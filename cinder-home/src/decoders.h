// decoders.h — the decoders (MP3, AAC, lossless), then the radio/DLNA/AirPlay output and the AirPlay receiver.
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// ── Decoders: MP3 by minimp3; AAC (LC, HE-AAC, HE-AAC v2) by Fraunhofer's FDK, reached by dlopen ──
// Cinder's own build of the current upstream (fdk-aac 2.0.3, cinder-aac/build_fdk.sh), shipped with
// the Wi-Fi option, comes first: the streams come from any station, or from anyone on the network
// with "Play to this player" on, and the firmware's libFraunhoferAAC.so is a 2016-compiler build
// shipped in 2019, without the decoder's fixes since (docs/AUDIT_2026-11-11.md row 8). The firmware's
// is the fallback. Same C interface. Checked 2026-11-15 under qemu (cinder-aac/test/dec_test.c): the
// two agree to 1 LSB on AAC-LC and to -91 dBFS on BBC World Service's HE-AAC; 2026-11-05 the
// firmware's matched ffmpeg on AAC-LC (FIP, Radio Paradise) and HE-AAC v2. Output: interleaved 16-bit.
struct Fdk {
    void* (*open)(int transport, unsigned layers);
    int (*fill)(void*, unsigned char** buf, const unsigned* size, unsigned* valid);
    int (*decode)(void*, short* pcm, int size, unsigned flags);
    const int* (*info)(void*);  // CStreamInfo begins sampleRate, frameSize, numChannels
    void (*close)(void*);
};

static const Fdk* fdk_get() {
    static Fdk f;
    static int state = 0;  // 0 untried, 1 loaded, -1 absent
    if (state == 0) {
        const char* name = "/system/vendor/cinder/wifi/libfdk-aac-dec.so";
        void* l = ::dlopen(name, RTLD_NOW | RTLD_LOCAL);
        if (!l) l = ::dlopen(name = "libFraunhoferAAC.so", RTLD_NOW | RTLD_LOCAL);
        if (l) {
            f.open = (void* (*)(int, unsigned))::dlsym(l, "aacDecoder_Open");
            f.fill = (int (*)(void*, unsigned char**, const unsigned*, unsigned*))::dlsym(l, "aacDecoder_Fill");
            f.decode = (int (*)(void*, short*, int, unsigned))::dlsym(l, "aacDecoder_DecodeFrame");
            f.info = (const int* (*)(void*))::dlsym(l, "aacDecoder_GetStreamInfo");
            f.close = (void (*)(void*))::dlsym(l, "aacDecoder_Close");
        }
        state = l && f.open && f.fill && f.decode && f.info && f.close ? 1 : -1;
        char m[128];
        std::snprintf(m, sizeof m, state == 1 ? "radio: AAC decoder = %s" : "radio: no AAC decoder", name);
        clog_(m);
    }
    return state == 1 ? &f : nullptr;
}

enum { RADIO_PCM_MAX = 16384 };  // shorts: 8 channels x 2048 (HE-AAC) and MP3's 1152 x 2 both fit

// What can make a stream break up, counted for the log (#55: "interrupted by random noises every
// couple of seconds"): the output running dry, frames the decoder could not use, and seconds spent
// waiting on the network. Reported once a minute while any of them moves.
static unsigned g_radio_xruns = 0, g_radio_bad = 0, g_radio_waits = 0;

struct RadioDec {
    bool aac = false;
    mp3dec_t mp3;
    void* h = nullptr;
    int errors = 0;  // damaged AAC frames in a row
    bool open(bool is_aac) {
        aac = is_aac;
        if (!aac) { mp3dec_init(&mp3); return true; }
        const Fdk* f = fdk_get();
        h = f ? f->open(2 /*TT_MP4_ADTS*/, 1) : nullptr;
        return h != nullptr;
    }
    ~RadioDec() { if (h) fdk_get()->close(h); }
    // One step over b[0..n): >0 = that many frames of interleaved PCM (`ch` channels at `hz`),
    // 0 = bytes taken (*used) but no sound yet, -1 = needs more bytes, -2 = cannot decode this.
    int step(const unsigned char* b, size_t n, size_t* used, short* pcm, int* hz, int* ch) {
        *used = 0;
        if (!aac) {
            // minimp3 reads a frame cut off by the end of the buffer as junk: it skips those bytes
            // and resets, losing the bits the next frame borrows. Decoding to the last byte of each
            // network read did that ~200 times a minute: the noise in #55. 4 KB holds a whole frame
            // (1,441 bytes at most) and the next one's header.
            if (n < 4096) return -1;
            mp3dec_frame_info_t info;
            int s = mp3dec_decode_frame(&mp3, b, (int)n, pcm, &info);
            if (info.frame_bytes == 0) return -1;
            if (s == 0) ++g_radio_bad;  // skipped bytes that were not a frame
            *used = (size_t)info.frame_bytes;
            *hz = info.hz;
            *ch = info.channels;
            return s;
        }
        const Fdk* f = fdk_get();
        int e = f->decode(h, pcm, RADIO_PCM_MAX, 0);
        if (e == 0) {
            const int* si = f->info(h);
            errors = 0;
            *hz = si[0];
            *ch = si[2];
            return si[2] >= 1 && si[1] * si[2] <= RADIO_PCM_MAX ? si[1] : 0;
        }
        if (e >= 0x2000 && e < 0x3000) return -2;  // an initialisation error: a kind of AAC it lacks
        if (e != 0x1002 /*AAC_DEC_NOT_ENOUGH_BITS*/) {  // skipped a damaged frame
            ++g_radio_bad;
            return ++errors > 500 ? -2 : 0;
        }
        if (n == 0) return -1;
        unsigned char* p = (unsigned char*)b;
        unsigned size = (unsigned)n, valid = (unsigned)n;
        f->fill(h, &p, &size, &valid);
        *used = n - valid;
        return *used ? 0 : -1;
    }
};

#include "radio_out.h"   // the radio/DLNA/AirPlay output: jack or Bluetooth bridge, resampled

