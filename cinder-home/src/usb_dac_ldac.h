// usb_dac_ldac.h — the USB-DAC to LDAC bridge.
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// ── USB-DAC → LDAC bridge ───────────────────────────────────────────────────────────────────
// The headline feature: PCM arriving from the PC over USB is re-encoded to LDAC and sent to the
// headphones, which stock refuses to do (its block is pure app policy — a "disconnect Bluetooth"
// overlay plus an explicit RequestDisconnection; we simply never do either).
//
// Data path, all of it proven on device 2026-07-29 by `cinder-probe --ldac`:
//
//   PC --USB--> UAC gadget ALSA capture card --> this thread --> abstract AF_UNIX socket
//               --> BtTransmitterService (LDAC encode) --> MTK BT chip --> headphones
//
// Control plane: SetLdac(true) -> SetLdacSoundQuality -> SetCurrentSource(true) makes the service
// bind and listen on the socket, then GetSocketName(std::string&) names it. Two traps, both already
// paid for and both documented at their call sites below: GetSocketName takes its string BY
// REFERENCE and is not sret, and the abstract socket's addrlen is part of its NAME.
//
// WHY THIS LIVES IN CINDER-HOME and not in ldac-bridge, which was written for it: these are
// `pst::services::*` clients, so every call is asynchronous and the reply arrives on
// pst::core::Framework's looper. A standalone daemon pumps nothing, so its calls do not fail — they
// return uninitialised stack, which is the trap that cost weeks on PlayerService. cinder-home is an
// easel app with a live framework and an already-working BtTransmitterServiceClient, so it is the
// only process here that can drive this correctly.
//
// THREADING: the capture/write loop blocks on ALSA, so it gets its OWN pthread. It must never run on
// the render thread — a stalled USB host would freeze the UI and then trip the frame watchdog into a
// fatal _exit. Nothing here touches the renderer or the navigator; the only shared state is two
// flags and the log.
static volatile sig_atomic_t g_ldac_run   = 0;   // 1 = the bridge should keep going
static volatile sig_atomic_t g_ldac_alive = 0;   // 1 = the thread exists (don't spawn a second)

// libasound is dlopen'd, NOT linked. This is a boot-safety decision, not a style one: cinder-home is
// the HOME app, so a DT_NEEDED entry that fails to resolve does not disable a feature — it stops the
// only user-facing process on the device from starting at all, and the device then boots to nothing.
// The same reasoning as the escape-ladder rule (an escape must depend on less than what it rescues):
// the UI must not depend on the audio library that one optional feature wants. Resolved lazily on
// first use, so a device without libasound simply reports the bridge unavailable and keeps running.
//
// Types and constants are declared here rather than pulled from <alsa/asoundlib.h> so this needs no
// armhf libasound2-dev on the host. The values are ALSA-ABI-stable.
typedef struct _snd_pcm snd_pcm_t;
enum { SND_PCM_STREAM_CAPTURE = 1 };
enum { SND_PCM_ACCESS_RW_INTERLEAVED = 3 };
enum { SND_PCM_FORMAT_S32_LE = 10 };

struct AlsaApi {
    void* h = nullptr;
    int  (*open)(snd_pcm_t**, const char*, int, int) = nullptr;
    int  (*set_params)(snd_pcm_t*, int, int, unsigned, unsigned, int, unsigned) = nullptr;
    long (*readi)(snd_pcm_t*, void*, unsigned long) = nullptr;
    // Playback, for the soundscape's own player only — optional, so a libasound missing it still
    // gives a working bridge.
    long (*writei)(snd_pcm_t*, const void*, unsigned long) = nullptr;
    int  (*drop)(snd_pcm_t*) = nullptr;
    int  (*prepare)(snd_pcm_t*) = nullptr;
    int  (*close)(snd_pcm_t*) = nullptr;
    const char* (*strerr)(int) = nullptr;
    // Diagnostics + explicit start. All OPTIONAL — ok() deliberately does not require them, so a
    // libasound missing any of these still gives a working bridge, just a quieter one.
    int  (*state)(snd_pcm_t*) = nullptr;
    int  (*start)(snd_pcm_t*) = nullptr;
    long (*avail_update)(snd_pcm_t*) = nullptr;
    int  (*wait)(snd_pcm_t*, int) = nullptr;
    int  (*delay)(snd_pcm_t*, long*) = nullptr;   // frames queued, not yet heard (AirPlay's clock)
    // Rate/channel interrogation. Also optional: without these the bridge falls back to the rate
    // Sony's service reports, and then to 44100.
    size_t (*hwp_sizeof)(void) = nullptr;
    int  (*hwp_any)(snd_pcm_t*, void*) = nullptr;
    int  (*hwp_rate_min)(const void*, unsigned*, int*) = nullptr;
    int  (*hwp_rate_max)(const void*, unsigned*, int*) = nullptr;
    int  (*hwp_chan_min)(const void*, unsigned*) = nullptr;
    bool ok() const { return open && set_params && readi && prepare && close; }
    bool can_query() const { return hwp_sizeof && hwp_any && hwp_rate_min && hwp_rate_max; }
};
static AlsaApi g_alsa;

// The kernel's low-power output (hw:0,4) forbids deep idle when its stream stops, and leaves it so.
// Sony's output library allows it again as it closes; so must we, or the CPU cannot sleep deeply
// until the next song (measured 2026-12-23: still off over a minute after a soundscape).
static void jack_allow_deep_idle() {
    const int fd = ::open("/sys/power/dpidle_state", O_WRONLY | O_CLOEXEC);
    if (fd < 0) return;
    if (::write(fd, "1", 1) != 1) clog_("jack: could not allow deep idle again");
    ::close(fd);
}

