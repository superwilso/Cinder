// probe_fm.h — --fm and the tuner probes, then --seqtime, --vpt and --eq.
//
// Moved out of probe.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once into probe.cpp at the point where this section used to sit, and relies on the helpers, includes and statics declared above it there.
#pragma once


// --fm [play] : bring the FM tuner up and sweep the band.
//
// The Si4708 has never been touched by Cinder — `fm.rs` draws a hardcoded 88.6 MHz and the shell
// makes zero tuner calls. This is the first contact. Interface from analysis/RE_fm_tuner.md: the
// client vtable at 0x1789c, recovered from R_ARM_ABS32 relocations because the slots are not
// stored in the file.
//
// TWO THINGS THIS PROBE IS CAREFUL ABOUT:
//
//   * It does NOT call Play() unless asked (`--fm play`). Play routes tuner audio to the output at
//     whatever the hardware volume happens to be, and this probe gets run on a device someone may
//     have left at 120/120 with headphones on.
//   * It sweeps and REPORTS rather than asserting. `SetFrequency` takes a bare uint32 whose unit is
//     not recovered — kHz, 10 kHz and Hz are all plausible — so the sweep is also the unit test:
//     tune across the FM band under each candidate unit and see which one makes GetSignalLevel
//     move. A flat reading under every unit means either the wrong unit or no antenna.
//
// FM NEEDS THE HEADPHONE CABLE AS ITS ANTENNA. With nothing in the jack, every frequency reads
// dead and the result says nothing.
extern "C" void* _ZN3pst8services31TunerPlayerServiceClientFactory14CreateInstanceEv(void);
// The tuner chip and the AUDIO PATH for analogue sources are two different services, both hosted
// in hagoromo28. TunerPlayerService tunes; nothing is audible until AudioInPlayerService is played.
// That is why Open/SetFrequency/Play all returned 0 and the output stayed at a flat -59.8 dBFS.
extern "C" void* _ZN3pst8services33AudioInPlayerServiceClientFactory14CreateInstanceEv(void);

namespace {
// Slot numbers from analysis/RE_fm_tuner.md. Slot 0 is the first virtual after the
// [offset, typeinfo] header, same convention as `vslot` uses for the BT clients.
enum {
    VIDX_GetTunerState   = 3,
    VIDX_Open            = 4,
    VIDX_Close           = 5,
    VIDX_Play            = 6,
    VIDX_Stop            = 7,
    VIDX_GetSenseMode    = 18,
    VIDX_SetSenseMode    = 19,
    VIDX_StartAutoTuning = 21,
    VIDX_GetMuteMode     = 8,
    VIDX_SetMuteMode     = 9,
    VIDX_GetStereoState  = 12,
    VIDX_GetFrequency    = 16,
    VIDX_SetFrequency    = 17,
    VIDX_GetSignalLevel  = 20,
    VIDX_IsRunningAuto   = 23,
};
typedef int (*fn_v)(void*);
typedef int (*fn_pu)(void*, unsigned*);
typedef int (*fn_cu)(void*, const unsigned*);
typedef int (*fn_pi)(void*, int*);
typedef int (*fn_ci)(void*, const int*);
typedef int (*fn_seek)(void*, const unsigned*, const bool*, const unsigned*);

int fm_signal(void* c) {
    int lvl = -1;
    try { ((fn_pi)vslot(c, VIDX_GetSignalLevel))(c, &lvl); } catch (...) { return -1; }
    return lvl;
}
} // namespace

// --fm tune <kHz> [seconds] : hold ONE station so its audio can be heard or CAPTURED.
//
// This is the one that answers the open question in analysis/RE_fm_tuner.md — "where does the
// tuner audio go?". Open/Play return 0, but a return code proves nothing on this device (see the
// high-gain finding, and dacdat). The honest test is to record the headphone output on a PC and
// look at the level: FM audio present or not, no ears required.
//
// Wiring: the headphone cable IS the aerial, so the SAME cable can run to a PC input and still
// receive. Keep the volume LOW — a headphone output into a mic input is already a level mismatch,
// and this holds for `seconds` with no way to turn it down from here.
// Select the tuner as the codec's analogue input. MEASURED 2026-08-18: without this,
// AudioInPlayerService::Play() returns rc=1 and the audio path never opens; with it, rc=0 and the
// player state moves 0 -> 2. The ADC has to have a source before the capture side will start.
static void fm_route_on()  { std::system("amixer -c0 cset numid=26 1 >/dev/null 2>&1"); }
static void fm_route_off() { std::system("amixer -c0 cset numid=26 0 >/dev/null 2>&1"); }

