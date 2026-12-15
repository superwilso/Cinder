// probe_sound.h — --eq and the sound-chain probes: fx, sound settings, DSD, tone, EQ presets, Clear Bass.
//
// Moved out of probe.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once into probe.cpp at the point where this section used to sit, and relies on the helpers, includes and statics declared above it there.
#pragma once

// ── --eq : what units does SetEq10BandValue actually take, and is the 10-band engine SELECTED? ──
//
// Two questions RE could not close, both of which decide whether the EQ screen does what it says:
//
//  1. UNITS. `libEffectCtrlDmp` exports BOTH `GetEq10BandValue` and `GetEq10BandValuedB`. Two
//     getters means the raw value is NOT dB, so the -10..+10 the UI sends may not be the range
//     Sony expects — and a value outside it would clip silently. Setting a known ladder and
//     reading BOTH getters back answers it outright.
//     The dB getter's RETURN TYPE is unknown too (mangling does not encode it), and this is armhf,
//     so a float comes back in s0 and an int in r0 — reading the wrong one gives a plausible
//     number from the wrong register. So the same address is called through both prototypes and
//     both results printed; exactly one of them will make sense.
//
//  2. SELECTION. `SetSelectUsingEq(EqType)` / `GetSelectUsingEq()` exist and Cinder calls neither.
//     `SetEq10Band(true)` may only arm the 10-band, not make the DSP USE it. Reading what stock
//     leaves the selector at says whether that call is missing.
//
// Read-mostly: it restores every band it touched, and it does the easel lifecycle not at all, so
// it cannot affect boot.
namespace pst { namespace services { namespace sound { class EffectCtrlDmp; } } }
extern "C" {
void _ZN3pst8services5sound13EffectCtrlDmpC1Ev(void*);
void _ZN3pst8services5sound13EffectCtrlDmp11SetEq10BandEb(void*, bool);
void _ZN3pst8services5sound13EffectCtrlDmp16SetEq10BandValueENS1_8Eq10BandEi(void*, int, int);
int  _ZN3pst8services5sound13EffectCtrlDmp16GetEq10BandValueENS1_8Eq10BandE(void*, int);
void _ZN3pst8services5sound13EffectCtrlDmp18GetEq10BandValuedBENS1_8Eq10BandE(void);
int  _ZN3pst8services5sound13EffectCtrlDmp16GetSelectUsingEqEv(void*);
int  _ZN3pst8services5sound13EffectCtrlDmp12IsEq10BandOnEv(void*);
}

// The effect shim (cinder-audio/src/effect_shim.cpp) — the probe links the same objects
// cinder-home does, so these resolve without pulling in the whole header.
extern "C" {
int cinder_effects_is_vpt_on(void);
int cinder_effects_is_dsee_hx_on(void);
int cinder_effects_is_dsee_ai_on(void);
int cinder_effects_is_clearaudio_on(void);
int cinder_effects_is_bt_effect_on(void);
int cinder_effects_is_source_direct_on(void);
int cinder_effects_is_normalizer_on(void);
int cinder_effects_is_dc_phase_on(void);
int cinder_effects_is_vinylizer_on(void);
int cinder_effects_is_eq10_on(void);
int cinder_effects_is_eq6_on(void);
int cinder_effects_is_tone_on(void);
int cinder_effects_is_clear_phase_hp_on(void);
int cinder_effects_get_select_using_eq(void);
int cinder_effects_set_select_using_eq(int t);
int cinder_effects_get_eq_band(int i);
int cinder_effects_set_eq_band(int i, int gain);
int cinder_effects_get_vinylizer_type(void);
int cinder_effects_set_vpt(int on);
int cinder_effects_set_vpt_mode(int mode);
int cinder_effects_get_vpt_mode(void);
int cinder_effects_set_dc_phase_type(int type);
int cinder_effects_get_dc_phase_type(void);
float cinder_effects_get_eq_band_db(int i);
int cinder_effects_set_tone_control(int on);
int cinder_effects_set_eq6(int on);
int cinder_effects_set_tone_value(int band, int gain);
int cinder_effects_get_tone_value(int band);
float cinder_effects_get_tone_value_db(int band);
int cinder_effects_set_tone_freq(int band, int f);
int cinder_effects_get_tone_freq(int band);
int cinder_effects_set_eq6_band(int b, int gain);
int cinder_effects_set_eq6(int on2);
int cinder_effects_set_dsee_hx(int on3);
int cinder_effects_save_user_preset(int no);
int cinder_effects_load_user_preset(int no);
int cinder_effects_set_vinylizer(int on4);
int cinder_effects_set_vinylizer_type(int t2);
int cinder_effects_set_dc_phase(int on5);
int cinder_effects_set_dynamic_normalizer(int on6);
int cinder_effects_get_eq6_band(int b);
float cinder_effects_get_eq6_band_db(int b);
int cinder_effects_set_eq6_preset(int p);
int cinder_effects_get_eq6_preset(void);
}

// --eqsel : find which EqType actually puts the 10-band EQ IN THE PATH.
//
// `cinder_effects_set_eq` switches the 10-band on and writes gains, but has never called
// SetSelectUsingEq — and the device reports EQ10, EQ6 and ToneControl all "on" simultaneously with
// SelectUsingEq=1. Sony's own manual says the Equalizer and the Tone Control are ALTERNATIVES whose
// settings are saved separately, so something selects between them, and if it is not sitting on the
// 10-band then Cinder's EQ has been writing to a control that is not in the signal path. Exactly
// the shape of the ClearAudio+ override that made VPT inaudible for a fortnight.
//
// Loads a deliberately absurd curve (+10 dB bass / -10 dB treble; raw units are HALF-decibels, so
// +-20) and holds it under the chosen selector value. If the EQ is in the path this is unmissable.
// The user's own curve is read first and put back on the way out.
static int eqsel_probe(int only, int hold_s) {
    start_probe_framework();

    char m[224];
    const int sel0 = cinder_effects_get_select_using_eq();
    int saved[10];
    for (int i = 0; i < 10; i++) saved[i] = cinder_effects_get_eq_band(i);
    std::snprintf(m, sizeof m,
                  "eqsel: on entry SelectUsingEq=%d  curve=%d,%d,%d,%d,%d,%d,%d,%d,%d,%d",
                  sel0, saved[0], saved[1], saved[2], saved[3], saved[4],
                  saved[5], saved[6], saved[7], saved[8], saved[9]);
    clog_(m);
    std::snprintf(m, sizeof m, "eqsel: gates — ClearAudio+=%d SourceDirect=%d (either one hides this test)",
                  cinder_effects_is_clearaudio_on(), cinder_effects_is_source_direct_on());
    clog_(m);

    if (only < 0) {
        clog_("eqsel: read-only. Re-run as --eqsel <n> [secs] to load a wild curve and listen.");
        g_pump_run = false;
        return 0;
    }

    // +10 dB on the bottom three, -10 dB on the top three. Raw is half-decibels.
    static const int wild[10] = { 20, 20, 20, 0, 0, 0, 0, -20, -20, -20 };
    for (int i = 0; i < 10; i++) cinder_effects_set_eq_band(i, wild[i]);
    cinder_effects_set_select_using_eq(only);
    std::snprintf(m, sizeof m,
                  "eqsel: SelectUsingEq(%d) -> reads back %d; wild curve loaded, HOLDING %ds — "
                  "bass should be huge and treble gone if the 10-band is in the path",
                  only, cinder_effects_get_select_using_eq(), hold_s);
    clog_(m);
    for (int i = 0; i < hold_s; i++) sleep(1);

    for (int i = 0; i < 10; i++) cinder_effects_set_eq_band(i, saved[i]);
    cinder_effects_set_select_using_eq(sel0);
    std::snprintf(m, sizeof m, "eqsel: restored SelectUsingEq=%d and your curve",
                  cinder_effects_get_select_using_eq());
    clog_(m);
    g_pump_run = false;
    return 0;
}