// Stop and close a jack output of ours. What is queued is discarded. Deep idle is allowed while the
// output is still ours, so this cannot land on top of what Sony writes when it opens it next.
static void jack_close(snd_pcm_t* pcm) {
    if (g_alsa.drop) g_alsa.drop(pcm);
    jack_allow_deep_idle();
    g_alsa.close(pcm);
}

static bool alsa_load() {
    if (g_alsa.h) return g_alsa.ok();
    // Try the versioned SONAME first: that is what actually exists on a stock rootfs, while the bare
    // .so is a dev symlink that may not be shipped.
    const char* cands[] = { "libasound.so.2", "libasound.so", "/lib/libasound.so.2",
                            "/lib/libasound.so", "/system/lib/libasound.so" };
    for (const char* c : cands) {
        g_alsa.h = dlopen(c, RTLD_NOW | RTLD_LOCAL);
        if (g_alsa.h) break;
    }
    if (!g_alsa.h) { clog_("ldac: dlopen(libasound) FAILED — bridge unavailable"); return false; }
    g_alsa.open       = (int  (*)(snd_pcm_t**, const char*, int, int))dlsym(g_alsa.h, "snd_pcm_open");
    g_alsa.set_params = (int  (*)(snd_pcm_t*, int, int, unsigned, unsigned, int, unsigned))
                        dlsym(g_alsa.h, "snd_pcm_set_params");
    g_alsa.readi      = (long (*)(snd_pcm_t*, void*, unsigned long))dlsym(g_alsa.h, "snd_pcm_readi");
    g_alsa.writei     = (long (*)(snd_pcm_t*, const void*, unsigned long))dlsym(g_alsa.h, "snd_pcm_writei");
    g_alsa.drop       = (int  (*)(snd_pcm_t*))dlsym(g_alsa.h, "snd_pcm_drop");
    g_alsa.prepare    = (int  (*)(snd_pcm_t*))dlsym(g_alsa.h, "snd_pcm_prepare");
    g_alsa.close      = (int  (*)(snd_pcm_t*))dlsym(g_alsa.h, "snd_pcm_close");
    g_alsa.strerr     = (const char* (*)(int))dlsym(g_alsa.h, "snd_strerror");
    g_alsa.state        = (int  (*)(snd_pcm_t*))dlsym(g_alsa.h, "snd_pcm_state");
    g_alsa.start        = (int  (*)(snd_pcm_t*))dlsym(g_alsa.h, "snd_pcm_start");
    g_alsa.avail_update = (long (*)(snd_pcm_t*))dlsym(g_alsa.h, "snd_pcm_avail_update");
    g_alsa.wait         = (int  (*)(snd_pcm_t*, int))dlsym(g_alsa.h, "snd_pcm_wait");
    g_alsa.delay        = (int  (*)(snd_pcm_t*, long*))dlsym(g_alsa.h, "snd_pcm_delay");
    g_alsa.hwp_sizeof   = (size_t (*)(void))dlsym(g_alsa.h, "snd_pcm_hw_params_sizeof");
    g_alsa.hwp_any      = (int (*)(snd_pcm_t*, void*))dlsym(g_alsa.h, "snd_pcm_hw_params_any");
    g_alsa.hwp_rate_min = (int (*)(const void*, unsigned*, int*))
                          dlsym(g_alsa.h, "snd_pcm_hw_params_get_rate_min");
    g_alsa.hwp_rate_max = (int (*)(const void*, unsigned*, int*))
                          dlsym(g_alsa.h, "snd_pcm_hw_params_get_rate_max");
    g_alsa.hwp_chan_min = (int (*)(const void*, unsigned*))
                          dlsym(g_alsa.h, "snd_pcm_hw_params_get_channels_min");
    if (!g_alsa.ok()) { clog_("ldac: libasound is missing a PCM symbol — bridge unavailable"); return false; }
    return true;
}

// snd_strerror is optional (only used for messages), so don't let a missing one break anything.
static const char* alsa_err(int e) {
    return g_alsa.strerr ? g_alsa.strerr(e) : "(errno)";
}

