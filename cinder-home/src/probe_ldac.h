// probe_ldac.h — --ldac and --btopen: USB-DAC to LDAC bring-up and the transmitter socket.
//
// Moved out of probe.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once into probe.cpp at the point where this section used to sit, and relies on the helpers, includes and statics declared above it there.
#pragma once

// ── --ldac : USB-DAC -> LDAC bring-up, the two questions ldac-bridge/TEST.md asks ────────────
//
// WHY IT LIVES HERE AND NOT IN ldac-bridge. The standalone bridge cannot answer either question
// as written: `libBtTransmitterService` is a `pst::services::*` client, so like every other one on
// this device its calls are ASYNC and their replies are delivered by pst::core::Framework's event
// looper. `ldac-bridge/main.c` starts no framework and pumps nothing, so SetLdac/SetCurrentSource
// never leave the process and GetSocketName returns UNINITIALISED STACK. That failure looks exactly
// like TEST.md's third outcome ("control plane assumption wrong -> go re-do Ghidra"), which is the
// same trap that cost weeks on PlayerService (Connect "returned" 0xb6xxxxxx; IsConnected
// true-from-garbage). Answering it here reuses the framework + pump + watchdog + backtrace that are
// already proven in this binary, and it needs no .UPG flash and no reboot — just an adb push.
//
//   adb push cinder-home/dist/dev/cinder-probe /tmp/cinder-probe
//   adb shell 'chmod 755 /tmp/cinder-probe && LD_LIBRARY_PATH=/system/vendor/sony/lib:/system/lib \
//              /tmp/cinder-probe --ldac'
//
// Q1: does the control plane make BtTransmitterService open its audio socket?
// Q2: can we open the USB-DAC capture PCM, or does Sony's UAC service hold it (-EBUSY)?
// The two are independent, and the whole point is to come back with an answer to EACH — a run that
// dies on Q1 still reports what Q2 would have said.
extern "C" {
// Exported factory. Ghidra typed it void; it returns the client*.
void* _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv(void);
}

// Vtable indices into the BtTransmitterServiceClient primary vtable, from
// analysis/E_usbdac_ldac/ghidra/DumpVtable.java (vptr = group_base+8, confirmed against
// CreateInstance; slot 0 = first virtual after the [0,typeinfo] header). Same table
// ldac-bridge/src/btclient.c uses — keep the two in step.
enum {
    VIDX_SetCurrentSource    = 12,   // SetCurrentSource(const bool&)
    VIDX_SetLdacSoundQuality = 18,   // SetLdacSoundQuality(const enum&)
    VIDX_SetLdac             = 20,   // SetLdac(const bool&)
    VIDX_GetSocketName       = 29,   // void GetSocketName(std::string&)  — NOT sret; see below
};

static void* vslot(void* obj, int idx) { return (*(void***)obj)[idx]; }

