// probe_panel_volume.h — --disp, --displight, the Bluetooth volume probes, the EQ/DSEE/AVLS meters and --btconnect.
//
// Moved out of probe.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once into probe.cpp at the point where this section used to sit, and relies on the helpers, includes and statics declared above it there.
#pragma once

// ── --disp / --dispoff : the PANEL POWER path (battery) ─────────────────────────────────────────
// Measured 2026-08-11, screen dark + idle + not playing: the system does ~354 context switches a
// second, and 230 of them belong to two MediaTek kernel threads —
//   /proc/<pid>/wchan = disp_ovl_engine_rdma0_update_kthread   (~120/s)
//   /proc/<pid>/wchan = _DISP_ConfigUpdateKThread              (~109/s)
// i.e. the display pipeline is still running with the backlight at 0, because Cinder's screen-off
// writes /sys/class/leds/lcd-backlight/brightness and nothing else. `echo 4 > fb0/blank` does NOT
// help: the write is accepted (rc=0) but `fb0/state` stays 0 and the two kthreads keep the same
// CPU (measured +5 jiffies/15 s blanked vs +7 unblanked — noise).
//
// Sony's own panel switch is a service call, not a node: DisplayService::SetLCDValidate(bool).
// Vtable recovered from the R_ARM_ABS32 relocations covering libDisplayService.so's .data.rel.ro
// (the words on disk are zero — see the same technique in RE_findings.md round g):
//   8 SetLCDValidate  9 SetLCDValidateGradually  10 GetLCDValidate
//  11 SetLCDBacklightBrightness  12 GetLCDBacklightBrightness
//  13 SetTouchPanelValidate  14 GetTouchPanelValidate  15 SetDimmer
//
// SetTouchPanelValidate matters too: the log line "input: touch WAKE — no touch sleep node found"
// means cinder-home's himax sleep-node path is a NO-OP on this unit, so the touch controller has
// never actually slept. This is the service that does it.
//
// TWO MODES ON PURPOSE. `--disp` is READ-ONLY and always safe. `--dispoff` is the experiment, and
// it can leave the panel dark if the service refuses to bring it back — so it forks a restore
// child FIRST. That child re-validates the LCD and the touch panel after the window regardless of
// what happens to the parent (crash, watchdog _exit, adb drop). Same rule as the boot ladder: the
// escape must depend on less than the thing it rescues, and a forked child that only calls
// SetLCDValidate(true) depends on less than the probe that turned it off.
extern "C" void* _ZN3pst8services27DisplayServiceClientFactory14CreateInstanceEv(void);

enum { VIDX_SetLCDValidate = 8, VIDX_GetLCDValidate = 10,
       VIDX_SetLCDBacklightBrightness = 11, VIDX_GetLCDBacklightBrightness = 12,
       VIDX_SetTouchPanelValidate = 13, VIDX_GetTouchPanelValidate = 14 };

// ── --displight <level> [restore_secs] : the backlight control that actually OWNS the panel ──
//
// Writing 0 to /sys/class/leds/lcd-backlight/brightness does NOT turn the panel off on this
// firmware: measured 2026-08-19 with the node reading 0 while the panel was lit and
// DisplayService reporting `backlight=2`. The LED node is not the effective control — Sony's
// DisplayService owns the level and re-asserts it — so the switch is slot 11,
// `SetLCDBacklightBrightness(const uint32_t&)`.
//
// Backlight only: the LCD and the touch panel stay VALID, unlike --dispoff. A restore child is
// armed first regardless, because the whole point of the test is a screen you cannot read.
static int displight_probe(unsigned level, int restore_secs) {
    start_probe_framework();

    void* d = _ZN3pst8services27DisplayServiceClientFactory14CreateInstanceEv();
    if (!d) { clog_("displight: DisplayServiceClientFactory returned null"); g_pump_run = false; _exit(1); }
    typedef void (*fnru)(void*, unsigned*);
    typedef void (*fnwu)(void*, const unsigned*);

    unsigned before = 0xDEADu;
    wd_arm(10);
    try { ((fnru)vslot(d, VIDX_GetLCDBacklightBrightness))(d, &before); } catch (...) {}
    wd_disarm();
    char node[16] = "?";
    {
        FILE* nf = std::fopen("/sys/class/leds/lcd-backlight/brightness", "r");
        if (nf) {
            if (!std::fgets(node, sizeof node, nf)) std::strcpy(node, "?");
            std::fclose(nf);
            char* nl = std::strpbrk(node, "\r\n");
            if (nl) *nl = 0;
        }
    }
    std::fprintf(stderr, "[cinder-probe] displight: before=%u (service)  node=%s\n", before, node);

    if (restore_secs > 0) {
        pid_t kid = fork();
        if (kid == 0) {
            signal(SIGHUP, SIG_IGN); signal(SIGINT, SIG_IGN); signal(SIGTERM, SIG_IGN);
            setsid();
            for (int i = 0; i < restore_secs; i++) sleep(1);
            void* d2 = _ZN3pst8services27DisplayServiceClientFactory14CreateInstanceEv();
            const unsigned back = (before == 0xDEADu || before == 0) ? 5u : before;
            if (d2) { try { ((fnwu)vslot(d2, VIDX_SetLCDBacklightBrightness))(d2, &back); } catch (...) {} }
            FILE* f = std::fopen("/sys/class/leds/lcd-backlight/brightness", "w");
            if (f) { std::fputs("5", f); std::fclose(f); }
            _exit(0);
        }
        std::fprintf(stderr, "[cinder-probe] displight: restore child pid=%d armed (+%ds)\n",
                     (int)kid, restore_secs);
    }

    wd_arm(10);
    try { ((fnwu)vslot(d, VIDX_SetLCDBacklightBrightness))(d, &level); }
    catch (...) { clog_("displight: SetLCDBacklightBrightness threw"); }
    wd_disarm();
    sleep(1);
    unsigned after = 0xDEADu;
    wd_arm(10);
    try { ((fnru)vslot(d, VIDX_GetLCDBacklightBrightness))(d, &after); } catch (...) {}
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] displight: SetLCDBacklightBrightness(%u) -> reads %u  "
                         "(LOOK AT THE PANEL NOW)\n", level, after);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