// --fm audioscan <start_kHz> <end_kHz> <dwell_ms> : tune each step for a fixed dwell, playing.
//
// `GetSignalLevel` is useless for finding a station on this hardware — with the aerial in it
// returns 1 for 203 of the 206 frequencies in the band. So the scan is done the only way that
// actually discriminates: PLAY each frequency for a known dwell and measure the analogue output on
// a PC. A carrier is loud, a dead frequency is quiet, and the difference is tens of dB.
//
// The dwell is fixed and printed so the host can slice one continuous recording into per-frequency
// bins without any clock sync — bin N is frequency start + N*step. Run it as:
//
//   (host) start recording for nsteps*dwell + margin
//   (device) cinder-probe --fm audioscan 88000 91000 1500
//   (host) slice the WAV into nsteps bins, RMS each, the loud ones are stations
static int fm_audioscan(int start_khz, int end_khz, int dwell_ms) {
    start_probe_framework();

    char m[224];
    fm_route_on();
    void* c = _ZN3pst8services31TunerPlayerServiceClientFactory14CreateInstanceEv();
    if (!c) { clog_("fm: CreateInstance NULL — STOP"); fm_route_off(); g_pump_run = false; return 1; }
    try { ((fn_v)vslot(c, VIDX_Open))(c); } catch (...) {}
    try { ((fn_v)vslot(c, VIDX_Play))(c); } catch (...) {}
    // Open the audio path too, or this sweep is silent and there is nothing to listen to.
    void* ain = _ZN3pst8services33AudioInPlayerServiceClientFactory14CreateInstanceEv();
    if (ain) {
        int rc2 = -1, st = -1;
        try { rc2 = ((fn_v)vslot(ain, 3))(ain); } catch (...) {}
        try { st = ((fn_v)vslot(ain, 6))(ain); } catch (...) {}
        std::snprintf(m, sizeof m, "fm: AudioIn Play() rc=%d state=%d (2 = audio path open)", rc2, st);
        clog_(m);
    }

    const int step = 100;
    int nsteps = (end_khz - start_khz) / step + 1;
    std::snprintf(m, sizeof m,
                  "fm: audioscan %d..%d kHz, %d steps of %d kHz, %d ms each = %.1f s total",
                  start_khz, end_khz, nsteps, step, dwell_ms, nsteps * dwell_ms / 1000.0);
    clog_(m);
    clog_("fm: START-NOW");   // the host lines its recording up on this
    for (int i = 0; i < nsteps; i++) {
        unsigned f = (unsigned)(start_khz + i * step);
        try { ((fn_cu)vslot(c, VIDX_SetFrequency))(c, &f); } catch (...) {}
        std::snprintf(m, sizeof m, "fm:   >>> %.1f MHz", f / 1000.0);
        clog_(m);
        usleep(dwell_ms * 1000);
    }
    clog_("fm: END");
    if (ain) { try { ((fn_v)vslot(ain, 5))(ain); } catch (...) {} }
    try { ((fn_v)vslot(c, VIDX_Stop))(c); } catch (...) {}
    try { ((fn_v)vslot(c, VIDX_Close))(c); } catch (...) {}
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --fm seek [from_kHz] : use Sony's own auto-tune to find a station.
//
// `GetSignalLevel` cannot discriminate (203 of 206 frequencies read 1) and an audio A/B of a known
// station against a dead frequency came out identical, so either nothing is receivable or the
// tuner needs more setup than Open/SetFrequency/Play. StartAutoTuning is the firmware's OWN seek —
// if any carrier is reachable it will stop on one, and where it stops is the answer.
//
// Signature: StartAutoTuning(const uint32_t&, const bool&, const uint32_t&). Argument roles are
// not recovered; best guess is (start frequency, direction-up, mode/threshold). Reported verbatim.
// --fm scan <start_kHz> <end_kHz> : a REAL station scanner, on-device, no PC needed.
//
// Neither of Sony's own primitives can find a station on this hardware:
//   * `GetSignalLevel` returns 1 at 203 of 206 frequencies — and still 1 everywhere once the aerial
//     is free. It is not an RSSI.
//   * `StartAutoTuning` returns within 100 ms with IsRunningAutoTuning()==0 and the frequency back
//     at its start value, in both directions — even when a station is AUDIBLY present.
// Both were verified against a station the user could hear. So a scan has to measure the AUDIO.
//
// The discriminator is spectral, not level. Unlocked FM is broadband hiss; a locked station is
// programme material with far less energy at the top of the band. So per frequency we capture from
// `hw:0,1` (the codec ADC, with `analog input device` = tuner) and compute
//
//     hf = mean(|x[n] - x[n-1]|) / mean(|x[n]|)
//
// a first-difference high-pass proxy. White noise sits near 1.4; music and speech sit well below
// it. LOW hf = station. Level alone does not work — hiss is often LOUDER than a locked carrier.
//
// AudioInPlayerService must NOT be playing during a scan: it owns hw:0,1 and the open would fail.
static int fm_scan(int start_khz, int end_khz) {
    start_probe_framework();

    char m[224];
    fm_route_on();
    void* c = _ZN3pst8services31TunerPlayerServiceClientFactory14CreateInstanceEv();
    if (!c) { clog_("fm: CreateInstance NULL"); fm_route_off(); g_pump_run = false; return 1; }
    try { ((fn_v)vslot(c, VIDX_Open))(c); } catch (...) {}
    try { ((fn_v)vslot(c, VIDX_Play))(c); } catch (...) {}

    snd_pcm_t* pcm = nullptr;
    int rc = snd_pcm_open(&pcm, "hw:0,1", SND_PCM_STREAM_CAPTURE, 0);
    if (rc < 0) {
        std::snprintf(m, sizeof m, "fm: cannot open hw:0,1 for capture: %s%s", snd_strerror(rc),
                      rc == -EBUSY ? "  (is AudioInPlayerService still playing?)" : "");
        clog_(m);
        try { ((fn_v)vslot(c, VIDX_Close))(c); } catch (...) {}
        fm_route_off(); g_pump_run = false; return 1;
    }
    const unsigned RATE = 44100;
    rc = snd_pcm_set_params(pcm, SND_PCM_FORMAT_S16_LE, SND_PCM_ACCESS_RW_INTERLEAVED,
                            2, RATE, 1, 200000);
    if (rc < 0) {
        std::snprintf(m, sizeof m, "fm: set_params failed: %s", snd_strerror(rc));
        clog_(m);
        snd_pcm_close(pcm);
        try { ((fn_v)vslot(c, VIDX_Close))(c); } catch (...) {}
        fm_route_off(); g_pump_run = false; return 1;
    }
    snd_pcm_start(pcm);   // the UAC lesson: this device does not start on its own

    const int step = 100, nsteps = (end_khz - start_khz) / step + 1;
    const int FR = RATE / 5;               // 200 ms of audio per frequency
    static short buf[(44100 / 5) * 2];
    std::snprintf(m, sizeof m, "fm: scanning %d..%d kHz, %d steps — LOW hf = station",
                  start_khz, end_khz, nsteps);
    clog_(m);

    struct Hit { unsigned f; double hf; double rms; };
    static Hit hits[256];
    int nh = 0;
    for (int i = 0; i < nsteps && nh < 256; i++) {
        unsigned f = (unsigned)(start_khz + i * step);
        try { ((fn_cu)vslot(c, VIDX_SetFrequency))(c, &f); } catch (...) {}
        usleep(250000);                     // let the tuner settle before believing the audio
        snd_pcm_drop(pcm); snd_pcm_prepare(pcm); snd_pcm_start(pcm);
        int got = 0;
        while (got < FR) {
            snd_pcm_sframes_t n = snd_pcm_readi(pcm, buf + got * 2, FR - got);
            if (n < 0) { snd_pcm_recover(pcm, (int)n, 1); break; }
            if (n == 0) break;
            got += (int)n;
        }
        if (got < FR / 2) { continue; }
        double sabs = 0, sdif = 0, sq = 0;
        int prev = buf[0];
        for (int k = 0; k < got; k++) {
            int v = buf[k * 2];             // left channel is enough
            sabs += (v < 0 ? -v : v);
            int d = v - prev; sdif += (d < 0 ? -d : d);
            sq += (double)v * v;
            prev = v;
        }
        double hf = sabs > 0 ? sdif / sabs : 9.9;
        double rms = 20.0 * std::log10((std::sqrt(sq / got) + 1e-9) / 32768.0);
        hits[nh].f = f; hits[nh].hf = hf; hits[nh].rms = rms; nh++;
    }
    snd_pcm_close(pcm);

    // Rank by hf ascending — the least hissy frequencies first.
    for (int a = 1; a < nh; a++) {
        Hit t = hits[a]; int b = a - 1;
        while (b >= 0 && hits[b].hf > t.hf) { hits[b + 1] = hits[b]; b--; }
        hits[b + 1] = t;
    }
    double med = nh ? hits[nh / 2].hf : 0;
    std::snprintf(m, sizeof m, "fm: median hf = %.3f (that is the no-station baseline)", med);
    clog_(m);
    clog_("fm: --- best candidates (lowest hf) ---");
    for (int i = 0; i < nh && i < 10; i++) {
        std::snprintf(m, sizeof m, "fm:   %6.1f MHz   hf %.3f   level %6.1f dBFS   %s",
                      hits[i].f / 1000.0, hits[i].hf, hits[i].rms,
                      hits[i].hf < med * 0.85 ? "<<< STATION" : "");
        clog_(m);
    }
    try { ((fn_v)vslot(c, VIDX_Stop))(c); } catch (...) {}
    try { ((fn_v)vslot(c, VIDX_Close))(c); } catch (...) {}
    fm_route_off();
    clog_("fm: scan done");
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --fm autotune : drive the CHIP'S OWN SEEK properly, with a listener registered.
//
// The earlier conclusion that `StartAutoTuning` "finds nothing" was WRONG, and the symbol table
// says why: the result arrives through
//
//     OnChangedAutoTuningInfo(const ITunerPlayerService::AutoTuningState&, const uint32_t&)
//
// so the call is ASYNCHRONOUS and LISTENER-DRIVEN. Returning within 100 ms is the documented
// shape. The probe that dismissed it never registered a listener and polled IsRunningAutoTuning
// instead of waiting for the callback.
//
// THE VTABLE ORDER of the five IServiceListener callbacks is not recovered, so this does what
// CinderBtListener does in cinder-home: implement every slot with the SAME uninterpreted shape and
// let one seek reveal which fires. Nothing is dereferenced, so a wrong arity cannot fault — the
// arguments are recorded as raw words and interpreted afterwards, on paper.
//
// If this lands on a real frequency, a Sony-speed scan is available and the audio-measuring
// scanner becomes a fallback.
namespace {

struct LsnHit { int slot; unsigned long a, b, c; };
volatile int g_lsn_n = 0;
LsnHit g_lsn[64];

void lsn_note(int slot, unsigned long a, unsigned long b, unsigned long c) {
    int i = g_lsn_n;
    if (i < 64) { g_lsn[i].slot = slot; g_lsn[i].a = a; g_lsn[i].b = b; g_lsn[i].c = c; g_lsn_n = i + 1; }
}

// Virtual destructor FIRST: the Itanium ABI puts D1/D0 in slots 0/1, so the callbacks land at
// 2.. — the layout the library dispatches through. Twelve of them, comfortably more than the five
// the interface declares, so an unexpected slot lands on a recorder rather than on garbage.
struct TunerLsn {
    virtual ~TunerLsn() {}
    virtual void s0(unsigned long a, unsigned long b, unsigned long c) { lsn_note(0, a, b, c); }
    virtual void s1(unsigned long a, unsigned long b, unsigned long c) { lsn_note(1, a, b, c); }
    virtual void s2(unsigned long a, unsigned long b, unsigned long c) { lsn_note(2, a, b, c); }
    virtual void s3(unsigned long a, unsigned long b, unsigned long c) { lsn_note(3, a, b, c); }
    virtual void s4(unsigned long a, unsigned long b, unsigned long c) { lsn_note(4, a, b, c); }
    virtual void s5(unsigned long a, unsigned long b, unsigned long c) { lsn_note(5, a, b, c); }
    virtual void s6(unsigned long a, unsigned long b, unsigned long c) { lsn_note(6, a, b, c); }
    virtual void s7(unsigned long a, unsigned long b, unsigned long c) { lsn_note(7, a, b, c); }
    virtual void s8(unsigned long a, unsigned long b, unsigned long c) { lsn_note(8, a, b, c); }
    virtual void s9(unsigned long a, unsigned long b, unsigned long c) { lsn_note(9, a, b, c); }
    virtual void s10(unsigned long a, unsigned long b, unsigned long c) { lsn_note(10, a, b, c); }
    virtual void s11(unsigned long a, unsigned long b, unsigned long c) { lsn_note(11, a, b, c); }
};

} // namespace

static int fm_autotune(int from_khz) {
    start_probe_framework();

    char m[224];
    fm_route_on();
    void* c = _ZN3pst8services31TunerPlayerServiceClientFactory14CreateInstanceEv();
    if (!c) { clog_("fm: CreateInstance NULL"); fm_route_off(); g_pump_run = false; return 1; }
    try { ((fn_v)vslot(c, VIDX_Open))(c); } catch (...) {}
    unsigned f0 = (unsigned)from_khz;
    try { ((fn_cu)vslot(c, VIDX_SetFrequency))(c, &f0); } catch (...) {}
    try { ((fn_v)vslot(c, VIDX_Play))(c); } catch (...) {}

    // Register. AddListener is client slot 26; `name` is a notify FILTER KEY, not a label.
    TunerLsn lsn;
    enum { VIDX_AddListener = 26, VIDX_RemoveListener = 27 };
    typedef int (*fn_add)(void*, void*, const std::string*);
    typedef int (*fn_rem)(void*, void*);
    int add_rc = -1;
    {
        std::string name("cinder");
        try { wd_arm(12); add_rc = ((fn_add)vslot(c, VIDX_AddListener))(c, &lsn, &name); wd_disarm(); }
        catch (...) { clog_("fm: AddListener THREW"); }
    }
    std::snprintf(m, sizeof m, "fm: AddListener rc=%d (raw ptr, client builds the proxy)", add_rc);
    clog_(m);

    // Now the seek. Try both directions; report every callback that arrives.
    for (int dir = 1; dir >= 0; dir--) {
        g_lsn_n = 0;
        unsigned start = (unsigned)from_khz;
        bool up = dir != 0;
        unsigned arg3 = 0;
        int running_before = -1, running_after = -1;
        try { running_before = ((fn_v)vslot(c, VIDX_IsRunningAuto))(c); } catch (...) {}
        try { ((fn_seek)vslot(c, VIDX_StartAutoTuning))(c, &start, &up, &arg3); }
        catch (...) { clog_("fm: StartAutoTuning THREW"); continue; }
        // WAIT FOR THE CALLBACK, which is the whole point — do not poll IsRunningAutoTuning and
        // conclude from it. 15 s is far longer than any seek should take.
        int waited = 0;
        while (waited < 150 && g_lsn_n == 0) { usleep(100000); waited++; }
        usleep(500000);                                  // let a burst finish arriving
        try { running_after = ((fn_v)vslot(c, VIDX_IsRunningAuto))(c); } catch (...) {}
        unsigned landed = 0;
        try { ((fn_pu)vslot(c, VIDX_GetFrequency))(c, &landed); } catch (...) {}
        std::snprintf(m, sizeof m,
                      "fm: seek %s from %.1f -> %.1f MHz | callbacks=%d after %d ms | running %d->%d",
                      up ? "UP" : "DOWN", from_khz / 1000.0, landed / 1000.0,
                      (int)g_lsn_n, waited * 100, running_before, running_after);
        clog_(m);
        for (int i = 0; i < g_lsn_n && i < 12; i++) {
            std::snprintf(m, sizeof m, "fm:   callback slot %2d  args %lu, %lu, %lu",
                          g_lsn[i].slot, g_lsn[i].a, g_lsn[i].b, g_lsn[i].c);
            clog_(m);
        }
        if (g_lsn_n == 0) clog_("fm:   (no callback at all — listener not registered, or seek never ran)");
    }

    try { ((fn_rem)vslot(c, VIDX_RemoveListener))(c, &lsn); } catch (...) {}
    try { ((fn_v)vslot(c, VIDX_Stop))(c); } catch (...) {}
    try { ((fn_v)vslot(c, VIDX_Close))(c); } catch (...) {}
    fm_route_off();
    clog_("fm: autotune done");
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --fm v4l2 : talk to the Si4708 DIRECTLY through the kernel's V4L2 radio node.
//
// Sony's StartAutoTuning is a stub (48 bytes, unconditionally returns 4 — see analysis/
// RE_fm_tuner.md), so their SEARCH interface does not exist. But the chip is not hidden:
//
//     /dev/radio0   "Silicon Labs. FM Tuner"   driver Si4708icx at i2c 2-0010
//
// V4L2 radio exposes exactly the two things Sony withheld: VIDIOC_G_TUNER carries a real signal
// strength and stereo flag, and VIDIOC_S_HW_FREQ_SEEK is the chip's hardware seek. If those work,
// an instant scanner and a real meter are both available — search over V4L2, audio still over
// TunerPlayerService + AudioInPlayerService.
//
// READ-ONLY except for tuning: it sets frequencies (which the tuner already lets anyone do) and
// tries one seek. Nothing here can write a register directly.
//
// The unit rule is easy to get wrong: with V4L2_TUNER_CAP_LOW the frequency field is in 1/16 kHz
// (62.5 Hz) steps, otherwise 1/16 MHz (62.5 kHz). Both are handled rather than assumed.
static int fm_v4l2(int station_khz, int dead_khz) {
    install_diagnostics();
    char m[224];

    int fd = open("/dev/radio0", O_RDWR);
    if (fd < 0) {
        std::snprintf(m, sizeof m, "v4l2: open(/dev/radio0) failed: %s%s", strerror(errno),
                      errno == EBUSY ? "  (TunerPlayerService probably holds it — stop FM first)"
                                     : "");
        clog_(m);
        return 1;
    }
    struct v4l2_capability cap;
    std::memset(&cap, 0, sizeof cap);
    if (ioctl(fd, VIDIOC_QUERYCAP, &cap) == 0) {
        std::snprintf(m, sizeof m, "v4l2: driver='%s' card='%s' caps=0x%08x",
                      cap.driver, cap.card, cap.capabilities);
        clog_(m);
        std::snprintf(m, sizeof m, "v4l2:   TUNER=%d RADIO=%d HW_FREQ_SEEK=%d RDS=%d",
                      !!(cap.capabilities & V4L2_CAP_TUNER),
                      !!(cap.capabilities & V4L2_CAP_RADIO),
                      !!(cap.capabilities & V4L2_CAP_HW_FREQ_SEEK),
                      !!(cap.capabilities & V4L2_CAP_RDS_CAPTURE));
        clog_(m);
    } else {
        std::snprintf(m, sizeof m, "v4l2: QUERYCAP failed: %s", strerror(errno));
        clog_(m);
    }

    struct v4l2_tuner tun;
    std::memset(&tun, 0, sizeof tun);
    if (ioctl(fd, VIDIOC_G_TUNER, &tun) != 0) {
        std::snprintf(m, sizeof m, "v4l2: G_TUNER failed: %s — no meter available here",
                      strerror(errno));
        clog_(m);
        close(fd);
        return 1;
    }
    const bool low = (tun.capability & V4L2_TUNER_CAP_LOW) != 0;
    const double unit_khz = low ? (1.0 / 16.0) : 62.5;   // field units expressed in kHz
    std::snprintf(m, sizeof m, "v4l2: tuner '%s' cap=0x%x CAP_LOW=%d range %.1f..%.1f MHz",
                  tun.name, tun.capability, (int)low,
                  tun.rangelow * unit_khz / 1000.0, tun.rangehigh * unit_khz / 1000.0);
    clog_(m);

    // The decisive test: does `signal` actually MOVE between a station and a dead frequency? A
    // constant is what Sony's own GetSignalLevel returns, and it is why the audio scanner exists.
    auto probe_at = [&](int khz, const char* label) {
        struct v4l2_frequency fr;
        std::memset(&fr, 0, sizeof fr);
        fr.tuner = 0;
        fr.type = V4L2_TUNER_RADIO;
        fr.frequency = (unsigned)(khz / unit_khz);
        if (ioctl(fd, VIDIOC_S_FREQUENCY, &fr) != 0) {
            std::snprintf(m, sizeof m, "v4l2: S_FREQUENCY(%.1f) failed: %s", khz / 1000.0,
                          strerror(errno));
            clog_(m);
            return;
        }
        usleep(300000);
        struct v4l2_tuner t2;
        std::memset(&t2, 0, sizeof t2);
        if (ioctl(fd, VIDIOC_G_TUNER, &t2) != 0) return;
        struct v4l2_frequency back;
        std::memset(&back, 0, sizeof back);
        back.tuner = 0; back.type = V4L2_TUNER_RADIO;
        ioctl(fd, VIDIOC_G_FREQUENCY, &back);
        std::snprintf(m, sizeof m,
                      "v4l2: %-8s %.1f MHz -> reads %.1f  signal=%5u/65535  stereo=%d",
                      label, khz / 1000.0, back.frequency * unit_khz / 1000.0,
                      t2.signal, !!(t2.rxsubchans & V4L2_TUNER_SUB_STEREO));
        clog_(m);
    };
    probe_at(station_khz, "STATION");
    probe_at(dead_khz,    "DEAD");
    probe_at(station_khz, "STATION");   // twice, so a drifting reading is visible as drift

    // And the hardware seek Sony stubbed out.
    struct v4l2_hw_freq_seek sk;
    std::memset(&sk, 0, sizeof sk);
    sk.tuner = 0;
    sk.type = V4L2_TUNER_RADIO;
    sk.seek_upward = 1;
    sk.wrap_around = 1;
    struct timespec a, b;
    clock_gettime(CLOCK_MONOTONIC, &a);
    int rc = ioctl(fd, VIDIOC_S_HW_FREQ_SEEK, &sk);
    clock_gettime(CLOCK_MONOTONIC, &b);
    long ms = (b.tv_sec - a.tv_sec) * 1000 + (b.tv_nsec - a.tv_nsec) / 1000000;
    struct v4l2_frequency landed;
    std::memset(&landed, 0, sizeof landed);
    landed.tuner = 0; landed.type = V4L2_TUNER_RADIO;
    ioctl(fd, VIDIOC_G_FREQUENCY, &landed);
    std::snprintf(m, sizeof m, "v4l2: HW_FREQ_SEEK up rc=%d (%s) in %ld ms -> %.1f MHz",
                  rc, rc == 0 ? "OK" : strerror(errno), ms,
                  landed.frequency * unit_khz / 1000.0);
    clog_(m);

    close(fd);
    clog_("v4l2: done");
    return 0;
}

// --fm v4l2scan <start_kHz> <end_kHz> : sweep the band reading the REAL signal meter.
//
// VIDIOC_G_TUNER.signal is full-scale on a carrier and zero on a dead frequency (measured
// 2026-08-18), so a scan no longer needs to demodulate anything. This characterises the meter
// across the whole band: how many steps report signal, whether it is graded or binary, and how
// long a step actually takes — which is what decides the settle time the shim should use.
static int fm_v4l2scan(int start_khz, int end_khz, int settle_ms, bool power) {
    install_diagnostics();
    char m[256];
    // POWER THE CHIP FIRST. V4L2 only READS the Si4708 — TunerPlayerService::Open() is what turns
    // it on. Measured 2026-08-18: a sweep run straight after an FM listening session (chip still
    // powered) reported signal, and the identical sweep run later, cold, reported 0 everywhere at
    // every settle time. The meter is not broken; an unpowered tuner receives nothing.
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    wd_arm(15);
    fw.StartForApplication(std::function<void()>(&pump_finish), true);
    wd_disarm();
    g_pump_run = true;
    pthread_t pt;
    pthread_create(&pt, nullptr, pump_thread, &fw);
    for (int i = 0; i < 50 && g_pump_ticks == 0; i++) usleep(10000);
    void* tc = nullptr;
    if (power) {
        fm_route_on();
        tc = _ZN3pst8services31TunerPlayerServiceClientFactory14CreateInstanceEv();
    }
    if (tc) {
        try { ((fn_v)vslot(tc, VIDX_Open))(tc); } catch (...) {}
        try { ((fn_v)vslot(tc, VIDX_Play))(tc); } catch (...) {}
    }
    std::snprintf(m, sizeof m, "v4l2: tuner powered (client %p, state %d)", tc,
                  tc ? ((fn_v)vslot(tc, VIDX_GetTunerState))(tc) : -1);
    clog_(m);

    int fd = open("/dev/radio0", O_RDWR);
    if (fd < 0) {
        std::snprintf(m, sizeof m, "v4l2: open failed: %s", strerror(errno));
        clog_(m); return 1;
    }
    struct v4l2_tuner tun;
    std::memset(&tun, 0, sizeof tun);
    if (ioctl(fd, VIDIOC_G_TUNER, &tun) != 0) { clog_("v4l2: G_TUNER failed"); close(fd); return 1; }
    const double unit_khz = (tun.capability & V4L2_TUNER_CAP_LOW) ? (1.0 / 16.0) : 62.5;

    struct timespec t0, t1;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    int steps = 0, hits = 0;
    unsigned hist[9] = {0};                 // signal distribution, in eighths of full scale
    static struct { int khz; unsigned sig; } found[64];
    int nf = 0;
    for (int khz = start_khz; khz <= end_khz; khz += 100) {
        struct v4l2_frequency fr;
        std::memset(&fr, 0, sizeof fr);
        fr.tuner = 0; fr.type = V4L2_TUNER_RADIO;
        fr.frequency = (unsigned)(khz / unit_khz);
        if (ioctl(fd, VIDIOC_S_FREQUENCY, &fr) != 0) continue;
        usleep(settle_ms * 1000);
        struct v4l2_tuner t;
        std::memset(&t, 0, sizeof t);
        if (ioctl(fd, VIDIOC_G_TUNER, &t) != 0) continue;
        steps++;
        hist[t.signal * 8 / 65536]++;
        if (t.signal > 32768) {
            hits++;
            if (nf < 64) { found[nf].khz = khz; found[nf].sig = t.signal; nf++; }
        }
    }
    clock_gettime(CLOCK_MONOTONIC, &t1);
    long ms = (t1.tv_sec - t0.tv_sec) * 1000 + (t1.tv_nsec - t0.tv_nsec) / 1000000;
    std::snprintf(m, sizeof m, "v4l2: %d steps in %ld ms (%.1f ms/step, settle %d ms) — %d above half scale",
                  steps, ms, steps ? (double)ms / steps : 0.0, settle_ms, hits);
    clog_(m);
    std::snprintf(m, sizeof m, "v4l2: signal histogram (eighths): %u %u %u %u %u %u %u %u %u",
                  hist[0], hist[1], hist[2], hist[3], hist[4], hist[5], hist[6], hist[7], hist[8]);
    clog_(m);
    // Collapse adjacent steps: a transmitter lights several 100 kHz slots.
    int i = 0;
    while (i < nf) {
        int j = i;
        while (j + 1 < nf && found[j + 1].khz == found[j].khz + 100) j++;
        int centre = found[i].khz + ((found[j].khz - found[i].khz) / 200) * 100;
        std::snprintf(m, sizeof m, "v4l2:   %6.1f MHz  (%5.1f-%5.1f, %d steps)  signal=%u",
                      centre / 1000.0, found[i].khz / 1000.0, found[j].khz / 1000.0,
                      j - i + 1, found[i].sig);
        clog_(m);
        i = j + 1;
    }
    close(fd);
    if (tc) {
        try { ((fn_v)vslot(tc, VIDX_Stop))(tc); } catch (...) {}
        try { ((fn_v)vslot(tc, VIDX_Close))(tc); } catch (...) {}
        fm_route_off();
    }
    g_pump_run = false;
    return 0;
}

// --fm i2c : read the Si4708's OWN registers over /dev/i2c-2, bypassing Sony's driver.
//
// WHY. Everything above it is lossy. TunerPlayerService::GetSignalLevel returns a constant, its
// StartAutoTuning is a 48-byte stub, and the kernel driver's V4L2 meter is BINARY — the histogram
// across the band is only ever 0 or 65535, which is a "tuned" flag rather than a signal strength,
// and it flickers on marginal stations (97.3 present in one sweep, absent in the next).
//
// The chip itself has neither problem. Si470x-family register map (public):
//
//   0x02 POWERCFG    SEEK(8) SEEKUP(9) SKMODE(10)      <- the hardware seek nothing else exposes
//   0x03 CHANNEL     TUNE(15) + channel
//   0x05 SYSCONFIG2  SEEKTH(15:8) BAND(7:6) SPACE(5:4) VOLUME(3:0)
//   0x0A STATUSRSSI  RSSI(7:0) ST(8) BLERA SF/BL(13) STC(14) RDSR(15)
//   0x0B READCHAN    channel(9:0)
//
// READ PROTOCOL: the Si470x returns registers starting at 0x0A and wrapping — read 32 bytes and
// you get 0x0A..0x0F then 0x00..0x09, big-endian 16-bit each. There is no register-address byte.
//
// THIS PROBE ONLY READS. It does not write POWERCFG, because the kernel driver is bound to this
// chip and a write underneath it could desynchronise the driver's shadow of the register file.
// Reading is safe: the chip has no read side effects except STC clearing, which we do not touch.
static int fm_i2c(void) {
    install_diagnostics();
    char m[256];
    int fd = open("/dev/i2c-2", O_RDWR);
    if (fd < 0) {
        std::snprintf(m, sizeof m, "i2c: open(/dev/i2c-2) failed: %s", strerror(errno));
        clog_(m);
        return 1;
    }
    // I2C_SLAVE = 0x0703. Using the numeric constant avoids needing linux/i2c-dev.h, which is not
    // in the device sysroot.
    if (ioctl(fd, 0x0703, 0x10) < 0) {
        std::snprintf(m, sizeof m, "i2c: I2C_SLAVE 0x10 failed: %s%s", strerror(errno),
                      errno == EBUSY ? "  (the Si4708icx driver holds it — try I2C_SLAVE_FORCE)"
                                     : "");
        clog_(m);
        // 0x0706 = I2C_SLAVE_FORCE: take the address even though a driver is bound. Read-only, so
        // the risk is a confused driver shadow at worst, not a bus fault.
        if (ioctl(fd, 0x0706, 0x10) < 0) {
            clog_("i2c: I2C_SLAVE_FORCE also failed — no direct access");
            close(fd);
            return 1;
        }
        clog_("i2c: took the address with I2C_SLAVE_FORCE");
    }
    // MediaTek's adapter does not implement the simple read()/write() file ops — plain read()
    // returns EINVAL. Use I2C_RDWR with an explicit message instead, and try progressively smaller
    // transfers: MTK controllers frequently cap a single transaction well below 32 bytes.
    struct i2c_msg_ { unsigned short addr, flags; unsigned short len; unsigned char* buf; };
    struct i2c_rdwr_ { struct i2c_msg_* msgs; int nmsgs; };
    unsigned char buf[32];
    std::memset(buf, 0, sizeof buf);
    ssize_t n = -1;
    int used = 0;
    for (int want : { 32, 16, 8 }) {
        struct i2c_msg_ msg;
        msg.addr = 0x10; msg.flags = 1 /* I2C_M_RD */; msg.len = (unsigned short)want; msg.buf = buf;
        struct i2c_rdwr_ rd; rd.msgs = &msg; rd.nmsgs = 1;
        if (ioctl(fd, 0x0707 /* I2C_RDWR */, &rd) >= 0) { n = want; used = want; break; }
        std::snprintf(m, sizeof m, "i2c: I2C_RDWR read of %d B failed: %s", want, strerror(errno));
        clog_(m);
    }
    if (n < 0) {
        clog_("i2c: no direct transfer worked — the adapter refuses userspace access to this device");
        close(fd);
        return 1;
    }
    std::snprintf(m, sizeof m, "i2c: read %d bytes via I2C_RDWR", used);
    clog_(m);
    if (used < 32) {
        clog_("i2c: PARTIAL — registers past the transfer length are stale zeros, read with care");
    }
    // Registers come back starting at 0x0A and wrapping to 0x09.
    unsigned short reg[16];
    for (int i = 0; i < 16; i++) {
        int r = (0x0A + i) & 0x0F;
        reg[r] = (unsigned short)((buf[i * 2] << 8) | buf[i * 2 + 1]);
    }
    for (int r = 0; r < 16; r++) {
        std::snprintf(m, sizeof m, "i2c: reg[0x%02X] = 0x%04X", r, reg[r]);
        clog_(m);
    }
    const unsigned short st = reg[0x0A];
    std::snprintf(m, sizeof m,
                  "i2c: STATUSRSSI RSSI=%u  ST=%u  STC=%u  SF/BL=%u  RDSR=%u",
                  st & 0xFF, (st >> 8) & 1, (st >> 14) & 1, (st >> 13) & 1, (st >> 15) & 1);
    clog_(m);
    std::snprintf(m, sizeof m, "i2c: READCHAN channel=%u   POWERCFG=0x%04X   SYSCONFIG2=0x%04X",
                  reg[0x0B] & 0x03FF, reg[0x02], reg[0x05]);
    clog_(m);
    // Device ID registers confirm we are talking to the right part rather than reading noise.
    std::snprintf(m, sizeof m, "i2c: DEVICEID=0x%04X CHIPID=0x%04X  (pn=%u mfgid=0x%03X)",
                  reg[0x00], reg[0x01], (reg[0x00] >> 12) & 0xF, reg[0x00] & 0xFFF);
    clog_(m);
    close(fd);
    return 0;
}

static int fm_seek(int from_khz) {
    start_probe_framework();

    char m[224];
    fm_route_on();
    void* c = _ZN3pst8services31TunerPlayerServiceClientFactory14CreateInstanceEv();
    if (!c) { clog_("fm: CreateInstance NULL"); fm_route_off(); g_pump_run = false; return 1; }
    try { ((fn_v)vslot(c, VIDX_Open))(c); } catch (...) {}
    try { ((fn_v)vslot(c, VIDX_Play))(c); } catch (...) {}
    void* ain = _ZN3pst8services33AudioInPlayerServiceClientFactory14CreateInstanceEv();
    if (ain) { try { ((fn_v)vslot(ain, 3))(ain); } catch (...) {} }

    unsigned f = (unsigned)from_khz;
    try { ((fn_cu)vslot(c, VIDX_SetFrequency))(c, &f); } catch (...) {}
    // Sense mode first: if it is a sensitivity/threshold setting, the least selective value gives
    // the best chance of finding anything indoors on a short aerial.
    for (int sm = 0; sm <= 2; sm++) {
        int cur = -1;
        try { ((fn_ci)vslot(c, VIDX_SetSenseMode))(c, &sm); } catch (...) {}
        try { ((fn_pi)vslot(c, VIDX_GetSenseMode))(c, &cur); } catch (...) {}
        std::snprintf(m, sizeof m, "fm: SetSenseMode(%d) -> reads %d", sm, cur);
        clog_(m);
    }
    for (int dir = 1; dir >= 0; dir--) {
        unsigned start = (unsigned)from_khz;
        bool up = dir != 0;
        unsigned arg3 = 0;
        try { ((fn_seek)vslot(c, VIDX_StartAutoTuning))(c, &start, &up, &arg3); }
        catch (...) { clog_("fm: StartAutoTuning threw"); continue; }
        int running = 1, waited = 0;
        while (waited < 150) {
            usleep(100000); waited++;
            try { running = ((fn_v)vslot(c, VIDX_IsRunningAuto))(c); } catch (...) { break; }
            if (!running) break;
        }
        unsigned landed = 0;
        try { ((fn_pu)vslot(c, VIDX_GetFrequency))(c, &landed); } catch (...) {}
        int stereo = -1;
        try { ((fn_pi)vslot(c, VIDX_GetStereoState))(c, &stereo); } catch (...) {}
        std::snprintf(m, sizeof m,
                      "fm: seek %s from %.1f -> landed %.1f MHz after %d ms (running=%d stereo=%d)",
                      up ? "UP" : "DOWN", from_khz / 1000.0, landed / 1000.0, waited * 100,
                      running, stereo);
        clog_(m);
    }
    if (ain) { try { ((fn_v)vslot(ain, 5))(ain); } catch (...) {} }
    try { ((fn_v)vslot(c, VIDX_Stop))(c); } catch (...) {}
    try { ((fn_v)vslot(c, VIDX_Close))(c); } catch (...) {}
    fm_route_off();
    clog_("fm: seek done");
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

static int fm_tune(int khz, int seconds, const char* ainame) {
    start_probe_framework();

    char m[224];
    // SELECT THE TUNER AS THE ADC'S SOURCE FIRST. Without this the capture side has nothing to
    // read and the whole path is silent even on a strong carrier — which is exactly what happened
    // on 2026-08-18: `--fm audioscan` had this call and was audible, `--fm tune` did not and played
    // 45 s of nothing on 97.3 MHz.
    fm_route_on();
    void* c = _ZN3pst8services31TunerPlayerServiceClientFactory14CreateInstanceEv();
    if (!c) { clog_("fm: CreateInstance returned NULL — STOP"); fm_route_off(); g_pump_run = false; return 1; }

    int rc = -1;
    try { wd_arm(12); rc = ((fn_v)vslot(c, VIDX_Open))(c); wd_disarm(); } catch (...) { rc = -99; }
    unsigned want = (unsigned)khz, got = 0;
    try { ((fn_cu)vslot(c, VIDX_SetFrequency))(c, &want); usleep(200000);
          ((fn_pu)vslot(c, VIDX_GetFrequency))(c, &got); } catch (...) {}
    if (got != want) {
        std::snprintf(m, sizeof m, "fm: asked for %u kHz, tuner holds %u — REJECTED, out of band?",
                      want, got);
        clog_(m);
    }
    // MUTE MODE. Never touched until 2026-08-18, when an audio sweep of 88-91 MHz came back FLAT
    // at -59.7 dBFS across all 31 steps — well above the -93 dBFS noise floor, so the amp was on,
    // but with no station discrimination whatsoever. A muted tuner looks exactly like that: you
    // hear the output stage, not the radio. Report what it holds, then explicitly clear it.
    int mute0 = -1;
    try { ((fn_pi)vslot(c, VIDX_GetMuteMode))(c, &mute0); } catch (...) {}
    {
        FILE* af = std::fopen("/sys/class/switch/cxd3778gf_antenna/state", "r");
        int ant = -1; if (af) { if (std::fscanf(af, "%d", &ant) != 1) ant = -1; std::fclose(af); }
        std::snprintf(m, sizeof m, "fm: antenna switch = %d (1 = something in the jack; it is the AERIAL)", ant);
        clog_(m);
    }
    std::snprintf(m, sizeof m, "fm: GetMuteMode = %d (clearing to 0 before Play)", mute0);
    clog_(m);
    { int off = 0; try { ((fn_ci)vslot(c, VIDX_SetMuteMode))(c, &off); } catch (...) {} }
    int mute1 = -1;
    try { ((fn_pi)vslot(c, VIDX_GetMuteMode))(c, &mute1); } catch (...) {}
    std::snprintf(m, sizeof m, "fm: MuteMode now %d", mute1);
    clog_(m);
    int play_rc = -1;
    try { wd_arm(12); play_rc = ((fn_v)vslot(c, VIDX_Play))(c); wd_disarm(); } catch (...) {}
    // ORDER MATTERS: the tuner must be STREAMING before the capture side opens. `--fm audioscan`
    // played (tuner Play, then AudioIn) and was audible; this function opened AudioIn first and was
    // SILENT even on a strong carrier. Same shape as reference_uac_capture_start — the capture PCM
    // must not be opened before the source is live.
    // …and OPEN THE ANALOGUE AUDIO PATH. Slot 3 Play(), slot 4 Play(const std::string&) — the
    // string overload names a source. Try the bare one first, then the named one, reporting the
    // player state after each so the log says which (if either) took.
    void* ain = nullptr;
    try { ain = _ZN3pst8services33AudioInPlayerServiceClientFactory14CreateInstanceEv(); } catch (...) {}
    if (!ain) {
        clog_("fm: AudioInPlayerServiceClient NULL — audio path cannot be opened");
    } else {
        int st0 = -1, r3 = -1, r4 = -1;
        try { st0 = ((fn_v)vslot(ain, 6))(ain); } catch (...) {}
        try { wd_arm(12); r3 = ((fn_v)vslot(ain, 3))(ain); wd_disarm(); } catch (...) {}
        int st1 = -1;
        try { st1 = ((fn_v)vslot(ain, 6))(ain); } catch (...) {}
        std::snprintf(m, sizeof m, "fm: AudioIn state %d -> Play() rc=%d -> state %d", st0, r3, st1);
        clog_(m);
        if (st1 == st0) {
            // The accepted names are the ones BOTH libAudioInPlayerService and libSoundServiceFw
            // carry: music, beep, hdmi, hfp, mic, mrmcloop. "tuner" is NOT among them — that was a
            // guess on 2026-08-18 and the device rebooted into stock. `Play()` with no argument
            // builds an EMPTY string (disassembled at 0xabf8) and returns rc=1, so the name is
            // required and validated.
            std::string src(ainame);
            typedef int (*fn_s)(void*, const std::string*);
            try { wd_arm(12); r4 = ((fn_s)vslot(ain, 4))(ain, &src); wd_disarm(); } catch (...) {}
            int st2 = -1;
            try { st2 = ((fn_v)vslot(ain, 6))(ain); } catch (...) {}
            std::snprintf(m, sizeof m, "fm: AudioIn Play(\"%s\") rc=%d -> state %d", ainame, r4, st2);
            clog_(m);
        }
    }
    int stereo = -1;
    try { ((fn_pi)vslot(c, VIDX_GetStereoState))(c, &stereo); } catch (...) {}

    std::snprintf(m, sizeof m,
                  "fm: Open=%d tuned %.1f MHz Play=%d signal=%d stereoState=%d — HOLDING %ds",
                  rc, got / 1000.0, play_rc, fm_signal(c), stereo, seconds);
    clog_(m);
    // Re-assert the frequency now that both players are up. `--fm audioscan` tunes AFTER the
    // plays and is audible; tuning only before them leaves room for Play() to reset it.
    try { ((fn_cu)vslot(c, VIDX_SetFrequency))(c, &want); } catch (...) {}
    clog_("fm: (capture the headphone output NOW — tools/measure_output.py on the host)");

    // Report every few seconds so a listener/capture can be lined up against the log.
    for (int t = 0; t < seconds; t++) {
        sleep(1);
        if (t % 5 == 4) {
            int st = -1;
            try { ((fn_pi)vslot(c, VIDX_GetStereoState))(c, &st); } catch (...) {}
            std::snprintf(m, sizeof m, "fm:   +%2ds  signal=%d stereoState=%d", t + 1,
                          fm_signal(c), st);
            clog_(m);
        }
    }

    if (ain) { try { ((fn_v)vslot(ain, 5))(ain); } catch (...) {} clog_("fm: AudioIn Stop()"); }
    fm_route_off();
    try { ((fn_v)vslot(c, VIDX_Stop))(c); } catch (...) {}
    try { ((fn_v)vslot(c, VIDX_Close))(c); } catch (...) {}
    fm_route_off();
    clog_("fm: Stop() + Close() — done");
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

static int fm_probe(bool do_play) {
    start_probe_framework();

    char m[224];
    clog_("fm: TunerPlayerServiceClientFactory::CreateInstance() …");
    wd_arm(12);
    void* c = _ZN3pst8services31TunerPlayerServiceClientFactory14CreateInstanceEv();
    wd_disarm();
    if (!c) { clog_("fm: CreateInstance returned NULL — STOP"); g_pump_run = false; return 1; }
    std::snprintf(m, sizeof m, "fm: client %p", c);
    clog_(m);

    int st = -1;
    try { wd_arm(10); st = ((fn_v)vslot(c, VIDX_GetTunerState))(c); wd_disarm(); }
    catch (...) { clog_("fm: GetTunerState threw"); }
    std::snprintf(m, sizeof m, "fm: GetTunerState (before Open) = %d", st);
    clog_(m);

    int rc = -1;
    try { wd_arm(12); rc = ((fn_v)vslot(c, VIDX_Open))(c); wd_disarm(); }
    catch (...) { clog_("fm: Open threw — STOP"); g_pump_run = false; std::fflush(nullptr); _exit(1); }
    std::snprintf(m, sizeof m, "fm: Open() rc=%d", rc);
    clog_(m);

    try { wd_arm(10); st = ((fn_v)vslot(c, VIDX_GetTunerState))(c); wd_disarm(); } catch (...) {}
    unsigned f0 = 0;
    try { ((fn_pu)vslot(c, VIDX_GetFrequency))(c, &f0); } catch (...) {}
    std::snprintf(m, sizeof m, "fm: after Open state=%d  GetFrequency=%u  signal=%d",
                  st, f0, fm_signal(c));
    clog_(m);

    if (do_play) {
        try { wd_arm(12); rc = ((fn_v)vslot(c, VIDX_Play))(c); wd_disarm(); }
        catch (...) { rc = -99; }
        std::snprintf(m, sizeof m, "fm: Play() rc=%d  (audio is live from here)", rc);
        clog_(m);
        sleep(1);
    } else {
        clog_("fm: NOT calling Play() — pass `--fm play` for that. Sweeping muted.");
    }

    // Unit test + band sweep in one. 98.0 MHz expressed three ways; whichever the service keeps
    // (and whichever makes the signal move) is the unit.
    static const struct { const char* name; unsigned v; } kUnits[] = {
        { "kHz   (98000)",    98000u    },
        { "10kHz (9800)",     9800u     },
        { "Hz    (98000000)", 98000000u },
    };
    for (unsigned i = 0; i < sizeof kUnits / sizeof kUnits[0]; i++) {
        unsigned back = 0;
        try {
            ((fn_cu)vslot(c, VIDX_SetFrequency))(c, &kUnits[i].v);
            usleep(200000);
            ((fn_pu)vslot(c, VIDX_GetFrequency))(c, &back);
        } catch (...) { back = 0xFFFFFFFFu; }
        std::snprintf(m, sizeof m, "fm: SetFrequency %-16s -> reads %-10u signal=%d",
                      kUnits[i].name, back, fm_signal(c));
        clog_(m);
    }

    // Sweep the band in kHz — the most likely unit, and the one the read-back above will have
    // confirmed or denied. 87.5 to 108.0 MHz in 100 kHz steps is the European raster.
    clog_("fm: sweeping 87.5-108.0 MHz in 100 kHz steps (kHz units) …");
    // MEASURED 2026-08-17 with the aerial in: GetSignalLevel returns 0 or 1, not an RSSI scale.
    // So there is no "strongest station" to rank — the useful output is the LIST of frequencies
    // that come back non-zero. The first version of this kept a top-8, which with a boolean signal
    // was just the first eight ties in sweep order and told you nothing.
    unsigned hits[256]; int nhits = 0;
    int seen_min = 1 << 30, seen_max = -(1 << 30);
    for (unsigned khz = 87500; khz <= 108000; khz += 100) {
        try { ((fn_cu)vslot(c, VIDX_SetFrequency))(c, &khz); } catch (...) { break; }
        usleep(30000);
        int lvl = fm_signal(c);
        if (lvl < seen_min) seen_min = lvl;
        if (lvl > seen_max) seen_max = lvl;
        if (lvl > 0 && nhits < 256) hits[nhits++] = khz;
    }
    std::snprintf(m, sizeof m, "fm: signal across the band: min=%d max=%d", seen_min, seen_max);
    clog_(m);
    if (seen_min == seen_max) {
        clog_("fm: *** FLAT — no station discrimination. Either the unit is wrong, the tuner needs");
        clog_("fm:     Play() first, or NOTHING IS PLUGGED INTO THE HEADPHONE JACK (it is the aerial).");
    } else {
        std::snprintf(m, sizeof m, "fm: %d of 206 frequencies report signal — collapsing to carriers:",
                      nhits);
        clog_(m);
        // A real transmitter lights several adjacent 100 kHz steps, so print RUNS. The centre of a
        // run is the station; a lone isolated step is more likely noise than a broadcaster.
        int i = 0;
        while (i < nhits) {
            int j = i;
            while (j + 1 < nhits && hits[j + 1] == hits[j] + 100) j++;
            unsigned centre = hits[i] + ((hits[j] - hits[i]) / 200) * 100;
            int stereo = -1;
            try { ((fn_cu)vslot(c, VIDX_SetFrequency))(c, &centre); usleep(200000);
                  ((fn_pi)vslot(c, VIDX_GetStereoState))(c, &stereo); } catch (...) {}
            std::snprintf(m, sizeof m,
                          "fm:   %6.1f MHz  (%5.1f-%5.1f, %2d steps)  stereoState=%d  %s",
                          centre / 1000.0, hits[i] / 1000.0, hits[j] / 1000.0, j - i + 1, stereo,
                          (j - i + 1) >= 3 ? "<- looks like a station" : "");
            clog_(m);
            i = j + 1;
        }
    }

    if (do_play) { try { ((fn_v)vslot(c, VIDX_Stop))(c); } catch (...) {} clog_("fm: Stop()"); }
    if (f0) { try { ((fn_cu)vslot(c, VIDX_SetFrequency))(c, &f0); } catch (...) {} }
    try { rc = ((fn_v)vslot(c, VIDX_Close))(c); } catch (...) { rc = -99; }
    std::snprintf(m, sizeof m, "fm: Close() rc=%d", rc);
    clog_(m);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --seqtime : how long does SetTrackSequence take as the sequence grows?
//
// Chasing a HANG reported 2026-08-18: "all songs" shuffled, shuffle pressed a couple of times, then
// the device stopped responding to any input and had to be force-rebooted (the launcher's bad-boot
// counter then reverted it to stock — the cable was NOT in, so that rung did its job).
//
// The suspect path is the queue flush, which runs under `run_guarded(..., 10, ...)`. If a large
// sequence pushes SetTrackSequence past that budget, SIGALRM fires and `fault_handler` siglongjmps
// out of the call — and a siglongjmp that unwinds out of code holding a lock leaves that lock held
// FOREVER. main.cpp already documents exactly this failure for malloc's arena lock (the 2026-07-02
// SIGABRT note). The same shape applied to cinder-ffi's renderer mutex would freeze every later
// FFI entry point, which is precisely "stopped responding to inputs from anything".
//
// That is a chain of plausible steps, not a measurement. This measures the first link: the actual
// cost of SetTrackSequence against sequence length. If 512 tracks lands well inside 10 s the
// theory is wrong and the hang is elsewhere; if it approaches or exceeds it, the theory stands and
// the guard budget is the thing to change.
//
// Builds its sequences from URIs the caller supplies, repeated — the SIZE is what is under test,
// not the content.
static int seqtime_probe(const char* uri) {
    start_probe_framework();

    char m[256];
    static const int kN[] = { 1, 10, 50, 100, 200, 350, 512 };
    static const char* ptrs[512];
    for (int i = 0; i < 512; i++) ptrs[i] = uri;

    // Bring the PlayerService client up FIRST. Without this every call returns -1 immediately and
    // the timings measure nothing but an early bail-out — which is exactly what the first run did.
    clog_("seqtime: cinder_audio_init(\"cinderprobe\") …");
    wd_arm(20);
    int ai = cinder_audio_init("cinderprobe");
    wd_disarm();
    int waited = 0;
    while (!cinder_audio_is_connected() && waited < 50) { usleep(100000); ++waited; }
    std::snprintf(m, sizeof m, "seqtime: audio_init=%d connected=%d after %d ms",
                  ai, cinder_audio_is_connected(), waited * 100);
    clog_(m);
    if (!cinder_audio_is_connected()) {
        clog_("seqtime: NOT CONNECTED — timings below would be meaningless, stopping");
        g_pump_run = false; std::fflush(nullptr); _exit(1);
    }
    clog_("seqtime: the queue flush is guarded at 10 s = 10000000 us. Watch for that line.");
    for (unsigned k = 0; k < sizeof kN / sizeof kN[0]; k++) {
        const int n = kN[k];
        struct timespec a, b;
        clock_gettime(CLOCK_MONOTONIC, &a);
        int rc = cinder_audio_play_tracks(ptrs, n, 0);
        clock_gettime(CLOCK_MONOTONIC, &b);
        long long us = (long long)(b.tv_sec - a.tv_sec) * 1000000LL
                     + (b.tv_nsec - a.tv_nsec) / 1000;
        std::snprintf(m, sizeof m, "seqtime: %4d tracks -> %8lld us (%.2f s) rc=%d%s",
                      n, us, us / 1e6, rc,
                      us > 10000000LL ? "   *** PAST THE 10 s GUARD ***"
                    : us >  5000000LL ? "   <- over half the budget" : "");
        clog_(m);
        usleep(300000);
    }
    clog_("seqtime: done — playback was left wherever the last call put it; press pause in the UI.");
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --vpt : settle the VptMode and DcPhaseFilterType enumerators by EXPERIMENT.
//
// Both effects have more than on/off in Sony's UI (VPT: Studio / Club / Concert Hall / Matrix;
// DC Phase: Low and Standard, each A and B) but Cinder renders them as a bool, because
// `EffectCtrlDmp::SetVptMode(VptMode)` takes an enum whose VALUES were never recovered — the
// symbols give the names, not the ordinals.
//
// Unlike most of this ABI, these two are directly probeable: `GetVptMode` and
// `GetDcPhaseFilterType` are exported. So write a candidate and read it back. A value the service
// KEEPS is a valid enumerator; one that reads back as something else was rejected and clamped.
// That distinguishes the real range from a guess without decompiling anything.
//
// It is also audible, which is the other half of the test — and the high-gain lesson says the
// read-back alone is not proof. Run it with music playing and VPT ON, and listen: the modes are
// room simulations and the difference is not subtle. `--vpt <n>` parks a single mode so you can sit
// on it; with no argument it sweeps and restores whatever was set when it started.
static int vpt_probe(int only, int hold_s) {
    install_diagnostics();
    clog_("vpt: effects client + sweep. Play something first, or there is nothing to hear.");

    // FRAMEWORK PUMP FIRST. Without a turning looper a pst client's reads are not answers — the
    // first run of this probe had every value read back 0, including ones the setter had just been
    // given, which is the signature of a reply that never arrived rather than of a rejected write.
    // Same invariant as --btinfo and every other mode here.
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    wd_arm(15);
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    wd_disarm();
    g_pump_run = true;
    pthread_t pt;
    pthread_create(&pt, nullptr, pump_thread, &fw);
    for (int i = 0; i < 50 && g_pump_ticks == 0; i++) usleep(10000);
    {
        char pm[96];
        std::snprintf(pm, sizeof pm, "vpt: StartForApplication=%d, pump running (%u ticks)",
                      sr, g_pump_ticks);
        clog_(pm);
    }

    const int vpt0 = cinder_effects_get_vpt_mode();
    const int dcp0 = cinder_effects_get_dc_phase_type();
    char m[192];
    std::snprintf(m, sizeof m, "vpt: on entry VptMode=%d DcPhaseFilterType=%d", vpt0, dcp0);
    clog_(m);
    if (vpt0 == -1) {
        clog_("vpt: no effects client — is the sound service up?");
        return 2;
    }

    cinder_effects_set_vpt(1);
    if (only >= 0) {
        cinder_effects_set_vpt_mode(only);
        const int rb = cinder_effects_get_vpt_mode();
        std::snprintf(m, sizeof m, "vpt: SetVptMode(%d) -> reads back %d%s",
                      only, rb, rb == only ? "  ACCEPTED" : "  REJECTED (clamped)");
        clog_(m);
        // HOLD, don't exit. The effect belongs to THIS process's EffectCtrlDmp client: returning
        // here tears the client down and the setting goes with it, so the first version was
        // unlistenable — "it doesn't last long enough for me to hear" (2026-08-17). Sit on the mode
        // with the pump still turning, re-asserting once a second because cinder-home's own
        // apply_sound_fn will overwrite it if the user touches anything on the Sound screen.
        std::snprintf(m, sizeof m, "vpt: HOLDING mode %d for %ds — listen now. Ctrl-C to stop early.",
                      only, hold_s);
        clog_(m);
        // Set ONCE and sit. The first version re-asserted every second to defend against
        // cinder-home's apply_sound_fn overwriting it — but re-applying a DSP effect mid-stream
        // reconfigures the pipeline, so the defence was itself audible. If something else does
        // steal the setting, the log below says so on the way out.
        for (int i = 0; i < hold_s; i++) sleep(1);
        const int held = cinder_effects_get_vpt_mode();
        if (held != only) {
            std::snprintf(m, sizeof m,
                          "vpt: mode was changed under us during the hold (%d -> %d) — something "
                          "else re-applied the sound chain", only, held);
            clog_(m);
        }
        cinder_effects_set_vpt_mode(vpt0);
        cinder_effects_set_vpt(0);
        std::snprintf(m, sizeof m, "vpt: hold over — restored VptMode=%d, VPT off",
                      cinder_effects_get_vpt_mode());
        clog_(m);
        g_pump_run = false;
        return 0;
    }

    for (int v = 0; v <= 7; v++) {
        cinder_effects_set_vpt_mode(v);
        const int rb = cinder_effects_get_vpt_mode();
        std::snprintf(m, sizeof m, "vpt:   VptMode %d -> %d%s", v, rb,
                      rb == v ? "   ACCEPTED" : "   rejected");
        clog_(m);
        sleep(3);   // long enough to actually hear the room change between steps
    }
    for (int t = 0; t <= 7; t++) {
        cinder_effects_set_dc_phase_type(t);
        const int rb = cinder_effects_get_dc_phase_type();
        std::snprintf(m, sizeof m, "vpt:   DcPhaseFilterType %d -> %d%s", t, rb,
                      rb == t ? "   ACCEPTED" : "   rejected");
        clog_(m);
    }
    // Put back exactly what was there, so a probe run is not a settings change.
    cinder_effects_set_vpt_mode(vpt0);
    cinder_effects_set_dc_phase_type(dcp0);
    cinder_effects_set_vpt(0);
    std::snprintf(m, sizeof m, "vpt: restored VptMode=%d DcPhaseFilterType=%d, VPT off",
                  cinder_effects_get_vpt_mode(), cinder_effects_get_dc_phase_type());
    clog_(m);
    g_pump_run = false;
    return 0;
}

static int eq_probe() {
    install_diagnostics();
    clog_("eq: Framework::GetReference() + StartForApplication …");
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    wd_arm(15);
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] eq: StartForApplication returned %d\n", sr);
    g_pump_run = true;
    pthread_t pt;
    pthread_create(&pt, nullptr, pump_thread, &fw);

    // Same over-allocation care as the shim: the real object size is RE-confirmed in
    // cinder-audio/src/effect_abi.hpp, and the 2026-06-25 heap corruption came from under-sizing.
    static unsigned char obj[1024];
    std::memset(obj, 0, sizeof obj);
    clog_("eq: EffectCtrlDmp ctor …");
    wd_arm(12);
    _ZN3pst8services5sound13EffectCtrlDmpC1Ev(obj);
    wd_disarm();

    // Q2 first — it needs nothing set, so it reports the state STOCK left behind.
    wd_arm(10);
    int sel = _ZN3pst8services5sound13EffectCtrlDmp16GetSelectUsingEqEv(obj);
    int on  = _ZN3pst8services5sound13EffectCtrlDmp12IsEq10BandOnEv(obj);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] eq: Q2 GetSelectUsingEq=%d  IsEq10BandOn=%d "
                 "(pump ticks %u)\n", sel, on, g_pump_ticks);
    if (g_pump_ticks == 0)
        clog_("eq: *** pump never ticked — nothing below is trustworthy ***");

    // Q1: set band 0 (32 Hz) across a ladder that brackets every plausible range and read back.
    // A value the DSP rejects comes back CLAMPED, which is exactly what identifies the range.
    void* dbfn = (void*)&_ZN3pst8services5sound13EffectCtrlDmp18GetEq10BandValuedBENS1_8Eq10BandE;
    typedef int   (*db_i)(void*, int);
    typedef float (*db_f)(void*, int);
    int saved = _ZN3pst8services5sound13EffectCtrlDmp16GetEq10BandValueENS1_8Eq10BandE(obj, 0);
    std::fprintf(stderr, "[cinder-probe] eq: band0 was %d — ladder (set -> raw / dB-as-int / "
                 "dB-as-float):\n", saved);
    _ZN3pst8services5sound13EffectCtrlDmp11SetEq10BandEb(obj, true);
    for (int v : { -20, -12, -10, -6, 0, 6, 10, 12, 20 }) {
        wd_arm(8);
        _ZN3pst8services5sound13EffectCtrlDmp16SetEq10BandValueENS1_8Eq10BandEi(obj, 0, v);
        int raw = _ZN3pst8services5sound13EffectCtrlDmp16GetEq10BandValueENS1_8Eq10BandE(obj, 0);
        int di  = ((db_i)dbfn)(obj, 0);
        float df = ((db_f)dbfn)(obj, 0);
        wd_disarm();
        std::fprintf(stderr, "    set %4d -> raw %4d   dB(int) %6d   dB(float) %8.3f%s\n",
                     v, raw, di, (double)df, raw == v ? "" : "   <-- CLAMPED");
    }
    wd_arm(8);
    _ZN3pst8services5sound13EffectCtrlDmp16SetEq10BandValueENS1_8Eq10BandEi(obj, 0, saved);
    wd_disarm();
    clog_("eq: band 0 restored");
    g_pump_run = false;
    std::fprintf(stderr, "[cinder-probe] eq: done (%u pump ticks)\n", g_pump_ticks);
    // _exit, not return: the pump thread is still inside libpstcore, and letting the process unwind
    // through static destructors while it is faults in the BT/effect libs. The measurement is
    // already printed by here, so the crash was pure noise on top of a good run — but noise in a
    // diagnostic's own output is exactly what makes the next one hard to read.
    std::fflush(nullptr);
    _exit(0);
}