static int ldac_probe() {
    install_diagnostics();

    // 1. The framework FIRST. Without it every call below reads back stack garbage, and the pump
    //    thread must exist before the first request or its reply has nobody to deliver it.
    clog_("ldac: Framework::GetReference() …");
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    std::fprintf(stderr, "[cinder-probe] ldac: Framework=%p BinderLastError=%d\n",
                 (void*)&fw, pst::core::Framework::GetBinderLastError());
    clog_("ldac: StartForApplication(finish_job, true) …");
    wd_arm(15);
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] ldac: StartForApplication returned %d\n", sr);
    g_pump_run = true;
    pthread_t pt;
    pthread_create(&pt, nullptr, pump_thread, &fw);
    // WAIT for the looper to actually be turning before the first client call. The first run of
    // this reported `pump ticks so far 0` at CreateInstance — the thread had not been scheduled
    // yet — and a pst client call made with a dead looper returns uninitialised stack, which is
    // the exact trap this probe exists to rule out.
    for (int i = 0; i < 50 && g_pump_ticks == 0; i++) usleep(10000);
    std::fprintf(stderr, "[cinder-probe] ldac: pump running (%u ticks)\n", g_pump_ticks);

    // 2. Control plane. Each call is watchdog-bounded, so a HANG names itself instead of looking
    //    like a silent failure.
    clog_("ldac: BtTransmitterServiceClientFactory::CreateInstance() …");
    wd_arm(12);
    void* bt = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] ldac: client=%p (pump ticks so far %u)\n",
                 bt, g_pump_ticks);
    if (!bt) { clog_("ldac: CreateInstance returned NULL — STOP"); return 1; }

    typedef void (*fn_b)(void*, const bool*);
    typedef void (*fn_i)(void*, const int*);
    bool t = true, f = false;
    int  q = 0;   // BtLdacSoundQuality::Auto
    clog_("ldac: SetLdac(true) …");
    wd_arm(12); ((fn_b)vslot(bt, VIDX_SetLdac))(bt, &t); wd_disarm();
    clog_("ldac: SetLdacSoundQuality(Auto) …");
    wd_arm(12); ((fn_i)vslot(bt, VIDX_SetLdacSoundQuality))(bt, &q); wd_disarm();
    clog_("ldac: SetCurrentSource(true) …");
    wd_arm(12); ((fn_b)vslot(bt, VIDX_SetCurrentSource))(bt, &t); wd_disarm();

    // CORRECTED 2026-07-29. This used to be called as if it returned a std::string BY VALUE —
    // `fn(s, bt)`, hidden sret pointer first, `this` second. It does not. The library states its
    // own prototype in .rodata (see reference: __PRETTY_FUNCTION__ literals):
    //
    //     void pst::services::BtTransmitterService::GetSocketName(pst::base::string &)
    //
    // Void return, string by REFERENCE. So the old call handed a 12-byte stack array to the
    // function as `this` and the client object as the out-param — which is why it "threw" with
    // libcxxrt reporting "Fatal error during phase 1 unwinding" and died at PC=0. That was a
    // swapped argument list, NOT evidence about the Bluetooth link, and the previous conclusion
    // ("this call throws unless a link is up") should not be trusted.
    //
    // `pst::base::string` is a typedef, not a distinct class: the mangled form N3pst4base6stringE
    // appears in no symbol anywhere in the vendor tree, while the marshaller's own PLT entry is
    //     TransactionParam::GetStr(std::__1::basic_string<char, ...>&)
    // so it is plain libc++ std::string. This translation unit is compiled against the libc++
    // 3.9.0 headers that match the device runtime, so a real std::string is ABI-correct here and
    // there is nothing left to hand-decode.
    clog_("ldac: GetSocketName(std::string&) …");
    typedef void (*fn_s)(void*, std::string*);
    std::string sock_name;
    bool got_name = false;
    wd_arm(12);
    try {
        ((fn_s)vslot(bt, VIDX_GetSocketName))(bt, &sock_name);
        got_name = true;
    } catch (...) {
        clog_("ldac: GetSocketName THREW");
    }
    wd_disarm();
    char name[128] = {0};
    if (got_name) {
        size_t n = sock_name.size();
        if (n >= sizeof name) n = sizeof name - 1;
        std::memcpy(name, sock_name.data(), n);
        name[n] = '\0';
    }
    std::fprintf(stderr, "[cinder-probe] ldac: Q1 socket name = '%s' (len %zu, pump ticks %u)\n",
                 name, std::strlen(name), g_pump_ticks);
    if (g_pump_ticks == 0)
        clog_("ldac: *** pump never ticked — the framework is NOT running; nothing below is "
              "trustworthy ***");

    // 3. Q1 proper: can we connect to the socket the server should now be listening on? The open is
    //    async after SetCurrentSource, so retry ~2 s before calling it a no.
    int sock = -1;
    if (!got_name) {
        clog_("ldac: Q1 INCONCLUSIVE — GetSocketName threw. With the argument order now corrected "
              "this is NO LONGER the expected outcome, so treat it as a real fault: check the pump "
              "tick count above before blaming the link.");
    } else if (name[0] == '\0') {
        clog_("ldac: Q1 FAIL — GetSocketName returned EMPTY with a live pump and a link up, so "
              "this really is the control plane: re-check the open trigger in FUN_00019aa0's "
              "callers");
    } else {
        // ADDRLEN IS PART OF THE NAME. An abstract AF_UNIX address is a BYTE STRING of length
        // (addrlen - offsetof(sun_path)), not a C string — the kernel compares those bytes exactly,
        // trailing NULs included. BtTransmitterService binds with the FULL sockaddr_un (addrlen 110),
        // so its real name is "pst::services::bttransmitterservice" followed by 72 NULs, and a
        // connect() sized to strlen() asks for a *different* name and gets ECONNREFUSED.
        //
        // This is invisible in /proc/net/unix, which prints the name up to the first NUL and pads the
        // column — the entry looks like an exact match. `od -c` on that line is what shows it: 107
        // bytes after the '@', i.e. 110 - sizeof(sa_family_t) - 1. Measured on device 2026-07-29.
        for (int i = 0; i < 20 && sock < 0; i++) {
            sock = socket(AF_UNIX, SOCK_STREAM, 0);
            struct sockaddr_un a; std::memset(&a, 0, sizeof a);
            a.sun_family = AF_UNIX;
            size_t n = std::strlen(name);
            if (n > sizeof a.sun_path - 1) n = sizeof a.sun_path - 1;
            std::memcpy(a.sun_path + 1, name, n);   // abstract namespace: sun_path[0] stays NUL
            socklen_t len = (socklen_t)sizeof a;    // 110 — match the server's bind exactly
            if (connect(sock, (struct sockaddr*)&a, len) < 0) { close(sock); sock = -1; usleep(100000); }
        }
        if (sock >= 0) clog_("ldac: Q1 PASS — connected to the transmitter's audio socket");
        else std::fprintf(stderr, "[cinder-probe] ldac: Q1 FAIL — connect(@%s): %s\n",
                          name, std::strerror(errno));
    }

    // 4. Q2, asked REGARDLESS of Q1's answer — the two failures need different fixes and one run
    //    should classify both. Card index is dynamic (card4 only exists in UAC mode), so walk the
    //    capture PCMs rather than assuming hw:4,0.
    clog_("ldac: Q2 — probing USB-DAC capture PCMs …");
    bool opened = false;
    for (int card = 0; card < 8 && !opened; card++) {
        char dev[32];
        std::snprintf(dev, sizeof dev, "hw:%d,0", card);
        snd_pcm_t* pcm = nullptr;
        int rc = snd_pcm_open(&pcm, dev, SND_PCM_STREAM_CAPTURE, SND_PCM_NONBLOCK);
        if (rc == 0) {
            std::fprintf(stderr, "[cinder-probe] ldac: Q2 PASS — %s opened for capture\n", dev);
            snd_pcm_close(pcm);
            opened = true;
        } else if (rc == -EBUSY) {
            std::fprintf(stderr, "[cinder-probe] ldac: Q2 FAIL — %s is BUSY (Sony's "
                         "UsbDeviceAudioPlayerService owns it; the fix is contention, not RE)\n", dev);
            opened = true;   // classified: stop walking
        } else if (rc != -ENOENT && rc != -ENODEV) {
            std::fprintf(stderr, "[cinder-probe] ldac: %s -> %s\n", dev, snd_strerror(rc));
        }
    }
    if (!opened)
        clog_("ldac: Q2 INCONCLUSIVE — no capture PCM at all. Is the gadget in UAC mode "
              "(sys.sony.config uac) with a PC actually feeding audio?");

    if (sock >= 0) close(sock);
    clog_("ldac: releasing the source …");
    wd_arm(12); ((fn_b)vslot(bt, VIDX_SetCurrentSource))(bt, &f); wd_disarm();
    g_pump_run = false;
    std::fprintf(stderr, "[cinder-probe] ldac: done (%u pump ticks)\n", g_pump_ticks);
    std::fflush(nullptr);
    _exit(0);   // same reason as eq_probe: do not unwind with the pump thread live
}