static int disp_probe(int off_secs) {
    start_probe_framework();

    void* d = _ZN3pst8services27DisplayServiceClientFactory14CreateInstanceEv();
    if (!d) { clog_("disp: DisplayServiceClientFactory returned null"); g_pump_run = false; _exit(1); }
    typedef void (*fnrb)(void*, bool*);
    typedef int  (*frtb)(void*, bool*);      // Set/GetTouchPanelValidate return bool
    typedef void (*fnwb)(void*, const bool*);
    typedef int  (*fwtb)(void*, const bool*);
    typedef void (*fnru)(void*, unsigned*);

    bool lcd = false, tp = false;
    unsigned bl = 0xDEADu;
    wd_arm(10);
    try {
        ((fnrb)vslot(d, VIDX_GetLCDValidate))(d, &lcd);
        ((frtb)vslot(d, VIDX_GetTouchPanelValidate))(d, &tp);
        ((fnru)vslot(d, VIDX_GetLCDBacklightBrightness))(d, &bl);
    } catch (...) { clog_("disp: a read threw"); }
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] disp: GetLCDValidate=%d  GetTouchPanelValidate=%d  "
                         "backlight=%u%s\n", (int)lcd, (int)tp, bl,
                 bl == 0xDEADu ? "  <-- UNTOUCHED: the service wrote nothing" : "");
    if (off_secs <= 0) {
        clog_("disp: read-only. Re-run as --dispoff <secs> to measure the panel actually powered "
              "down (that mode arms a restore child first).");
        g_pump_run = false;
        std::fflush(nullptr);
        _exit(0);
    }

    // ARM THE ESCAPE BEFORE TAKING THE RISK. This child holds its own client, so it does not share
    // a single object (or a single crash) with the parent.
    pid_t kid = fork();
    if (kid == 0) {
        for (int i = 0; i < off_secs + 10; i++) sleep(1);
        void* d2 = _ZN3pst8services27DisplayServiceClientFactory14CreateInstanceEv();
        const bool on = true;
        if (d2) {
            try { ((fnwb)vslot(d2, VIDX_SetLCDValidate))(d2, &on); } catch (...) {}
            try { ((fwtb)vslot(d2, VIDX_SetTouchPanelValidate))(d2, &on); } catch (...) {}
        }
        // Belt and braces: the backlight node is not a service call and cannot fail the same way.
        FILE* f = std::fopen("/sys/class/leds/lcd-backlight/brightness", "w");
        if (f) { std::fputs("5", f); std::fclose(f); }
        _exit(0);
    }
    std::fprintf(stderr, "[cinder-probe] disp: restore child pid=%d armed (+%ds)\n", (int)kid,
                 off_secs + 10);

    const bool off = false;
    wd_arm(10);
    try { ((fnwb)vslot(d, VIDX_SetLCDValidate))(d, &off); } catch (...) { clog_("disp: SetLCDValidate threw"); }
    try { ((fwtb)vslot(d, VIDX_SetTouchPanelValidate))(d, &off); } catch (...) { clog_("disp: SetTouchPanelValidate threw"); }
    wd_disarm();
    clog_("disp: LCD + touch panel INVALIDATED — measure now");

    for (int i = 0; i < off_secs; i++) sleep(1);

    bool lcd2 = false, tp2 = false;
    const bool on = true;
    wd_arm(10);
    try { ((fnwb)vslot(d, VIDX_SetLCDValidate))(d, &on); } catch (...) {}
    try { ((fwtb)vslot(d, VIDX_SetTouchPanelValidate))(d, &on); } catch (...) {}
    try {
        ((fnrb)vslot(d, VIDX_GetLCDValidate))(d, &lcd2);
        ((frtb)vslot(d, VIDX_GetTouchPanelValidate))(d, &tp2);
    } catch (...) {}
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] disp: restored — GetLCDValidate=%d GetTouchPanelValidate=%d\n",
                 (int)lcd2, (int)tp2);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// ── --btvollisten : which listener slot carries the sink's volume? ──────────────────────────────
// The sink is the authority on its own level: with a step-only link (SetCurrentVolume refused —
// measured on CMF Buds Pro 2, every press) Cinder's absolute 0..MAX counter has no relationship to
// what the headphones are actually doing, which is why the UI can read mute while audio plays.
// BtTransmitterServiceListener::OnNotifyChangeVolume is the sink telling us the truth.
//
// The callback ORDER is inferred from the order the `BtTransmitterServiceListener::*` strings
// appear in .rodata, which is declaration order for a vtable-heavy class but is not proof — so
// every slot is instrumented and the one that fires when the volume moves is the answer. Args are
// logged as POINTERS plus one byte, never dereferenced as a container: a wrong guess about a slot
// taking a vector or a string would otherwise be a crash rather than a measurement.
struct VolListener {
    virtual ~VolListener() {}
    static void hit(int slot, const char* name, const void* a, const void* b, const void* c) {
        unsigned first = 0xFFFFu;
        if (a) first = *(const unsigned char*)a;
        std::fprintf(stderr, "[cinder-probe] btvollisten: slot %-2d %-28s a=%p b=%p c=%p  *a=%u\n",
                     slot, name, a, b, c, first);
        std::fflush(nullptr);
    }
    virtual void s2 (const void* a, const void* b, const void* c) { hit(2,  "OnNotifyAvSrcConnStatus", a,b,c); }
    virtual void s3 (const void* a, const void* b, const void* c) { hit(3,  "OnNotifyAvrcpConnStatus", a,b,c); }
    virtual void s4 (const void* a, const void* b, const void* c) { hit(4,  "OnNotifyConnectInformation", a,b,c); }
    virtual void s5 (const void* a, const void* b, const void* c) { hit(5,  "OnNotifyAvrcpGetPlayStatus", a,b,c); }
    virtual void s6 (const void* a, const void* b, const void* c) { hit(6,  "OnNotifyAvrcpGetMediaAttr", a,b,c); }
    virtual void s7 (const void* a, const void* b, const void* c) { hit(7,  "OnNotifyError", a,b,c); }
    virtual void s8 (const void* a, const void* b, const void* c) { hit(8,  "NotifyConfigiration", a,b,c); }
    virtual void s9 (const void* a, const void* b, const void* c) { hit(9,  "OnNotifySoundStatus", a,b,c); }
    virtual void s10(const void* a, const void* b, const void* c) { hit(10, "OnNotifyChangeVolume?", a,b,c); }
    virtual void s11(const void* a, const void* b, const void* c) { hit(11, "OnNotifyUpdateCapabilities", a,b,c); }
    // Spares: if the real vtable is longer than the strings suggested, a notification landing here
    // says so instead of running off the end of the object.
    virtual void s12(const void* a, const void* b, const void* c) { hit(12, "(beyond the string list)", a,b,c); }
    virtual void s13(const void* a, const void* b, const void* c) { hit(13, "(beyond the string list)", a,b,c); }
};
// Static storage: AddListener keeps a RAW pointer (see the BtCommon listener in cinder-home).
static VolListener g_vol_listener;

static int btvollisten_probe(int secs) {
    start_probe_framework();

    void* x = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
    if (!x) { clog_("btvollisten: factory returned null"); g_pump_run = false; _exit(1); }
    // Slots 3-38 are the service methods (RE_findings, full client vtable), so Add/Remove follow at
    // 39/40 — the same "immediately after the last method" rule BtCommon and Nfc both obeyed.
    enum { VIDX_AddListener = 39, VIDX_RemoveListener = 40,
           VIDX_SetVolumeUp = 17, VIDX_SetVolumeDown = 16 };
    typedef int (*fnadd)(void*, void*, const std::string*);
    typedef int (*fnrem)(void*, unsigned);
    typedef int (*fn0)(void*);
    std::string key;                       // "" — a NotifyListeners filter key, not a label
    int rc = -1;
    wd_arm(10);
    try { rc = ((fnadd)vslot(x, VIDX_AddListener))(x, (void*)&g_vol_listener, &key); }
    catch (...) { clog_("btvollisten: AddListener threw"); }
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] btvollisten: AddListener rc=%d (%s)\n", rc,
                 rc == 0 ? "registered" : "FAILED — 1=bad arg, 4=no service");
    if (rc != 0) { g_pump_run = false; std::fflush(nullptr); _exit(1); }

    clog_("btvollisten: registered. Nudging the volume so the sink reports back — and change it on "
          "the HEADPHONES too; that is the case only a listener can see.");
    for (int i = 0; i < secs; i++) {
        if (i == 2 || i == 6) {
            wd_arm(8);
            try { ((fn0)vslot(x, VIDX_SetVolumeUp))(x); } catch (...) {}
            wd_disarm();
        }
        if (i == 4 || i == 8) {
            wd_arm(8);
            try { ((fn0)vslot(x, VIDX_SetVolumeDown))(x); } catch (...) {}
            wd_disarm();
        }
        sleep(1);
    }
    wd_arm(10);
    try { ((fnrem)vslot(x, VIDX_RemoveListener))(x, (unsigned)(uintptr_t)&g_vol_listener); }
    catch (...) {}
    wd_disarm();
    clog_("btvollisten: unregistered");
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// ── --eqmeter : is the EQ actually in the audio path, and by how much does it move the level? ───
//
// This is the load-bearing question under "artificial volume steps on Bluetooth". Sony's AVRCP
// step is 4 units of 127 (measured, both sinks), and there is no absolute-volume path on this
// firmware (also measured), so the only way to subdivide a step is to attenuate at the SOURCE —
// and the only source-side gain any Sony library exposes is the 10-band EQ, in half-dB units.
//
// A listening test is not enough to build on: "it sounded quieter" cannot tell 10 dB from 3 dB, and
// the whole scheme depends on the EQ moving the level by the amount it claims. So the analyzer is
// used as a METER. It reports per-band magnitudes off the live stream; a flat -10 dB EQ must show
// up as a ~3.16x drop in every band. Anything much less means the EQ is not in the path being
// measured, and the vernier idea dies here rather than after being built.
//
// Run with music playing. Prints flat / -10 dB / flat, so the restore is visible too.
extern "C" int cinder_effects_set_eq(const signed char* bands, int n);
extern "C" int cinder_effects_set_bt_audio_effect(int on);
extern "C" int cinder_effects_is_bt_effect_on(void);