// The handshake that turns the connection into a PCM pipe. Returns true if the service kept it.
//
// THIS IS THE WHOLE FEATURE, AND SKIPPING IT IS WHAT REBOOTED THE DEVICE TWICE ON 2026-08-11.
// The socket starts in frame-parsing mode: `4-byte type | 4-byte length | new[](length) | payload`,
// with type 0 => len 0, type 1 => len 28, type 2 => len 12 and anything else closed. PCM written
// before the handshake is read as a type and a length, and a garbage length reaches `operator new[]`
// inside a core service — hence the reboots.
//
// A *type-1* frame does not merely configure the stream, it hands the connection over.
// `BtTransmitterExHal::OnEvent` (libBtTransmitterService.so @0x9fc0) ends that path with
//
//     r1 = p[4]; p[4] = 0;   old = this->[12];   this->[12] = r1;   this->[0x2c] = 1;
//     pthread_create(stream thread)
//
// and the thread it starts (@0xa714) is a pump: `reader->Read(pcm_buf, pcm_size, &got)` then
// `BtAvSrcComponentIf::SendData(got, pcm_buf)`. `this->[12]` is *our* connection, so from that
// point the same fd carries raw PCM and Sony does the LDAC encoding (blueangel links libldacBTBC)
// and the AVDTP bookkeeping. `WriteSilent()` is the identical loop over a zeroed buffer.
//
// Measured end to end 2026-08-11 with `cinder-probe --btopen tone`: accepted, and 10 s of audio
// took 9.8 s of wall clock to write — the peer drains at exactly rate x channels x 2 bytes, which
// is both the proof that it is a live A2DP stream and the proof that the wire format is S16_LE.
// The tone was audible in the headphones.
static bool ldac_handshake(int fd, unsigned rate, unsigned chans) {
    unsigned char frame[8 + 28];
    std::memset(frame, 0, sizeof frame);
    unsigned type = 1, len = 28;
    std::memcpy(frame + 0, &type, 4);
    std::memcpy(frame + 4, &len,  4);
    // Only the three fields OnEvent actually reads. The rest stays zero deliberately: the handler
    // never touches payload +0/+8/+12/+16, and inventing values for fields we have not identified
    // is exactly how the previous round went wrong.
    std::memcpy(frame + 8 + 4,  &chans, 4);   // channel count: 1 stays 1, anything else becomes 2
    frame[8 + 20] = 1;                        // the u8 flag at payload+20
    std::memcpy(frame + 8 + 24, &rate,  4);   // Hz, checked against the negotiated BtSoundFrequency
                                              // (.rodata 0x1c130: 1->44100 2->48000 4->88200 8->96000)
    if (send(fd, frame, sizeof frame, MSG_NOSIGNAL) != (ssize_t)sizeof frame) {
        clog_("ldac: handshake send failed");
        return false;
    }

    // VERIFY BEFORE SENDING A SINGLE SAMPLE. A rejected frame gets the connection closed; an
    // accepted one leaves it open with the ExHal's stream thread blocked reading it. Those are
    // distinguishable from here, and the cost of being wrong is a device reboot, so pay the second.
    for (int i = 0; i < 20; i++) {
        struct pollfd p = { fd, POLLIN, 0 };
        int pr = poll(&p, 1, 100);
        if (pr > 0) {
            if (p.revents & (POLLHUP | POLLERR)) {
                clog_("ldac: handshake REJECTED — the transmitter closed the connection; not "
                      "sending audio");
                return false;
            }
            char b[64];
            ssize_t r = recv(fd, b, sizeof b, MSG_DONTWAIT);
            if (r == 0) {
                clog_("ldac: handshake REJECTED — the transmitter closed the connection; not "
                      "sending audio");
                return false;
            }
        }
    }
    clog_("ldac: handshake accepted — the socket is now a PCM pipe");
    return true;
}

// Connect to the transmitter's PCM socket and complete the handshake at the host's actual format.
// Returns a ready fd, or -1.
static int ldac_connect_socket(unsigned rate, unsigned chans) {
    enum { VIDX_GetSocketName = 29 };
    void* x = bt_xmit();
    if (!x) { clog_("ldac: BtTransmitterServiceClient unavailable"); return -1; }

    // void GetSocketName(pst::base::string&) — READ from the library's own __PRETTY_FUNCTION__
    // literal, not inferred. It is NOT sret: calling it as `fn(sret, this)` hands a stack buffer to
    // the function as `this`, which is what used to die at PC=0 with libcxxrt reporting "Fatal error
    // during phase 1 unwinding" — a swapped argument list that got misread as evidence about the
    // Bluetooth link. `pst::base::string` is a typedef for libc++ std::string (the mangled form
    // N3pst4base6stringE exists nowhere in the vendor tree, and the marshaller's own PLT entry is
    // TransactionParam::GetStr(std::__1::basic_string<char,...>&)); this file compiles against the
    // libc++ 3.9.0 headers matching the device runtime, so a real std::string is ABI-correct.
    std::string name;
    try {
        typedef void (*fns)(void*, std::string*);
        ((fns)bt_slot(x, VIDX_GetSocketName))(x, &name);
    } catch (...) { clog_("ldac: GetSocketName threw"); return -1; }
    if (name.empty()) { clog_("ldac: GetSocketName returned empty — source not open"); return -1; }

    char m[192];
    std::snprintf(m, sizeof m, "ldac: socket name '%s'", name.c_str());
    clog_(m);

    // ADDRLEN IS PART OF THE NAME. An abstract AF_UNIX address is a byte string of length
    // (addrlen - offsetof(sun_path)), compared exactly, trailing NULs included. The service binds
    // with the FULL sockaddr_un (addrlen 110), so its real name is the 35-character string followed
    // by 72 NULs; sizing addrlen to strlen() asks for a different name and earns ECONNREFUSED from a
    // socket that /proc/net/unix plainly shows as listening (flags 00010000 = SO_ACCEPTCON).
    // The bind is also ASYNC after SetCurrentSource, hence the retry.
    for (int i = 0; i < 30 && g_ldac_run; i++) {
        int fd = socket(AF_UNIX, SOCK_STREAM, 0);
        if (fd < 0) return -1;
        struct sockaddr_un a;
        std::memset(&a, 0, sizeof a);
        a.sun_family = AF_UNIX;
        size_t n = name.size();
        if (n > sizeof a.sun_path - 1) n = sizeof a.sun_path - 1;
        std::memcpy(a.sun_path + 1, name.data(), n);   // abstract: sun_path[0] stays NUL
        if (connect(fd, (struct sockaddr*)&a, (socklen_t)sizeof a) == 0) {
            // The rate here MUST be the one the capture is opened at — the service checks it
            // against the negotiated BtSoundFrequency, and a mismatch is rejected rather than
            // silently mishandled, which is the behaviour we want.
            if (ldac_handshake(fd, rate, chans)) return fd;
            close(fd);
            return -1;      // rejected is a real answer — retrying the same frame gets the same one
        }
        close(fd);
        usleep(100000);
    }
    clog_("ldac: connect to the transmitter socket FAILED");
    return -1;
}

