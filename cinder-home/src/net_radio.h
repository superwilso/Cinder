// net_radio.h — internet radio and its HLS reader.
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// ── Internet radio (Settings > Wi-Fi > Internet radio) ───────────────────────────────────────────
// Stations from /contents/cinder_radio.txt (parsed by the UI, netradio.rs). An MP3, AAC, FLAC or
// WAV stream (Icecast/SHOUTcast, HLS, or a song a phone sends with Play to this player) from curl
// (the Wi-Fi option's, run as cinder-home itself: it is in the inet group), decoded by minimp3
// (third_party/, CC0), the firmware's own AAC decoder, or lossless.h (dr_flac; WAV by hand), and
// played the way a soundscape plays on its own: straight to the
// jack PCM, or over Bluetooth through the transmitter's socket at 44.1 kHz. It is a bridge in the
// same sense as the soundscape's: music, FM, USB-DAC, the receiver and USB storage each take the
// output back through ambient_yield_for_music, which stops the radio first.
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wall"
#pragma GCC diagnostic ignored "-Wextra"
#pragma GCC diagnostic ignored "-Wshorten-64-to-32"
#pragma GCC diagnostic ignored "-Wunused-function"
#define MINIMP3_IMPLEMENTATION
#define MINIMP3_ONLY_MP3
#include "../third_party/minimp3/minimp3.h"
#pragma GCC diagnostic pop
#include "icy.h"
#include "hls.h"
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wall"
#pragma GCC diagnostic ignored "-Wextra"
#pragma GCC diagnostic ignored "-Wunused-function"
#include "lossless.h"
#pragma GCC diagnostic pop

static const char* const RADIO_CURL = "/system/vendor/cinder/wifi/curl";
static const char* const RADIO_CA = "/system/vendor/cinder/wifi/cacert.pem";
static const char* const RADIO_HDR = "/tmp/cinder-radio.hdr";
static volatile sig_atomic_t g_radio_run = 0;
// A DLNA controller's Pause: the radio thread holds the stream unread and lets the output go.
static volatile sig_atomic_t g_radio_paused = 0;
static bool g_radio_bt = false;           // this play goes to Bluetooth (decided at start)
static bool g_radio_source_held = false;  // we asked the transmitter for its source
static pthread_mutex_t g_radio_mu = PTHREAD_MUTEX_INITIALIZER;
static std::string g_radio_url, g_radio_status = "state=off\n";
static int g_radio_station = -1;
static bool g_radio_dirty = false;

static void radio_say(const char* state, const std::string& title, const std::string& note) {
    std::string t = "state=" + std::string(state) + "\nstation=" + std::to_string(g_radio_station) +
                    "\ntitle=" + title + "\nnote=" + note + "\n";
    pthread_mutex_lock(&g_radio_mu);
    g_radio_status = t;
    g_radio_dirty = true;
    pthread_mutex_unlock(&g_radio_mu);
}

// curl, by argv (never a shell: the URL is the user's text), stdout to a pipe. -1 on failure.
// `live`: a station's endless stream (ICY titles asked for, the header kept in RADIO_HDR, aborted
// when it stalls). Otherwise one whole file (a playlist or an HLS segment): an HTTP error fails it,
// 20 s at most; `want_url` appends "\n#CINDER-URL:<the address after redirects>\n" to the body.
static pid_t radio_spawn(const std::string& url, int* fd_out, bool live, bool want_url = false) {
    // argv is built before fork: the child of a threaded process must not allocate.
    std::vector<const char*> a = { "curl", "-sS", "-L", "--max-redirs", "5", "--connect-timeout", "15",
                                   "--cacert", RADIO_CA, "-A", "Cinder" };
    if (live) {
        // Abort a stream that delivers under 1 byte a second for 20 s: a dead station must not
        // leave the page saying PLAYING over silence. A link a controller sent can be paused, which
        // stalls it on purpose: 5 minutes there, then Play starts it again from the beginning.
        // ponytail: a pause longer than that loses the place; resume by Range when anyone asks.
        const char* stall = g_radio_station <= -2 ? "300" : "20";
        for (const char* s : { "--speed-limit", "1", "--speed-time", stall, "-H", "Icy-MetaData: 1", "-D", RADIO_HDR })
            a.push_back(s);
    } else {
        for (const char* s : { "-f", "--max-time", "20" }) a.push_back(s);
        if (want_url) { a.push_back("-w"); a.push_back("\n#CINDER-URL:%{url_effective}\n"); }
    }
    a.push_back("--");
    a.push_back(url.c_str());
    a.push_back(nullptr);
    int fd[2];
    if (::pipe(fd) < 0) return -1;
    pid_t p = ::fork();
    if (p < 0) { ::close(fd[0]); ::close(fd[1]); return -1; }
    if (p == 0) {
        ::dup2(fd[1], 1);
        int nul = ::open("/dev/null", O_WRONLY);
        if (nul >= 0) ::dup2(nul, 2);
        for (int i = 3; i < 256; i++) ::close(i);
        ::execv(RADIO_CURL, (char* const*)a.data());
        ::_exit(127);
    }
    ::close(fd[1]);
    *fd_out = fd[0];
    return p;
}