static void eqm_set_flat_gain(int half_db) {
    signed char bands[10];
    for (int i = 0; i < 10; ++i) bands[i] = (signed char)half_db;
    wd_arm(8);
    int rc = cinder_effects_set_eq(bands, 10);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] eqmeter: EQ all bands = %d half-dB (%.1f dB) rc=%d\n",
                 half_db, half_db / 2.0, rc);
    std::fflush(nullptr);
}

// Mean of every band of every frame captured since `from`, as a double — one number that stands in
// for "how loud is the stream right now".
static double eqm_mean(int from, int* frames_out) {
    const int to = cinder_analyzer_log_count();
    int vals[24];
    double sum = 0.0; long n = 0; int frames = 0;
    for (int i = from; i < to; ++i) {
        unsigned ts; int gen;
        int nb = cinder_analyzer_log_get(i, &ts, &gen, vals, 24);
        if (nb <= 0) continue;
        frames++;
        for (int b = 0; b < nb && b < 24; ++b) { sum += vals[b]; n++; }
    }
    if (frames_out) *frames_out = frames;
    return n ? sum / (double)n : 0.0;
}

static int eqmeter_job() {
    std::fprintf(stderr, "[cinder-probe] eqmeter: BtAudioSoundEffect on? %d\n",
                 cinder_effects_is_bt_effect_on());
    // Effects over A2DP are a switch of Sony's, and it is what puts the EQ in the Bluetooth path at
    // all. Set it explicitly: measuring with it off would answer a different question.
    wd_arm(8);
    cinder_effects_set_bt_audio_effect(1);
    wd_disarm();

    wd_arm(12);
    int rc = cinder_analyzer_start(CINDER_ANALYZER_SPECTRUM, 20.0f, 0);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] eqmeter: analyzer start rc=%d\n", rc);
    if (rc != 0) { clog_("eqmeter: no analyzer, no meter"); return 1; }

    // Three phases, and the middle one is the measurement. The two flats either side are what makes
    // it a measurement rather than an anecdote: music changes on its own, so a drop that does not
    // come back when the EQ does is the music, not the EQ.
    struct Phase { const char* name; int half_db; };
    const Phase phases[] = {
        { "flat (before)", 0 }, { "-10 dB", -20 }, { "flat (after)", 0 }, { "-5 dB", -10 },
    };
    double first_flat = 0.0;
    for (const Phase& ph : phases) {
        eqm_set_flat_gain(ph.half_db);
        usleep(500000);                       // let the DSP settle before counting frames
        int from = cinder_analyzer_log_count();
        sleep(4);
        int frames = 0;
        double mean = eqm_mean(from, &frames);
        double db = (first_flat > 0.0 && mean > 0.0) ? 20.0 * log10(mean / first_flat) : 0.0;
        if (first_flat == 0.0) first_flat = mean;
        std::fprintf(stderr, "[cinder-probe] eqmeter: %-14s frames=%-3d mean=%14.0f  %+6.1f dB vs first flat\n",
                     ph.name, frames, mean, db);
        std::fflush(nullptr);
    }
    // COST OF A TRIM. A volume vernier writes the whole 10-band EQ on every keypress, and a rocker
    // repeats — so if one write costs tens of ms this has to be coalesced rather than applied per
    // press. Measured here rather than assumed.
    {
        unsigned lo = 0xffffffffu, hi = 0, tot = 0;
        for (int i = 0; i < 20; ++i) {
            signed char bands[10];
            for (int b = 0; b < 10; ++b) bands[b] = (signed char)(-(i % 4));
            unsigned t0 = vl_now_ms();
            wd_arm(8);
            cinder_effects_set_eq(bands, 10);
            wd_disarm();
            unsigned dt = vl_now_ms() - t0;
            if (dt < lo) lo = dt;
            if (dt > hi) hi = dt;
            tot += dt;
        }
        std::fprintf(stderr, "[cinder-probe] eqmeter: 10-band EQ write cost min=%ums avg=%ums max=%ums\n",
                     lo, tot / 20, hi);
        std::fflush(nullptr);
    }
    eqm_set_flat_gain(0);
    wd_arm(8); cinder_analyzer_stop(); wd_disarm();
    clog_("eqmeter: done, EQ restored flat. A -10 dB row near -10 dB means the EQ is in the metered "
          "path and a source-side volume vernier is possible; near 0 means it is not.");
    return 0;
}

static void eqmeter_job_entry() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    g_pump_run = true;
    pthread_t th;
    if (pthread_create(&th, nullptr, pump_thread, &fw) != 0) { clog_("eqmeter: pthread_create FAILED"); _exit(1); }
    usleep(300000);
    _exit(eqmeter_job());
}

// ── --avls : Sony's volume limiter — is it featured, and what does it cap at? ───────────────────
//
// `VolumeService` is the ONLY volume API Sony's own player uses, and it is the one surface in the
// volume stack that does something Cinder cannot already do. Two mechanisms live behind it, and
// they are NOT the same thing:
//
//   * AVLS — a fixed cap. `VolumeAdlerOut::SetVolume` CLAMPS to the threshold rather than refusing
//     the press ("limit volume to avls threshold"), so it behaves like a ceiling, not a lockout.
//   * VolumeLimitObserver — a listening-DOSE limiter: `StartMeasureElapsedTime`,
//     `UpdateElapsedTime`, `CheckIfVolumeLimitAlertNeeded`, "Alert shortage was set [%d] min",
//     and `ReplyVolumeLimitAlert` for the user's acknowledgement. This is the EN 50332-shaped
//     "you have been listening loudly for N minutes" regulator, not a cap.
//
// WHY THIS NEEDS THE DEVICE. `VolumeServiceServiceImpl::GetAvls` gates on a feature flag at
// `impl+8`; when it is clear the service logs `!!! not featured vol avls` and returns 0 without
// consulting anything. Whether the NW-A55 has AVLS featured at all is a RUNTIME value that no
// amount of disassembly settles — hence a probe rather than another RE pass.
//
// READ-ONLY. It calls no setter: nothing here changes the device's volume, its AVLS state, or the
// DmpConfig key 226 that persists it. Full write-up in analysis/RE_volume_service.md.
namespace pst { namespace services { namespace volume {

// Layout from `VolumeServiceFwClient::WriteAvlsCondition` (@0x28d90), which marshals exactly
// [+0]=u8, [+4]=u32, [+8]=u8, [+9]=u8 — and Sony's own log line names all four fields:
// `FireAvlsConditionChanged([on:%u, thrs:%u, adapt:%u, work:%u])`.
struct AvlsCondition {
    unsigned char on;
    unsigned char _pad0[3];
    unsigned int  threshold;
    unsigned char adaptive;
    unsigned char working;
    unsigned char _reserve[26];   // slack: the service writes, we own the buffer
};

// Non-virtual exported members, called by mangled symbol (same pattern as playerservice_abi.hpp).
// The reserve matters: the real object is 8 bytes (the ctor does `strd r1,r1,[r0]`), and a class
// with no members would be sizeof 1 — the 2026-06-25 sizing bug, which this avoids by over-
// reserving rather than by guessing exactly.
class VolumeService {
public:
    VolumeService();
    ~VolumeService();
    unsigned GetVolume();
    bool     SetVolume(unsigned);
    bool     SetAvls(bool);
    bool     GetAvls();
    unsigned GetAvlsThresholdValue();
    bool     GetAvlsCondition(AvlsCondition*);
private:
    void* _reserve[8];
};

}}} // namespace pst::services::volume