// Find the UAC gadget's capture PCM. The gadget registers a SEPARATE ALSA card only while it is in
// UAC mode, and the kernel gives it the next free index — so "hw:4,0" is a guess, not a fact. Scan
// for a capture-capable card that is not the built-in codec instead.
static bool ldac_find_capture(char* out, size_t outn) {
    FILE* f = std::fopen("/proc/asound/cards", "r");
    if (!f) return false;
    char line[256];
    bool found = false;
    while (!found && std::fgets(line, sizeof line, f)) {
        int idx; char id[64];
        if (std::sscanf(line, " %d [%63[^]]", &idx, id) != 2) continue;
        char* e = id + std::strlen(id);
        while (e > id && e[-1] == ' ') *--e = 0;              // trim the pad spaces
        if (std::strcmp(id, "sonysoccard") == 0) continue;    // built-in codec, not the gadget
        for (int d = 0; d < 8 && !found; ++d) {
            char p[64];
            std::snprintf(p, sizeof p, "/proc/asound/card%d/pcm%dc", idx, d);
            if (access(p, F_OK) == 0) {
                std::snprintf(out, outn, "hw:%d,%d", idx, d);
                found = true;
            }
        }
    }
    std::fclose(f);
    return found;
}

// Is the HOST streaming? Returns the format word; 0 = kFormatNone = it is not.
//
// GetStatus (client slot 3) is a pure read of the same stream_info_t Start() fills in —
// { format, freq, bitwidth } — so unlike Start() it does NOT take the capture PCM the bridge needs,
// which is what makes it usable as a gate at all. The render loop does that read once a second and
// publishes the result here (see g_uac_host_fmt); the bridge only ever reads the word.
static unsigned uac_stream_format() {
    return (unsigned)g_uac_host_fmt;
}

// One line of PCM state on a stall: whether the stream never started or started and starved.
static const char* pcm_state_name(int s) {
    static const char* n[] = { "OPEN", "SETUP", "PREPARED", "RUNNING", "XRUN",
                               "DRAINING", "PAUSED", "SUSPENDED", "DISCONNECTED" };
    return (s >= 0 && s < (int)(sizeof n / sizeof n[0])) ? n[s] : "?";
}

static void ldac_log_state(snd_pcm_t* pcm, const char* when) {
    if (!g_alsa.state) return;
    int  st = g_alsa.state(pcm);
    long av = g_alsa.avail_update ? g_alsa.avail_update(pcm) : -1;
    char m[160];
    std::snprintf(m, sizeof m, "ldac: %s state=%d (%s) avail=%ld", when, st, pcm_state_name(st), av);
    clog_(m);
}

// Block until Sony's service reports a live host stream. Returns the format word, or 0 if the
// bridge was stopped while waiting.
//
// WAIT FOR THE HOST BEFORE OPENING THE PCM. The capture card appears as soon as the gadget enters
// UAC mode — long before the PC has selected the Walkman as its output and pressed play. Opening
// then yields a PCM with no stream behind it, and measured on device 2026-08-11 that PCM is
// UNRECOVERABLE: the first read returns -EIO and every read afterwards returns -EBADFD ("file
// descriptor in bad state") no matter how many times snd_pcm_prepare is called. Retrying harder was
// the previous fix and it could not have worked — the object was already poisoned by being opened
// too early.
//
// Sony's service already knows when the host starts: it learns the format from the kernel's netlink
// announcement, and GetStatus reads it back without touching the PCM. So gate on that.
static unsigned ldac_wait_for_host() {
    for (int i = 0; g_ldac_run; i++) {
        unsigned fmt = uac_stream_format();
        if (fmt) return fmt;
        if (i % 150 == 0)          // ~30 s between notes at 200 ms
            clog_("ldac: waiting for the host to start streaming (GetStatus format=0)");
        usleep(200000);
    }
    return 0;
}

// What rate is the host ACTUALLY running the gadget at?
//
// Ask ALSA before configuring anything: on a freshly opened PCM, snd_pcm_hw_params_any gives the
// endpoint's full capability set, and a USB gadget whose host has selected an altsetting reports a
// single rate (min == max). That is the hardware's own answer. Once set_params has run the query
// only reads back whatever we ourselves asked for, so this must happen first.
//
// Returns 0 if it cannot tell, in which case the caller falls back to Sony's reported freq and then
// to 44100. `chans_out` is advisory and only ever set to something this bridge can carry.
static unsigned ldac_capture_rate(snd_pcm_t* pcm, unsigned* chans_out) {
    if (chans_out) *chans_out = 2;
    if (!g_alsa.can_query()) return 0;
    std::vector<unsigned char> hwp(g_alsa.hwp_sizeof(), 0);
    if (g_alsa.hwp_any(pcm, hwp.data()) < 0) return 0;
    unsigned lo = 0, hi = 0;
    int dir = 0;
    if (g_alsa.hwp_rate_min(hwp.data(), &lo, &dir) < 0) return 0;
    dir = 0;
    if (g_alsa.hwp_rate_max(hwp.data(), &hi, &dir) < 0) return 0;
    if (chans_out && g_alsa.hwp_chan_min) {
        unsigned c = 0;
        if (g_alsa.hwp_chan_min(hwp.data(), &c) == 0 && c >= 1) *chans_out = c;
    }
    char m[160];
    std::snprintf(m, sizeof m, "ldac: capture advertises rate %u..%u Hz, %u ch", lo, hi,
                  chans_out ? *chans_out : 2);
    clog_(m);
    // A pinned endpoint says one rate. A range means the gadget has not committed and the query
    // cannot answer the question — say so rather than picking an end of the range at random.
    return (lo == hi) ? lo : 0;
}