static void* radio_thread(void*) {
    g_radio_alive = 1;
    if (g_radio_bt) { g_ldac_alive = 1; }
    pthread_mutex_lock(&g_radio_mu);
    std::string url = g_radio_url;
    pthread_mutex_unlock(&g_radio_mu);
    std::string note, title, ctype;
    static unsigned char buf[16384];
    int fd = -1;
    pid_t pid = -1;
    long metaint = 0;
    std::shared_ptr<HlsJob> hls_job;
    std::vector<unsigned char> in;
    // Connect; a playlist link is followed to its first stream (twice at most), an HLS playlist
    // goes to the HLS thread.
    for (int hop = 0; hop < 3 && g_radio_run; hop++) {
        ::unlink(RADIO_HDR);
        pid = radio_spawn(url, &fd, true);
        if (pid < 0) { note = "Could not start the download"; break; }
        ssize_t n = 0;
        for (int waited = 0; n == 0 && waited < 25 && g_radio_run; waited++) n = radio_read(fd, buf, sizeof buf);
        if (n <= 0) { note = radio_fail_note(); break; }
        ctype = radio_header("content-type");
        for (char& c : ctype) c = (char)std::tolower((unsigned char)c);
        std::string head((const char*)buf, (size_t)n);
        const bool list = ctype.find("mpegurl") != std::string::npos || ctype.find("scpls") != std::string::npos ||
                          head.compare(0, 7, "#EXTM3U") == 0 || head.compare(0, 10, "[playlist]") == 0;
        if (list)
            hls::whole_list(head, [&](unsigned char* b, size_t cap) {
                return g_radio_run ? radio_read(fd, b, cap) : (ssize_t)-1;
            }, now_ms);
        if (list && head.find("#EXT-X-") != std::string::npos) {
            radio_reap(pid, fd); pid = -1; fd = -1;
            hls_job = radio_hls_start(url, &fd);
            if (!hls_job) { note = "Could not start the download"; break; }
            n = 0;
            for (int waited = 0; n == 0 && waited < 45 && g_radio_run; waited++) n = radio_read(fd, buf, sizeof buf);
            if (n <= 0) {
                pthread_mutex_lock(&g_radio_mu);
                note = hls_job->note.empty() ? std::string(radio_fail_note()) : hls_job->note;
                pthread_mutex_unlock(&g_radio_mu);
                break;
            }
            ctype.clear();  // HLS: the bytes say AAC or MP3
            in.assign(buf, buf + n);
            break;
        }
        if (list) {
            std::string next = radio_playlist_url(head);
            radio_reap(pid, fd); pid = -1; fd = -1;
            if (next.empty()) { note = "The playlist names no stream"; break; }
            url = next;
            continue;
        }
        if (ctype.find("ogg") != std::string::npos || ctype.find("opus") != std::string::npos) {
            note = "Ogg and Opus stations are not supported yet";
            break;
        }
        metaint = std::atol(radio_header("icy-metaint").c_str());
        in.assign(buf, buf + n);
        break;
    }
    if (note.empty() && !in.empty()) {
        static short pcm[RADIO_PCM_MAX];
        static short st[RADIO_PCM_MAX];
        RadioDec dec;
        RadioOut out;
        bool opened = false, playing_said = false;
        IcySplit icy(metaint);
        std::vector<unsigned char> audio;
        size_t junk = 0;
        // Audio into `audio`; a new song title goes straight to the page.
        auto take = [&](const unsigned char* b, size_t n) {
            if (icy.feed(b, n, audio, title) && opened) radio_say("playing", title, "");
        };
        take(in.data(), in.size());
        // Buffer about two seconds of a 128 kbit/s stream before the first sound, so a weak link
        // does not stutter at the start.
        while (g_radio_run && audio.size() < 32768) {
            ssize_t n = radio_read(fd, buf, sizeof buf);
            if (n < 0) break;
            take(buf, (size_t)n);
        }
        // The header says which decoder; a station that does not say (or HLS) is told by its bytes.
        const bool flac = lossless::is_flac(audio.data(), audio.size()) || ctype.find("flac") != std::string::npos;
        const bool wav = !flac && (lossless::is_wav(audio.data(), audio.size()) || ctype.find("wav") != std::string::npos);
        const bool aac = !flac && !wav && (ctype.find("aac") != std::string::npos ||
                         (ctype.find("mpeg") == std::string::npos && hls::is_adts(audio.data(), audio.size())));
        const char* kind = flac ? "FLAC" : wav ? "WAV" : aac ? "AAC" : "MP3";
        // Decoded PCM to the output: opened at the first frame's rate, reopened if the rate changes,
        // mono and multichannel down to stereo. False = stop (`note` says why).
        auto emit = [&](const short* pcm, int frames, int hz, int ch) -> bool {
            // A broken header can say 0 Hz, and resampling from that never ends.
            if (hz < 8000 || hz > 384000) return false;
            // Paused: the download waits unread, the output (and the codec or Bluetooth) is free.
            if (g_radio_paused && g_radio_run) {
                if (opened) { radio_out_close(out); opened = false; }
                clog_("radio: paused");
                while (g_radio_paused && g_radio_run) usleep(100000);
                if (g_radio_run) clog_("radio: going on from the pause");
            }
            if (opened && (unsigned)hz != out.src_rate) {
                // The stream changed rate (an HLS stream switching, a station restarting).
                if (out.fd >= 0) { out.src_rate = (unsigned)hz; out.pos = 0; }
                else { radio_out_close(out); opened = false; }
            }
            if (!opened) {
                if (!radio_out_open(out, (unsigned)hz, g_radio_bt)) {
                    note = g_radio_bt ? "Bluetooth would not take the stream" : "The headphone output is busy";
                    return false;
                }
                opened = true;
                char m[160];
                std::snprintf(m, sizeof m, "radio: playing %s%s %d Hz %d ch, %s at %u Hz", kind,
                              hls_job ? " (HLS)" : "", hz, ch, g_radio_bt ? "Bluetooth" : "the jack", out.rate);
                clog_(m);
            }
            const short* frame = pcm;
            if (ch != 2) {
                // Mono to both sides; more than two channels: the first two (front left, right).
                for (int i = 0; i < frames; i++) {
                    st[2 * i] = pcm[i * ch];
                    st[2 * i + 1] = pcm[i * ch + (ch > 1 ? 1 : 0)];
                }
                frame = st;
            }
            if (!radio_out_write(out, frame, (unsigned)frames)) { note = "The output closed"; return false; }
            {
                static long long said_ms = 0;
                static unsigned said[3] = { 0, 0, 0 };
                const long long t = now_ms();
                const unsigned now[3] = { g_radio_xruns, g_radio_bad, g_radio_waits };
                if (t - said_ms >= 60000) {
                    if (now[0] != said[0] || now[1] != said[1] || now[2] != said[2]) {
                        char m[160];
                        std::snprintf(m, sizeof m, "radio: last minute — %u underruns, %u bad frames, %u s waiting "
                                      "for the network", now[0] - said[0], now[1] - said[1], now[2] - said[2]);
                        clog_(m);
                    }
                    said_ms = t;
                    std::memcpy(said, now, sizeof said);
                }
            }
            if (!playing_said) { radio_say("playing", title, ""); playing_said = true; }
            return true;
        };
        // FLAC and WAV pull their bytes: `audio`, then the download, until it ends.
        bool ended = false;
        // The network, once sound is playing: nothing for 50 ms feeds the output 50 ms of silence.
        // Left unfed, the jack's hardware ring kept cycling its last second of audio until the
        // underrun was noticed: the "loop machine" when Wi-Fi went off (#59).
        unsigned starved = 0;
        auto net_read = [&]() -> ssize_t {
            if (!opened || g_radio_paused) return radio_read(fd, buf, sizeof buf);
            ssize_t n = radio_read(fd, buf, sizeof buf, 50);
            if (n != 0) {
                if (n > 0 && starved >= 20) {
                    char m[96];
                    std::snprintf(m, sizeof m, "radio: the network is back after %u s of silence", starved / 20);
                    clog_(m);
                }
                starved = 0;
                return n;
            }
            static const short quiet[2 * 4800] = {};
            if (++starved == 1) clog_("radio: nothing from the network — silence until it returns");
            if (starved % 20 == 0) ++g_radio_waits;  // a second with nothing from the network
            radio_out_write(out, quiet, std::min(out.src_rate / 20, 4800u));
            return 0;
        };
        auto more = [&]() -> bool {
            while (g_radio_run) {
                ssize_t n = net_read();
                if (n < 0) { ended = true; return false; }
                if (n > 0) { take(buf, (size_t)n); return true; }
            }
            return false;
        };
        struct Pull { std::vector<unsigned char>* audio; size_t at; decltype(more)* read_more; };
        Pull pull = { &audio, 0, &more };
        auto pull_read = [](void* c, unsigned char* o, size_t n) -> size_t {
            Pull* p = (Pull*)c;
            while (p->at == p->audio->size()) {
                p->audio->clear();
                p->at = 0;
                if (!(*p->read_more)()) return 0;
            }
            size_t k = std::min(n, p->audio->size() - p->at);
            std::memcpy(o, p->audio->data() + p->at, k);
            p->at += k;
            return k;
        };
        if (flac) {
            lossless::Flac f;
            if (!f.open(pull_read, &pull)) {
                if (g_radio_run) note = "This FLAC stream could not be read";
            } else {
                const int ch = f.ch();
                const size_t cap = RADIO_PCM_MAX / (ch < 2 ? 2 : ch);
                size_t got;
                while (g_radio_run && (got = f.next(pcm, cap)) > 0)
                    if (!emit(pcm, (int)got, (int)f.hz(), ch)) break;
            }
        } else if (wav) {
            lossless::Wav w;
            int h;
            while ((h = lossless::wav_header(audio.data(), audio.size(), &w)) == -1 && audio.size() < (1u << 20) && more()) {}
            if (h != 1) {
                if (g_radio_run) note = w.problem ? w.problem : "This WAV stream could not be read";
            } else {
                pull.at = w.data_at;
                const size_t bpf = (size_t)w.ch * (size_t)(w.bits / 8);
                const size_t cap = RADIO_PCM_MAX / (w.ch < 2 ? 2 : (size_t)w.ch);
                static unsigned char raw[RADIO_PCM_MAX * 4];
                while (g_radio_run) {
                    size_t got = 0, k;
                    while (got < cap * bpf && (k = pull_read(&pull, raw + got, cap * bpf - got)) > 0) got += k;
                    const size_t frames = got / bpf;
                    if (!frames) break;
                    lossless::to_s16(raw, frames * (size_t)w.ch, w.bits, pcm);
                    if (!emit(pcm, (int)frames, (int)w.hz, w.ch)) break;
                }
            }
        }
        if (flac || wav) {
            // A controller's link is one song: its end is the normal end, not a fault.
            if (ended && note.empty() && g_radio_station > -2) note = "The station stopped sending";
        } else if (!dec.open(aac)) { note = "This player has no AAC decoder"; g_radio_run = 0; }
        while (g_radio_run && !flac && !wav) {
            size_t used = 0;
            while (g_radio_run) {
                size_t k = 0;
                int hz = 0, ch = 0;
                const int frames = dec.step(audio.data() + used, audio.size() - used, &k, pcm, &hz, &ch);
                used += k;
                if (frames == -1) break;  // needs more data
                if (frames == -2) { note = "This station's format is not supported"; g_radio_run = 0; break; }
                if (frames == 0) {
                    // Bytes with no sound before the first frame: an MP3 decoder skips tags and
                    // junk; the AAC decoder takes whole buffers in, so it is allowed more.
                    if (!opened && (junk += k) > (aac ? 524288u : 65536u)) {
                        note = "This station's format is not supported";
                        g_radio_run = 0;
                    }
                    continue;
                }
                if (!emit(pcm, frames, hz, ch)) { g_radio_run = 0; break; }
            }
            audio.erase(audio.begin(), audio.begin() + (long)used);
            if (!g_radio_run) break;
            ssize_t n = net_read();
            if (n == 0 && !opened) ++g_radio_waits;  // a second with nothing from the network
            if (n < 0) {
                // A controller's link is one song: its end is the normal end, not a fault.
                note = g_radio_station <= -2 ? "" : "The station stopped sending";
                if (hls_job) {
                    pthread_mutex_lock(&g_radio_mu);
                    if (!hls_job->note.empty()) note = hls_job->note;
                    pthread_mutex_unlock(&g_radio_mu);
                }
                break;
            }
            take(buf, (size_t)n);
        }
        // Ended with no sound at all: a server's error page, not a song.
        if (note.empty() && !playing_said && g_radio_run) note = radio_fail_note();
        radio_out_close(out);
    } else if (note.empty() && g_radio_run) {
        note = radio_fail_note();
    }
    if (hls_job) hls_job->go = 0;
    radio_reap(pid, fd);
    ::unlink(RADIO_HDR);
    {
        char m[200];
        std::snprintf(m, sizeof m, "radio: stopped%s%s", note.empty() ? "" : " — ", note.c_str());
        clog_(m);
    }
    radio_say("off", "", note);
    if (g_radio_bt) { g_ldac_run = 0; g_ldac_alive = 0; }
    g_radio_run = 0;
    g_radio_alive = 0;
    return nullptr;
}