// Set by the dispatcher from `--avls set <n>`: -1 means the default read-only run.
static int g_avls_set = -1;
// Set by `--avls enforce`: run the does-it-actually-clamp test.
static bool g_avls_enforce = false;

// ── --dseemeter : is DSEE HX / DSEE AI actually in the path, or is it another high gain? ────────
//
// THE QUESTION. Sound ▸ Advanced carries DSEE HX and DSEE AI, and DEVICE_CHECKLIST 2B.3 marks AI
// as *Unknown* — "labelled UNVERIFIED, not removed, because nobody has measured it inert, unlike
// high gain, which was". High gain accepted its write, read back, persisted across a reboot, and
// did nothing, because the A50 lacks the hardware; it was cut on 2026-08-17 and sound.rs still
// carries the note. DSEE has never been given the same test.
//
// THE METHOD. The analyzer as a meter, the same instrument that settled the EQ question
// (--eqmeter). DSEE HX is an upscaler: it synthesises content ABOVE a lossy file's cutoff, so if
// it is in the path at all, the TOP bands must move when it is switched on. The bottom bands are
// the control — DSEE should not touch them, so a change there would mean something else moved
// (a track change, a level change) and the run is void.
//
// PLAY A LOSSY FILE. On lossless input there is nothing above the cutoff to restore and a null
// result would mean nothing. The band table is 32 Hz..16 kHz, so a 128-320 kbps MP3/AAC (cutoff
// ~16-20 kHz) is what puts the interesting region inside the top band.
//
// WHAT A NULL RESULT MEANS. If the top bands do not move, DSEE is either not in the metered path
// or not doing anything — and the honest response is the one high gain got: measure, then say so
// in the UI or remove the row. It is NOT proof on its own that the feature is inert; it is proof
// that this instrument cannot see it, which is the same evidence high gain was cut on.
extern "C" int cinder_effects_set_dsee_hx(int on);
extern "C" int cinder_effects_set_dsee_ai(int on);
extern "C" int cinder_effects_is_dsee_hx_on(void);
extern "C" int cinder_effects_is_dsee_ai_on(void);

// Mean of each band over the frames captured since `from`. Unlike eqm_mean (one number for the
// whole spectrum) this keeps the bands apart, because WHERE the change lands is the entire point.
static void dsee_band_means(int from, double* out, int nbands, int* frames_out) {
    const int to = cinder_analyzer_log_count();
    int vals[24];
    long n[24] = {0};
    for (int b = 0; b < nbands; ++b) out[b] = 0.0;
    int frames = 0;
    for (int i = from; i < to; ++i) {
        unsigned ts; int gen;
        int nb = cinder_analyzer_log_get(i, &ts, &gen, vals, 24);
        if (nb <= 0) continue;
        frames++;
        for (int b = 0; b < nb && b < nbands; ++b) { out[b] += vals[b]; n[b]++; }
    }
    for (int b = 0; b < nbands; ++b) if (n[b]) out[b] /= (double)n[b];
    if (frames_out) *frames_out = frames;
}

static int dseemeter_job() {
    const int NB = 12;
    double off_m[24], on_m[24];

    std::fprintf(stderr, "[cinder-probe] dsee: at entry HX=%d AI=%d\n",
                 cinder_effects_is_dsee_hx_on(), cinder_effects_is_dsee_ai_on());

    wd_arm(12);
    int rc = cinder_analyzer_start(CINDER_ANALYZER_SPECTRUM, 20.0f, 0);
    wd_disarm();
    if (rc != 0) { clog_("dsee: no analyzer, no meter"); return 1; }

    // Settle, then measure OFF for 4 s, ON for 4 s, and OFF again — the second OFF is the control
    // for drift. Music changes under us; a result that does not come back is not a result.
    auto dwell = [&](const char* what, int hx, int ai, double* dst) {
        wd_arm(8);
        cinder_effects_set_dsee_hx(hx);
        cinder_effects_set_dsee_ai(ai);
        wd_disarm();
        usleep(1200000);                        // let the chain settle before counting
        int from = cinder_analyzer_log_count();
        usleep(4000000);
        int frames = 0;
        dsee_band_means(from, dst, NB, &frames);
        std::fprintf(stderr, "[cinder-probe] dsee: %-10s HX=%d AI=%d frames=%d\n", what, hx, ai, frames);
    };

    double back_m[24];
    dwell("OFF", 0, 0, off_m);
    dwell("HX+AI ON", 1, 1, on_m);
    dwell("OFF again", 0, 0, back_m);

    std::fprintf(stderr, "[cinder-probe] dsee: band   off            on             back           on/off\n");
    for (int b = 0; b < NB; ++b) {
        double ratio = off_m[b] > 0 ? on_m[b] / off_m[b] : 0.0;
        std::fprintf(stderr, "[cinder-probe] dsee: %2d   %13.0f  %13.0f  %13.0f  %6.2fx\n",
                     b, off_m[b], on_m[b], back_m[b], ratio);
    }

    // The verdict, computed rather than eyeballed. Top three bands vs bottom three: DSEE should
    // move the top and leave the bottom alone, and the drift control must come back.
    double top_off = 0, top_on = 0, bot_off = 0, bot_on = 0, top_back = 0;
    for (int b = NB - 3; b < NB; ++b) { top_off += off_m[b]; top_on += on_m[b]; top_back += back_m[b]; }
    for (int b = 0; b < 3; ++b)       { bot_off += off_m[b]; bot_on += on_m[b]; }
    const double top_r = top_off > 0 ? top_on / top_off : 0.0;
    const double bot_r = bot_off > 0 ? bot_on / bot_off : 0.0;
    const double drift = top_off > 0 ? top_back / top_off : 0.0;
    std::fprintf(stderr, "[cinder-probe] dsee: top3 on/off = %.3fx   bottom3 on/off = %.3fx   "
                 "top3 drift (back/off) = %.3fx\n", top_r, bot_r, drift);

    if (drift < 0.7 || drift > 1.4) {
        clog_("dsee: VOID — the control run did not come back, so the programme material moved "
              "more than the effect could. Re-run on a steady passage.");
    } else if (top_r > 1.15 && bot_r > 0.85 && bot_r < 1.15) {
        clog_("dsee: DSEE moves the top of the spectrum and leaves the bottom alone — it is in the "
              "metered path and doing something.");
    } else {
        clog_("dsee: no measurable change in the top bands. Same evidence high gain was cut on — "
              "either it is not in this path, or it does nothing. Do not claim it works.");
    }

    wd_arm(8);
    cinder_effects_set_dsee_hx(0);
    cinder_effects_set_dsee_ai(0);
    cinder_analyzer_stop();
    wd_disarm();
    clog_("dsee: restored DSEE HX/AI to OFF");
    return 0;
}

static void dseemeter_job_entry() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    g_pump_run = true;
    pthread_t th;
    if (pthread_create(&th, nullptr, pump_thread, &fw) != 0) { clog_("dsee: pthread_create FAILED"); _exit(1); }
    usleep(300000);
    _exit(dseemeter_job());
}

static int dseemeter_probe() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    std::fprintf(stderr, "[cinder-probe] dsee: StartForApplication returned %d\n", sr);
    dseemeter_job_entry();
    return 0; // unreachable
}