// Sony's stream_info_t freq word, if it looks like a rate in Hz rather than an enum we have not
// decoded. Deliberately conservative: a value outside audio range is treated as "no answer".
static unsigned uac_host_rate_hint() {
    unsigned f = (unsigned)g_uac_host_freq;
    return (f >= 8000 && f <= 384000) ? f : 0;
}

// The transmitter negotiates one of exactly four rates — the table at libBtTransmitterService.so
// .rodata 0x1c130, indexed by BtSoundFrequency: 1->44100, 2->48000, 4->88200, 8->96000. There is no
// resampler anywhere in this path, so a host at any other rate cannot be carried: sending 32000 Hz
// audio through a stream negotiated at 44100 plays it sharp, which is worse than not playing it.
static bool ldac_rate_supported(unsigned r) {
    return r == 44100 || r == 48000 || r == 88200 || r == 96000;
}

// Why a capture session ended. The distinction is what lets the bridge survive a PC that stops and
// restarts playback: only a dead socket (or an explicit stop) ends the thread.
enum ldac_end {
    LDAC_END_STOPPED,       // g_ldac_run cleared — the user toggled USB-DAC off
    LDAC_END_HOST_GONE,     // the PC stopped streaming; go back to waiting
    LDAC_END_PCM_DEAD,      // the PCM is unusable; drop it and reopen
    LDAC_END_SOCKET_GONE    // the transmitter closed — the bridge is finished
};

// The pump. 512 frames × 8 bytes = 4 KB a go, which is ~11.6 ms of audio — small enough to keep
// latency sane, large enough that the syscall rate stays negligible on one ARMv7 core.
// FM recording over Bluetooth (fm_record_fn): the radio bridge feeds every block it reads here
// while the tap is set. Only fmbt_thread sets it; the USB-DAC bridge shares ldac_pump and never does.
static struct fmrec g_fmrec_bt;
static volatile int g_fmrec_bt_tap = 0;