static void radio_bt_source(bool on) {
    amb_guarded_source("radio: SetCurrentSource", on);
    g_radio_source_held = on;
}

// Stop the radio and wait (at most 2 s) for its output to be free. `why` goes to the page.
static void radio_yield(const char* why) {
    if (!g_radio_alive) return;
    g_radio_run = 0;
    if (g_radio_bt) g_ldac_run = 0;
    for (int i = 0; i < 400 && g_radio_alive; i++) usleep(5000);
    if (g_radio_source_held && !g_radio_alive) radio_bt_source(false);
    if (why && *why) radio_say("off", "", why);
    clog_(g_radio_alive ? "radio: yield TIMED OUT" : "radio: the output is free");
}

// Play `url` as station `idx` (-2: a link a DLNA controller sent, Settings > Wi-Fi > Options >
// Play to this player; -3: a song from a media server, Settings > Wi-Fi > Media servers). Both are
// songs, not stations: they end, and an end is not a failure.
static void radio_start(int idx, const char* url);
static void radio_play() {
    char url[600];
    int idx = cinder_take_radio(url, (int)sizeof url);
    if (idx < 0) return;
    radio_start(idx, url);
}

static void radio_start(int idx, const char* url) {
    radio_yield(nullptr);
    // A stream that did not end in time still holds the buffers, and its end would stop this one.
    if (g_radio_alive) { radio_say("off", "", "The output is in use"); return; }
    g_radio_paused = 0;
    g_radio_station = idx;
    if (::access(RADIO_CURL, X_OK) != 0) { radio_say("off", "", "Needs the Wi-Fi option"); return; }
    const bool bridge = g_ldac_alive && !g_amb_bt_alive;
    if (g_msc_active || g_rx_active || g_fm_on || bridge) {
        radio_say("off", "", g_fm_on ? "FM radio is using the output" : "The output is in use");
        return;
    }
    // Music and a soundscape give the output up first.
    if (g_playing) {
        set_transport(false);
        run_guarded("radio: pause", 6, []() { cinder_audio_pause(); });
    }
    if (g_amb_alive) g_amb_run = 0;
    if (g_amb_bt_alive) { g_amb_bt_run = 0; g_ldac_run = 0; }
    for (int i = 0; i < 60 && (g_amb_alive || g_amb_bt_alive); i++) usleep(5000);
    if (g_amb_bt_source_held && !g_amb_bt_alive) amb_bt_source(false);
    g_radio_bt = g_bt_link_last == 1;
    if (!g_radio_bt && !amb_can_play_jack()) { radio_say("off", "", "The headphone output cannot be opened"); return; }
    if (g_radio_bt) {
        amb_guarded("radio: codec", apply_bt_codec);
        radio_bt_source(true);
        g_ldac_run = 1;
    }
    pthread_mutex_lock(&g_radio_mu);
    g_radio_url = url;
    pthread_mutex_unlock(&g_radio_mu);
    radio_say("connecting", "", "");
    g_radio_run = 1;
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
    pthread_attr_setstacksize(&at, 256 * 1024);   // the decoder's state is ~7 KB; frames are static
    pthread_t th;
    g_radio_alive = 1;                 // from here, not from the thread's first line: see amb_spawn
    if (g_radio_bt) g_ldac_alive = 1;
    if (pthread_create(&th, &at, radio_thread, nullptr) != 0) {
        g_radio_run = g_radio_alive = 0;
        if (g_radio_bt) { g_ldac_run = g_ldac_alive = 0; radio_bt_source(false); }
        radio_say("off", "", "Could not start the player");
    }
    pthread_attr_destroy(&at);
    clog_("radio: play requested");
}

static void radio_act(int act) {
    if (act == CINDER_ACT_RADIO_OPEN) {
        std::string text;
        if (FILE* f = std::fopen("/contents/cinder_radio.txt", "r")) {
            char b[4096];
            size_t n;
            while ((n = std::fread(b, 1, sizeof b, f)) > 0 && text.size() < 65536) text.append(b, n);
            std::fclose(f);
        }
        cinder_set_radio_stations(text.c_str());
        return;
    }
    if (act == CINDER_ACT_RADIO_PLAY) { radio_play(); return; }
    if (act == CINDER_ACT_RADIO_STOP) radio_yield("");
}

// Render thread, once a second: hand the status to the UI, and give the transmitter's source back
// once a Bluetooth play has ended.
static void radio_tick() {
    std::string st;
    pthread_mutex_lock(&g_radio_mu);
    bool dirty = g_radio_dirty;
    if (dirty) { st = g_radio_status; g_radio_dirty = false; }
    pthread_mutex_unlock(&g_radio_mu);
    if (dirty) cinder_set_radio_status(st.c_str());
    if (g_radio_source_held && !g_radio_alive) radio_bt_source(false);
    // A DLNA controller's Play or Stop.
    char url[1024];
    const int ask = cinder_renderer_take(url, (int)sizeof url);
    if (ask == 1) {
        clog_("radio: a network controller asked to play");
        radio_start(-2, url);
    } else if (ask == 5) {
        clog_("radio: a song from a media server");
        radio_start(-3, url);
    } else if (ask == 6 && g_radio_station == -3 && g_radio_alive) {
        g_radio_paused = 1;
    } else if (ask == 7) {
        if (g_radio_station == -3 && g_radio_alive && g_radio_paused) {
            g_radio_paused = 0;
        } else {
            clog_("radio: the paused server song had ended; playing it again from the start");
            radio_start(-3, url);
        }
    } else if (ask == 2 && g_radio_station == -2 && g_radio_alive) {
        g_radio_paused = 0;
        radio_yield(nullptr);
    } else if (ask == 3 && g_radio_station == -2 && g_radio_alive) {
        g_radio_paused = 1;
    } else if (ask == 4) {
        if (g_radio_station == -2 && g_radio_alive && g_radio_paused) {
            g_radio_paused = 0;
        } else {
            clog_("radio: the paused stream had ended; playing it again from the start");
            radio_start(-2, url);
        }
    }
}


#include "airplay_rx.h"   // the AirPlay receiver: shairport-sync, its audio and its metadata

static void ambient_tick() {
    int ma = 0, mm = 0;
    const int sound = cinder_get_ambient(&ma, &mm);
    g_amb_want_sound = sound;
    g_amb_milli_alone = ma;
    g_amb_milli_music = mm;
    const bool music = amb_music_on();
    const bool bridge = g_ldac_alive && !g_amb_bt_alive;          // USB-DAC or FM over Bluetooth
    const bool fm_jack = g_fm_on && !bridge;                       // the radio on the jack
    const bool busy = g_msc_active || g_rx_active || fm_jack || g_radio_alive || g_ap_out_open;
    amb_write_control(sound, sound ? ((music || g_fm_on) ? mm : ma) : 0);

    const bool off = !sound || ma <= 0;      // a running player fades itself out and finishes
    const bool want = !off && !music && !bridge && !busy && now_ms() >= g_amb_hold_until;
    const bool want_bt = want && g_bt_link_last == 1;
    // A reason to stop that is not "switched off": stop at once.
    if (g_amb_alive && !off && (!want || want_bt)) g_amb_run = 0;
    if (g_amb_bt_alive && !off && (!want || !want_bt)) { g_amb_bt_run = 0; g_ldac_run = 0; }
    if (g_amb_bt_source_held && !g_amb_bt_alive) {
        amb_bt_source(false);
        if (!g_amb_bt_streamed) g_amb_bt_retry_at = now_ms() + 15000;   // do not flap the radio
    }
    if (want && !g_amb_alive && !g_amb_bt_alive) {
        if (want_bt) {
            if (now_ms() >= g_amb_bt_retry_at) amb_bt_start();
        } else if (amb_can_play_jack()) {
            g_amb_run = 1;
            g_amb_route = 6;
            amb_spawn(amb_jack_thread);
        }
    }

    int code;
    if (!sound) code = 0;
    else if (bridge) code = 4;
    else if (music) code = mono_shim_seen() == 1 ? 1 : 5;
    else if (busy) code = 7;
    else if (g_amb_alive || g_amb_bt_alive) code = (int)g_amb_route;
    else if (want && !want_bt && !amb_can_play_jack()) code = 7;
    else code = ma > 0 ? 6 : 0;
    if (code != g_amb_route_sent) {
        g_amb_route_sent = code;
        cinder_set_ambient_route(code);
    }
}