static int avls_job() {
    using pst::services::volume::AvlsCondition;
    using pst::services::volume::VolumeService;

    VolumeService vs;
    std::fprintf(stderr, "[cinder-probe] avls: VolumeService constructed\n");

    // GetVolume FIRST, as the canary. On the jack it is a real read; on Bluetooth and USB-DAC the
    // framework's output class inherits a no-op that always returns 0 (RE_volume_service.md §2), so
    // a 0 here on a BT route is the expected answer, not a failure to reach the service.
    wd_arm(8);
    unsigned vol = vs.GetVolume();
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] avls: GetVolume() = %u\n", vol);

    wd_arm(8);
    bool on = vs.GetAvls();
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] avls: GetAvls() = %d\n", (int)on);

    wd_arm(8);
    unsigned thr = vs.GetAvlsThresholdValue();
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] avls: GetAvlsThresholdValue() = %u  (volume units, 0..120)\n", thr);

    AvlsCondition c;
    std::memset(&c, 0, sizeof c);
    wd_arm(8);
    bool okc = vs.GetAvlsCondition(&c);
    wd_disarm();
    std::fprintf(stderr,
                 "[cinder-probe] avls: GetAvlsCondition() rc=%d  on=%u thrs=%u adapt=%u work=%u\n",
                 (int)okc, c.on, c.threshold, c.adaptive, c.working);

    // OPT-IN WRITE. `--avls set <n>` exists to answer one question the read-only run cannot: the
    // threshold came back EQUAL to the service's current volume, and a cap that happens to equal
    // the volume is indistinguishable from a field that merely echoes it. So move the volume
    // through Sony's own setter and read the threshold again — if it follows, it is an echo; if it
    // holds, it is a real cap. Restores the level it found before exiting.
    if (g_avls_set >= 0 && vol == 0) {
        // REFUSED. The restore below puts back `vol`, and on any route that is not the jack
        // `GetVolume()` is the inherited stub that always returns 0 (RE_volume_service.md §2) — so
        // "restoring" would write SILENCE and call it success. A 0 here means the active output is
        // Bluetooth or USB-DAC; unplug/disconnect and re-run on the jack.
        clog_("avls: GetVolume()==0 — not the jack route, refusing the write test (the restore "
              "would write 0). Re-run on the 3.5 mm jack.");
    } else if (g_avls_set >= 0) {
        std::fprintf(stderr, "[cinder-probe] avls: --- SetVolume(%d), then re-read ---\n", g_avls_set);
        wd_arm(8);
        bool sv = vs.SetVolume((unsigned)g_avls_set);
        wd_disarm();
        usleep(200000);
        wd_arm(8);
        unsigned v2 = vs.GetVolume();
        unsigned t2 = vs.GetAvlsThresholdValue();
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] avls: SetVolume rc=%d -> GetVolume()=%u  threshold=%u\n",
                     (int)sv, v2, t2);
        if (t2 == thr) {
            clog_("avls: the threshold did NOT move with the volume — it is a real cap.");
        } else {
            clog_("avls: the threshold FOLLOWED the volume — it is not an independent cap.");
        }
        // Put it back where it was, whatever happened above.
        wd_arm(8);
        vs.SetVolume(vol);
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] avls: restored volume to %u\n", vol);
        // Say plainly whose number that is. Sony's cached level and Cinder's UI level are two
        // different things (that is the whole finding in §7b), so this restore returns the mixer to
        // SONY's remembered value, which may not be where Cinder had it. Cinder's own
        // `bt_resync_volume` corrects it on the next screen wake, jack edge or BT disconnect.
        clog_("avls: NOTE — that restore is Sony's remembered level, not Cinder's UI level. If they "
              "differ, Cinder resyncs on the next screen wake / jack edge / BT disconnect.");
    }

    // DOES IT ACTUALLY CLAMP? The question the read-only run cannot answer, and the one that
    // decides whether AVLS is worth a settings row at all.
    //
    // THE PRECEDENT: "High gain output" shipped on this screen and was cut on 2026-08-17 because
    // `headphone smaster gain mode` accepted `high`, read back 1, survived a reboot — and did
    // nothing audible, the A50 simply lacking the hardware. cinder-ui/src/sound.rs still carries
    // that note so it is not rediscovered and re-added. A control that ACCEPTS a write is not a
    // control that WORKS, so AVLS gets asked the only question that matters: with the limiter on,
    // does a SetVolume above the threshold come back clamped?
    //
    // Restores both the volume and the AVLS flag it found. AVLS persists to DmpConfig key 226
    // (VolumeAdlerOut::SetAvls @0x1f966), so leaving it on would be a setting the user never chose.
    if (g_avls_enforce) {
        if (vol == 0) {
            clog_("avls: GetVolume()==0 — not the jack route. Re-run on the 3.5 mm jack.");
        } else if (thr == 0 || thr >= 120) {
            clog_("avls: no usable threshold to test against.");
        } else {
            const unsigned over = (thr + 120u) / 2u;   // comfortably above the cap, below the max
            std::fprintf(stderr, "[cinder-probe] avls: --- enforce test: on, then SetVolume(%u) vs cap %u ---\n",
                         over, thr);
            wd_arm(8); bool sa = vs.SetAvls(true); wd_disarm();
            usleep(200000);
            wd_arm(8); bool on2 = vs.GetAvls(); wd_disarm();
            std::fprintf(stderr, "[cinder-probe] avls: SetAvls(true) rc=%d -> GetAvls()=%d\n", (int)sa, (int)on2);

            wd_arm(8); vs.SetVolume(over); wd_disarm();
            usleep(300000);
            wd_arm(8); unsigned got = vs.GetVolume(); wd_disarm();
            std::fprintf(stderr, "[cinder-probe] avls: asked for %u -> GetVolume()=%u (cap %u)\n", over, got, thr);

            if (got <= thr) clog_("avls: CLAMPED — the limiter is real and enforces. Worth a settings row.");
            else            clog_("avls: NOT clamped — it reports a cap it does not enforce. Same shape as "
                                  "high gain (sound.rs): do NOT add a row for it.");

            // Restore, in the order that cannot leave the device loud: volume first, then the flag.
            wd_arm(8); vs.SetVolume(vol); vs.SetAvls(on); wd_disarm();
            std::fprintf(stderr, "[cinder-probe] avls: restored volume=%u avls=%d\n", vol, (int)on);
        }
    }

    // The verdict, stated so the log answers the question without needing the reader to interpret
    // four numbers. A featured-but-off AVLS still reports a threshold; an unfeatured one cannot.
    if (thr == 0 && !on && c.threshold == 0) {
        clog_("avls: everything zero — check logcat for '!!! not featured vol avls'. If that line "
              "is there, AVLS is not featured on this model and there is nothing to expose.");
    } else {
        clog_("avls: the service answered with real values — AVLS is featured, and the threshold "
              "above is the cap SetVolume clamps to.");
    }
    return 0;
}

static void avls_job_entry() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    g_pump_run = true;
    pthread_t th;
    if (pthread_create(&th, nullptr, pump_thread, &fw) != 0) { clog_("avls: pthread_create FAILED"); _exit(1); }
    usleep(300000);
    _exit(avls_job());
}

static int avls_probe() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    std::fprintf(stderr, "[cinder-probe] avls: StartForApplication returned %d\n", sr);
    avls_job_entry();
    return 0; // unreachable
}

static int eqmeter_probe() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    std::fprintf(stderr, "[cinder-probe] eqmeter: StartForApplication returned %d\n", sr);
    eqmeter_job_entry();
    return 0; // unreachable
}