// --fx : dump the ENTIRE effect chain's state.
//
// Exists because "I set VPT and cannot hear it" has at least three explanations and the setter's
// return value distinguishes none of them:
//   * ClearAudioPlus is ON — Sony's one-touch tuning OVERRIDES the manual EQ and DSP outright.
//   * SourceDirect is ON — bypasses the chain entirely for the purest path.
//   * BtAudioSoundEffect is OFF — the chain runs but never reaches a Bluetooth sink, which is the
//     whole of project goal #7 and the reason cinder-home asserts it unconditionally.
// Any of those makes every other setting inaudible while still reading back exactly as written.
static int fx_probe() {
    start_probe_framework();

    char m[256];
    std::snprintf(m, sizeof m,
                  "fx: GATES  ClearAudio+=%d  SourceDirect=%d  BtAudioSoundEffect=%d",
                  cinder_effects_is_clearaudio_on(), cinder_effects_is_source_direct_on(),
                  cinder_effects_is_bt_effect_on());
    clog_(m);
    clog_("fx:   ^ ClearAudio+ overrides EQ+DSP; SourceDirect bypasses everything;");
    clog_("fx:     BtAudioSoundEffect=0 means none of it reaches Bluetooth.");
    std::snprintf(m, sizeof m,
                  "fx: VPT=%d mode=%d   DcPhase=%d type=%d   Vinylizer=%d type=%d",
                  cinder_effects_is_vpt_on(), cinder_effects_get_vpt_mode(),
                  cinder_effects_is_dc_phase_on(), cinder_effects_get_dc_phase_type(),
                  cinder_effects_is_vinylizer_on(), cinder_effects_get_vinylizer_type());
    clog_(m);
    std::snprintf(m, sizeof m,
                  "fx: DSEE HX=%d  DSEE AI=%d  Normalizer=%d  ToneControl=%d  ClearPhaseHP=%d",
                  cinder_effects_is_dsee_hx_on(), cinder_effects_is_dsee_ai_on(),
                  cinder_effects_is_normalizer_on(), cinder_effects_is_tone_on(),
                  cinder_effects_is_clear_phase_hp_on());
    clog_(m);
    std::snprintf(m, sizeof m, "fx: EQ10=%d  EQ6=%d  SelectUsingEq=%d",
                  cinder_effects_is_eq10_on(), cinder_effects_is_eq6_on(),
                  cinder_effects_get_select_using_eq());
    clog_(m);
    g_pump_run = false;
    // _exit, not return — see --tone: the pump thread is still inside libpstcore, and unwinding
    // through static destructors while it runs faults in the BT/effect libs. Returning here is
    // what made a clean run report exit 42 with a PC=0 backtrace.
    std::fflush(nullptr);
    _exit(0);
}

// --soundsettings : READ Sony's six SoundServiceSettingsDmp values. Writes nothing.
//
// The R5 parity pass (2026-09-30) found a second sound class beside EffectCtrlDmp that nothing in
// Cinder had ever called: the DSD -> PCM conversion filter and gain, the DSD processing/output
// modes, the LPCM playback mode and the headphone model. Every signature behind this is FROM
// DISASSEMBLY AND UNVERIFIED ON DEVICE (cinder-audio/src/sound_settings_abi.hpp; DEVICE_CHECKLIST
// 26.7) — this probe is that verification, and it is deliberately read-only: the enum values are
// unrecovered, so there is nothing safe to write yet.
//
// How to read the output: -1 = the client could not be built; -2 = the library threw parsing the
// service's reply (it calls std::stoi unguarded — an EMPTY reply lands here); 0 = either a real 0
// or a failed read, Sony's getter does not say which. Check `logcat` for the service's own line
// before believing a 0 (reference: the pst IPC pump — a silent server means the call never left).
// Same framework + pump setup as --fx, in case this class needs its replies dispatched too.
static int soundsettings_probe() {
    start_probe_framework();

    char m[256];
    // One call per line, each under its own watchdog and logged BEFORE it is made: if one of
    // these hangs or faults, the log names which.
    struct { const char* name; int (*get)(void); } rows[] = {
        { "dsd conv filter type    ", cinder_sound_settings_get_dsd_filter },
        { "dsd conv gain mode      ", cinder_sound_settings_get_dsd_gain },
        { "builtin dsd processing  ", cinder_sound_settings_get_dsd_processing },
        { "uac output dsd mode     ", cinder_sound_settings_get_uac_dsd_output },
        { "lpcm playback mode      ", cinder_sound_settings_get_lpcm_mode },
        { "headphone model         ", cinder_sound_settings_get_headphone_model },
    };
    for (auto& r : rows) {
        std::snprintf(m, sizeof m, "soundsettings: reading %s...", r.name);
        clog_(m);
        wd_arm(8);
        const int v = r.get();
        wd_disarm();
        std::snprintf(m, sizeof m, "soundsettings: %s = %d%s", r.name, v,
                      v == -1 ? "  (no client)" : v == -2 ? "  (library threw on the reply)" : "");
        clog_(m);
    }
    std::snprintf(m, sizeof m, "soundsettings: done, pump ticks=%u (0 = the framework never ran)", g_pump_ticks);
    clog_(m);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);   // not return — see --fx
}