// Why a station gave nothing. With the clock before 2020 (it was reset) every https station
// fails its certificate check, so say what fixes it (#68).
static const char* radio_fail_note() {
    if (g_radio_station <= -2) return "The song could not be played";
    return ::time(nullptr) < 1577836800 ? "Set the clock first: secure stations need today's date"
                                        : "The station did not answer";
}

static void radio_reap(pid_t p, int fd) {
    if (fd >= 0) ::close(fd);
    if (p > 0) { ::kill(p, SIGTERM); ::waitpid(p, nullptr, 0); }
}

// Read up to n bytes, waiting at most `ms` (1 s by default, so a stop is seen within a second).
// 0 = nothing yet, -1 = the stream ended.
static ssize_t radio_read(int fd, unsigned char* b, size_t n, int ms = 1000) {
    struct pollfd pf = { fd, POLLIN, 0 };
    int r = ::poll(&pf, 1, ms);
    if (r <= 0) return r == 0 ? 0 : -1;
    ssize_t k = ::read(fd, b, n);
    return k > 0 ? k : -1;
}

// One whole file into `body` (at most `cap` bytes), while `*go` holds. `final_url`, when given,
// gets the address the file came from after redirects (an HLS playlist's links are relative to it).
static bool radio_fetch(const std::string& url, std::string& body, size_t cap, volatile sig_atomic_t* go,
                        std::string* final_url = nullptr) {
    int fd = -1;
    pid_t p = radio_spawn(url, &fd, false, final_url != nullptr);
    if (p < 0) return false;
    body.clear();
    unsigned char b[16384];
    bool ok = true;
    for (;;) {
        if (!*go) { ok = false; break; }
        ssize_t n = radio_read(fd, b, sizeof b);
        if (n < 0) break;
        body.append((const char*)b, (size_t)n);
        if (body.size() > cap) { ok = false; break; }
    }
    ::close(fd);
    if (!ok) ::kill(p, SIGTERM);
    int st = 0;
    ::waitpid(p, &st, 0);
    ok = ok && WIFEXITED(st) && WEXITSTATUS(st) == 0;
    if (ok && final_url) {
        size_t m = body.rfind("\n#CINDER-URL:");
        if (m != std::string::npos) {
            *final_url = body.substr(m + 13);
            while (!final_url->empty() && (final_url->back() == '\n' || final_url->back() == '\r')) final_url->pop_back();
            body.resize(m + 1);
        }
        if (final_url->empty()) *final_url = url;
    }
    return ok;
}

// The LAST response's header (curl -L appends one block per redirect), lower-cased names.
static std::string radio_header(const char* name) {
    FILE* f = std::fopen(RADIO_HDR, "r");
    if (!f) return "";
    char line[512];
    std::string v;
    const size_t n = std::strlen(name);
    while (std::fgets(line, sizeof line, f)) {
        if (::strncasecmp(line, name, n) == 0 && line[n] == ':') {
            const char* p = line + n + 1;
            while (*p == ' ') p++;
            v = p;
            while (!v.empty() && (v.back() == '\r' || v.back() == '\n')) v.pop_back();
        }
    }
    std::fclose(f);
    return v;
}

// A playlist's first stream: .pls "File1=http..." or an .m3u's first http line.
static std::string radio_playlist_url(const std::string& body) {
    size_t at = 0;
    while (at < body.size()) {
        size_t end = body.find('\n', at);
        std::string l = body.substr(at, end == std::string::npos ? std::string::npos : end - at);
        at = end == std::string::npos ? body.size() : end + 1;
        while (!l.empty() && (l.back() == '\r' || l.back() == ' ')) l.pop_back();
        size_t eq = l.find('=');
        if (::strncasecmp(l.c_str(), "file", 4) == 0 && eq != std::string::npos) l = l.substr(eq + 1);
        if (l.compare(0, 7, "http://") == 0 || l.compare(0, 8, "https://") == 0) return l;
    }
    return "";
}