// ── --btvolabs : does THIS sink honour absolute volume, and how big is its step? ────────────────
//
// `SetCurrentVolume` was measured inert on 2026-08-26 — but on one sink (CMF Buds Pro 2), which is
// not the same statement as "inert on this firmware". The distinction decides a feature: if a sink
// takes absolute volume, Bluetooth has 128 real steps and nothing else needs building; if it does
// not, the only way to subdivide its ~4-unit step is source-side attenuation.
//
// So: register the volume listener, then interleave RELATIVE steps (known to work, and their
// notifications measure the sink's own step size) with ABSOLUTE writes to levels far from where the
// sink is. Every notification is printed with the elapsed ms, so which call produced which report
// is not a matter of interpretation. A sink that honours absolute answers the write within a few
// hundred ms; one that does not stays silent while the steps either side of it report normally.
static int btvolabs_probe() {
    start_probe_framework();

    void* x = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
    if (!x) { clog_("btvolabs: factory returned null"); g_pump_run = false; _exit(1); }
    enum { VIDX_AddListener = 39, VIDX_RemoveListener = 40,
           VIDX_SetVolumeUp = 17, VIDX_SetVolumeDown = 16,
           VIDX_SetCurrentVolume = 34, VIDX_SetControlAbsoluteVolume = 31 };
    typedef int  (*fnadd)(void*, void*, const std::string*);
    typedef int  (*fnrem)(void*, unsigned);
    typedef int  (*fn0)(void*);
    typedef int  (*fnu8)(void*, const unsigned char*);
    typedef void (*fnb)(void*, const bool*);
    std::string key;
    int rc = -1;
    wd_arm(10);
    try { rc = ((fnadd)vslot(x, VIDX_AddListener))(x, (void*)&g_vol_listener, &key); }
    catch (...) { clog_("btvolabs: AddListener threw"); }
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] btvolabs: AddListener rc=%d\n", rc);
    if (rc != 0) { g_pump_run = false; std::fflush(nullptr); _exit(1); }

    // Absolute volume is documented (by Sony's own logging) as gated on this switch, so it is set
    // explicitly rather than assumed: a NO here would make the whole test meaningless.
    bool on = true;
    wd_arm(8);
    try { ((fnb)vslot(x, VIDX_SetControlAbsoluteVolume))(x, &on); } catch (...) {}
    wd_disarm();

    struct Step { const char* what; int slot; int val; };
    const Step plan[] = {
        { "relative UP   (baseline)", VIDX_SetVolumeUp,   -1 },
        { "relative UP   (baseline)", VIDX_SetVolumeUp,   -1 },
        { "ABSOLUTE 20",              VIDX_SetCurrentVolume, 20 },
        { "ABSOLUTE 90",              VIDX_SetCurrentVolume, 90 },
        { "ABSOLUTE 45",              VIDX_SetCurrentVolume, 45 },
        { "relative DOWN (baseline)", VIDX_SetVolumeDown, -1 },
        { "relative DOWN (baseline)", VIDX_SetVolumeDown, -1 },
    };
    for (const Step& st : plan) {
        std::fprintf(stderr, "[cinder-probe] btvolabs: --- %s ---\n", st.what);
        std::fflush(nullptr);
        int r = -1;
        wd_arm(8);
        try {
            if (st.val < 0) r = ((fn0)vslot(x, st.slot))(x);
            else { unsigned char v = (unsigned char)st.val; r = ((fnu8)vslot(x, st.slot))(x, &v); }
        } catch (...) { clog_("btvolabs: call threw"); }
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] btvolabs: rc=%d — waiting 2s for the sink to report\n", r);
        std::fflush(nullptr);
        sleep(2);
    }
    wd_arm(10);
    try { ((fnrem)vslot(x, VIDX_RemoveListener))(x, (unsigned)(uintptr_t)&g_vol_listener); } catch (...) {}
    wd_disarm();
    clog_("btvolabs: done. A report after an ABSOLUTE line = this sink takes absolute volume; "
          "reports only after the relative lines = it does not, and the gap between consecutive "
          "relative reports IS its step size.");
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// ── --btvolslot : find the REAL SetCurrentVolume slot ───────────────────────────────────────────
// Measured 2026-08-11: with the buds connected, absolute volume enabled and all three capability
// reads returning 1, calling slot 34 with a uint8_t makes BtTransmitterService log NOTHING — while
// slots 16/17 (SetVolumeUp/Down) reliably log either "Send absolute volute(%u)" or "Not support
// absolute volume". A slot that reaches no logging branch at all is a slot that is not the method
// we think it is.
//
// The client exports only its factory, so slot names cannot be read from the symbol table, and the
// `virtual ...` prototype strings that the original table was inferred from only exist for methods
// that log — IsAvrcpTgVolumeSupported, for one, is absent from them. So the map has to be measured.
//
// ONE SLOT PER INVOCATION, deliberately: a wrong signature here can corrupt memory (GetSocketName
// takes a base::string&, and handing it a uint8_t* would have it marshal from our stack), so a
// crash must cost one slot rather than the whole scan. The caller checks the service log after each.
static int btvolslot_probe(int slot, int value) {
    start_probe_framework();

    void* x = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
    if (!x) { clog_("btvolslot: factory returned null"); g_pump_run = false; _exit(1); }
    unsigned char v = (unsigned char)(value > 127 ? 127 : (value < 0 ? 0 : value));
    typedef int (*fnu)(void*, const unsigned char*);
    std::fprintf(stderr, "[cinder-probe] btvolslot: calling slot %d with uint8_t %u\n", slot, v);
    std::fflush(nullptr);
    int rc = -1;
    wd_arm(8);
    try { rc = ((fnu)vslot(x, slot))(x, &v); } catch (...) { clog_("btvolslot: threw"); }
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] btvolslot: slot %d rc=%d (now grep the service log for "
                         "'volute' / 'absolute volume')\n", slot, rc);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// ── --btvol : drive the sink's volume directly ──────────────────────────────────────────────────
// Reported 2026-08-11: with "Use Enhanced Mode" on and the log saying "sink takes ABSOLUTE volume",
// the rocker still does not change the CMF Buds' volume. That leaves two possibilities, and this
// mode separates them: either SetCurrentVolume(uint8_t) does nothing on this link (a service/ABI
// problem), or cinder-home is calling it with a value that never moves (a UI/level problem).
//
// Sweeps a few absolute levels with a pause between each, so the answer is audible. 0..127 is the
// AVRCP scale. Prints IsAvrcpTgVolumeSupported / GetControlAbsoluteVolume / IsSupportedAbsoluteVolume
// first, because SetCurrentVolume is a no-op unless the last two are BOTH true.
static int btvol_probe(int want) {
    start_probe_framework();

    void* x = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
    if (!x) { clog_("btvol: BtTransmitterServiceClientFactory returned null"); g_pump_run = false; _exit(1); }
    enum { VIDX_SetVolumeDown = 16, VIDX_SetVolumeUp = 17,
           VIDX_IsAvrcpTgVolumeSupported = 30, VIDX_GetControlAbsoluteVolume = 32,
           VIDX_IsSupportedAbsoluteVolume = 33, VIDX_SetCurrentVolume = 34 };
    typedef int (*fn0)(void*);
    typedef int (*fnu)(void*, const unsigned char*);

    int tg = -1, ctrl = -1, sup = -1;
    wd_arm(10);
    try {
        tg   = ((fn0)vslot(x, VIDX_IsAvrcpTgVolumeSupported))(x);
        ctrl = ((fn0)vslot(x, VIDX_GetControlAbsoluteVolume))(x);
        sup  = ((fn0)vslot(x, VIDX_IsSupportedAbsoluteVolume))(x);
    } catch (...) { clog_("btvol: a capability read threw"); }
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] btvol: IsAvrcpTgVolumeSupported=%d GetControlAbsoluteVolume=%d "
                         "IsSupportedAbsoluteVolume=%d\n", tg, ctrl, sup);
    if (ctrl != 1 || sup != 1)
        clog_("btvol: SetCurrentVolume will be REFUSED by the service in this state — expect silence");

    if (want >= 0) {
        unsigned char v = (unsigned char)(want > 127 ? 127 : want);
        wd_arm(10);
        int rc = -1;
        try { rc = ((fnu)vslot(x, VIDX_SetCurrentVolume))(x, &v); } catch (...) { clog_("btvol: SetCurrentVolume threw"); }
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] btvol: SetCurrentVolume(%u) rc=%d — judge by EAR, not rc\n", v, rc);
    } else {
        // Sweep. Deliberately capped at 55/127 (~43%): this goes straight into earbuds someone is
        // wearing, and an unmistakable change does not require a painful one.
        const unsigned char steps[] = { 15, 35, 55, 25 };
        for (unsigned i = 0; i < sizeof steps / sizeof *steps; i++) {
            unsigned char v = steps[i];
            wd_arm(10);
            int rc = -1;
            try { rc = ((fnu)vslot(x, VIDX_SetCurrentVolume))(x, &v); } catch (...) {}
            wd_disarm();
            std::fprintf(stderr, "[cinder-probe] btvol: SetCurrentVolume(%u) rc=%d\n", v, rc);
            sleep(3);
        }
        // …then the RELATIVE path, for comparison. If these move the volume and the absolute ones
        // did not, the sink is ignoring absolute volume whatever its capability bits claim.
        for (int i = 0; i < 3; i++) {
            wd_arm(10);
            int rc = -1;
            try { rc = ((fn0)vslot(x, VIDX_SetVolumeUp))(x); } catch (...) {}
            wd_disarm();
            std::fprintf(stderr, "[cinder-probe] btvol: SetVolumeUp() rc=%d\n", rc);
            sleep(2);
        }
    }
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