// Sound > Advanced > Volume curve (player/cinder-ui/src/vol_curve.rs). The owner's curve is built
// by the setuid cinder-voltable from the player's own table (src/vol_curve.h) and written into the
// codec now; /contents/cinder_voltable.conf then says `curve,stock,P0,...` so the launcher applies
// it at every start. The keyword it replaced (stock, wm1a, w1, eu or region) is kept in
// cinder_voltable.prev and put back when the curve is switched off. GUARD_FATAL, like apply_dac_eq:
// the volume helper owns a child.
static const char kVolConf[] = "/contents/cinder_voltable.conf";
static const char kVolPrev[] = "/contents/cinder_voltable.prev";

static void vol_read_word(const char* path, char* out, size_t n) {
    out[0] = 0;
    FILE* f = std::fopen(path, "r");
    if (!f) return;
    if (!std::fgets(out, (int)n, f)) out[0] = 0;
    std::fclose(f);
    out[std::strcspn(out, " \t\r\n")] = 0;
}

static bool vol_write_word(const char* path, const char* word) {
    char tmp[96];
    std::snprintf(tmp, sizeof tmp, "%s.tmp", path);
    FILE* f = std::fopen(tmp, "w");
    if (!f) return false;
    const bool ok = std::fprintf(f, "%s\n", word) > 0 && std::fclose(f) == 0;
    if (!ok) { ::unlink(tmp); return false; }
    return ::rename(tmp, path) == 0;
}

void apply_vol_curve() {
    if (g_msc_active) {
        clog_("volume curve: the drive is with the PC — not applied; change it again afterwards");
        return;
    }
    unsigned char p[7];
    char conf[96], m[200];
    vol_read_word(kVolConf, conf, sizeof conf);
    if (cinder_get_vol_curve(p) == 7) {
        char args[64], word[80];
        std::snprintf(args, sizeof args, "curve stock %d %d %d %d %d %d %d",
                      p[0], p[1], p[2], p[3], p[4], p[5], p[6]);
        std::snprintf(word, sizeof word, "curve,stock,%d,%d,%d,%d,%d,%d,%d",
                      p[0], p[1], p[2], p[3], p[4], p[5], p[6]);
        const int code = volume_tools::device.curve(p);
        bool saved = false;
        if (code == 0) {
            // Keep what the installer chose, once: a second curve must not overwrite it.
            if (std::strncmp(conf, "curve,", 6) != 0)
                vol_write_word(kVolPrev, conf[0] ? conf : "stock");
            saved = vol_write_word(kVolConf, word);
        }
        std::snprintf(m, sizeof m, "volume curve: %s -> rc=%d%s", args, code,
                      code == 0 ? (saved ? " (applied, saved for every start)" : " (applied; the conf did not save)")
                                : code == 4 ? " (no Sony table found)" : " (not applied)");
        clog_(m);
        return;
    }
    // Off: the installer's choice comes back.
    if (std::strncmp(conf, "curve,", 6) != 0) return;   // nothing of ours to undo
    char prev[32];
    vol_read_word(kVolPrev, prev, sizeof prev);
    static const char* const ok[] = { "stock", "wm1a", "w1", "eu", "region" };
    bool known = false;
    for (const char* k : ok) known |= std::strcmp(prev, k) == 0;
    if (!known) std::snprintf(prev, sizeof prev, "stock");
    vol_write_word(kVolConf, prev);
    ::unlink(kVolPrev);
    if (std::strcmp(prev, "region") == 0) {
        // The boot script's own table is the region one, and nothing can reload it now.
        clog_("volume curve: off — the region curve comes back at the next start");
        return;
    }
    const int code = volume_tools::device.preset(prev);
    std::snprintf(m, sizeof m, "volume curve: off -> %s rc=%d", prev, code);
    clog_(m);
}

// A seek owed at the end of the frame, -1 = nothing owed: a rail drop banks one (scrub_tick makes
// it), and so does the Winamp skin's stop.
static int  g_seek_pending_ms = -1;

// What is making the sound when it is not the library (cinder.h CINDER_LIVE_*), 0 = the library.
// A media server's song (station -3) is left to the FFI, which already shows it.
static int live_source(bool* playing) {
    *playing = true;
    if (g_radio_alive && g_radio_station >= -2) {
        *playing = !g_radio_paused;
        return g_radio_station == -2 ? CINDER_LIVE_DLNA : CINDER_LIVE_RADIO;
    }
    if (g_ap_out_open) return CINDER_LIVE_AIRPLAY;
    if (g_fm_on) return CINDER_LIVE_FM;
    if (g_rx_active) { *playing = g_rx_phase == 3; return CINDER_LIVE_RECEIVER; }   // 1-2: no sound yet
    // The cached flag, not gadget_in_dac_mode(): that runs getprop (~47 ms) and this is every second.
    // A song started while the DAC is on is what is heard, so it is what is shown.
    if (cinder_get_usb_dac() != 0 && !(g_playing && cinder_audio_is_playing()))
        return CINDER_LIVE_USB_DAC;
    return 0;
}

static void live_report() {
    bool playing;
    const int kind = live_source(&playing);
    cinder_set_live_source(kind, playing ? 1 : 0);
}

// While a live source has the sound the transport keys are its own: Play/Pause pauses a stream
// and ends AirPlay or FM; skips do nothing. They used to reach the hidden library, which stopped
// the stream and resumed an album Now Playing was not showing.
static bool g_alarm_carry = false;   // the alarm's Play is for the library, whatever else is on

static bool live_transport(int act) {
    if (g_alarm_carry) return false;
    if (act != CINDER_ACT_PLAYPAUSE && act != CINDER_ACT_NEXT && act != CINDER_ACT_PREV
        && act != CINDER_ACT_NEXT_ALBUM && act != CINDER_ACT_PREV_ALBUM) return false;
    bool playing;
    const int kind = live_source(&playing);
    if (!kind) return false;
    if (act == CINDER_ACT_PLAYPAUSE) {
        switch (kind) {
            case CINDER_LIVE_RADIO: case CINDER_LIVE_DLNA:
                g_radio_paused = playing ? 1 : 0;
                clog_(playing ? "live: Play/Pause -> stream paused" : "live: Play/Pause -> stream going on");
                break;
            case CINDER_LIVE_AIRPLAY: clog_("live: Play/Pause -> AirPlay ended"); airplay_yield(); break;
            case CINDER_LIVE_FM: clog_("live: Play/Pause -> FM off"); run_guarded("live: FM off", 8, fm_off_now); break;
            default: break;   // the receiver and the USB DAC: the other device has the transport
        }
    }
    live_report();
    return true;
}

// run_guarded for what the user pressed: with CINDER_ASYNC_PLAYER the player calls in `fn` go to the
// player's thread and this returns at once, so `fn` sees 0 for them and what fails later comes
// back through player_worker_tick(). A ZAPPIN preview acts on the answers, so it keeps waiting.
static void run_handed_over(const char* what, unsigned timeout, void (*fn)()) {
    worker::defer(!g_zappin.owns_sequence && !g_zappin.active);
    run_guarded(what, timeout, fn);
    worker::defer(false);
}

void carry_out(int act);

// The computer may have changed the settings files (by hand, or with the settings page on the themes
// site). v0.5 takes them again and names the actions its own rows would have asked for, each guarded
// as it always is. After exit_usb_msc's guard, not inside it: the guards share one jump buffer.
static void settings_after_usb() {
    int acts[16];
    const int n = cinder_settings_reread(acts, 16);
    for (int i = 0; i < n; i++) {
        char m[64];
        std::snprintf(m, sizeof m, "usb-msc: settings changed on the computer, action %d", acts[i]);
        clog_(m);
        carry_out(acts[i]);
    }
}