// `s16_in`: the capture is S16_LE (FM's hw:0,1) rather than the UAC gadget's S32_LE. Until 10-23
// FM went through the S32 conversion too, which reads two of its frames as one: half the samples,
// at the wrong rate. It had never been run with a headphone connected (STATUS.md, FM).
static ldac_end ldac_pump(int fd, snd_pcm_t* pcm, unsigned rate, unsigned long long* frames_out,
                          bool s16_in) {
    static unsigned char buf[512 * 8];
    unsigned long long frames = 0;
    int err_streak   = 0;      // consecutive recoverable errors in this stall
    int stall_rounds = 0;      // ~5 s stalls survived while the host still claims to be streaming
    int dry_waits    = 0;      // consecutive 1 s waits that produced no data at all
    ldac_end why = LDAC_END_STOPPED;
    // Read ONCE per session, not per buffer: this loop runs ~86 times a second and the FFI getter
    // takes the renderer's lock. A change lands on the next session, which for a setting you turn
    // on once is the right trade — and CINDER_ACT_MONO_CHANGED logs that it will.
    const bool mono = cinder_get_mono() != 0;
    {
        char m[64];
        std::snprintf(m, sizeof m, "ldac: mono downmix %s", mono ? "ON" : "off");
        clog_(m);
    }

    while (g_ldac_run) {
        // NEVER BLOCK INDEFINITELY IN readi. The first on-device run sat inside one blocking read
        // for over half a minute and produced a single line of log at the end of it, which is the
        // least informative possible outcome. Waiting with a timeout first costs nothing when audio
        // is flowing (the fd is already readable) and turns a silent hang into a measurement.
        if (g_alsa.wait) {
            int w = g_alsa.wait(pcm, 1000);
            if (w == 0) {                                   // timeout: no data for a whole second
                if (++dry_waits == 3 || dry_waits % 15 == 0) {
                    char m[160];
                    std::snprintf(m, sizeof m, "ldac: no capture data for %d s", dry_waits);
                    clog_(m);
                    ldac_log_state(pcm, "dry");
                }
                if (dry_waits >= 5 && uac_stream_format() == 0) {
                    clog_("ldac: the host stopped streaming — closing the capture and waiting");
                    why = LDAC_END_HOST_GONE;
                    break;
                }
                continue;
            }
            if (w < 0) {
                // -EPIPE etc. from the wait itself — fall through to the read, which reports it
                // through the single error path below rather than duplicating the handling here.
                if (w != -EPIPE && w != -EINTR) {
                    char m[128];
                    std::snprintf(m, sizeof m, "ldac: snd_pcm_wait -> %s", alsa_err(w));
                    clog_(m);
                }
            }
            dry_waits = 0;
        }
        long got = g_alsa.readi(pcm, buf, 512);
        if (got == -EAGAIN || got == -EINTR) continue;

        if (got == -EPIPE || got == -ESTRPIPE || got == -EIO) {
            // Overrun, suspend, or a momentary gap. snd_pcm_prepare fixes all three *when there is
            // still a stream behind the endpoint*; when there is not, it fixes nothing, so cap how
            // long we are willing to sit here before dropping back to the waiting state.
            if (err_streak == 0) {
                char m[128];
                std::snprintf(m, sizeof m, "ldac: capture stalled (%s) — recovering",
                              alsa_err((int)got));
                clog_(m);
                ldac_log_state(pcm, "stalled");
            }
            g_alsa.prepare(pcm);
            usleep(20000);
            if (++err_streak >= 250) {                  // ~5 s
                err_streak = 0;
                if (uac_stream_format() == 0) {
                    clog_("ldac: the host stopped streaming — closing the capture and waiting");
                    why = LDAC_END_HOST_GONE;
                    break;
                }
                if (++stall_rounds >= 3) {              // ~15 s stalled with a live host: poisoned
                    clog_("ldac: capture will not recover though the host is streaming — reopening");
                    why = LDAC_END_PCM_DEAD;
                    break;
                }
                clog_("ldac: still stalled but the host is streaming — retrying");
            }
            continue;
        }

        if (got == -ENODEV || got == -ENXIO) {
            // The gadget's ALSA card went away: the cable was pulled, or USB-DAC was switched off.
            // That is a normal end of session, not a failure — measured 2026-08-11, a 14.8 s bridge
            // session ended exactly here when the mode was toggled off, and calling it "capture
            // stalled" in the log made a clean shutdown read like a fault.
            clog_("ldac: the UAC card went away (cable out, or DAC mode off) — waiting for it");
            why = LDAC_END_HOST_GONE;
            break;
        }
        if (got < 0) {
            // -EBADFD lands here: the PCM object itself is wrong-state, and no amount of prepare()
            // will move it. Reopening is the only cure, so say so rather than ending the bridge.
            char m[128];
            std::snprintf(m, sizeof m, "ldac: readi -> %s%s", alsa_err((int)got),
                          got == -EBADFD ? "  (PCM wrong-state — reopening)" : "");
            clog_(m);
            why = LDAC_END_PCM_DEAD;
            break;
        }

        if (err_streak || stall_rounds) {
            clog_("ldac: capture recovered");
            err_streak = stall_rounds = 0;
        }
        if (frames == 0) {
            char m[128];
            std::snprintf(m, sizeof m, "ldac: FIRST CAPTURE READ ok — %ld frames from the host", got);
            clog_(m);
        }
        // FM recording over Bluetooth: the radio's own frames, as read (fmbt_thread opens S16_LE).
        if (g_fmrec_bt_tap) fmrec_feed(&g_fmrec_bt, buf, (unsigned long)got, rate, 2, 2);

        // S32_LE in, S16_LE out. The capture side is 32-bit because that is what the UAC gadget
        // presents; the transmitter's reader is 16-bit, which is not a guess — the peer drained the
        // probe's tone at exactly rate x channels x 2 bytes per second, and a 16-bit sine came out
        // of the headphones as a clean 440 Hz tone rather than noise. Taking the top 16 bits is the
        // whole conversion: the gadget's low half is padding on a 24-bit-in-32 container.
        //
        // MONO (accessibility) is applied HERE, and this is the only place on the device it can
        // be: these are the only audio frames Cinder ever has its hands on. Ordinary playback goes
        // Sony's PlayerService -> SoundServiceFw -> codec, and Bluetooth transmit goes straight
        // from Sony's AudioInRecorder to BtTransmitterService over a socket — neither passes any
        // code of ours, neither exposes a channel-sum control, and the codec register that might
        // do it is ruled out standing by SECURITY.md rule 1. See analysis/RE_mono_audio.md.
        //
        // The SUM IS HALVED, not clipped: L+R of a correlated mix is up to +6 dB, and a bridge
        // that distorted the moment mono was switched on would be worse than no mono at all. The
        // wire format stays TWO channels carrying the same signal rather than switching the
        // handshake to chans=1 — that is what "both ears get everything" means, it needs no
        // renegotiation mid-session, and the handshake's channel field is read once at connect.
        static short out16[512 * 2];
        if (s16_in) {
            const short* s16 = (const short*)buf;
            for (long i = 0; i < got; i++) {
                if (mono) {
                    const short m = (short)((s16[i * 2] + s16[i * 2 + 1]) / 2);
                    out16[i * 2] = out16[i * 2 + 1] = m;
                } else {
                    out16[i * 2] = s16[i * 2];
                    out16[i * 2 + 1] = s16[i * 2 + 1];
                }
            }
        } else {
            const int* s32 = (const int*)buf;
            if (mono) {
                for (long i = 0; i < got; i++) {
                    const int l = s32[i * 2] >> 16;
                    const int r = s32[i * 2 + 1] >> 16;
                    const short m = (short)((l + r) / 2);
                    out16[i * 2] = m;
                    out16[i * 2 + 1] = m;
                }
            } else {
                for (long i = 0; i < got * 2; i++) out16[i] = (short)(s32[i] >> 16);
            }
        }
        // SOUNDSCAPES ride this stream too, at the "with music" level: the PC's audio is the music
        // here. One bridge runs at a time, so one generator serves them all. Re-summed afterwards
        // when mono is on — summing an already-summed frame changes nothing, and it keeps the
        // soundscape mono with the music.
        {
            static ss_state amb;
            static bool amb_ready = false;
            if (!amb_ready) {
                ss_init(&amb, (uint32_t)now_ms() ^ ((uint32_t)getpid() << 16));
                amb_ready = true;
            }
            ss_set(&amb, (int)g_amb_want_sound, (float)g_amb_milli_music / 1000.0f);
            if (ss_active(&amb) && ss_mix(&amb, (uint8_t*)out16, (size_t)got, SS_FMT_S16_LE, 2, rate) && mono) {
                for (long i = 0; i < got; i++) {
                    const short m = (short)((out16[i * 2] + out16[i * 2 + 1]) / 2);
                    out16[i * 2] = out16[i * 2 + 1] = m;
                }
            }
        }
        size_t want = (size_t)got * 4;
        const unsigned char* p = (const unsigned char*)out16;
        bool broken = false;
        while (want && !broken) {
            // send(MSG_NOSIGNAL), NOT write(). A write() to a socket whose peer has closed raises
            // SIGPIPE, whose default disposition is to KILL THE PROCESS — so the EPIPE branch below
            // could never run, and the first time this bridge actually carried audio it took the
            // Home app down with it (rc=141 = 128+SIGPIPE, measured 2026-08-11: the transmitter
            // closed its end and cinder-home died mid-session, leaving the launcher to hand back to
            // appmgr and the device with no Home app at all). MSG_NOSIGNAL turns that into the
            // errno it should always have been.
            ssize_t w = send(fd, p, want, MSG_NOSIGNAL);
            if (w < 0) {
                if (errno == EINTR) continue;
                // The transmitter closed its end — headphones dropped, or the source was released.
                // EPIPE here is normal shutdown, not a bug.
                char m[160];
                std::snprintf(m, sizeof m, "ldac: %s after %llu frames (%llu s)",
                              errno == EPIPE ? "transmitter closed the socket"
                                             : "socket write failed",
                              frames, frames / (rate ? rate : 44100));
                clog_(m);
                broken = true;
                break;
            }
            p += w;
            want -= (size_t)w;
        }
        if (broken) { why = LDAC_END_SOCKET_GONE; break; }
        frames += (unsigned long long)got;
    }

    *frames_out = frames;
    return why;
}