static int btwho_probe() {
    start_probe_framework();

    void* xmit = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
    void* cmn  = _ZN3pst8services28BtCommonServiceClientFactory14CreateInstanceEv();
    enum { VIDX_GetBtStatus = 3, VIDX_GetAvSrcConnectionStatus = 3, VIDX_GetAvrcpConnectionStatus = 4,
           VIDX_GetConnectInformation = 5, VIDX_GetSoundStatus = 26,
           VIDX_IsAvrcpTgVolumeSupported = 30, VIDX_GetControlAbsoluteVolume = 32,
           VIDX_IsSupportedAbsoluteVolume = 33 };
    typedef int (*fn0)(void*);
    typedef int (*fn2)(void*, std::vector<unsigned char>*, std::string*);
    // virtual void GetSoundStatus(BtSoundCodec&, BtSoundFrequency&, BtSoundChannel&, bool&)
    // — four OUT params, every one a scalar (three enums + a bool), so there is no container to
    // get wrong here. That is the whole reason this is safe to call blind, unlike GetCapabilities
    // (which takes a pst::base::vector) or GetConnectInformation (which holds a std::string).
    // Declared `unsigned` rather than the real enum types: an enum's underlying type is int-sized
    // on this ABI, and we want to print whatever arrives rather than assume the enumerators.
    typedef void (*fn4)(void*, unsigned*, unsigned*, unsigned*, bool*);

    int st = -1, avsrc = -1, avrcp = -1, rc = -1;
    std::vector<unsigned char> addr;
    std::string name;
    // Sentinels: GetSoundStatus returns void, so an untouched buffer is the only way to tell
    // "the service wrote nothing" from "the service wrote 0" (0 is a legitimate codec value).
    unsigned codec = 0xDEADu, freq = 0xDEADu, chan = 0xDEADu;
    bool scmst = false;
    // The three reads behind Sony's "Use Enhanced Mode" checkbox (firmware message 230077, help
    // text 230079 "Select this check box if you cannot change the volume"). All three take no
    // arguments and return bool, so they are as safe to call blind as GetAvSrcConnectionStatus.
    int tgvol = -1, ctrlabs = -1, supabs = -1;
    wd_arm(12);
    try {
        if (cmn)  st    = ((fn0)vslot(cmn,  VIDX_GetBtStatus))(cmn);
        if (xmit) avsrc = ((fn0)vslot(xmit, VIDX_GetAvSrcConnectionStatus))(xmit);
        if (xmit) avrcp = ((fn0)vslot(xmit, VIDX_GetAvrcpConnectionStatus))(xmit);
        if (xmit) rc    = ((fn2)vslot(xmit, VIDX_GetConnectInformation))(xmit, &addr, &name);
        if (xmit) ((fn4)vslot(xmit, VIDX_GetSoundStatus))(xmit, &codec, &freq, &chan, &scmst);
        if (xmit) tgvol   = ((fn0)vslot(xmit, VIDX_IsAvrcpTgVolumeSupported))(xmit);
        if (xmit) ctrlabs = ((fn0)vslot(xmit, VIDX_GetControlAbsoluteVolume))(xmit);
        if (xmit) supabs  = ((fn0)vslot(xmit, VIDX_IsSupportedAbsoluteVolume))(xmit);
    } catch (...) { clog_("btwho: a read threw"); }
    wd_disarm();

    char mac[24];
    mac_str(addr, mac, sizeof mac);
    std::fprintf(stderr, "[cinder-probe] btwho: GetBtStatus=%d  AvSrc=%d  Avrcp=%d\n", st, avsrc, avrcp);
    std::fprintf(stderr, "[cinder-probe] btwho: GetConnectInformation rc=%d addr=%s name='%s'\n",
                 rc, mac, name.c_str());
    // The ADDRESS decides, not `rc`. Measured on the run that motivated this mode: rc=0 came back
    // together with a valid MAC and 'WH-1000XM4', so the stub's int is a transaction status (0 = OK)
    // and not the service method's bool. Judging by rc is what made the Bluetooth screen claim
    // nothing was connected while audio was playing.
    // THE NEGOTIATED CODEC. Everything the Bluetooth screen shows today is the user's PREFERENCE
    // (SetLdac/SetAptxHD/SetAptxClassic, applied before connecting) — but A2DP negotiates, so a
    // sink that cannot do LDAC silently lands on SBC while the UI still reads "LDAC". This is the
    // call that says what actually happened. Enumerators are printed raw and NOT interpreted:
    // the service's own log line is `codec:0x%02x channel:0x%02x frequency:0x%02x`, so the map
    // gets built from a run with a known headphone rather than from a guess.
    std::fprintf(stderr, "[cinder-probe] btwho: GetSoundStatus codec=0x%02x freq=0x%02x chan=0x%02x scmst=%d%s\n",
                 codec, freq, chan, (int)scmst,
                 codec == 0xDEADu ? "   <-- UNTOUCHED: the service wrote nothing" : "");
    // VOLUME PATH. `GetControlAbsoluteVolume` is the preference behind Sony's "Use Enhanced Mode";
    // `IsSupportedAbsoluteVolume` is what the SINK can do. libBtTransmitterService.so refuses to
    // transmit unless BOTH are true — it logs "Not control absolute volume mode" for a false
    // preference and "Not support absolute volume" for an incapable sink, and only then
    // "Send absolute volute(%u)". With the preference off, volume goes out as AVRCP
    // VOLUME_UP/VOLUME_DOWN key events instead, which is what makes sinks play their own beep.
    std::fprintf(stderr,
                 "[cinder-probe] btwho: IsAvrcpTgVolumeSupported=%d  GetControlAbsoluteVolume=%d "
                 "(Sony 'Use Enhanced Mode')  IsSupportedAbsoluteVolume=%d  -> volume goes out as %s\n",
                 tgvol, ctrlabs, supabs,
                 (ctrlabs == 1 && supabs == 1) ? "ABSOLUTE (SetCurrentVolume)"
                                               : "VOLUME_UP/DOWN key events (sink may beep)");
    if (!addr.empty())
        clog_("btwho: CONNECTED — and note rc above: a zero return with a filled address means rc is "
              "NOT a connected flag. Gate on the address.");
    else
        clog_("btwho: the service reports nothing connected (so the codec fields above are stale/unset)");

    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// ── --btconnect [row] : does a `const pst::base::vector<uint8_t>&` IN-param marshal correctly? ───
//
// The Devices screen (Bluetooth ▸ paired list) rests on two calls that pass a BD address INTO the
// service — `BtTransmitterService::RequestConnection(const vector<uint8_t>&)` and
// `BtCommonService::DeleteLinkkey(const vector<uint8_t>&)`. Everything proven so far went the other
// way: the service filled containers we handed it. An in-param exercises the opposite direction
// (`TransactionParam::Set*` over our bytes), so it is worth one throwaway process rather than finding
// out inside the Home app.
//
// RequestConnection is the safe half of the pair to test with: it is reversible (disconnect, or just
// walk away) whereas DeleteLinkkey destroys a pairing the device cannot recreate — Cinder cannot scan
// yet. So this mode tests the connect and reasons about the delete by identical signature.
//
// If the radio was OFF, it is powered up for the attempt and **put back** afterwards: a probe should
// leave the device as it found it.
static int btconnect_probe(int row) {
    install_diagnostics();

    clog_("btconnect: Framework::GetReference() + StartForApplication …");
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    wd_arm(15);
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] btconnect: StartForApplication returned %d\n", sr);
    g_pump_run = true;
    pthread_t pt;
    pthread_create(&pt, nullptr, pump_thread, &fw);
    for (int i = 0; i < 50 && g_pump_ticks == 0; i++) usleep(10000);

    void* xmit = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
    void* cmn  = _ZN3pst8services28BtCommonServiceClientFactory14CreateInstanceEv();
    if (!xmit || !cmn) {
        std::fprintf(stderr, "[cinder-probe] btconnect: client build failed (xmit=%p cmn=%p)\n", xmit, cmn);
        _exit(1);
    }

    enum { VIDX_GetBtStatus = 3, VIDX_SetRfOnOff = 4, VIDX_GetConnectInformation = 5,
           VIDX_RequestConnection = 6, VIDX_GetPairedDeviceInfo = 20 };
    typedef int  (*fn0)(void*);
    typedef void (*fnb)(void*, const bool*);
    typedef int  (*fnv)(void*, std::vector<BtPairedDeviceInformation>*);
    typedef int  (*fna)(void*, const std::vector<unsigned char>*);
    typedef int  (*fn2)(void*, std::vector<unsigned char>*, std::string*);

    // The list first — the row index is only meaningful against it.
    std::vector<BtPairedDeviceInformation> devs;
    wd_arm(12);
    try { ((fnv)vslot(cmn, VIDX_GetPairedDeviceInfo))(cmn, &devs); }
    catch (...) { clog_("btconnect: GetPairedDeviceInfo threw"); }
    wd_disarm();
    for (size_t i = 0; i < devs.size(); i++) {
        char mac[24];
        mac_str(devs[i].addr, mac, sizeof mac);
        std::fprintf(stderr, "[cinder-probe] btconnect:   [%zu] %s  '%s'\n", i, mac, devs[i].name.c_str());
    }
    if (row < 0 || (size_t)row >= devs.size() || devs[(size_t)row].addr.size() != 6) {
        std::fprintf(stderr, "[cinder-probe] btconnect: row %d is not a usable device (%zu paired) — "
                     "pass a row from the list above\n", row, devs.size());
        _exit(1);
    }
    const std::vector<unsigned char> addr = devs[(size_t)row].addr;

    int st0 = -1;
    wd_arm(10);
    try { st0 = ((fn0)vslot(cmn, VIDX_GetBtStatus))(cmn); } catch (...) {}
    wd_disarm();
    bool we_powered = false;
    std::fprintf(stderr, "[cinder-probe] btconnect: GetBtStatus=%d (2 idle / 3 connected / 7 off)\n", st0);
    if (st0 != 2 && st0 != 3) {
        clog_("btconnect: radio is not up — powering it on for this test, and back off at the end");
        bool on = true;
        wd_arm(10);
        try { ((fnb)vslot(cmn, VIDX_SetRfOnOff))(cmn, &on); we_powered = true; } catch (...) {}
        wd_disarm();
        for (int i = 0; i < 20; i++) {
            usleep(200000);
            int st = -1;
            try { st = ((fn0)vslot(cmn, VIDX_GetBtStatus))(cmn); } catch (...) {}
            if (st == 2 || st == 3) { std::fprintf(stderr, "[cinder-probe] btconnect: radio up (status=%d)\n", st); break; }
        }
    }

    // The call under test.
    char mac[24];
    mac_str(addr, mac, sizeof mac);
    std::fprintf(stderr, "[cinder-probe] btconnect: RequestConnection(%s) …\n", mac);
    int rc = -1;
    wd_arm(15);
    try { rc = ((fna)vslot(xmit, VIDX_RequestConnection))(xmit, &addr); }
    catch (...) { clog_("btconnect: RequestConnection THREW — the in-param marshalling is wrong"); }
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] btconnect: RequestConnection rc=%d\n", rc);

    // Connection setup is asynchronous, so watch the status for a while. A2DP + AVRCP on this stack
    // takes a couple of seconds when the headphones are awake and nothing at all when they are not.
    //
    // The link is only ATTRIBUTABLE to our request if there wasn't one already: measured 2026-07-30,
    // `SetRfOnOff(true)` makes the stack reconnect the last device by itself, so the status was
    // already 3 before RequestConnection was called. The first version of this loop printed
    // "*** LINKED after 1s ***" off exactly that pre-existing link — a diagnostic that credits the
    // call under test with something it didn't do is worse than one that reports nothing.
    bool baseline_linked = false;
    {
        std::vector<unsigned char> live;
        std::string nm;
        try { ((fn2)vslot(xmit, VIDX_GetConnectInformation))(xmit, &live, &nm); } catch (...) {}
        baseline_linked = !live.empty();
    }
    bool linked = false;
    for (int i = 0; i < 15; i++) {
        usleep(1000000);
        int st = -1;
        std::vector<unsigned char> live;
        std::string nm;
        try {
            st = ((fn0)vslot(cmn, VIDX_GetBtStatus))(cmn);
            ((fn2)vslot(xmit, VIDX_GetConnectInformation))(xmit, &live, &nm);
        } catch (...) {}
        if (!live.empty() && live == addr) {
            char who[24];
            mac_str(live, who, sizeof who);
            std::fprintf(stderr, "[cinder-probe] btconnect: %s after %ds — %s '%s' status=%d\n",
                         baseline_linked ? "linked, but it ALREADY WAS before the request"
                                         : "*** LINKED by our request ***",
                         i + 1, who, nm.c_str(), st);
            linked = true;
            break;
        }
        if (i % 3 == 0) std::fprintf(stderr, "[cinder-probe] btconnect:   t+%ds status=%d\n", i + 1, st);
    }
    if (!linked)
        clog_("btconnect: no link to THAT address inside 15 s. rc above still answers the ABI "
              "question — a rejected or ignored request is a headphones/radio outcome, whereas a "
              "THROW would have been our bug. Check logcat for 'RequestConnection [mac]': the "
              "service echoes the address it received, which is the real proof the bytes arrived.");

    // Leave the radio as we found it. Deliberately does NOT disconnect a link the user already had.
    if (we_powered) {
        bool off = false;
        wd_arm(10);
        try { ((fnb)vslot(cmn, VIDX_SetRfOnOff))(cmn, &off); } catch (...) {}
        wd_disarm();
        clog_("btconnect: radio powered back OFF (it was off when this started)");
    }

    g_pump_run = false;
    std::fprintf(stderr, "[cinder-probe] btconnect: done (%u pump ticks)\n", g_pump_ticks);
    std::fflush(nullptr);
    _exit(0);
}