// --dsdnative read|on|off|KEY=VALUE : Sony's native-DSD switches for the built-in output, through the sound
// settings channel. The stock A50 library fixes `builtin_dsd_process_mode` at 2 (convert) when the
// service starts, because DmpFeature says the model has no native DSD; its runtime setter takes
// the key with no such check (FilterInConfig::Set). On the single-ended jack (output device 2)
// native also needs `se_hp_dsd_native_enabled` (dsdprocessrules::ResolveProcCond).
// analysis/RE_walkmanone_tunings.md section 10. `on` sends 1 and 1, `off` 2 and 0; both read back.
// In memory only: the service's next start puts Sony's values back.
static int dsdnative_probe(const char* what) {
    start_probe_framework();
    char m[256], v[64];
    const bool on = std::strcmp(what, "on") == 0, off = std::strcmp(what, "off") == 0;
    if (on || off) {
        const char* kv[2] = { on ? "builtin_dsd_process_mode=1" : "builtin_dsd_process_mode=2",
                              on ? "se_hp_dsd_native_enabled=1" : "se_hp_dsd_native_enabled=0" };
        for (const char* k : kv) {
            wd_arm(8);
            const int r = cinder_sound_settings_set_param(k);
            wd_disarm();
            std::snprintf(m, sizeof m, "dsdnative: set %s -> %d", k, r);
            clog_(m);
        }
    }
    // `KEY=VALUE`: any one setting, then read back with the two above and the converter's pair
    // (dsd_conv_gain_mode / dsd_conv_filter_type, checklist §50).
    if (std::strchr(what, '=')) {
        wd_arm(8);
        const int r = cinder_sound_settings_set_param(what);
        wd_disarm();
        std::snprintf(m, sizeof m, "dsdnative: set %s -> %d", what, r);
        clog_(m);
    }
    for (const char* k : { "builtin_dsd_process_mode", "se_hp_dsd_native_enabled", "dsd_conv_gain_mode",
                           "dsd_conv_filter_type" }) {
        wd_arm(8);
        const int r = cinder_sound_settings_get_param(k, v, sizeof v);
        wd_disarm();
        std::snprintf(m, sizeof m, "dsdnative: get %s -> %d \"%s\"", k, r, v);
        clog_(m);
    }
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --tone : settle the Tone Control and 6-band EQ units, ranges and enumerators.
//
// WHY THIS IS MEASURABLE WITHOUT EARS. On this device a read-back does NOT bound an enum — the
// service stores whatever int it is handed (proven for VptMode and for SelectUsingEq, where 0..7
// all echoed). But there are two harder signals available here:
//
//   * a dB getter whose conversion happens INSIDE the service, against its own table, so it
//     reports the scale AND the clamp rather than the value it was handed; and
//   * `SetEq6BandPreset`, which is the rare setter with a VISIBLE SIDE EFFECT — if a preset is
//     real, the six band values move. A preset that is merely stored leaves them alone.
//
// The 10-band's dB getter is the CONTROL: its scale is already measured (raw = half-decibels,
// +-20 = +-10 dB), so if it reads sensibly in the same run then a flat 0 from one of the others
// is a fact about that control, not about the probe.
//
// PASS 1 (2026-08-17) established, with tone control OFF and eq6 preset 0:
//   * ToneType ordinals ARE 0/1/2 — the service logs `eqtone,type=N`, N in {0,1,2}, i.e. the
//     catalogue order BASS/MIDDLE/TREBLE is the enum order.
//   * Tone raw echoes -30..+30 unclamped and the dB twin reads 0 throughout.
//   * Eq6 band writes DO NOT STICK — set +-30, read back 0, every band.
//   * Eq6 presets 1..7 each load a DIFFERENT six-value curve. Preset 0 is flat.
// Pass 2 (this code) asks the two questions those answers raise: does the dB twin come alive when
// the effect is switched ON, and do band writes stick once a preset is selected?
//
// Everything written here is read first and put back on the way out.

// Ladder deliberately overshoots on both sides: the interesting reading is where dB STOPS
// following the raw value, because that is the clamp.
static const int kToneLadder[] = { -30, -24, -20, -12, -6, 0, 6, 12, 20, 24, 30 };
static const int kToneLadderN = (int)(sizeof kToneLadder / sizeof kToneLadder[0]);

// Sweep one band of one control, printing raw and dB side by side.
static void tone_sweep(const char* tag, int band,
                       int (*set)(int, int), int (*getraw)(int), float (*getdb)(int)) {
    char raw[160] = {0}, db[160] = {0}, m[256];
    int rl = 0, dl = 0;
    for (int i = 0; i < kToneLadderN; i++) {
        set(band, kToneLadder[i]);
        rl += std::snprintf(raw + rl, sizeof raw - rl, "%d ", getraw(band));
        dl += std::snprintf(db + dl, sizeof db - dl, "%.1f ", (double)getdb(band));
        if (rl >= (int)sizeof raw || dl >= (int)sizeof db) break;
    }
    std::snprintf(m, sizeof m, "tone: %-10s raw %s", tag, raw);
    clog_(m);
    std::snprintf(m, sizeof m, "tone: %-10s dB  %s", tag, db);
    clog_(m);
}

// --sstrack [seconds] [hz]: Cinder's OWN track in Sony's sound service (docs/PLAN_hardware_first.md,
// Phase 3 spike). A sine at -20 dBFS goes through SoundService::CreateTrack(type 0) and
// AudioTrack::Write exactly as AudioInPlayerService feeds the FM radio, so it passes Sony's whole
// effect chain and output routing (jack or Bluetooth). Nothing is linked: libSoundService.so is
// dlopened, so the payload's stand-in libraries need no change. Pause music first: every Sony player
// uses type 0 and the service refuses a second track of a type ("same type").
//
// ABI (artifacts/decomp, 2026-11-18): CreateTrack returns unique_ptr<AudioTrack> through r0 (sret),
// `this` in r1; TrackParam is 100 bytes, filled as AudioInPlayerExhal::MakeTrackParam does.
// AudioTrack vtable from the vptr: +0x10 Start, +0x14 Write(TrackBuffer{ptr,size} const&, unsigned*),
// +0x2c Drop, +0x30 Stop, +0x04 deleting destructor.
static void* g_sst_track = nullptr;
static void sst_release() {
    void* t = g_sst_track;
    g_sst_track = nullptr;
    if (!t) return;
    void** vt = *(void***)t;
    alarm(5);
    ((int (*)(void*))vt[0x2c / 4])(t);   // Drop
    ((int (*)(void*))vt[0x30 / 4])(t);   // Stop
    ((void (*)(void*))vt[0x04 / 4])(t);  // delete: the service destroys the track
    alarm(0);
}

extern "C" {
void* cinder_flac_open(const char* path);
void cinder_flac_info(const void* h, unsigned* rate, unsigned* channels, unsigned* bits,
                      unsigned long long* total);
long cinder_flac_read(void* h, int* out, size_t frames);
void cinder_flac_close(void* h);
}

// `flac` null: a sine of `hz`. Otherwise that file, decoded by cinder-ffi's own FLAC decoder, at
// its own rate and depth (16-bit as 2 bytes, 24 packed in 3, 32 in 4 — AudioIn's three formats).
// `mode` (Phase 3 engine questions), acted on 5 s in: 1 = stop writing for 3 s (a stall), 2 = Stop,
// wait 3 s, Start (pause as the service knows it), 3 = Drop (vptr+0x2c) and carry on (a seek's flush),
// 4 = Pause (vptr+0x28), wait 3 s, Start. Each logs the ALSA state of hw:0,4 around it.
static void sst_alsa_state(const char* when) {
    char line[96] = "?";
    if (FILE* f = std::fopen("/proc/asound/card0/pcm4p/sub0/status", "r")) {
        if (!std::fgets(line, sizeof line, f)) std::strcpy(line, "?");
        std::fclose(f);
    }
    if (char* nl = std::strchr(line, '\n')) *nl = 0;
    char m[160];
    std::snprintf(m, sizeof m, "sstrack: %s: hw:0,4 %s", when, line);
    clog_(m);
}

static int sstrack_probe(int seconds, int hz, const char* flac, int mode = 0) {
    start_probe_framework();
    char m[240];
    void* lib = dlopen("libSoundService.so", RTLD_NOW);
    typedef void (*ctor_fn)(void*);
    typedef void (*create_fn)(void** out, void* self, int type, const void* param, int* err,
                              const std::vector<std::string>* names);
    ctor_fn ctor = lib ? (ctor_fn)dlsym(lib, "_ZN3pst8services5sound12SoundServiceC1Ev") : nullptr;
    create_fn create = lib ? (create_fn)dlsym(lib,
        "_ZN3pst8services5sound12SoundService11CreateTrackENS1_9TrackTypeERKNS1_10TrackParamEPNS1_3"
        "ErrERKNSt3__16vectorINS9_12basic_stringIcNS9_11char_traitsIcEENS9_9allocatorIcEEEENSE_ISG_EEEE")
        : nullptr;
    if (!ctor || !create) { clog_("sstrack: libSoundService.so or its symbols are missing"); return 1; }

    unsigned rate = 44100, ch = 2, bits = 16;
    unsigned long long total = 0;
    void* dec = nullptr;
    if (flac) {
        dec = cinder_flac_open(flac);
        if (!dec) { clog_("sstrack: not a FLAC the decoder can play"); return 1; }
        cinder_flac_info(dec, &rate, &ch, &bits, &total);
        if (ch != 2) { clog_("sstrack: stereo files only in this spike"); return 1; }
    }
    const unsigned bytes = bits <= 16 ? 2 : bits <= 24 ? 3 : 4;

    alignas(8) static unsigned char service[256];
    ctor(service);
    int param[25] = {0};
    param[0] = (int)rate;  param[1] = (int)(bytes * 8);  param[2] = 2;  param[3] = 2;
    param[10] = 1;  param[11] = (int)bytes;  param[12] = 1;  param[13] = 1;  param[14] = 3;
    const std::vector<std::string> names;
    void* track = nullptr;
    int err = -1;
    wd_arm(10);
    create(&track, service, 0, param, &err, &names);
    wd_disarm();
    std::snprintf(m, sizeof m, "sstrack: CreateTrack(type 0, %u Hz, %u-bit in %u bytes) -> track=%p err=%d",
                  rate, bits, bytes, track, err);
    clog_(m);
    if (!track || err != 0) _exit(2);
    g_sst_track = track;
    g_crash_cleanup = sst_release;

    void** vt = *(void***)track;
    typedef int (*fn0)(void*);
    struct TrackBuffer { const void* ptr; unsigned size; };
    typedef int (*write_fn)(void*, const TrackBuffer*, unsigned*);
    // AudioInPlayerExhal::Open: Init (+0x08) moves the track to "ready" and maps its shared memory,
    // GetTrackEnvironment (+0x0c) gives the period size in bytes first; only then Start.
    unsigned env[16] = {0};
    wd_arm(10);
    const int in = ((fn0)vt[0x08 / 4])(track);
    const int ge = in == 0 ? ((int (*)(void*, void*))vt[0x0c / 4])(track, env) : -1;
    wd_disarm();
    std::snprintf(m, sizeof m, "sstrack: Init -> %d, GetTrackEnvironment -> %d, period %u bytes", in, ge, env[0]);
    clog_(m);
    if (in != 0 || ge != 0) { g_crash_cleanup = nullptr; sst_release(); _exit(4); }
    const unsigned frame_bytes = bytes * 2;
    const unsigned period = env[0] ? env[0] / frame_bytes * frame_bytes : 8192;
    wd_arm(10);
    const int st = ((fn0)vt[0x10 / 4])(track);
    wd_disarm();
    std::snprintf(m, sizeof m, "sstrack: Start -> %d; writing %d s of %s …", st, seconds,
                  flac ? flac : "a sine");
    clog_(m);

    enum { FRAMES = 2048 };
    static int dec_buf[FRAMES * 2];
    static unsigned char out[FRAMES * 2 * 4];
    double ph = 0;
    const double step = 2 * M_PI * hz / rate;
    struct timespec t0, t1, d0, d1;
    double decode_s = 0;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    long long sent = 0;
    int bad = 0, short_writes = 0;
    while (sent < (long long)seconds * rate) {
        long got = FRAMES;
        if (dec) {
            clock_gettime(CLOCK_MONOTONIC, &d0);
            got = cinder_flac_read(dec, dec_buf, FRAMES);
            clock_gettime(CLOCK_MONOTONIC, &d1);
            decode_s += (d1.tv_sec - d0.tv_sec) + (d1.tv_nsec - d0.tv_nsec) / 1e9;
            if (got <= 0) break;
        } else {
            for (int i = 0; i < FRAMES; i++, ph += step) dec_buf[2 * i] = dec_buf[2 * i + 1] = (int)(3277 * std::sin(ph));
        }
        // Little-endian, `bytes` per sample, right-aligned values at the file's own depth.
        unsigned char* o = out;
        for (long i = 0; i < got * 2; i++) {
            const int v = dec_buf[i];
            for (unsigned k = 0; k < bytes; k++) *o++ = (unsigned char)(v >> (8 * k));
        }
        const unsigned char* p = out;
        unsigned left = (unsigned)(o - out);
        while (left) {
            TrackBuffer b = { p, left < period ? left : period };
            unsigned done = 0;
            wd_arm(5);
            const int rc = ((write_fn)vt[0x14 / 4])(track, &b, &done);
            wd_disarm();
            if (rc != 0) { if (++bad <= 3) { std::snprintf(m, sizeof m, "sstrack: Write -> %d", rc); clog_(m); } break; }
            if (done < b.size) ++short_writes;
            if (!done) usleep(5000);
            p += done;
            left -= done;
        }
        if (bad) break;
        sent += got;
        if (mode && sent >= 5LL * rate && sent - got < 5LL * rate) {
            sst_alsa_state("before");
            int rc = 0;
            if (mode == 2) rc = ((fn0)vt[0x30 / 4])(track);
            if (mode == 3) rc = ((fn0)vt[0x2c / 4])(track);
            if (mode == 4) rc = ((fn0)vt[0x28 / 4])(track);
            std::snprintf(m, sizeof m, "sstrack: mode %d call -> %d", mode, rc);
            clog_(m);
            if (mode != 3) {
                usleep(1500000);
                sst_alsa_state("1.5 s in");
                usleep(1500000);
                sst_alsa_state("3 s in");
            } else {
                usleep(100000);
                sst_alsa_state("0.1 s after the drop");
            }
            if (mode == 2 || mode == 4) {
                std::snprintf(m, sizeof m, "sstrack: Start again -> %d", ((fn0)vt[0x10 / 4])(track));
                clog_(m);
            }
        }
    }
    clock_gettime(CLOCK_MONOTONIC, &t1);
    const double el = (t1.tv_sec - t0.tv_sec) + (t1.tv_nsec - t0.tv_nsec) / 1e9;
    std::snprintf(m, sizeof m, "sstrack: wrote %.1f s of audio in %.1f s (%d short writes, %d errors); "
                  "decoding took %.2f s = %.0fx real time", sent / (double)rate, el, short_writes, bad,
                  decode_s, decode_s > 0 ? sent / (double)rate / decode_s : 0.0);
    clog_(m);
    if (dec) cinder_flac_close(dec);
    usleep(500000);   // let the queue drain before stopping
    clog_("sstrack: Drop, Stop, delete …");
    g_crash_cleanup = nullptr;
    sst_release();
    clog_("sstrack: track deleted");
    _exit(bad ? 3 : 0);
}

static int tone_probe() {
    start_probe_framework();

    char m[224];
    static const char* kBand[3] = { "BASS", "MID", "TREB" };

    // ── entry state, so every write below can be put back ────────────────────────────────────
    const int tone_on0 = cinder_effects_is_tone_on();
    const int eq6_on0  = cinder_effects_is_eq6_on();
    const int preset0  = cinder_effects_get_eq6_preset();
    int tsaved[3], fsaved[3], esaved[6], qsaved[10];
    for (int b = 0; b < 3; b++)  tsaved[b] = cinder_effects_get_tone_value(b);
    for (int b = 0; b < 3; b++)  fsaved[b] = cinder_effects_get_tone_freq(b);
    for (int b = 0; b < 6; b++)  esaved[b] = cinder_effects_get_eq6_band(b);
    for (int b = 0; b < 10; b++) qsaved[b] = cinder_effects_get_eq_band(b);
    std::snprintf(m, sizeof m, "tone: entry ToneOn=%d Eq6On=%d preset=%d tone=%d,%d,%d freq=%d,%d,%d",
                  tone_on0, eq6_on0, preset0, tsaved[0], tsaved[1], tsaved[2],
                  fsaved[0], fsaved[1], fsaved[2]);
    clog_(m);
    clog_("tone: ladder = -30 -24 -20 -12 -6 0 6 12 20 24 30");

    // ── A. the control: the 10-band, whose scale is already known ────────────────────────────
    clog_("tone: === A. 10-band EQ (CONTROL — raw is half-decibels, +-20 = +-10 dB) ===");
    tone_sweep("eq10[0]", 0, cinder_effects_set_eq_band,
               cinder_effects_get_eq_band, cinder_effects_get_eq_band_db);
    cinder_effects_set_eq_band(0, qsaved[0]);

    // ── B. Tone Control, with the effect switched ON ─────────────────────────────────────────
    // Pass 1 read a flat 0 dB with the effect off. If that was the reason, this comes alive.
    clog_("tone: === B. Tone Control, effect ON ===");
    cinder_effects_set_tone_control(1);
    for (int b = 0; b < 3; b++) {
        tone_sweep(kBand[b], b, cinder_effects_set_tone_value,
                   cinder_effects_get_tone_value, cinder_effects_get_tone_value_db);
        cinder_effects_set_tone_value(b, tsaved[b]);
    }
    cinder_effects_set_tone_control(tone_on0);

    // ── C. how far up does the preset enum go? ───────────────────────────────────────────────
    // The catalogue lists seven names (Bright, Excited, Mellow, Relaxed, Vocal, Custom 1,
    // Custom 2) and pass 1 saw eight distinct behaviours, 0..7, with 0 flat. Push past the end:
    // an out-of-range preset should stop changing the curve.
    clog_("tone: === C. eq6 preset ordinals (a REAL preset moves the six band values) ===");
    for (int p = 0; p < 16; p++) {
        cinder_effects_set_eq6_preset(p);
        std::snprintf(m, sizeof m, "tone: preset %2d -> reads %2d  bands %d,%d,%d,%d,%d,%d",
                      p, cinder_effects_get_eq6_preset(),
                      cinder_effects_get_eq6_band(0), cinder_effects_get_eq6_band(1),
                      cinder_effects_get_eq6_band(2), cinder_effects_get_eq6_band(3),
                      cinder_effects_get_eq6_band(4), cinder_effects_get_eq6_band(5));
        clog_(m);
    }

    // ── D. do 6-band writes stick, and under which preset? ───────────────────────────────────
    // Pass 1 wrote +-30 to every band under preset 0 and read back 0 every time. The obvious
    // explanation is that the band values belong to the SELECTED preset and only the two Custom
    // slots are writable — which is exactly how Sony's own UI behaves. Test the flat slot, and
    // the last two, which are the Custom candidates.
    clog_("tone: === D. eq6 band writes under different presets ===");
    static const int kTryPresets[3] = { 0, 6, 7 };
    for (int i = 0; i < 3; i++) {
        cinder_effects_set_eq6_preset(kTryPresets[i]);
        char tag[24];
        std::snprintf(tag, sizeof tag, "eq6[0]@p%d", kTryPresets[i]);
        tone_sweep(tag, 0, cinder_effects_set_eq6_band,
                   cinder_effects_get_eq6_band, cinder_effects_get_eq6_band_db);
    }

    // ── restore ──────────────────────────────────────────────────────────────────────────────
    cinder_effects_set_eq6_preset(preset0);
    for (int b = 0; b < 6; b++)  cinder_effects_set_eq6_band(b, esaved[b]);
    for (int b = 0; b < 10; b++) cinder_effects_set_eq_band(b, qsaved[b]);
    for (int b = 0; b < 3; b++) {
        cinder_effects_set_tone_value(b, tsaved[b]);
        cinder_effects_set_tone_freq(b, fsaved[b]);
    }
    cinder_effects_set_tone_control(tone_on0);
    cinder_effects_set_eq6(eq6_on0);
    std::snprintf(m, sizeof m, "tone: restored ToneOn=%d Eq6On=%d preset=%d tone=%d,%d,%d eq10[0]=%d",
                  cinder_effects_is_tone_on(), cinder_effects_is_eq6_on(),
                  cinder_effects_get_eq6_preset(),
                  cinder_effects_get_tone_value(0), cinder_effects_get_tone_value(1),
                  cinder_effects_get_tone_value(2), cinder_effects_get_eq_band(0));
    clog_(m);
    g_pump_run = false;
    // _exit, not return: the pump thread is still inside libpstcore, and unwinding through static
    // destructors while it runs faults in the BT/effect libs. Same reason --eq does it. Returning
    // here is what made this probe (and --fx) exit 42 with a PC=0 backtrace after a clean run.
    std::fflush(nullptr);
    _exit(0);
}

// --inpath <t> : which EqType value puts WHICH tone system in the signal path.
//
// The breakthrough that makes this answerable without ears is in the service's own log, not in
// any getter: `FilterChain::ExecEffectParam` is followed by `<Effect>::UpdateProcCond(bool,bool)
// ... isproc is N`, and **isproc is the service saying whether that effect is actually
// processing**. A setter's return value cannot distinguish "stored" from "in the path"; isproc
// can. So: switch all three tone systems ON, give them non-flat values, select one EqType, poke
// each system once, and read which one reports isproc 1.
//
// Run it once per candidate with the log cleared in between:
//   for t in 0 1 2 3 4; do adb shell logcat -c; cinder-probe --inpath $t;
//       adb shell logcat -d | grep -oE '(Eq10band|Eq6band|EqTone)::UpdateProcCond.*isproc is [01]'; done
//
// MEASURED 2026-08-17 with only the 10-band on: EqType **2** is the one under which Eq10band
// reports `isproc is 1`. 0, 1 and 3 never do — and the device was sitting on 1, which means the
// EQ Cinder has been writing since June was stored and never in the path.
static int inpath_probe(int t) {
    start_probe_framework();

    char m[224];
    const int sel0 = cinder_effects_get_select_using_eq();
    const int eq10_0 = cinder_effects_is_eq10_on();
    const int eq6_0  = cinder_effects_is_eq6_on();
    const int tone_0 = cinder_effects_is_tone_on();
    const int pre0   = cinder_effects_get_eq6_preset();
    int q0 = cinder_effects_get_eq_band(0);
    int t0 = cinder_effects_get_tone_value(0);

    // All three ON and non-flat, so "not processing" can only mean "not selected".
    cinder_effects_set_eq_band(0, 12);      // +6 dB, inside the +-20 raw range
    cinder_effects_set_tone_control(1);
    cinder_effects_set_tone_value(0, 12);
    cinder_effects_set_eq6(1);
    cinder_effects_set_eq6_preset(4);

    cinder_effects_set_select_using_eq(t);

    // Poke each system so each emits one UpdateProcCond under THIS selector.
    for (int i = 0; i < 3; i++) {
        cinder_effects_set_eq_band(0, 12 - i);
        cinder_effects_set_tone_value(0, 12 - i);
        cinder_effects_set_eq6_preset(4);
        usleep(100000);
    }
    std::snprintf(m, sizeof m, "inpath: selector %d applied (reads %d); poked eq10/eq6/tone",
                  t, cinder_effects_get_select_using_eq());
    clog_(m);
    sleep(1);

    // Restore. Selector LAST, so nothing above is re-evaluated under the old value.
    cinder_effects_set_eq6_preset(pre0);
    cinder_effects_set_eq6(eq6_0);
    cinder_effects_set_tone_value(0, t0);
    cinder_effects_set_tone_control(tone_0);
    cinder_effects_set_eq_band(0, q0);
    if (!eq10_0) { /* leave as found — the 10-band is switched on by set_eq, not here */ }
    cinder_effects_set_select_using_eq(sel0);
    std::snprintf(m, sizeof m, "inpath: restored selector=%d eq10[0]=%d tone[0]=%d preset=%d",
                  cinder_effects_get_select_using_eq(), cinder_effects_get_eq_band(0),
                  cinder_effects_get_tone_value(0), cinder_effects_get_eq6_preset());
    clog_(m);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --fxtime : how expensive IS an effect call?
//
// The Sound screen re-applies the whole chain on every change, and the band fields became
// draggable on 2026-08-17 — so a drag was emitting ~25 IPC round-trips per motion event and the
// audio stuttered. The shell now caches and writes only what moved, but "25 calls is too many"
// was an inference, not a measurement. This measures it: median and worst-case microseconds for
// each call, so the budget is a number rather than a hunch.
//
// Reads are separated from writes because they are different animals — a getter is a round-trip to
// the service, a setter is a round-trip PLUS whatever the DSP does about it downstream.
static long long usec_now() {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000000LL + ts.tv_nsec / 1000;
}

static void fxtime_row(const char* name, int reps, void (*call)(int), int arg) {
    long long worst = 0, total = 0;
    long long samples[64];
    if (reps > 64) reps = 64;
    for (int i = 0; i < reps; i++) {
        long long t0 = usec_now();
        call(arg);
        long long d = usec_now() - t0;
        samples[i] = d;
        total += d;
        if (d > worst) worst = d;
    }
    // Median by insertion sort — n is tiny and this keeps the probe dependency-free.
    for (int i = 1; i < reps; i++) {
        long long v = samples[i];
        int j = i - 1;
        while (j >= 0 && samples[j] > v) { samples[j + 1] = samples[j]; j--; }
        samples[j + 1] = v;
    }
    char m[224];
    std::snprintf(m, sizeof m, "fxtime: %-22s median %6lld us   mean %6lld us   worst %6lld us",
                  name, samples[reps / 2], total / (reps ? reps : 1), worst);
    clog_(m);
}

static void c_eqband(int v)   { cinder_effects_set_eq_band(0, v); }
static void c_tone(int v)     { cinder_effects_set_tone_value(0, v); }
static void c_vptmode(int v)  { cinder_effects_set_vpt_mode(v); }
static void c_dsee(int v)     { cinder_effects_set_dsee_hx(v); }
static void c_geteq(int v)    { (void)v; (void)cinder_effects_get_eq_band(0); }
static void c_isvpt(int v)    { (void)v; (void)cinder_effects_is_vpt_on(); }

static int fxtime_probe() {
    start_probe_framework();

    const int q0 = cinder_effects_get_eq_band(0);
    const int t0 = cinder_effects_get_tone_value(0);
    const int vm0 = cinder_effects_get_vpt_mode();
    const int dsee0 = cinder_effects_is_dsee_hx_on();

    clog_("fxtime: 32 reps each. A UI frame is 16000 us; a drag emits one apply per frame.");
    fxtime_row("get_eq_band", 32, c_geteq, 0);
    fxtime_row("is_vpt_on", 32, c_isvpt, 0);
    fxtime_row("set_eq_band (same val)", 32, c_eqband, q0);
    fxtime_row("set_eq_band (alternating)", 32, c_eqband, 4);
    fxtime_row("set_tone_value", 32, c_tone, 4);
    fxtime_row("set_vpt_mode", 32, c_vptmode, vm0);
    fxtime_row("set_dsee_hx", 32, c_dsee, dsee0);

    cinder_effects_set_eq_band(0, q0);
    cinder_effects_set_tone_value(0, t0);
    cinder_effects_set_vpt_mode(vm0);
    cinder_effects_set_dsee_hx(dsee0);
    char m[224];
    std::snprintf(m, sizeof m, "fxtime: restored eq10[0]=%d tone[0]=%d vptmode=%d dsee=%d",
                  cinder_effects_get_eq_band(0), cinder_effects_get_tone_value(0),
                  cinder_effects_get_vpt_mode(), cinder_effects_is_dsee_hx_on());
    clog_(m);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --eq6custom : is the 6-band EQ editable, and which presets are the Custom slots?
//
// The service told us the rule itself on 2026-08-17:
//   EffectCtrlDmp.cc:534  !!! cannot set value except for UserCustom preset
// so band writes are rejected under a NAMED preset and accepted under a Custom one. The same run
// showed `!!! unknown preset. use fallback` for 11..15 but NOT for 9 and 10 — so the enum is
// 0..10, eleven slots, and 9/10 are the two Customs (both flat, because nothing has ever written
// them). This confirms it by writing and reading back under every valid preset.
static int eq6custom_probe() {
    start_probe_framework();

    char m[224];
    const int pre0 = cinder_effects_get_eq6_preset();
    const int on0 = cinder_effects_is_eq6_on();
    std::snprintf(m, sizeof m, "eq6: entry preset=%d Eq6On=%d", pre0, on0);
    clog_(m);
    clog_("eq6: writing 6,-6 to band0/band1 under each preset; a slot that KEEPS them is a Custom.");

    for (int p = 0; p <= 11; p++) {
        cinder_effects_set_eq6_preset(p);
        const int before0 = cinder_effects_get_eq6_band(0);
        cinder_effects_set_eq6_band(0, 6);
        cinder_effects_set_eq6_band(1, -6);
        const int a0 = cinder_effects_get_eq6_band(0);
        const int a1 = cinder_effects_get_eq6_band(1);
        std::snprintf(m, sizeof m,
                      "eq6: preset %2d  band0 %3d -> wrote 6 -> reads %3d   band1 reads %3d   %s",
                      p, before0, a0, a1,
                      (a0 == 6 && a1 == -6) ? "*** WRITABLE (UserCustom) ***" : "rejected");
        clog_(m);
    }

    // Put the user's world back: reselect the entry preset, which reloads its own curve.
    cinder_effects_set_eq6_preset(pre0);
    std::snprintf(m, sizeof m, "eq6: restored preset=%d bands %d,%d,%d,%d,%d,%d",
                  cinder_effects_get_eq6_preset(),
                  cinder_effects_get_eq6_band(0), cinder_effects_get_eq6_band(1),
                  cinder_effects_get_eq6_band(2), cinder_effects_get_eq6_band(3),
                  cinder_effects_get_eq6_band(4), cinder_effects_get_eq6_band(5));
    clog_(m);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --eq6read : what the six-band EQ holds right now. Reads only: the selector, the switch, the
// preset in use and its six bands (band 0 is Clear Bass). Nothing is selected or written, so it
// is safe while music plays.
static int eq6read_probe() {
    start_probe_framework();
    char m[224];
    std::snprintf(m, sizeof m, "eq6read: selector=%d Eq6On=%d preset=%d bands %d,%d,%d,%d,%d,%d",
                  cinder_effects_get_select_using_eq(), cinder_effects_is_eq6_on(),
                  cinder_effects_get_eq6_preset(),
                  cinder_effects_get_eq6_band(0), cinder_effects_get_eq6_band(1),
                  cinder_effects_get_eq6_band(2), cinder_effects_get_eq6_band(3),
                  cinder_effects_get_eq6_band(4), cinder_effects_get_eq6_band(5));
    clog_(m);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --eq6reset [preset] : put the six-band EQ back to a known state — both Custom slots (9, 10) flat,
// then select `preset` (default 0). For recovering from a --clearbass or --eq6custom run that was
// cut off before its restore: both write Custom 1, and EffectCtrlDmp keeps what they wrote.
static int eq6reset_probe(int preset) {
    start_probe_framework();

    char m[224];
    for (int p = 9; p <= 10; p++) {
        cinder_effects_set_eq6_preset(p);
        std::snprintf(m, sizeof m, "eq6reset: preset %d was %d,%d,%d,%d,%d,%d", p,
                      cinder_effects_get_eq6_band(0), cinder_effects_get_eq6_band(1),
                      cinder_effects_get_eq6_band(2), cinder_effects_get_eq6_band(3),
                      cinder_effects_get_eq6_band(4), cinder_effects_get_eq6_band(5));
        clog_(m);
        for (int b = 0; b < 6; b++) cinder_effects_set_eq6_band(b, 0);
    }
    cinder_effects_set_eq6_preset(preset);
    std::snprintf(m, sizeof m, "eq6reset: now preset=%d Eq6On=%d selector=%d bands %d,%d,%d,%d,%d,%d",
                  cinder_effects_get_eq6_preset(), cinder_effects_is_eq6_on(),
                  cinder_effects_get_select_using_eq(),
                  cinder_effects_get_eq6_band(0), cinder_effects_get_eq6_band(1),
                  cinder_effects_get_eq6_band(2), cinder_effects_get_eq6_band(3),
                  cinder_effects_get_eq6_band(4), cinder_effects_get_eq6_band(5));
    clog_(m);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// Set by SIGINT/SIGHUP/SIGTERM during a --clearbass hold, so an interrupted run still restores.
static volatile sig_atomic_t g_clearbass_stop = 0;
static void clearbass_on_signal(int) { g_clearbass_stop = 1; }

// --clearbass <level> [secs] [selector] [period] : HOLD Sony's own Clear Bass so it can be heard.
//
// Clear Bass is not missing from this firmware; it is band 0 of the six-band EQ. libSoundServiceFw
// exports the whole Walkman implementation as CB_6bandEQ_* (analysis/RE_clear_bass.md §4):
// CB_6bandEQ_eq runs band 0 through the two low resonators in CB_6bandEQ_geq_coef (about 45 and
// 173 Hz at 44.1 kHz) with its own limiter, then bands 1-5 (400 Hz .. 16 kHz). Levels are -10..+10.
//
// Only presets 9 and 10 (Custom 1/2) keep band writes (--eq6custom), so this selects Custom 1,
// remembers what Custom 1 held, writes band 0, and sits on it like --vpt does: the setting belongs
// to this process's EffectCtrlDmp client. `selector` is SetSelectUsingEq (1 = six-band, 2 = the
// ten-band Cinder drives); pass 2 to hear whether Clear Bass still processes next to Cinder's EQ —
// Eq6band::UpdateProcCond also wants a field == 1 that may be exactly that selector. Everything is
// put back on the way out, selector last — also when the run is interrupted (SIGINT/HUP/TERM), which
// matters: EffectCtrlDmp keeps what Custom 1 was given, so a cut-off run leaves Clear Bass on.
//
// With a period, band 0 alternates between `level` and what Custom 1 held, every `period` seconds
// for `secs`, logging a monotonic timestamp at each switch — for measuring the jack against
// whatever Cinder is already playing. It does NOT play anything itself. An earlier version played a
// file as an extra PlayerService client: SoundService never opened a PCM for it (no audio at the
// jack), each run leaked a session, and the fifth run died inside SetTrackSequence and POWERED THE
// PLAYER OFF (2026-09-17, bootreason=power_key, no WDT/KE). Do not bring that back.
static long long clearbass_now_ms() {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

static int clearbass_probe(int level, int hold_s, int selector, int period_s) {
    start_probe_framework();

    char m[224];
    const int sel0 = cinder_effects_get_select_using_eq();
    const int on0 = cinder_effects_is_eq6_on();
    const int pre0 = cinder_effects_get_eq6_preset();
    std::snprintf(m, sizeof m, "clearbass: entry selector=%d Eq6On=%d preset=%d", sel0, on0, pre0);
    clog_(m);
    if (sel0 == -1) {
        clog_("clearbass: no effects client — is the sound service up?");
        return 2;
    }

    struct sigaction sa;
    std::memset(&sa, 0, sizeof sa);
    sa.sa_handler = clearbass_on_signal;
    sigaction(SIGINT, &sa, nullptr);
    sigaction(SIGHUP, &sa, nullptr);
    sigaction(SIGTERM, &sa, nullptr);

    cinder_effects_set_eq6(1);
    cinder_effects_set_eq6_preset(9);
    const int keep = cinder_effects_get_eq6_band(0);
    cinder_effects_set_eq6_band(0, level);
    if (selector >= 0) cinder_effects_set_select_using_eq(selector);
    std::snprintf(m, sizeof m,
                  "clearbass: t=%lld band0 %d -> reads %d (%.1f dB), preset %d, Eq6On %d, selector %d — "
                  "HOLDING %ds, listen now",
                  clearbass_now_ms(), level, cinder_effects_get_eq6_band(0),
                  cinder_effects_get_eq6_band_db(0), cinder_effects_get_eq6_preset(),
                  cinder_effects_is_eq6_on(), cinder_effects_get_select_using_eq(), hold_s);
    clog_(m);
    bool on = true;
    for (int i = 1; i <= hold_s && !g_clearbass_stop; i++) {
        sleep(1);
        if (period_s > 0 && i % period_s == 0 && i < hold_s) {
            on = !on;
            cinder_effects_set_eq6_band(0, on ? level : keep);
            std::snprintf(m, sizeof m, "clearbass: t=%lld band0 %s (%d)", clearbass_now_ms(),
                          on ? "ON" : "off", cinder_effects_get_eq6_band(0));
            clog_(m);
        }
    }

    cinder_effects_set_eq6_band(0, keep);
    cinder_effects_set_eq6_preset(pre0);
    cinder_effects_set_eq6(on0);
    cinder_effects_set_select_using_eq(sel0);
    std::snprintf(m, sizeof m, "clearbass: t=%lld restored selector=%d Eq6On=%d preset=%d (Custom 1 band0 back to %d)",
                  clearbass_now_ms(), cinder_effects_get_select_using_eq(), cinder_effects_is_eq6_on(),
                  cinder_effects_get_eq6_preset(), keep);
    clog_(m);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --eq10alt <band> <gain> <secs> <period> : the POSITIVE CONTROL for --clearbass's period mode.
// Alternates one band of the ten-band EQ Cinder drives (gain in the service's half-dB units, ±20 =
// ±10 dB) between `gain` and what it held, on the same logged timeline. If a jack recording sees this
// and not Clear Bass, the recording chain is not the reason Clear Bass reads as silent. Restores the
// band on the way out, including when interrupted.
static int eq10alt_probe(int band, int gain, int hold_s, int period_s) {
    start_probe_framework();

    char m[200];
    const int keep = cinder_effects_get_eq_band(band);
    std::snprintf(m, sizeof m, "eq10alt: entry selector=%d band%d=%d", cinder_effects_get_select_using_eq(),
                  band, keep);
    clog_(m);
    struct sigaction sa;
    std::memset(&sa, 0, sizeof sa);
    sa.sa_handler = clearbass_on_signal;
    sigaction(SIGINT, &sa, nullptr);
    sigaction(SIGHUP, &sa, nullptr);
    sigaction(SIGTERM, &sa, nullptr);

    bool on = true;
    cinder_effects_set_eq_band(band, gain);
    std::snprintf(m, sizeof m, "eq10alt: t=%lld band%d ON (%d)", clearbass_now_ms(), band,
                  cinder_effects_get_eq_band(band));
    clog_(m);
    for (int i = 1; i <= hold_s && !g_clearbass_stop; i++) {
        sleep(1);
        if (period_s > 0 && i % period_s == 0 && i < hold_s) {
            on = !on;
            cinder_effects_set_eq_band(band, on ? gain : keep);
            std::snprintf(m, sizeof m, "eq10alt: t=%lld band%d %s (%d)", clearbass_now_ms(), band,
                          on ? "ON" : "off", cinder_effects_get_eq_band(band));
            clog_(m);
        }
    }
    cinder_effects_set_eq_band(band, keep);
    std::snprintf(m, sizeof m, "eq10alt: restored band%d=%d", band, cinder_effects_get_eq_band(band));
    clog_(m);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --userpreset [--write] : settle UserPresetNo, and find out what Sony's saved setups hold.
//
// Cinder's A/B is its own thing — two `SoundSetup`s in Cinder's settings file. Sony has its own
// two-or-three saved setups ("Saved Sound Settings 1/2/3" in the catalogue) behind
// `SaveUserPreset(UserPresetNo)` / `LoadUserPreset(UserPresetNo)`, and backing A/B onto those would
// make the setups survive being edited from the stock UI. The enum's ordinals were never recovered.
//
// READ-ONLY BY DEFAULT, deliberately. `SaveUserPreset` would OVERWRITE whatever the user has in
// Sony's slots, and that is their data — however unlikely it is to matter on a device that boots
// Cinder as Home. So the default pass only LOADS: a load overwrites the LIVE chain, which Cinder
// re-asserts on its next apply anyway, and the chain is snapshotted and put back here regardless.
// What comes back after a load IS the slot's content, so this reads the store without writing it.
//
// Pass --write to additionally prove the round trip (save a marker, disturb it, load it back).
// That one DOES overwrite the slot it tests.
struct FxSnap {
    int eq[10];
    int dsee, vpt, vptmode, dc, dctype, norm, vinyl, vinyltype, tone, tv[3], eq6preset, sel;
};

static void fx_snap(FxSnap& s) {
    for (int i = 0; i < 10; i++) s.eq[i] = cinder_effects_get_eq_band(i);
    s.dsee = cinder_effects_is_dsee_hx_on();
    s.vpt = cinder_effects_is_vpt_on();
    s.vptmode = cinder_effects_get_vpt_mode();
    s.dc = cinder_effects_is_dc_phase_on();
    s.dctype = cinder_effects_get_dc_phase_type();
    s.norm = cinder_effects_is_normalizer_on();
    s.vinyl = cinder_effects_is_vinylizer_on();
    s.vinyltype = cinder_effects_get_vinylizer_type();
    s.tone = cinder_effects_is_tone_on();
    for (int i = 0; i < 3; i++) s.tv[i] = cinder_effects_get_tone_value(i);
    s.eq6preset = cinder_effects_get_eq6_preset();
    s.sel = cinder_effects_get_select_using_eq();
}

static void fx_restore(const FxSnap& s) {
    for (int i = 0; i < 10; i++) cinder_effects_set_eq_band(i, s.eq[i]);
    cinder_effects_set_dsee_hx(s.dsee);
    cinder_effects_set_vpt(s.vpt);
    cinder_effects_set_vpt_mode(s.vptmode);
    cinder_effects_set_dc_phase(s.dc);
    cinder_effects_set_dc_phase_type(s.dctype);
    cinder_effects_set_dynamic_normalizer(s.norm);
    cinder_effects_set_vinylizer(s.vinyl);
    cinder_effects_set_vinylizer_type(s.vinyltype);
    cinder_effects_set_tone_control(s.tone);
    for (int i = 0; i < 3; i++) cinder_effects_set_tone_value(i, s.tv[i]);
    cinder_effects_set_eq6_preset(s.eq6preset);
    cinder_effects_set_select_using_eq(s.sel);
}

static bool fx_same(const FxSnap& a, const FxSnap& b) {
    for (int i = 0; i < 10; i++) if (a.eq[i] != b.eq[i]) return false;
    for (int i = 0; i < 3; i++) if (a.tv[i] != b.tv[i]) return false;
    return a.dsee == b.dsee && a.vpt == b.vpt && a.vptmode == b.vptmode && a.dc == b.dc
        && a.dctype == b.dctype && a.norm == b.norm && a.vinyl == b.vinyl
        && a.vinyltype == b.vinyltype && a.tone == b.tone && a.eq6preset == b.eq6preset
        && a.sel == b.sel;
}

static void fx_log(const char* tag, const FxSnap& s) {
    char m[224];
    std::snprintf(m, sizeof m,
                  "userpreset: %-14s eq %d,%d,%d,%d,%d,%d,%d,%d,%d,%d", tag,
                  s.eq[0], s.eq[1], s.eq[2], s.eq[3], s.eq[4], s.eq[5], s.eq[6], s.eq[7],
                  s.eq[8], s.eq[9]);
    clog_(m);
    std::snprintf(m, sizeof m,
                  "userpreset: %-14s dsee=%d vpt=%d/%d dc=%d/%d norm=%d vinyl=%d/%d tone=%d "
                  "tv=%d,%d,%d eq6p=%d sel=%d", tag,
                  s.dsee, s.vpt, s.vptmode, s.dc, s.dctype, s.norm, s.vinyl, s.vinyltype,
                  s.tone, s.tv[0], s.tv[1], s.tv[2], s.eq6preset, s.sel);
    clog_(m);
}

static int userpreset_probe(bool do_write) {
    start_probe_framework();

    char m[224];
    FxSnap live;
    fx_snap(live);
    fx_log("LIVE (entry)", live);

    // Pass 1, read-only: what does each slot hold? A load that changes nothing is either an empty
    // slot, an out-of-range ordinal, or a slot that happens to match the live chain — the log says
    // which by showing the content.
    for (int n = 0; n < 5; n++) {
        cinder_effects_load_user_preset(n);
        FxSnap got;
        fx_snap(got);
        std::snprintf(m, sizeof m, "userpreset: --- LoadUserPreset(%d) -> %s ---", n,
                      fx_same(got, live) ? "chain UNCHANGED (empty slot, or out of range)"
                                         : "chain CHANGED (this slot holds a setup)");
        clog_(m);
        if (!fx_same(got, live)) {
            char tag[20];
            std::snprintf(tag, sizeof tag, "slot %d", n);
            fx_log(tag, got);
        }
        fx_restore(live);
    }

    if (do_write) {
        clog_("userpreset: === --write: round-tripping slot 0 and 1 (THIS OVERWRITES THEM) ===");
        for (int n = 0; n < 2; n++) {
            // A marker no real setup would be: full boost on band 0, full cut on band 9.
            cinder_effects_set_eq_band(0, 20);
            cinder_effects_set_eq_band(9, -20);
            cinder_effects_save_user_preset(n);
            // Disturb it, then load it back.
            cinder_effects_set_eq_band(0, 0);
            cinder_effects_set_eq_band(9, 0);
            cinder_effects_load_user_preset(n);
            const int b0 = cinder_effects_get_eq_band(0), b9 = cinder_effects_get_eq_band(9);
            std::snprintf(m, sizeof m,
                          "userpreset: slot %d round trip -> band0=%d band9=%d   %s", n, b0, b9,
                          (b0 == 20 && b9 == -20) ? "*** SAVE/LOAD WORKS ***" : "did not round trip");
            clog_(m);
            fx_restore(live);
        }
    }

    fx_restore(live);
    FxSnap back;
    fx_snap(back);
    std::snprintf(m, sizeof m, "userpreset: restored — chain %s the entry state",
                  fx_same(back, live) ? "MATCHES" : "DOES NOT MATCH");
    clog_(m);
    if (!fx_same(back, live)) fx_log("AFTER", back);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// --tonefreq : recover the Tone Control CENTRE FREQUENCIES in Hz.
//
// `GetToneCenterFreq` echoes whatever it is handed and has no dB twin, so the ordinals cannot be
// settled by read-back the way the gains were. But the DSP prints the real numbers itself, from
// inside EffectSetParamHQEQ_ToneControl:
//
//     FS = [%u] FREQ = [%d] BFREQ1 = [%d] BFREQ2 = [%d]
//
// — and only while the effect is ACTUALLY PROCESSING, which is why this needs music playing, Tone
// Control on, and EqType 3 selected. An attempt on 2026-08-17 right after a reboot logged nothing
// because every PCM was closed.
//
// The correlation needs no marker of its own: the service logs `eqtone,type=N,centerfreq=F`
// immediately before the DSP reconfigures, so reading logcat in order pairs each ordinal with the
// Hz that follow it. Run as:
//
//     adb shell logcat -c
//     cinder-probe --tonefreq
//     adb shell logcat -d | grep -E 'centerfreq=|FREQ = \['
static int tonefreq_probe() {
    start_probe_framework();

    char m[224];
    const int tone0 = cinder_effects_is_tone_on();
    const int sel0 = cinder_effects_get_select_using_eq();
    int tv0[3], tf0[3];
    for (int b = 0; b < 3; b++) tv0[b] = cinder_effects_get_tone_value(b);
    for (int b = 0; b < 3; b++) tf0[b] = cinder_effects_get_tone_freq(b);
    std::snprintf(m, sizeof m, "tonefreq: entry ToneOn=%d sel=%d values=%d,%d,%d freqs=%d,%d,%d",
                  tone0, sel0, tv0[0], tv0[1], tv0[2], tf0[0], tf0[1], tf0[2]);
    clog_(m);

    // The effect has to be IN THE PATH and doing something, or it never reconfigures and never
    // logs. Non-zero gains on every band, tone control on, EqType 3 = ToneControl.
    for (int b = 0; b < 3; b++) cinder_effects_set_tone_value(b, 12);   // +6 dB
    cinder_effects_set_tone_control(1);
    cinder_effects_set_select_using_eq(3);
    clog_("tonefreq: tone control ON, EqType 3 — sweeping centre frequencies");
    sleep(1);

    for (int b = 0; b < 3; b++) {
        for (int f = 0; f < 8; f++) {
            cinder_effects_set_tone_freq(b, f);
            std::snprintf(m, sizeof m, "tonefreq: >>> band %d freq ordinal %d <<<", b, f);
            clog_(m);
            usleep(400000);   // let the DSP reconfigure and log before the next write
        }
        cinder_effects_set_tone_freq(b, tf0[b]);
    }

    for (int b = 0; b < 3; b++) {
        cinder_effects_set_tone_value(b, tv0[b]);
        cinder_effects_set_tone_freq(b, tf0[b]);
    }
    cinder_effects_set_tone_control(tone0);
    cinder_effects_set_select_using_eq(sel0);
    std::snprintf(m, sizeof m, "tonefreq: restored ToneOn=%d sel=%d values=%d,%d,%d freqs=%d,%d,%d",
                  cinder_effects_is_tone_on(), cinder_effects_get_select_using_eq(),
                  cinder_effects_get_tone_value(0), cinder_effects_get_tone_value(1),
                  cinder_effects_get_tone_value(2),
                  cinder_effects_get_tone_freq(0), cinder_effects_get_tone_freq(1),
                  cinder_effects_get_tone_freq(2));
    clog_(m);
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}