static void* ldac_thread(void*) {
    g_ldac_alive = 1;
    clog_("ldac: bridge thread up");

    // THE SOCKET IS OPENED LATE, AND THAT ORDER IS LOAD-BEARING. The handshake declares the stream
    // format, so it cannot be sent until the capture has told us what the host actually chose. This
    // used to connect first and hardcode 44100 in both the handshake and set_params, which was right
    // only for a host that happened to pick 44.1 kHz and would have played ~9% sharp on a 48 kHz one.
    int fd = -1;
    unsigned fd_rate = 0;      // the rate the current connection was handshaken at

    {
        // Wait for the gadget's capture card. It only appears once the gadget is in UAC mode, so
        // "not there yet" is the normal state for the first seconds after the toggle — poll rather
        // than failing.
        char dev[32] = {0};
        for (int i = 0; i < 100 && g_ldac_run && !ldac_find_capture(dev, sizeof dev); i++)
            usleep(100000);

        if (dev[0] == '\0') {
            clog_("ldac: no UAC capture card appeared — is the gadget actually in UAC mode?");
        } else {
            char m[160];
            std::snprintf(m, sizeof m, "ldac: capture device %s", dev);
            clog_(m);

            // SESSION LOOP. A PC pausing, switching output device, or sleeping ends the capture
            // stream but not the bridge: close the PCM, go back to waiting on GetStatus, and open a
            // fresh one when audio returns. Previously the first stream ending killed the thread,
            // which meant the bridge worked exactly once per USB-DAC toggle.
            int reopens = 0, reconnects = 0;
            unsigned long long total = 0;
            while (g_ldac_run) {
                unsigned fmt = ldac_wait_for_host();
                if (!fmt) break;                        // stopped while waiting
                std::snprintf(m, sizeof m, "ldac: host is streaming (format=%u) — opening %s",
                              fmt, dev);
                clog_(m);

                snd_pcm_t* pcm = nullptr;
                int rc = g_alsa.open(&pcm, dev, SND_PCM_STREAM_CAPTURE, 0);
                if (rc == -ENOENT || rc == -ENODEV) {
                    // The card index is not there any more. The gadget's card is created and
                    // destroyed with the USB connection, and its index is whatever the kernel had
                    // free, so a replug can land on a different one — rescan instead of ending the
                    // bridge, which is what used to happen and meant a cable pull cost you the
                    // feature until you toggled USB-DAC off and on again.
                    clog_("ldac: the capture card is gone — rescanning");
                    dev[0] = '\0';
                    for (int i = 0; i < 100 && g_ldac_run && !ldac_find_capture(dev, sizeof dev); i++)
                        usleep(100000);
                    if (dev[0] == '\0') {
                        clog_("ldac: no capture card came back — ending the bridge");
                        break;
                    }
                    std::snprintf(m, sizeof m, "ldac: capture device is now %s", dev);
                    clog_(m);
                    continue;
                }
                if (rc < 0) {
                    std::snprintf(m, sizeof m, "ldac: snd_pcm_open(%s) -> %s%s", dev, alsa_err(rc),
                                  rc == -EBUSY ? "  (Sony's UsbDeviceAudioPlayerService holds it — "
                                                 "this is contention, not RE)" : "");
                    clog_(m);
                    break;
                }
                // RATE FIRST, on the untouched handle: hw_params_any reports what the endpoint can
                // do, and once set_params has run it only reports back what we asked for.
                unsigned chans = 2;
                unsigned rate = ldac_capture_rate(pcm, &chans);
                if (!rate) {
                    rate = uac_host_rate_hint();
                    if (rate) {
                        std::snprintf(m, sizeof m, "ldac: ALSA would not name a single rate — using "
                                      "the service's freq (%u Hz)", rate);
                        clog_(m);
                    }
                }
                if (!rate) {
                    rate = 44100;
                    clog_("ldac: no rate from ALSA or the service — assuming 44100");
                }
                // Only stereo is carried. The gadget is stereo and the conversion buffer below is
                // sized for it; quietly reinterpreting some other channel count would come out as
                // noise, so fix it here and say so.
                if (chans != 2) {
                    std::snprintf(m, sizeof m, "ldac: capture reports %u channels — forcing stereo",
                                  chans);
                    clog_(m);
                    chans = 2;
                }
                if (!ldac_rate_supported(rate)) {
                    // Nothing in this path resamples: not the gadget, not us, not the transmitter,
                    // which negotiates one of 44100/48000/88200/96000 at connection setup. Carrying
                    // the audio anyway would mean playing it at the wrong pitch.
                    std::snprintf(m, sizeof m, "ldac: host is at %u Hz and the transmitter only "
                                  "negotiates 44100/48000/88200/96000 — cannot bridge this stream "
                                  "without resampling, so it is not being carried", rate);
                    clog_(m);
                    g_alsa.close(pcm);
                    break;
                }
                // soft_resample = 0. We do not want a rate conversion — the gadget runs at whatever
                // the host negotiated and the transmitter is told that same rate in the handshake —
                // and asking a bare hw: device for resampling only adds a way for this call to
                // half-succeed.
                rc = g_alsa.set_params(pcm, SND_PCM_FORMAT_S32_LE, SND_PCM_ACCESS_RW_INTERLEAVED,
                                       chans, rate, 0, 100000);
                if (rc < 0) {
                    std::snprintf(m, sizeof m, "ldac: set_params(%u ch, %u Hz) -> %s", chans, rate,
                                  alsa_err(rc));
                    clog_(m);
                    g_alsa.close(pcm);
                    break;
                }

                // Now — and only now — is there something true to tell the transmitter. A rate
                // change between sessions means the old handshake described a different stream, so
                // the connection is torn down and remade rather than reused.
                if (fd >= 0 && fd_rate != rate) {
                    std::snprintf(m, sizeof m, "ldac: host changed rate %u -> %u Hz — re-opening "
                                  "the transmitter stream", fd_rate, rate);
                    clog_(m);
                    close(fd);
                    fd = -1;
                }
                if (fd < 0) {
                    fd = ldac_connect_socket(rate, chans);
                    if (fd < 0) { g_alsa.close(pcm); break; }
                    fd_rate = rate;
                }
                ldac_log_state(pcm, "after set_params");

                // START EXPLICITLY. snd_pcm_set_params leaves start_threshold at 1, so the first
                // read is *supposed* to start the stream — but that is a library-side convention and
                // this is a gadget driver we have no source for. Starting by hand costs one syscall
                // and turns "did it ever start?" from a guess into a logged return value.
                if (g_alsa.start) {
                    int s = g_alsa.start(pcm);
                    std::snprintf(m, sizeof m, "ldac: snd_pcm_start -> %s",
                                  s == 0 ? "ok" : alsa_err(s));
                    clog_(m);
                    ldac_log_state(pcm, "after start");
                }

                std::snprintf(m, sizeof m, "ldac: streaming %u Hz %u ch", rate, chans);
                clog_(m);
                unsigned long long frames = 0;
                ldac_end why = ldac_pump(fd, pcm, rate, &frames, false);
                g_alsa.close(pcm);
                total += frames;
                std::snprintf(m, sizeof m, "ldac: session ended after %llu frames (%llu s at %u Hz)",
                              frames, frames / rate, rate);
                clog_(m);

                if (why == LDAC_END_STOPPED) break;
                // A session that actually carried audio earns back the error budgets. Without this
                // the counters are cumulative over the life of the bridge, so a long listening
                // session with a few pauses in it would exhaust `reconnects` and give up on a
                // feature that had just been working for an hour.
                if (frames > 0) { reconnects = 0; reopens = 0; }
                if (why == LDAC_END_HOST_GONE && fd >= 0) {
                    // GIVE THE SOCKET BACK WHEN THE MUSIC STOPS. While our connection is the ExHal's
                    // PCM reader, its stream thread is blocked in Read on our fd and Sony's own
                    // WriteSilent() is NOT running — so a paused PC leaves the A2DP stream with no
                    // data at all rather than with silence, which is what the sink expects and what
                    // keeps the link from stalling. Closing hands the stream back; the next session
                    // re-handshakes, which is cheap and exactly what the probe did repeatedly.
                    clog_("ldac: host paused — handing the transmitter stream back");
                    close(fd);
                    fd = -1;
                    fd_rate = 0;
                }
                if (why == LDAC_END_SOCKET_GONE) {
                    // The transmitter dropped us. That is normal at the end of a stream, so try to
                    // get back in rather than ending the feature — bounded, because a service that
                    // refuses us repeatedly is telling us something and a reconnect spin would just
                    // bury it in the log.
                    close(fd);
                    if (++reconnects > 3) {
                        clog_("ldac: transmitter keeps closing the socket — giving up");
                        fd = -1;
                        break;
                    }
                    clog_("ldac: reconnecting to the transmitter");
                    usleep(300000);
                    fd = ldac_connect_socket(rate, chans);
                    if (fd < 0) break;
                    fd_rate = rate;
                    continue;
                }
                if (why == LDAC_END_PCM_DEAD && ++reopens > 8) {
                    clog_("ldac: too many failed reopens — giving up on this session");
                    break;
                }
                usleep(200000);
            }
            std::snprintf(m, sizeof m, "ldac: bridge carried %llu frames in total", total);
            clog_(m);
        }
        if (fd >= 0) close(fd);        // the reconnect path may already have closed and given up
    }

    clog_("ldac: bridge thread down");
    g_ldac_alive = 0;
    g_ldac_run = 0;
    return nullptr;
}