void carry_out(int act) {
    // Music, radio or a cast picked while receiving: the UI has turned the switch off, and Sony's
    // player is released until receiver mode is left, so that comes first, to the end. The switch
    // itself has nothing after it to wait for.
    if (g_rx_active && !cinder_get_rx_on()) apply_receiver(act != CINDER_ACT_RX_CHANGED);
    if (g_bringup_settled) post_up();   // the sound chain is in place before anything acts on it
    if (live_transport(act)) return;
    zappin_clear_stale_handoff_for_action(act);
    if (g_zappin.owns_sequence && g_zappin.active
        && (act == CINDER_ACT_NEXT || act == CINDER_ACT_PREV)) {
        if (act == CINDER_ACT_NEXT)
            run_guarded("ZAPPIN: next preview candidate", 10, []() { zappin_advance(true); });
        else
            run_guarded("ZAPPIN: previous preview candidate", 10, []() { zappin_advance(false); });
        return;
    }
    const bool transport = act == CINDER_ACT_NEXT
        || act == CINDER_ACT_PREV || act == CINDER_ACT_NEXT_ALBUM || act == CINDER_ACT_PREV_ALBUM
        || act == CINDER_ACT_REPEAT_CHANGED;
    if (g_zappin.owns_sequence && transport) {
        // PlayerService currently holds only the preview URI. Restore the selected candidate's
        // normal queue before applying an ordinary transport command to that queue.
        g_zappin_transport_restore_succeeded = false;
        run_guarded("ZAPPIN: restore normal queue before transport", 12, []() {
            g_zappin_transport_restore_succeeded =
                zappin_restore_origin("ZAPPIN transport hand-over");
        });
        // Do not send a transport command to PlayerService if it still holds the one-URI preview.
        if (!g_zappin_transport_restore_succeeded) return;
    } else {
        zappin_cancel_for_action(act);
    }
    // PAINT THE UI'S ANSWER BEFORE DOING THE SLOW PART.
    //
    // The navigator has already updated itself by the time we get here — cinder_tap/cinder_input
    // flip the state and set the dirty flag, then hand back an action code. But the frame is not
    // painted until cinder_render_tick() runs, which is BELOW input_pump in the render loop, so
    // every control that triggers a Sony IPC call showed its new state only after that call
    // returned. Reported 2026-08-16 as "a bit of delay on the shuffle toggle showing": shuffle
    // re-issues the track sequence, and a SetTrackSequence + seek is a measured 360–450 ms round
    // trip. The toggle was already on; the glass just could not say so yet.
    //
    // One extra tick, and it is nearly free: the renderer is dirty-flag gated, so this costs a real
    // frame exactly when something changed (which is the case worth paying for) and returns
    // immediately otherwise — including on the housekeeping-driven calls into here, where nothing
    // has. Skipped entirely while the panel is dark, where there is nothing to show.
    //
    // The USB-MSC path already did this by hand for its own 8 s blocking call; this generalises it
    // to every action rather than to the one that was slow enough to notice first.
    if (g_screen_on) cinder_render_tick();

    // Every transport call is a PlayerService IPC call → guard it (same invariant as the EQ apply
    // and the now-playing poll): a hung/crashing PlayerService then skips that one action and the UI
    // keeps running, instead of tripping the per-frame watchdog into a fatal _exit/reboot. The
    // lambdas are non-capturing (g_playing is global) so they convert to run_guarded's fn pointer.
    switch (act) {
        case CINDER_ACT_ZAPPIN_START:
            if (g_fm_on || g_rx_active || cinder_get_usb_dac() != 0 || g_msc_active || gadget_in_dac_mode()) {
                // The FFI set its hold when it took the action; nothing was played, so release it
                // (the origin it just captured is the current state) instead of leaving resume
                // saves, play counts and scrobbles suppressed with no handoff ever coming.
                cinder_zappin_abandon();
                const bool owns = g_zappin.owns_sequence;   // an earlier pass's sample, if any
                g_zappin = ZappinShellState{};
                g_zappin.owns_sequence = owns;
                cinder_toast_key("Preview is unavailable in this audio mode");
                break;
            }
            run_guarded("ZAPPIN: start finite preview", 10, zappin_start);
            break;
        case CINDER_ACT_ZAPPIN_END:
            g_zappin.active = false;
            g_zappin.waiting_uri = false;
            g_zappin.started = false;
            set_transport(false);
            run_guarded("ZAPPIN: stop preview", 8, []() { cinder_audio_pause(); });
            break;
        case CINDER_ACT_ZAPPIN_FULL:
            run_guarded("ZAPPIN: play selected track in full", 12, []() {
                g_zappin.active = false;
                g_zappin.waiting_uri = false;
                g_zappin.started = false;
                cinder_resume_cancel();
                if (play_pending_sequence("ZAPPIN full track", PendingSequenceMode::StartNew)) {
                    g_zappin.owns_sequence = false;
                    zappin_arm_last_play_handoff(false, 0);
                } else {
                    cinder_audio_pause();
                    set_transport(false);
                    g_zappin.owns_sequence = true;
                    cinder_toast_key("No playable music queue");
                }
            });
            break;
        case CINDER_ACT_ZAPPIN_NEXT:
            run_guarded("ZAPPIN: next candidate", 10, []() { zappin_advance(true); });
            break;
        case CINDER_ACT_ZAPPIN_PREV:
            run_guarded("ZAPPIN: previous candidate", 10, []() { zappin_advance(false); });
            break;
        case CINDER_ACT_ZAPPIN_LENGTH:
            // FFI updates all not-yet-started candidate plans. The current sample keeps its
            // original bounded duration; the selected length takes effect at the next candidate.
            break;
        case CINDER_ACT_PLAYPAUSE:
            set_transport(!g_playing);
            run_handed_over("carry_out: play/pause", 12, []() {
                // End leaves PlayerService on the paused one-URI sample. Play — every Play while
                // the shell still owns that sample, whatever happened since — restores the saved
                // multi-track queue and its pre-preview bookmark. A Pause just pauses.
                if (g_zappin.owns_sequence && !g_zappin.active && g_playing) {
                    zappin_restore_origin("resume after ZAPPIN End");
                    return;
                }
                if (!g_zappin.owns_sequence && g_playing && resume_pending_sequence()) return;
                if (g_playing) cinder_audio_play(); else cinder_audio_pause();
            });
            break;
        case CINDER_ACT_NEXT:
            // ▷ CONSULTS THE QUEUE FIRST. A queue edit is deferred to a track boundary because
            // handing PlayerService a new sequence restarts the music — but a skip never reaches
            // that boundary, so NextTrack() walked the sequence the service was given BEFORE the
            // queue existed. The user got the album's next track, then the queue took over at the
            // boundary after it: "it jumps to what would be the next song excluding the queue, only
            // to skip it and go to the queue."
            //
            // Re-issuing here is free for the same reason it is free at a boundary: the current
            // track is being abandoned by intent, so there is no playback to preserve — which is
            // also why this passes restore_position = false and the queued track starts at 0.
            // cinder_prepare_skip_play returns 0 when the live sequence already leads with the
            // queue, so an ordinary skip through an album is one NextTrack and no rebuild.
            run_handed_over("carry_out: next", 8, []() {
                if (cinder_prepare_skip_play()) {
                    play_pending_sequence("skip into queue", PendingSequenceMode::StartNew);
                    clog_("transport: next -> user queue");
                    return;
                }
                // A file with a CUE sheet: the next CUE track is a seek inside it.
                const int cue = cinder_cue_skip(1);
                if (cue >= 0) {
                    cinder_notify_seek_ms(cue);
                    cinder_audio_seek_ms(cue);
                    clog_("transport: next -> next CUE track");
                    return;
                }
                cinder_audio_next_track();
            });
            break;
        case CINDER_ACT_PREV:
            // ◁ WITH A REWIND. The report was "no rewind in some queue situations", and this
            // button is the whole of it. It used to be an unconditional PrevTrack(), which has
            // two failure modes that look opposite but are the same missing rule:
            //   • at the HEAD of a sequence (single-track queue, or track 1 of an album you just
            //     tapped) there is nowhere to step back to, so ◁ did NOTHING;
            //   • mid-track it jumped to the previous track when the user meant "start this over".
            // Both are handled here: past the 3 s grace window ◁ restarts the track, and if
            // PrevTrack itself fails we restart rather than silently no-op. cinder_audio_seek_ms
            // is the proven path (it pauses, seeks and resumes — the engine refuses to seek while
            // streaming), and notify_seek re-anchors the bar so it doesn't drift back for a second.
            run_handed_over("carry_out: prev", 8, []() {
                // A file with a CUE sheet: the CUE track's start, or the one before, by seeking.
                const int cue = cinder_cue_skip(-1);
                if (cue >= 0) {
                    cinder_notify_seek_ms(cue);
                    cinder_audio_seek_ms(cue);
                    clog_("transport: prev -> CUE track");
                    return;
                }
                if (cinder_prev_means_restart()) {
                    cinder_notify_seek_ms(0);
                    cinder_audio_seek_ms(0);
                    clog_("transport: prev -> restart current track (past the 3 s grace)");
                    return;
                }
                if (cinder_prepare_previous_play()) {
                    // Paused stays paused, as Next does (it goes through the service's own
                    // NextTrack). The song is handed over now, so a resume the start left armed
                    // is spent: the first ▶ plays this one from 0:00.
                    const bool paused = !g_playing;
                    if (paused) cinder_resume_cancel();
                    play_pending_sequence("previous from Cinder history",
                                          paused ? PendingSequenceMode::LoadPaused : PendingSequenceMode::StartNew);
                    clog_("transport: prev -> Cinder playback history");
                    return;
                }
                int rc = cinder_audio_prev_track();
                if (rc != 0) {
                    cinder_notify_seek_ms(0);
                    cinder_audio_seek_ms(0);
                    char m[96];
                    std::snprintf(m, sizeof m, "transport: PrevTrack rc=%d (head of sequence) -> restart", rc);
                    clog_(m);
                }
            });
            break;
        case CINDER_ACT_NEXT_ALBUM: run_handed_over("carry_out: next album", 6, []() { cinder_audio_next_group(); }); break;
        case CINDER_ACT_PREV_ALBUM: run_handed_over("carry_out: prev album", 6, []() { cinder_audio_prev_group(); }); break;
        case CINDER_ACT_VOLUP:
        case CINDER_ACT_VOLDOWN:
            if (g_bt_vol_walk_alarm) bt_vol_walk_stop();   // the listener's hand wins
            // The rocker drives whichever output is actually carrying audio, and the two levels are
            // kept apart end to end (separate UI fields, separate persisted keys). On Bluetooth the
            // codec master is left exactly where the jack had it, so unplugging headphones doesn't
            // dump the headphone level into your ears.
            if (own_bt_volume_step(act == CINDER_ACT_VOLUP)) {
                // Cinder's own Bluetooth stack has the headphones (Phase 4a): see own_bt_volume_step.
            } else if (cinder_get_bt_route()) {
                // Not coalesced the way the amixer path is. That optimisation exists because an
                // amixer write costs a fork+exec of /bin/sh; this is a single IPC message, and on
                // the step fallback the calls are RELATIVE, so dropping one during a ramp loses a
                // step outright rather than being superseded by the next write.
                if (act == CINDER_ACT_VOLUP) run_guarded("carry_out: BT volume up",   4, []() { apply_bt_volume(true);  });
                else                         run_guarded("carry_out: BT volume down", 4, []() { apply_bt_volume(false); });
            } else {
                // apply the new UI volume to the hardware via the configured backend (guarded).
                // Defaults to the discovered control (amixer card0 'master volume' 0..120) with no
                // conf present; /contents/cinder_volume.conf overrides it.
                run_guarded("carry_out: volume", 4, apply_volume);
            }
            break;
        case CINDER_ACT_PLAY_INDEX:
            // Play the tapped track inside its album context: drain the pending-play URI list the
            // UI resolved (cinder_pending_play_*), hand PlayerService a NodeTrackSequence, start
            // at the tapped index. Guarded: JSON->Node + SetTrackSequence are Sony-service calls.
            // FM mixes with the player instead of giving way to it, so it goes off first (the
            // radio and AirPlay do in ambient_yield_for_music). Before the play, so that the
            // resume it arms is cancelled below.
            if (g_fm_on) run_guarded("carry_out: FM off for a song", 8, fm_off_now);
            run_handed_over("carry_out: play selected track", 10, []() {
                // The user chose their own sequence, so the one the last boot left behind is dead.
                // Without this a resume armed at boot would still be waiting, and the next ▶ after
                // a pause would drag playback back to wherever the previous session stopped.
                cinder_resume_cancel();
                const bool had_preview = g_zappin.owns_sequence || g_zappin.active;
                bool started = play_pending_sequence("play", PendingSequenceMode::StartNew);
                if (started) {
                    // A chosen row is a new ordinary play, even if it names the same URI as the
                    // preview. Ordinary music/books without a held preview must not start a poll.
                    const bool held_preview = cinder_zappin_abandon_for_normal_play() != 0;
                    if (held_preview) zappin_arm_last_play_handoff(false, 0);
                    g_zappin.active = false;
                    g_zappin.waiting_uri = false;
                    g_zappin.started = false;
                    g_zappin.owns_sequence = false;
                } else if (had_preview) {
                    // The service still holds a preview sample: pause it and keep owning it, so
                    // the next Play restores the pre-preview queue (the hold stays until then).
                    cinder_audio_pause();
                    set_transport(false);
                    g_zappin.active = false;
                    g_zappin.waiting_uri = false;
                    g_zappin.started = false;
                    cinder_toast_key("No playable music queue");
                } else {
                    // No preview: main's behaviour, the music is left alone. A handoff still
                    // pending from an earlier preview is released rather than left held.
                    cinder_zappin_abandon();
                }
                // An audiobook starts where the listener left it: the saved offset in the chapter
                // the sequence began on (0 for everything else). The same seek the boot resume does.
                // Always taken, so an offset armed for a play that failed cannot reach the next one.
                int book_ms = cinder_take_play_seek_ms();
                if (started && book_ms > 0) {
                    // After the start: handed over, it is not yet known to have worked.
                    worker::after_start([book_ms] { cinder_audio_seek_ms(book_ms); });
                    cinder_notify_seek_ms(book_ms);
                }
            });
            break;
        case CINDER_ACT_QUEUE_CHANGED:
            run_guarded("queue: apply now", 10, []() {
                if (cinder_take_queue_flush()) {
                    const auto mode = g_zappin_internal_mutation_had_state
                        ? PendingSequenceMode::StartNew
                        : PendingSequenceMode::RestoreIfSame;
                    const bool started = play_pending_sequence("queue", mode);
                    if (started && g_zappin_internal_mutation_had_state) {
                        g_zappin.owns_sequence = false;
                        zappin_arm_last_play_handoff(false, 0);
                    } else if (!started && g_zappin_internal_mutation_had_state) {
                        cinder_audio_pause();
                        set_transport(false);
                    }
                }
                g_zappin_internal_mutation_had_state = false;
            });
            break;
        case CINDER_ACT_EQ_CHANGED:
            // apply EQ to the DSP, guarded (a sound-service fault skips it, UI keeps running)
            run_guarded("carry_out: apply EQ to DSP", 6, apply_eq_fn);
            break;
        case CINDER_ACT_BATTERY_CARE_CHANGED:
            // apply the new battery-care (Itawari) state to PowerMgrServiceClient, guarded.
            run_guarded("carry_out: apply battery care", 6,
                        []() { cinder_power_set_battery_care(cinder_get_battery_care()); });
            break;
        case CINDER_ACT_SOUND_CHANGED:
            // apply the Sound screen's effect toggles to the DSP, guarded — and the EQ with them.
            // The A/B control switches a whole setup (effects + balance + EQ) through this single
            // action, because the shell only ever receives one action per input. apply_eq_fn writes
            // only the bands that differ from what was last sent, so on an ordinary effect toggle it
            // costs a compare and no IPC.
            run_guarded("carry_out: apply sound effects", 6, apply_sound_fn);
            run_guarded("carry_out: apply EQ with the sound setup", 6, apply_eq_fn);
            mono_flag_apply();   // a profile can carry mono: see apply_profile_if_switched
            // Source Direct holds the DAC EQ flat; a compare unless that is what just changed.
            run_watchdog_only("carry_out: DAC EQ with the sound setup", 6, apply_dac_eq);
            break;
        case CINDER_ACT_DAC_EQ_CHANGED:
            run_watchdog_only("carry_out: DAC EQ", 6, apply_dac_eq);
            break;
        case CINDER_ACT_VOL_CURVE_CHANGED:
            run_watchdog_only("carry_out: volume curve", 8, apply_vol_curve);
            break;
        case CINDER_ACT_STOP:
            // The Winamp skin's stop: pause, then 0:00, the seek banked like a rail drop's.
            if (g_playing) {
                set_transport(false);
                run_guarded("carry_out: stop", 6, []() { cinder_audio_pause(); });
            }
            g_seek_pending_ms = 0;
            break;
        case CINDER_ACT_LYRIC_SEEK: {
            // Same deferred, guarded seek as releasing the rail, including a cast's opt-out.
            const int ms = cinder_scrub_end();
            if (ms >= 0) g_seek_pending_ms = ms;
            break;
        }
        case CINDER_ACT_BUG_REPORT:
            report_start(g_msc_active);
            break;
        case CINDER_ACT_CLOCK_SET:
            run_guarded("carry_out: set clock", 8, apply_clock);
            break;
        case CINDER_ACT_WIFI_ON:
        case CINDER_ACT_WIFI_OFF:
        case CINDER_ACT_WIFI_SCAN:
        case CINDER_ACT_WIFI_JOIN:
        case CINDER_ACT_WIFI_WPS:
        case CINDER_ACT_WIFI_TIMESYNC:
        case CINDER_ACT_WIFI_FORGET:
        case CINDER_ACT_WIFI_LISTENBRAINZ:
        case CINDER_ACT_WIFI_UPDATE_CHECK:
        case CINDER_ACT_WIFI_UPDATE_INSTALL:
            wifi_act(act);
            break;
        case CINDER_ACT_RADIO_OPEN:
        case CINDER_ACT_RADIO_PLAY:
        case CINDER_ACT_RADIO_STOP:
            radio_act(act);
            break;
        case CINDER_ACT_WIFI_AIRPLAY:
            airplay_tick(now_ms());   // start or stop now rather than at the next second
            break;
        case CINDER_ACT_BALANCE_CHANGED:
            // The balance slider, live under a finger. Just the two mixer writes — NOT
            // apply_sound_fn, which would run six EffectCtrlDmp round trips per motion event and
            // turn a drag into the poll storm that caused the audio stutter (docs/DEVICE_TESTS.md section 7).
            run_guarded("carry_out: balance", 4, []() { apply_balance(cinder_get_balance()); });
            break;
        case CINDER_ACT_AMBIENT_CHANGED:
            ambient_tick();   // tmpfs writes and, at most, a thread start; no Sony call unless Bluetooth
            break;
        case CINDER_ACT_MONO_CHANGED: {
            mono_flag_apply();
            mono_shim_poll();
            // NOTHING TO APPLY HERE, and that is the honest state of this feature rather than an
            // omission. The only frames Cinder can sum are the LDAC bridge's, and `ldac_pump`
            // reads the flag when a session starts — so a change made mid-session takes effect on
            // the next one. Every other path belongs to Sony end to end: no ALSA control sums
            // channels (51 on card 0, all inventoried), the DSP surface has no mono call, and
            // Bluetooth transmit never passes either. analysis/RE_mono_audio.md has the evidence.
            //
            // Logged, because "I turned it on and nothing happened" is exactly the report this
            // note exists to answer, and the log is where that gets answered.
            const int on = cinder_get_mono();
            char m[160];
            std::snprintf(m, sizeof m,
                          mono_shim_seen() == 1
                              ? "sound: mono %s — jack and Bluetooth at once (libcinder_mono.so), "
                                "USB-DAC->LDAC from its next session"
                              : "sound: mono %s — applies to USB-DAC->LDAC only (next session); "
                                "libcinder_mono.so is not loaded in SoundServiceFw",
                          on ? "ON" : "off");
            clog_(m);
            break;
        }
        case CINDER_ACT_SOUND_BYPASS:
            // A/B compare: bypass or re-enable the whole effect chain, guarded.
            run_guarded("carry_out: A/B bypass", 6,
                        []() { cinder_effects_set_bypass(cinder_get_sound_bypass()); });
            break;
        case CINDER_ACT_THEME_CHANGED:
            // night/day toggled -> set the panel backlight (night = minimal light), guarded.
            // NOT WITH THE PANEL DARK: the Night schedule flips the theme from the clock tick, and
            // set_backlight would light a screen the user (or the idle timer) turned off. Waking
            // runs apply_backlight, which reads the theme then.
            if (g_screen_on) run_guarded("carry_out: backlight (theme)", 4, apply_backlight);
            break;
        case CINDER_ACT_BOOT_TO_STOCK:
            // NOT run_guarded, for the same reason CINDER_ACT_RESTART below is not: this call does
            // not return when it works, and the guard's answer to a call that does not return is
            // _exit(42) — which hands back to the launcher with no restart behind it, i.e. exactly
            // the dead-screen fault this path was just fixed for.
            boot_to_stock();
            break;
        case CINDER_ACT_BOOT_TO_SONY_RX:
            // Not run_guarded, as above: on success it ends in boot_to_stock(). Its one Sony call
            // (the Configuration write) carries its own guard inside.
            boot_to_sony_receiver();
            break;
        case CINDER_ACT_SCREEN_OFF_CHANGED:
            // Nothing to apply now — the countdown lives in the pump and reads the value each tick.
            // Just treat the change itself as activity so picking a short timeout doesn't blank the
            // screen a moment later while the user is still reading the row.
            g_last_input_ms = now_ms();
            break;
        case CINDER_ACT_LIBRARY_RESCAN:
            // NOT WITH THE CARD MISSING — the same rule as the automatic scan after a USB session
            // (see exit_usb_msc). With a card in the slot but unmounted, the scanner sees none of it
            // and records every album on it as deleted, which turns "my SD music isn't showing" into
            // "my SD music is gone from the library". Say why instead. Taking the card out is the
            // way to scan internal storage on its own.
            if (sd_card_present() && !sd_card_mounted()) {
                clog_("rescan: Settings ▸ Database declined — the SD card is in the slot but not "
                      "mounted, and a scan now would drop every album on it");
                cinder_rescan_refused();
                cinder_toast("SD card not mounted — restart, then scan");
                break;
            }
            // Guarded like every other Sony IPC: a hung MediaStore then costs this one action
            // rather than tripping the per-frame watchdog. The scan itself is asynchronous — Scan()
            // returns as soon as the request is queued (measured: rc back immediately, the store
            // rewritten within ~25 s for 3,400 tracks) — so this does not block the render thread
            // for the length of a scan.
            clog_("rescan: Settings ▸ Database — asking MediaStore to re-scan");
            run_guarded("carry_out: library rescan", 20, media_rescan);
            // ARM THE CAMPAIGN. One Scan() only ever gets part of the way (see the table over
            // RESCAN_MAX_ROUNDS), and the user pressing the row twice is not a scanning strategy.
            rescan_campaign_arm();
            break;
        case CINDER_ACT_RESTART:  power_action(true);  break;
        case CINDER_ACT_POWER_OFF: power_action(false); break;
        case CINDER_ACT_REPEAT_CHANGED:
            // Repeat-one → NodeTrackSequence::SetOneTrackMode on the pinned sequence. Guarded:
            // it is a call into Sony-constructed object layout, and a wedge here must not take
            // the frame loop with it.
            // Named on every change: run_guarded logs its label only once a boot, so a log could
            // not say which mode was on when a track ended (2026-10-30). "album" is neither flag.
            clog_(cinder_get_repeat_one() ? "repeat: one"
                  : cinder_get_repeat_all() ? "repeat: all" : "repeat: off or album");
            run_guarded("repeat: set one-track mode", 4,
                        []() { cinder_audio_set_repeat_one(cinder_get_repeat_one()); });
            break;
        case CINDER_ACT_BRIGHTNESS_CHANGED:
            // Settings Brightness row cycled 1..5 → recompute the day level + rewrite the node.
            run_guarded("carry_out: backlight (brightness)", 4, apply_brightness);
            break;
        case CINDER_ACT_SETTINGS_RESET:
            // Everything moved at once, so re-apply the whole chain rather than the one control a
            // normal change would touch. Same order and the same functions the boot path uses
            // (deferred_up), because "reset" should leave the device in the state a first boot
            // with this build would have produced.
            //
            // Each step is separately guarded, as everywhere else: a fault inside one Sony service
            // must not stop the remaining ones from being restored — a half-reset chain is worse
            // than either end of it.
            clog_("carry_out: settings reset — re-applying the whole chain");
            run_guarded("reset: EQ", 6, apply_eq_fn);
            run_guarded("reset: sound effects + high gain + balance", 8, apply_sound_fn);
            run_watchdog_only("reset: DAC EQ", 6, apply_dac_eq);
            run_guarded("reset: volume", 4, apply_volume);
            run_guarded("reset: backlight", 4, apply_brightness);
            run_guarded("reset: repeat-one", 4,
                        []() { cinder_audio_set_repeat_one(cinder_get_repeat_one()); });
            run_guarded("reset: battery care", 6,
                        []() { cinder_power_set_battery_care(cinder_get_battery_care()); });
            // The reset also cleared the screen-off timeout back to its default; treat the change
            // as activity so the panel does not blank while the user is still reading the toast.
            g_last_input_ms = now_ms();
            break;
        case CINDER_ACT_BT_CODEC_CHANGED:
            // device-wide codec/quality changed → persist it for every BT path (file IO, safe)…
            write_bt_pref();
            // …and apply it to the live radio, which the conf file alone never did.
            run_guarded("carry_out: BT codec apply", 6, apply_bt_codec);
            // AAC and aptX HD share one slot, filled when Bluetooth starts (bt_read_codecs): moving
            // between them restarts Bluetooth, through the same off and on as the switch, which
            // also reconnects the headphones. 10 s: the off, up to 2 s for the radio to go down,
            // then the toggle's own 8 s path.
            if (bt_slot_stale()) {
                clog_("bt-codec: the AAC / aptX HD slot or the SBC endpoint is the other one — restarting Bluetooth");
                run_guarded("carry_out: BT restart for the codec slot", 10, []() {
                    cinder_set_bt_on(0);
                    apply_bt_toggle();
                    for (int i = 0; i < 20 && bt_radio_up(bt_status()); i++) usleep(100000);
                    cinder_set_bt_on(1);
                    apply_bt_toggle();
                });
            }
            break;
        case CINDER_ACT_BT_ENHANCED_CHANGED:
            // "Use Enhanced Mode" toggled → hand the preference to the radio, then re-push the
            // level so the change is audible immediately rather than at the next volume press.
            run_guarded("carry_out: BT enhanced mode", 6, []() {
                bt_apply_enhanced_mode("user toggle");
                if (bt_use_absolute_volume()) apply_bt_volume(true);
            });
            break;
        case CINDER_ACT_RX_CHANGED:
            // Guards its own steps, like apply_usb_dac.
            apply_receiver();
            break;
        case CINDER_ACT_RX_CODEC_CHANGED:
            // One UI action performs one stop/set/start renegotiation; rx_tick never polls it.
            rx_reconfigure_codec();
            break;
        case CINDER_ACT_USBDAC_LDAC:
            // 18 s, not 6: this used to be one setprop via cinder-msc, but it now also builds a
            // UsbDeviceAudioPlayerServiceClient and makes a Start()/Stop() IPC round trip on top of
            // the gadget re-enumerating. A budget sized for the old body would fire the guard
            // mid-call and _exit a perfectly healthy app.
            // apply_usb_dac owns guards for each Sony IPC step; the single global jump buffer
            // cannot safely be nested around the whole transition.
            apply_usb_dac();
            // Entering or leaving DAC mode is a change of output, and USB-DAC has its own sound
            // profile (R5). The UI swapped it when the switch was tapped; make the DSP match.
            apply_profile_if_switched("usb-dac switch");
            break;
        case CINDER_ACT_BT_TOGGLE:
            // 8 s: SetRfOnOff + at most ~0.9 s of polling + the connect request. Deliberately not
            // generous — this runs on the render thread, and a long budget here buys a frozen UI.
            run_guarded("carry_out: Bluetooth toggle", 8, apply_bt_toggle);
            break;
        case CINDER_ACT_BT_DEBUG_LOG:
            apply_bt_debug_log();
            break;
        case CINDER_ACT_BT_DISCONNECT:
            // One no-arg IPC call plus two status reads — nothing here polls, so 6 s is plenty.
            run_guarded("carry_out: Bluetooth disconnect", 6, apply_bt_disconnect);
            break;
        case CINDER_ACT_BT_PAIRED_REFRESH:
            run_guarded("carry_out: Bluetooth paired list", 6, refresh_bt_paired);
            break;
        case CINDER_ACT_BT_CONNECT_DEVICE:
            // Codec apply + one connect request, then a list re-read. The connect itself is async, so
            // this does not wait for the link — 8 s matches the toggle path for the same reason.
            run_guarded("carry_out: Bluetooth connect device", 8, apply_bt_connect_device);
            break;
        case CINDER_ACT_BT_FORGET_DEVICE:
            run_guarded("carry_out: Bluetooth forget device", 6, apply_bt_forget_device);
            break;
        case CINDER_ACT_BT_SCAN_TOGGLE:
            // Registers the listener on first use, then one SetSearchMode call — nothing waits here.
            run_guarded("carry_out: Bluetooth scan", 6, apply_bt_scan);
            break;
        case CINDER_ACT_BT_PAIR_DEVICE:
            run_guarded("carry_out: Bluetooth pair device", 8, apply_bt_pair_device);
            break;
        case CINDER_ACT_BT_PROMPT_CONFIRM:
            run_guarded("carry_out: Bluetooth prompt confirm", 6, []() { apply_bt_prompt_reply(true); });
            break;
        case CINDER_ACT_BT_PROMPT_CANCEL:
            run_guarded("carry_out: Bluetooth prompt cancel", 6, []() { apply_bt_prompt_reply(false); });
            break;
        // Power = panel on/off (not lock). GUARDED: waking now also verifies the mixer against the
        // UI level, which on the amixer backend is a popen — a wedged amixer must not stall the
        // render/input thread with the panel half-woken.
        case CINDER_ACT_SLEEP:
            run_guarded("carry_out: screen toggle", 8, screen_toggle);
            break;
        case CINDER_ACT_ENTER_USB_MSC:
            // device-gated USB-mode switch (hands storage to the PC; disruptive — validate live).
            // 25 s budget: Stop IPC + the 5 s umount verify + recovery + the 3 s gadget-state
            // settle all run under this ONE guard (run_guarded skips only what is inside it).
            // Entering by hand clears the refusal — asking for mass storage IS changing your mind,
            // and leaving the latch set would make the auto path stay dead after this session ends.
            g_msc_user_off = false;
            g_msc_off_gone = 0;
            run_guarded("carry_out: enter USB MSC", 25, enter_usb_msc);
            break;
        case CINDER_ACT_FM_POWER:
            // 20 s: bringing the tuner up opens two Sony services and re-routes the codec.
            run_guarded("carry_out: FM power", 20, fm_power_fn);
            break;
        case CINDER_ACT_FM_TUNE:
            run_guarded("carry_out: FM tune", 8, fm_tune_fn);
            break;
        case CINDER_ACT_FM_SEEK:
            // A full band traversal at ~0.14 s a step is ~30 s worst case; budget generously,
            // because the guard firing mid-seek would leave the tuner holding the capture PCM.
            // That hazard is specific to the AUDIO seek, which is all this budget is for now: the
            // register seek returns immediately from here and is polled by fm_job_tick().
            run_guarded("carry_out: FM seek", 45, fm_seek_fn);
            break;
        case CINDER_ACT_FM_BT_OUT:
            run_guarded("carry_out: FM Bluetooth out", 20, fm_btout_fn);
            break;
        case CINDER_ACT_FM_RECORD:
            run_guarded("carry_out: FM record", 4, fm_record_fn);
            break;
        case CINDER_ACT_FM_SCAN:
            // 150 s is for the AUDIO fallback (~0.45 s per step across 206 steps), which still
            // blocks. On the register path this call only STARTS the sliced job and returns at
            // once — fm_job_tick() does the work, one channel per frame, with its own guard.
            run_guarded("carry_out: FM scan", 150, fm_scan_fn);
            break;
        case CINDER_ACT_EXIT_USB_MSC:
            // Back on the modal (or the unplug watcher) → remount /contents + restore the log.
            // Latch the refusal FIRST: exit_usb_msc takes seconds, and a watcher tick landing in
            // the middle of it would re-enter before the flag was set.
            // `usb_connected()`, not `usb_data_host()`: by the time this runs the gadget may
            // already be mid-switch, and the question being asked is "is the cable in", not "is the
            // gadget enumerated right now".
            if (usb_connected() && !g_msc_watch_exit) {
                g_msc_user_off = true;
                g_msc_off_gone = 0;
                clog_("usb-msc: left by hand with the cable still in — auto-MSC is off until unplug");
            }
            run_guarded("carry_out: exit USB MSC", 10, exit_usb_msc);
            if (contents_mounted()) settings_after_usb();
            break;
        default: break;
    }
}