// ── --btopen : send the ONE frame that turns the transmitter socket into a PCM pipe ─────────────
//
// Round o concluded that `@pst::services::bttransmitterservice` is a control channel and nothing
// else. That was half right and the wrong half mattered. The frame grammar is real —
//
//     recv 4 -> type | recv 4 -> length | new[](length) | recv payload
//     type 0 => len 0 | 1 => 28 | 2 => 12 | anything else => close
//
// — but a type-1 frame does not merely *configure* the stream, it HANDS THE CONNECTION OVER.
// `BtTransmitterExHal::OnEvent` (libBtTransmitterService.so @0x9fc0) ends the type-1 path with:
//
//     r1 = p[4]; p[4] = 0;          // the accepted connection, moved out of the event
//     old = this->[12];
//     this->[12] = r1;              // it becomes the ExHal's PCM READER
//     if (old) old->release();
//     this->[0x2c] = 1;             // streaming = true
//     pthread_create(stream thread)
//
// and that thread (@0xa714) is a plain pump:
//
//     while (streaming) {
//         if (reader->Read(pcm_buf, pcm_size, &got)) continue;   // vtable slot +8
//         if (!got) break;
//         src->SendData((uint16)got, pcm_buf);                   // BtAvSrcComponentIf, slot +0x2c
//     }
//
// So after the handshake the SAME fd carries raw PCM, and Sony does the LDAC encoding
// (libbluetooth.blueangel.so links libldacBTBC.so) and the AVDTP bookkeeping. `WriteSilent()` is
// the identical loop over a zeroed buffer — that is all the "silence keeper" ever was.
//
// WHY THIS MODE SENDS NO AUDIO BY DEFAULT. Writing PCM while the connection is still in
// frame-parsing mode is what rebooted the device twice on 2026-08-11: two audio samples get read as
// a type and a length, and a garbage length reaches `operator new[]` inside a core service. So the
// default run sends the handshake and then does nothing but watch the socket. A peer that keeps the
// connection open accepted it; a peer that closes rejected it. Only `--btopen silence` follows up
// with zeros, and only if the connection actually stayed open.
//
//   adb push cinder-home/dist/dev/cinder-probe /tmp/cinder-probe
//   adb shell 'chmod 755 /tmp/cinder-probe && LD_LIBRARY_PATH=/system/vendor/sony/lib:/system/lib \
//              /tmp/cinder-probe --btopen'            # handshake only
//   ... --btopen silence                              # handshake, then 3 s of zeros
//   ... --btopen tone [rate] [chans] [secs]           # handshake, then an audible 440 Hz sine
//
// Headphones must be connected first: the handler requires (avsrc_status & ~1) == 4.
static int btopen_probe(bool send_silence, bool send_tone, unsigned rate, unsigned chans,
                        unsigned secs) {
    install_diagnostics();

    clog_("btopen: Framework::GetReference() …");
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    wd_arm(15);
    fw.StartForApplication(std::function<void()>(&pump_finish), true);
    wd_disarm();
    g_pump_run = true;
    pthread_t pt;
    pthread_create(&pt, nullptr, pump_thread, &fw);
    for (int i = 0; i < 50 && g_pump_ticks == 0; i++) usleep(10000);
    if (g_pump_ticks == 0) {
        clog_("btopen: pump never ticked — every call below would read back stack garbage. STOP");
        return 1;
    }

    wd_arm(12);
    void* bt = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
    wd_disarm();
    if (!bt) { clog_("btopen: CreateInstance returned NULL — STOP"); return 1; }

    typedef void (*fn_b)(void*, const bool*);
    typedef void (*fn_i)(void*, const int*);
    bool t = true, f = false;
    int  q = 0;   // BtLdacSoundQuality::Auto
    clog_("btopen: SetLdac(true) / SetLdacSoundQuality(Auto) / SetCurrentSource(true) …");
    wd_arm(12); ((fn_b)vslot(bt, VIDX_SetLdac))(bt, &t); wd_disarm();
    wd_arm(12); ((fn_i)vslot(bt, VIDX_SetLdacSoundQuality))(bt, &q); wd_disarm();
    wd_arm(12); ((fn_b)vslot(bt, VIDX_SetCurrentSource))(bt, &t); wd_disarm();

    typedef void (*fn_s)(void*, std::string*);
    std::string sock_name;
    wd_arm(12);
    try { ((fn_s)vslot(bt, VIDX_GetSocketName))(bt, &sock_name); }
    catch (...) { clog_("btopen: GetSocketName THREW — STOP"); return 1; }
    wd_disarm();
    if (sock_name.empty()) { clog_("btopen: GetSocketName returned EMPTY — STOP"); return 1; }
    std::fprintf(stderr, "[cinder-probe] btopen: socket '%s'\n", sock_name.c_str());

    // addrlen 110, not strlen — see the note in ldac_probe: the server binds the full sockaddr_un
    // and an abstract name is a byte string, trailing NULs included.
    int sock = -1;
    for (int i = 0; i < 20 && sock < 0; i++) {
        sock = socket(AF_UNIX, SOCK_STREAM, 0);
        struct sockaddr_un a; std::memset(&a, 0, sizeof a);
        a.sun_family = AF_UNIX;
        size_t n = sock_name.size();
        if (n > sizeof a.sun_path - 1) n = sizeof a.sun_path - 1;
        std::memcpy(a.sun_path + 1, sock_name.data(), n);
        if (connect(sock, (struct sockaddr*)&a, (socklen_t)sizeof a) < 0) {
            close(sock); sock = -1; usleep(100000);
        }
    }
    if (sock < 0) {
        std::fprintf(stderr, "[cinder-probe] btopen: connect failed: %s — STOP\n",
                     std::strerror(errno));
        return 1;
    }
    clog_("btopen: connected");

    // The frame. Eight bytes of header then exactly 28 bytes of payload — the length word is what
    // the service allocates on, so it is written as a constant and never computed from anything
    // that could be short.
    unsigned char frame[8 + 28];
    std::memset(frame, 0, sizeof frame);
    unsigned type = 1, len = 28;
    std::memcpy(frame + 0, &type, 4);
    std::memcpy(frame + 4, &len,  4);
    // Payload fields OnEvent actually reads. Everything else stays zero: the handler does not touch
    // +0/+8/+12/+16, and inventing values for fields we have not identified is how the last round
    // went wrong.
    std::memcpy(frame + 8 + 4,  &chans, 4);   // channel count: 1 stays 1, anything else becomes 2
    frame[8 + 20] = 1;                        // the u8 flag at payload+20
    std::memcpy(frame + 8 + 24, &rate,  4);   // sample rate in Hz, checked against BtSoundFrequency
    std::fprintf(stderr, "[cinder-probe] btopen: sending type=1 len=28 chans=%u rate=%u\n",
                 chans, rate);
    ssize_t w = send(sock, frame, sizeof frame, MSG_NOSIGNAL);
    if (w != (ssize_t)sizeof frame) {
        std::fprintf(stderr, "[cinder-probe] btopen: send returned %zd (%s) — STOP\n",
                     w, std::strerror(errno));
        close(sock);
        return 1;
    }

    // Verdict by observation. An accepted frame leaves the connection open with the stream thread
    // blocked in Read(); a rejected one gets closed by the service. Three seconds is far longer
    // than either decision takes.
    bool alive = true;
    for (int i = 0; i < 30 && alive; i++) {
        struct pollfd p = { sock, POLLIN, 0 };
        int pr = poll(&p, 1, 100);
        if (pr > 0) {
            if (p.revents & (POLLHUP | POLLERR)) { alive = false; break; }
            char b[64];
            ssize_t r = recv(sock, b, sizeof b, MSG_DONTWAIT);
            if (r == 0) { alive = false; break; }
            if (r > 0)
                std::fprintf(stderr, "[cinder-probe] btopen: peer sent %zd bytes back\n", r);
        }
    }

    if (!alive) {
        clog_("btopen: REJECTED — the service closed the connection. The payload layout or the "
              "AvSrc state is wrong; do NOT send PCM on this shape of frame.");
        close(sock);
        g_pump_run = false;
        std::fflush(nullptr);
        _exit(2);
    }
    clog_("btopen: ACCEPTED — connection still open 3 s after the handshake, which means the ExHal "
          "took it as its PCM reader and its stream thread is now blocked reading this fd.");

    if (send_silence || send_tone) {
        // Zeros are exactly what WriteSilent() already pushes, so `silence` adds no failure mode
        // beyond "was the handshake really accepted" — which the gate above just answered. The tone
        // is the same write path with audible content, because a silent run cannot tell "the bytes
        // reached the headphones" apart from "the bytes went into a bit bucket". S16_LE stereo is
        // assumed: it is the only interleaved 16-bit layout the ExHal's chunk sizes make sense for,
        // and if the assumption is wrong the tone comes out as noise, which is still an answer.
        std::fprintf(stderr, "[cinder-probe] btopen: writing %u s of %s (S16_LE, %u ch, %u Hz) …\n",
                     secs, send_tone ? "440 Hz tone" : "silence", chans, rate);
        std::vector<unsigned char> buf(4096, 0);
        const size_t frame_bytes = (size_t)chans * 2;
        const size_t total = (size_t)rate * frame_bytes * secs;
        size_t sent = 0;
        unsigned phase = 0;
        while (sent < total) {
            size_t want = buf.size() - (buf.size() % frame_bytes);
            if (want > total - sent) want = total - sent;
            if (send_tone) {
                for (size_t i = 0; i + frame_bytes <= want; i += frame_bytes) {
                    // 440 Hz at a third of full scale — loud enough to hear, quiet enough not to
                    // hurt if the headphones are already on someone's head.
                    double th = 2.0 * 3.14159265358979 * 440.0 * (double)phase / (double)rate;
                    short s = (short)(10000.0 * sin(th));
                    phase++;
                    for (unsigned c = 0; c < chans; c++)
                        std::memcpy(&buf[i + c * 2], &s, 2);
                }
            }
            ssize_t n = send(sock, buf.data(), want, MSG_NOSIGNAL);
            if (n <= 0) {
                std::fprintf(stderr, "[cinder-probe] btopen: send stopped after %zu bytes: %s\n",
                             sent, std::strerror(errno));
                break;
            }
            sent += (size_t)n;
        }
        std::fprintf(stderr, "[cinder-probe] btopen: wrote %zu of %zu bytes\n", sent, total);
    }

    // Closing the fd is the documented stop: the stream thread's Read returns 0 and the loop ends.
    close(sock);
    clog_("btopen: closed — releasing the source");
    wd_arm(12); ((fn_b)vslot(bt, VIDX_SetCurrentSource))(bt, &f); wd_disarm();
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}