// ── HLS: a thread fetches the segments and writes their audio into a socket the player reads ──────
// like any other station's stream (hls.h does the parsing). Live playlists start three segments from
// the end, as the HLS spec asks, and are fetched again when the segments run out. The socket's
// buffer is the read-ahead: the writer blocks while it is full, so a slow fetch eats into it, not
// into the sound. The thread stops when the player closes its end (EPIPE) or clears `go`.
struct HlsJob {
    std::string url, note;        // note: why the stream ended, under g_radio_mu
    int fd = -1;                  // the writing end
    volatile sig_atomic_t go = 1;
};

static bool radio_send_all(int fd, const unsigned char* p, size_t n) {
    while (n) {
        ssize_t w = ::send(fd, p, n, MSG_NOSIGNAL);
        if (w < 0) { if (errno == EINTR) continue; return false; }
        p += w;
        n -= (size_t)w;
    }
    return true;
}

static void* radio_hls_thread(void* arg) {
    std::shared_ptr<HlsJob> j = *(std::shared_ptr<HlsJob>*)arg;
    delete (std::shared_ptr<HlsJob>*)arg;
    std::string url = j->url, base, body, seg, why, map;
    std::vector<unsigned char> es;
    hls::Mp4 mp4;
    long next = -1;
    int pid = -1, misses = 0, hops = 0;
    long long fed = now_ms();
    while (j->go && g_radio_run) {
        if (!radio_fetch(url, body, 512 * 1024, &j->go, &base)) {
            if (++misses >= 3) { why = "The station stopped sending"; break; }
            usleep(2000000);
            continue;
        }
        hls::Playlist p = hls::parse(body, base);
        if (!p.problem.empty()) { why = p.problem; break; }
        if (p.master) {
            if (++hops > 3) { why = "The playlist names no stream"; break; }
            url = p.variant;
            continue;
        }
        if (p.segs.empty()) { why = "The playlist names no stream"; break; }
        if (p.map != map) {  // fMP4: the init segment says what the codec is
            if (!radio_fetch(p.map, seg, 1u << 20, &j->go)) { why = "The station stopped sending"; break; }
            map = p.map;
            mp4 = hls::mp4_init((const unsigned char*)seg.data(), seg.size());
            if (!mp4.problem.empty()) { why = mp4.problem; break; }
        }
        const long first = p.seq, last = p.seq + (long)p.segs.size() - 1;
        // The live edge at the start; and again if the station restarted its numbering or we fell
        // so far behind that our next segment has left the list.
        if (next < 0 || next > last + 1 + (long)p.segs.size()) next = std::max(first, last - 2);
        if (next < first) next = first;
        bool got = false;
        for (long s = next; s <= last && j->go; s++) {
            next = s + 1;
            if (!radio_fetch(p.segs[(size_t)(s - first)], seg, 8u << 20, &j->go)) { misses++; continue; }
            misses = 0;
            es.clear();
            if (map.empty()) hls::audio((const unsigned char*)seg.data(), seg.size(), es, &pid);
            else hls::mp4_audio(mp4, (const unsigned char*)seg.data(), seg.size(), es);
            if (!radio_send_all(j->fd, es.data(), es.size())) { j->go = 0; break; }
            got = true;
        }
        if (got) fed = now_ms();
        else if (hls::gone_quiet((now_ms() - fed) / 1000.0, p.target)) { why = "The station stopped sending"; break; }
        if (misses >= 6) { why = "The station stopped sending"; break; }
        if (p.end && next > last) break;
        // Nothing new yet: look again in half a segment's time.
        for (int t = 0; !got && j->go && g_radio_run && t < (int)(p.target * 2); t++) usleep(250000);
    }
    pthread_mutex_lock(&g_radio_mu);
    j->note = why;
    pthread_mutex_unlock(&g_radio_mu);
    ::close(j->fd);
    j->fd = -1;
    return nullptr;
}

// Start the HLS thread on `url`; the player's reading end in *fd_out.
static std::shared_ptr<HlsJob> radio_hls_start(const std::string& url, int* fd_out) {
    int sv[2];
    if (::socketpair(AF_UNIX, SOCK_STREAM, 0, sv) < 0) return nullptr;
    int sz = 512 * 1024;  // as much read-ahead as the kernel allows (net.core.wmem_max caps it)
    ::setsockopt(sv[1], SOL_SOCKET, SO_SNDBUF, &sz, sizeof sz);
    auto j = std::make_shared<HlsJob>();
    j->url = url;
    j->fd = sv[1];
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
    pthread_attr_setstacksize(&at, 256 * 1024);
    pthread_t th;
    auto* arg = new std::shared_ptr<HlsJob>(j);
    if (pthread_create(&th, &at, radio_hls_thread, arg) != 0) {
        delete arg;
        ::close(sv[0]);
        ::close(sv[1]);
        j = nullptr;
    } else {
        *fd_out = sv[0];
    }
    pthread_attr_destroy(&at);
    return j;
}