// Drain pending input from every node; map raw code -> logical button -> navigator -> action.
// Classify a finished contact (finger-up), from BTN_TOUCH=0 or a type-A empty-frame lift.
// A settings-slider drag can have work for us on EVERY motion event, not just on release — the
// balance slider writes the codec's two attenuators as the finger moves, because the point of
// dragging a balance control is hearing the image move. The progress rail reports nothing here; it
// returns its seek target from cinder_scrub_end() instead.
//
// AND IT IS RATE-LIMITED, because MEASURED 2026-08-17 (`cinder-probe --fxtime`) an effect write is
// not cheap:
//
//     get_eq_band          median      1 us      <- reads are free
//     set_eq_band          median 10304 us      <- writes are 10 ms, changed value or not
//     set_tone_value       median  6956 us
//     set_vpt_mode         median  2981 us
//
// A UI frame is 16 ms. One EQ band write is most of a frame; the ten the shell used to send on
// every change were 103 ms, six frames, which is exactly the stutter the user reported when
// dragging the EQ. Two fixes, and both are needed:
//
//   1. `fx_dirty` (see apply_sound_fn) skips the calls whose value has not moved — a drag then
//      touches ONE band instead of twenty-five controls. Note the probe line above: writing the
//      SAME value costs the same 10 ms, so the service does not short-circuit and the caller must.
//   2. this throttle, because even one 10 ms write per motion event eats 60% of the frame budget.
//      During a drag the write happens at most every SCRUB_APPLY_MS; in between, the UI still
//      follows the finger at full rate because the value lives in the navigator, not the DSP.
//
// Correctness of dropping writes rests on one thing: the scrub's RELEASE always emits the action
// again (nav's `scrub_end` re-emits EqChanged/SoundChanged for exactly this reason), so the final
// value is never the one that got skipped.
static const long SCRUB_APPLY_MS = 60;
static long long g_scrub_last_apply_ms = 0;
