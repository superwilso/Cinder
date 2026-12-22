// sound_chain.h — the sound-chain write cache, per-output sound profiles, and the volume backend.
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// ── Sound-chain write cache ─────────────────────────────────────────────────────────────────
// WHY THIS EXISTS. Every effect setter here is an IPC round-trip to the sound service, and the UI
// re-applies the WHOLE chain on any change: ten EQ bands plus ~fifteen effect calls. That was fine
// while the controls were toggles you press once. It stopped being fine the moment the EQ and Tone
// Control band fields became DRAGGABLE (2026-08-17) — a drag emits a change per motion event, so
// the shell was doing twenty-five round-trips per frame and the audio stuttered while you moved a
// slider. The user's report, verbatim: "reduce the amount of stuttering and glitches when
// adjusting eq".
//
// So: remember what was last handed to the service and skip the calls whose value has not moved.
// A drag then costs ONE call — the band under the finger.
//
// The cache is a claim about the service's state, so anything that can invalidate that claim has
// to say so. `fx_cache_drop()` is called at boot and after a Bluetooth reconnect, which are the
// two places the chain is re-asserted precisely BECAUSE something else may have moved it.
static int  g_fx_last[40];
static bool g_fx_have = false;
static int  g_eq_last[10];
static bool g_eq_have = false;

void fx_cache_drop() { g_fx_have = false; g_eq_have = false; }
static bool direct_by_hand();

// True if slot `i` changed (and records the new value). Slots are private to each apply_* below.
static inline bool fx_dirty(int i, int val) {
    if (!g_fx_have || g_fx_last[i] != val) { g_fx_last[i] = val; return true; }
    return false;
}

// Read the UI's EQ bands and push them to the device DSP. Run ONLY via run_guarded (below): the
// EffectCtrlDmp connect can crash/hang if the sound service is down → caught, UI continues.
void apply_eq_fn() {
    signed char bands[10];
    cinder_get_eq_bands(bands);
    if (direct_by_hand()) std::memset(bands, 0, sizeof bands);   // the trim below is volume: it stays
    // THE BLUETOOTH FINE-VOLUME TRIM rides along here, and this is the only place it is applied.
    //
    // AVRCP gives one step of 4 units in 127 — about 2 dB — and there is no finer command to send:
    // SetCurrentVolume is inert on this firmware, measured on a WH-1000XM4 and a set of CMF buds,
    // both of which report every relative step and ignore every absolute write. So the steps between
    // steps are made at the SOURCE, by attenuating the whole curve in half-dB units (measured: a
    // flat -10 dB EQ moves the analyzer's reading -9.5 dB, a flat -5 dB moves it -5.8 dB).
    //
    // Folded into `bands` BEFORE the dirty-check below, so the cache compares what was actually
    // sent. The clamp is the service's own rule (`cinder_eq_clamp_gain`): a value outside ±20 does
    // not clamp inside the DSP, it ZEROES the band — and the UI keeps the trim within the headroom
    // the user's curve leaves, so this is a second net rather than the only one.
    const int trim = cinder_get_bt_trim_half_db();
    if (trim) {
        for (int i = 0; i < 10; i++) bands[i] = (signed char)cinder_eq_clamp_gain(bands[i] + trim);
    }
    // A FLAT CURVE SWITCHES THE 10-BAND OFF. cinder_effects_set_eq always switches it on, and an
    // enabled filter keeps Sony's whole effect chain running (FilterChain::ConfigureDoProcess),
    // so a flat EQ cost processor time for nothing. That is also the jack's normal state since
    // 2026-10-18, when its curve moved to the DAC and the 10-band is handed flat bands there.
    bool flat = true;
    for (int i = 0; i < 10; i++) flat = flat && bands[i] == 0;
    static bool s_flat = false;
    if (!g_eq_have || flat != s_flat) {
        // First apply, a dropped cache, or the curve went flat or stopped being flat: assert the
        // whole curve, and the 10-band's own on-switch to match.
        cinder_effects_set_eq(bands, 10);
        if (flat) cinder_effects_set_eq10_on(0);
        for (int i = 0; i < 10; i++) g_eq_last[i] = bands[i];
        g_eq_have = true;
        s_flat = flat;
        return;
    }
    for (int i = 0; i < 10; i++) {
        if (g_eq_last[i] == bands[i]) continue;
        g_eq_last[i] = bands[i];
        cinder_effects_set_eq_band(i, bands[i]);
    }
}

// Apply the Sound screen's effect toggles to the DSP. Run ONLY via run_guarded (the EffectCtrlDmp
// connect can crash/hang). The bitmask matches cinder_get_sound_flags(): bit0 DSEE · bit1 Vinyl ·
// bit2 VPT · bit3 DC-Phase · bit4 Normalizer · bit5 ClearAudio+. VPT's ROOM is not a bit — it is
// an enum read separately via cinder_get_vpt_mode() and applied with SetVptMode. DC-Phase's filter
// TYPE is still on/off only; it is the same shape of change and the next one to make.
// See analysis/RE_dsp_effects_surface.md.
// HIGH GAIN OUTPUT — CUT 2026-08-17, and this note is here so it is not re-added.
//
// Sony's sid_4116. It is the CXD3778GF's own S-Master gain mode, not an EffectCtrlDmp effect:
//
//   numid=28 'headphone smaster gain mode'      ENUMERATED  normal | high
//   numid=29 'headphone smaster se gain mode'   ENUMERATED  normal | high   (single-ended)
//   numid=30 'headphone smaster btl gain mode'  ENUMERATED  normal | high   (balanced)
//
// Both 28 and 29 accepted `high`, read back 1, and the value survived a reboot. The write lands.
// The CODEC IGNORES IT — measured by ear on device, no audible change on any headphones. The A50's
// output stage does not have the high-gain hardware the ZX/WM1 series does; these controls come
// from the shared CXD3778GF driver and are inert on this model. (30 was never written: the NW-A55
// has only a stereo-mini jack, so `btl` describes hardware that isn't there.)
//
// THE LESSON, which is the reason this comment survives the code: on this device a mixer control
// accepting a write, reading the value back, and persisting it is NOT evidence the feature works.
// Only a measurable change in the output is. Bit 6 of the sound flags used to carry this and is now
// permanently clear; cinder-ui has a test that keeps it that way, because an older shell would
// still apply a set bit.

// L/R BALANCE — Sony's sid_0514, and the other Sound row that is a codec control rather than a DSP
// effect. `l balance volume` / `r balance volume`, INTEGER 0..88, and both are ATTENUATION: 0 is
// "no cut". So panning LEFT means turning the RIGHT channel down, not turning the left one up.
//
// Position 0..=100 with 50 = centre — a continuous drag slider since 2026-08-17 (it was 7 discrete
// stops). Both controls are always written, so moving back toward centre RELEASES the previous cut
// instead of leaving it applied on top of the new one.
//
// The control's range is 0..88 and its unit is the HALF-DECIBEL — the same unit the EQ bands were
// measured to use (analysis/RE_playerservice_sound.md). The original `away * 88 / 3` curve put the
// outermost stop at 88 raw = -44 dB, which is not a pan, it is a mute: reported 2026-08-16 as "it
// fully cuts the other side". A balance control exists to nudge a stereo image a few dB for an
// asymmetric pair of ears or headphones, so full deflection is -12 dB and you can still hear the
// quiet channel.
//
// Linear in dB across the travel, which is what makes a slider predictable — half way out is half
// the cut in dB, not half the power. 50 slider steps map onto 24 raw values, so most steps do not
// change the mixer at all and the cache below swallows them; a full sweep is at most 24 writes per
// side however fast the finger moves.
static const int BAL_MAX_ATT = 24;   // raw half-dB at full deflection = -12.0 dB

static void apply_balance(int pos) {
    const int CENTRE = 50;
    if (pos < 0) pos = 0;
    if (pos > 100) pos = 100;
    const int away = pos > CENTRE ? pos - CENTRE : CENTRE - pos;          // 0..50
    const int cut  = (away * BAL_MAX_ATT + CENTRE / 2) / CENTRE;          // rounded, 0..24
    const int l_att = pos > CENTRE ? cut : 0;   // panning right cuts the LEFT
    const int r_att = pos < CENTRE ? cut : 0;   // panning left cuts the RIGHT

    // Skip a write that changes nothing. apply_balance rides apply_sound_fn, so it used to run on
    // EVERY sound change, boot and BT reconnect — each one two shell forks and two codec writes for
    // a value that had not moved. It now ALSO runs on every motion event of a live drag, where the
    // same cache is what keeps the slider from forking a shell per pixel. -1 is "unknown", so the
    // first call always writes.
    static int s_l = -1, s_r = -1;
    if (l_att == s_l && r_att == s_r) return;

    // Two ioctls back to back, no fork (the shim, by control name). Two separate `system()` calls
    // were what the user heard as "a bit of stutter"; the shell is kept only as the fallback, one
    // amixer in batch mode (-s) so both channels still move inside a single process.
    int rc = cinder_codec_set_balance(l_att, r_att);
    if (rc != 0) {
        char cmd[288];
        std::snprintf(cmd, sizeof cmd,
                      "{ echo \"cset name='l balance volume' %d\"; "
                      "echo \"cset name='r balance volume' %d\"; } "
                      "| amixer -c 0 -s >/dev/null 2>&1",
                      l_att, r_att);
        rc = std::system(cmd);
    }
    if (rc == 0) { s_l = l_att; s_r = r_att; }
    char m[160];
    std::snprintf(m, sizeof m, "sound: balance pos=%d -> l_att=%d r_att=%d (raw half-dB) rc=%d",
                  pos, l_att, r_att, rc);
    clog_(m);
}

#include "driver_read.h"
#include "firmware.h"   // Walkman One or stock; Walkman One 3.02's sound library and Clear Bass

// Does this firmware have ClearAudio+? Sony's own answer: `DmpFeature::IsFeaturedClearAudioPlus`,
// a static that returns a constant compiled into the build (1 on the stock A50, 0 on Walkman One;
// analysis/RE_dmp_feature.md). Asked once, by dlopen so the Home app gains no DT_NEEDED. Anything
// that fails reads as "yes": the write-and-read-back check in apply_sound_fn still catches a no.
static bool dmp_feature(const char* sym) {
    if (void* h = dlopen("libDmpFeature.so", RTLD_NOW)) {
        typedef bool (*fn)();
        if (fn f = (fn)dlsym(h, sym)) return f();
    }
    return true;
}
static bool clearaudio_featured() {
    static int known = -1;
    if (known < 0) {
        known = dmp_feature("_ZN3pst10dmpfeature10DmpFeature24IsFeaturedClearAudioPlusEv") ? 1 : 0;
        if (!known) clog_("sound: this firmware has no ClearAudio+; the Sound page offers Direct and Custom");
    }
    return known == 1;
}

// Source Direct is the mirror image: `IsFeaturedSourceDirect` is 0 on the stock A50 and 1 on Walkman
// One, and on stock the service keeps SetSourceDirect(1) at 0. Read back on the owner's stock player
// on every apply of 2026-11-09 (`fx-verify: srcdirect=0(want 1)`), with VPT, Clear Bass and the EQ
// all still in the path under a Sound page that said DIRECT MODE: BYPASSED. So where Sony has no
// bypass, Direct is made here: every effect off, Clear Bass 0, the EQ flat. Not Sony's path (theirs
// also sends 32-bit, RE_sound_service.md), but nothing the page calls bypassed is left running.
static bool direct_by_hand() {
    static int known = -1;
    if (known < 0) {
        known = dmp_feature("_ZN3pst10dmpfeature10DmpFeature22IsFeaturedSourceDirectEv") ? 1 : 0;
        if (!known) clog_("sound: this firmware has no Source Direct; Direct switches every effect off instead");
    }
    return known == 0 && (cinder_get_adv_flags() & 1);
}

void apply_sound_fn() {
    cinder_set_clear_bass_available(clear_bass_in_chain());
    // The Volume curve screen: is the helper here, and is the owner's curve the one the launcher
    // applies? Asked until /contents answers (it is unreadable for the first ~10 s of a boot), so
    // an Update that chose another curve turns the screen's switch off instead of leaving it lying.
    static bool vc_told = false;
    if (!vc_told) {
        const bool helper = ::access("/system/vendor/cinder/bin/cinder-voltable", X_OK) == 0;
        if (FILE* f = std::fopen("/contents/cinder_voltable.conf", "r")) {
            char w[16] = {0};
            if (!std::fgets(w, sizeof w, f)) w[0] = 0;
            std::fclose(f);
            cinder_set_vol_curve_available(!helper ? 0 : std::strncmp(w, "curve,", 6) == 0 ? 2 : 3);
            vc_told = true;
        } else {
            cinder_set_vol_curve_available(helper ? 1 : 0);
        }
    }
    cinder_set_w1_chain(g_w1_chain);
    if (!clearaudio_featured()) cinder_set_clearaudio_supported(0);
    // Slot numbers are local to this function and only have to be unique; see fx_dirty's note for
    // why the calls are skipped at all. Order is unchanged — only the "has it moved" guard is new.
    enum { S_DSEE, S_VINYL, S_VPT, S_VPTMODE, S_DC, S_DCTYPE, S_CLEARPH, S_DSEEAI, S_DSEECUST,
           S_DSEEMODE, S_TONE, S_TONE0, S_TONE1, S_TONE2, S_VINYLTYPE, S_SRCDIRECT,
           S_NORM, S_CLEARAUDIO };
    const bool by_hand = direct_by_hand();
    int f = by_hand ? 0 : cinder_get_sound_flags();
    if (fx_dirty(S_DSEE, (f >> 0) & 1)) cinder_effects_set_dsee_hx((f >> 0) & 1);
    if (fx_dirty(S_VINYL, (f >> 1) & 1)) cinder_effects_set_vinylizer((f >> 1) & 1);
    if (fx_dirty(S_VPT, (f >> 2) & 1)) cinder_effects_set_vpt((f >> 2) & 1);
    // Which room. Sent unconditionally rather than only when VPT is on: stock leaves a mode behind
    // with VPT off (it read back 1 = Club), so keeping the service's idea of the room in step with
    // ours means turning VPT on later cannot land in a room the UI is not showing.
    if (fx_dirty(S_VPTMODE, cinder_get_vpt_mode())) cinder_effects_set_vpt_mode(cinder_get_vpt_mode());
    if (fx_dirty(S_DC, (f >> 3) & 1)) cinder_effects_set_dc_phase((f >> 3) & 1);
    // Which filter. Sent unconditionally, same reasoning as the VPT room above.
    if (fx_dirty(S_DCTYPE, cinder_get_dc_type())) cinder_effects_set_dc_phase_type(cinder_get_dc_type());

    // Sound ▸ Advanced. Same read-flags-then-apply shape as the rows above.
    // NOTE ON ORDER: Source Direct is applied LAST of the bypass-class controls, after the effects
    // it hides have been set. The service keeps each effect's own state regardless, so this only
    // decides what is in the path — but setting the chain first and the bypass after means the
    // chain is already correct the moment the bypass is lifted.
    int af = by_hand ? 0 : cinder_get_adv_flags();
    if (fx_dirty(S_CLEARPH, (af >> 1) & 1)) cinder_effects_set_clear_phase((af >> 1) & 1);
    if (fx_dirty(S_DSEEAI, (af >> 2) & 1)) cinder_effects_set_dsee_ai((af >> 2) & 1);
    if (fx_dirty(S_DSEECUST, (af >> 3) & 1)) cinder_effects_set_dsee_hx_custom((af >> 3) & 1);
    if (fx_dirty(S_DSEEMODE, cinder_get_dsee_mode())) cinder_effects_set_dsee_hx_mode(cinder_get_dsee_mode());
    if (fx_dirty(S_TONE, (af >> 4) & 1)) cinder_effects_set_tone_control((af >> 4) & 1);
    // The three Tone Control band gains. Raw HALF-DECIBELS, Sony order BASS/MIDDLE/TREBLE — both
    // measured on device (cinder-probe --tone), not assumed. Sent whenever the chain is applied,
    // like the VPT room and the DC Phase filter, so switching Tone Control on later cannot land on
    // gains the UI is not showing.
    {
        signed char tb[3] = { 0, 0, 0 };
        int n = cinder_get_tone_bands(tb);
        for (int i = 0; i < n && i < 3; i++)
            if (fx_dirty(S_TONE0 + i, tb[i])) cinder_effects_set_tone_value(i, tb[i]);
    }
    // …AND SELECT WHICH TONE SYSTEM IS IN THE PATH. This was the hole: Sony's Equalizer and Tone
    // Control are ALTERNATIVES, SetSelectUsingEq picks between them, and NOTHING IN CINDER HAD EVER
    // CALLED IT. The device sat on 1 = the 6-band EQ, which Cinder does not even expose — so every
    // band the EQ screen has written since June was stored by the service and never in the path.
    // Measured, not inferred: the sound service logs `isproc is 1` for exactly one of the three
    // under each value (see effect_abi.hpp EqType, and `cinder-probe --inpath`).
    // NOT CACHED, and for the same reason SetBtAudioSoundEffect below is not: this call's entire
    // job is to make sure the right tone system is IN THE PATH, so skipping it because "we already
    // set it once" is skipping the assertion, not an optimisation.
    //
    // It is not hypothetical. MEASURED 2026-08-17 (`cinder-probe --userpreset`): Sony's three saved
    // setups each hold `SelectUsingEq = 1` — the SIX-band, which Cinder does not expose. Anything
    // that loads one (the stock UI, a stray LoadUserPreset) silently takes Cinder's EQ out of the
    // path, and a cached selector would keep quietly agreeing that everything was fine. That is the
    // exact bug this whole selector fix exists to kill; re-introducing it through a cache would be
    // a poor trade for ~3 ms on an apply that already only runs when something changed.
    // Clear Bass is band 0 of the six-band's Custom 1, and the six-band is a THIRD alternative:
    // measured 2026-10-11, with the selector on it a 10-band change does nothing at the jack, and
    // with the selector on the 10-band Clear Bass does nothing. So a level above 0 takes the
    // selector, and 0 gives it back. Band 0 is only written back to 0 after this process raised
    // it, so a player that never used the row keeps whatever the stock UI stored there.
    const int cb = by_hand ? 0 : cinder_get_clear_bass();
    static int cb_sent = 0;
    if (cb > 0 || cb_sent > 0) {
        if (cb > 0) { cinder_effects_set_eq6(1); cinder_effects_set_eq6_preset(9); }
        cinder_effects_set_eq6_band(0, cb);
        cb_sent = cb;
    }
    cinder_effects_set_tone_system(cb > 0 ? CINDER_TONE_SYS_EQ6
                                   : ((af >> 4) & 1) ? CINDER_TONE_SYS_TONE : CINDER_TONE_SYS_EQ10);
    // Sent unconditionally: the device read back Vinylizer type=7, which is not a member of the
    // four-value enum at all, because nothing had ever set it.
    if (fx_dirty(S_VINYLTYPE, cinder_get_vinyl_type())) cinder_effects_set_vinylizer_type(cinder_get_vinyl_type());
    if (fx_dirty(S_SRCDIRECT, (af >> 0) & 1)) cinder_effects_set_source_direct((af >> 0) & 1);
    if (fx_dirty(S_NORM, (f >> 4) & 1)) cinder_effects_set_dynamic_normalizer((f >> 4) & 1);
    if (fx_dirty(S_CLEARAUDIO, (f >> 5) & 1)) {
        cinder_effects_set_clearaudio_plus((f >> 5) & 1);
        // Walkman One's firmware has no ClearAudio+ (DmpFeature says 0) and its service keeps the
        // switch at 0 whatever it is sent (read back 2026-10-11). Tell the UI, which drops the mode.
        if (((f >> 5) & 1) && cinder_effects_is_clearaudio_on() == 0) {
            clog_("sound: ClearAudio+ did not take; this firmware has none, the mode is withdrawn");
            cinder_set_clearaudio_supported(0);
        }
    }
    // …AND LET THE WHOLE CHAIN REACH BLUETOOTH. Project goal #7, and until now a hole: the shim has
    // exported this since the effects were first wired and NOTHING EVER CALLED IT, so over A2DP the
    // EQ, DSEE HX, VPT and Vinyl were applied or bypassed according to whatever the stock player had
    // last left the flag at. Every toggle on the Sound screen was potentially a lie the moment you
    // put headphones on — the same class of defect as the codec preference that only ever reached a
    // conf file (see apply_bt_codec).
    //
    // Unconditional rather than a setting: the user already chose these effects, and "apply them,
    // except silently not over Bluetooth" is not a choice anyone would make on purpose. It rides
    // apply_sound_fn so it is re-asserted everywhere the chain is — at boot, on the user's change,
    // and on every reconnect (the radio does not carry it across a link, exactly like the codec
    // preference and the volume).
    cinder_effects_set_bt_audio_effect(1);
    // NOT cached, deliberately: this is the one call whose whole job is to be re-asserted after
    // something else may have cleared it (a reconnect, the stock player). Caching it would make
    // the re-assert a no-op, which is the bug it was added to fix.
    g_fx_have = true;
    apply_balance(cinder_get_balance());
}

// ── Sound profiles per output (R5) ──────────────────────────────────────────────────────────
// A profile is one of the UI's two sound setups — the EQ, every effect, the Tone Control bands and
// the balance — and each output (jack, Bluetooth, USB-DAC) remembers which one it uses. The UI
// swaps the live one when the shell reports a route (cinder_set_bt_route / cinder_set_usb_dac) or
// the USB-DAC switch is tapped; the shell's half is to ask cinder_take_profile_apply() straight
// afterwards and, when it says a swap happened, push the whole chain at the DSP. That is exactly
// the CINDER_ACT_SOUND_CHANGED work, so it is the same three calls in the same order.
//
// fx_verify — READ THE CHAIN BACK. Sony's EffectCtrlDmp has a getter for nearly everything it has
// a setter for, and until R5 cinder-home called none of them: a profile switch moves up to thirty
// values at once, and "the setters returned" is not evidence the service holds them (the high-gain
// lesson, and the SelectUsingEq one — every band stored, none in the path). So after a profile is
// applied the values are read back and compared with what the UI asked for, and ONE line goes to
// the log: `fx-verify(<why>): ok, N values` or the list of what differs.
//
// SIGNATURES FROM THE LIBRARY'S SYMBOL TABLE AND THE PROBE, UNVERIFIED ON DEVICE FROM INSIDE
// cinder-home (DEVICE_CHECKLIST 26.3). cinder-probe has run every getter here with its own
// Framework pump. cinder-home is an easel app, so the looper should already be running — but if a
// reply is not dispatched the getters return a constant 0, which this would report as a mismatch on
// everything that is switched on. A wall of mismatches therefore means "the read-back does not
// work in-app", NOT "the profile did not apply"; nothing acts on the result, it is a log line.
// The dB getters (which return FLOAT — reading them as int yields 0) are deliberately not used:
// the raw getters echo what was sent, which is all a did-it-land check needs.
static void fx_verify_fn(const char* why) {
    char bad[384];
    size_t n = 0;
    int checks = 0;
    bad[0] = 0;
    auto chk = [&](const char* name, int want, int got) {
        checks++;
        if (want == got) return;
        if (n < sizeof bad - 1)
            n += (size_t)std::snprintf(bad + n, sizeof bad - n, " %s=%d(want %d)", name, got, want);
        if (n >= sizeof bad) n = sizeof bad - 1;
    };
    const bool by_hand = direct_by_hand();   // what apply_sound_fn sent, not what the UI holds
    const int f  = by_hand ? 0 : cinder_get_sound_flags();
    const int af = by_hand ? 0 : cinder_get_adv_flags();
    const int cb = by_hand ? 0 : cinder_get_clear_bass();
    chk("dsee",       (f >> 0) & 1, cinder_effects_is_dsee_hx_on());
    chk("vinyl",      (f >> 1) & 1, cinder_effects_is_vinylizer_on());
    chk("vpt",        (f >> 2) & 1, cinder_effects_is_vpt_on());
    chk("vptmode",    cinder_get_vpt_mode(), cinder_effects_get_vpt_mode());
    chk("dc",         (f >> 3) & 1, cinder_effects_is_dc_phase_on());
    chk("dctype",     cinder_get_dc_type(), cinder_effects_get_dc_phase_type());
    chk("norm",       (f >> 4) & 1, cinder_effects_is_normalizer_on());
    chk("clearaudio", (f >> 5) & 1, cinder_effects_is_clearaudio_on());
    chk("srcdirect",  (af >> 0) & 1, cinder_effects_is_source_direct_on());
    chk("clearphase", (af >> 1) & 1, cinder_effects_is_clear_phase_hp_on());
    chk("dseeai",     (af >> 2) & 1, cinder_effects_is_dsee_ai_on());
    chk("dseecustom", (af >> 3) & 1, cinder_effects_is_dsee_hx_custom());
    chk("dseemode",   cinder_get_dsee_mode(), cinder_effects_get_dsee_hx_mode());
    chk("tone",       (af >> 4) & 1, cinder_effects_is_tone_on());
    chk("vinyltype",  cinder_get_vinyl_type(), cinder_effects_get_vinylizer_type());
    chk("eqsel",      cb > 0 ? CINDER_TONE_SYS_EQ6
                      : ((af >> 4) & 1) ? CINDER_TONE_SYS_TONE : CINDER_TONE_SYS_EQ10,
                      cinder_effects_get_select_using_eq());
    chk("bteffect",   1, cinder_effects_is_bt_effect_on());
    {
        signed char tb[3] = { 0, 0, 0 };
        const int nb = cinder_get_tone_bands(tb);
        static const char* const tn[3] = { "bass", "middle", "treble" };
        for (int i = 0; i < nb && i < 3; i++) chk(tn[i], tb[i], cinder_effects_get_tone_value(i));
    }
    // The EQ is compared with what was SENT (g_eq_last), not with the UI's curve: the Bluetooth
    // fine-volume trim is folded into the bands on the way out, so the two differ by design.
    if (g_eq_have) {
        static const char* const bn[10] = { "eq32", "eq64", "eq125", "eq250", "eq500",
                                            "eq1k", "eq2k", "eq4k", "eq8k", "eq16k" };
        for (int i = 0; i < 10; i++) chk(bn[i], g_eq_last[i], cinder_effects_get_eq_band(i));
    }
    char m[512];
    if (n == 0) std::snprintf(m, sizeof m, "fx-verify(%s): ok, %d values read back as sent", why, checks);
    else std::snprintf(m, sizeof m, "fx-verify(%s): %d values checked, differ:%s", why, checks, bad);
    clog_(m);
}

static const char* g_fx_verify_why = "";
static void fx_verify_thunk() { fx_verify_fn(g_fx_verify_why); }

// Did a route change move the jack's EQ between the DAC and the 10-band? If so, make the DSP match. Called straight
// after every place the shell tells the UI about a route. Cheap when nothing switched: one FFI
// call that returns 0.
static void apply_profile_if_switched(const char* why) {
    if (!cinder_take_profile_apply()) return;
    static const char* const out[3] = { "the 3.5 mm jack", "Bluetooth", "USB-DAC" };
    const int o = cinder_get_profile_output();
    char m[160];
    std::snprintf(m, sizeof m, "eq: %s -> now %s, the jack's curve %s", why,
                  out[(o >= 0 && o < 3) ? o : 0], o == 0 ? "in the DAC" : "back on the 10-band");
    clog_(m);
    // The same work, in the same order, as CINDER_ACT_SOUND_CHANGED — a profile is that action's
    // payload, arriving by a route instead of by a tap.
    run_guarded("profile: apply sound effects", 6, apply_sound_fn);
    run_guarded("profile: apply EQ", 6, apply_eq_fn);
    // Mono can be a profile's own since 2026-10-04 (Sound profiles > ALSO PER PROFILE). One tmpfs
    // create or unlink; the linear amp follows by itself (hp_amp_tick reads the flag).
    mono_flag_apply();
    // Source Direct is in the profile and holds the DAC EQ flat; a compare unless that changed.
    run_watchdog_only("profile: DAC EQ", 6, apply_dac_eq);
    g_fx_verify_why = why;
    run_guarded("profile: read the chain back", 6, fx_verify_thunk);
}

// ── Volume backend ──────────────────────────────────────────────────────────────────────────
// Configured by /contents/cinder_volume.conf, populated from the discovery report (the amixer
// control name / CXD3778GF sysfs node + range). Until that file exists, the volume keys stay a
// no-op (the HUD still shows) — so dropping the config ACTIVATES hardware volume with no rebuild.
//   backend=sysfs   path=<node>             min=<n> max=<n>   → write the scaled value to the node
//   backend=amixer  control=<name> card=<n> min=<n> max=<n>   → amixer -c<card> cset name='<name>' <v>
struct VolCfg { int valid = 0, amixer = 0, card = 0, min = 0, max = 0; char path[256] = {0}, control[128] = {0}; };
VolCfg g_vol;
bool g_vol_read = false;

void load_vol_cfg() {
    g_vol_read = true;
    FILE* f = std::fopen("/contents/cinder_volume.conf", "r");
    if (!f) {
        // No conf: default to the device-DISCOVERED hardware control (2026-07-02 discovery dump:
        // card 0, numid=10 `'master volume'` INTEGER 0..120 — the CXD3778GF master, matching the
        // stock 120-step volume; `amixer` confirmed present, it produced that dump). The conf
        // file, when present, fully overrides this. Wrong-hardware safety: if the control name
        // doesn't exist, `amixer cset` just fails → the keys stay HUD-only, same as before.
        g_vol.amixer = 1; g_vol.card = 0; g_vol.min = 0; g_vol.max = 120;
        std::snprintf(g_vol.control, sizeof g_vol.control, "master volume");
        g_vol.valid = 1;
        clog_("volume: using built-in default (amixer card0 'master volume' 0..120)");
        return;
    }
    char line[256];
    while (std::fgets(line, sizeof line, f)) {
        if (line[0] == '#' || line[0] == '\n') continue;
        char* eq = std::strchr(line, '=');
        if (!eq) continue;
        *eq = 0;
        char* k = line; char* v = eq + 1;
        char* nl = std::strpbrk(v, "\r\n"); if (nl) *nl = 0;
        if      (!std::strcmp(k, "backend")) g_vol.amixer = !std::strcmp(v, "amixer");
        else if (!std::strcmp(k, "path"))    std::strncpy(g_vol.path, v, sizeof g_vol.path - 1);
        else if (!std::strcmp(k, "control")) {
            // This value is interpolated into a /bin/sh command inside single quotes, and the file
            // it comes from lives on /contents — which the user can write over USB-MSC. A single
            // quote in the name would break out of the quoting, so anything outside the character
            // set real ALSA control names use is rejected outright rather than escaped: a name we
            // don't recognise is far more likely to be a typo than something worth running.
            bool safe = v[0] != 0;
            for (const char* q = v; *q && safe; ++q) {
                safe = (*q >= 'a' && *q <= 'z') || (*q >= 'A' && *q <= 'Z') ||
                       (*q >= '0' && *q <= '9') || *q == ' ' || *q == '_' || *q == '-' ||
                       *q == '.' || *q == ',' || *q == '(' || *q == ')' || *q == '/';
            }
            if (safe) std::strncpy(g_vol.control, v, sizeof g_vol.control - 1);
            else clog_("volume: control name has unsafe characters — IGNORED (check cinder_volume.conf)");
        }
        else if (!std::strcmp(k, "card"))    g_vol.card = (int)std::strtol(v, nullptr, 10);
        else if (!std::strcmp(k, "min"))     g_vol.min = (int)std::strtol(v, nullptr, 10);
        else if (!std::strcmp(k, "max"))     g_vol.max = (int)std::strtol(v, nullptr, 10);
    }
    std::fclose(f);
    g_vol.valid = (g_vol.max > g_vol.min) && (g_vol.amixer ? g_vol.control[0] : g_vol.path[0]);
}

// Read the device's CURRENT hardware volume and seed the UI level from it (once, at boot), so the
// first Vol± press nudges from the real level instead of jumping the hardware to the UI default.
// amixer backend only (cget + parse "values="); sysfs backend reads the node directly. Guarded.
// TRUE when the configured mixer is EXACTLY the one `cinder_codec_*_master_volume` drives, so the
// fork-free ioctl can stand in for `amixer`. The shim opens /dev/snd/controlC0 and addresses the
// control named "master volume" (codec_shim.cpp: kControlDev, kMasterVolCtl); the built-in default
// config is card 0 / "master volume" / 0..120, i.e. the same control by the same name. Those two
// agreeing is not a coincidence — they were derived from the same 2026-07-02 discovery dump — but
// they are declared in different files, so this checks rather than assumes.
//
// WHY THE CHECK MATTERS: /contents/cinder_volume.conf can point the backend at another card, at a
// different control name, or at a sysfs path. That file is the documented escape hatch for a unit
// whose mixer is not this one, and an escape hatch that a later optimisation silently ignores is
// no escape hatch. So an overridden config keeps the fork; only the default takes the ioctl.
//
// The min/max are deliberately NOT part of the test: they only scale the level into `val` before
// either backend is chosen, so a conf that rescales the range still writes the same raw number to
// the same control.
bool vol_ctl_is_shim_control() {
    return g_vol.amixer && g_vol.card == 0 && std::strcmp(g_vol.control, "master volume") == 0;
}

// Read the raw hardware volume through the configured backend. -1 = unreadable (no backend, the
// node/control is missing, or the value parsed out of range). Split out of sync_volume_from_hw so
// the reconnect resync can VERIFY the mixer before it writes anything to it.
long read_volume_hw() {
    if (!g_vol_read) load_vol_cfg();
    if (!g_vol.valid) return -1;
    long val = -1;
    // Same substitution as the write, and the same fallback. `popen` here is a fork+exec of
    // /bin/sh plus one of amixer plus parsing its human-readable output for ": values="; the shim
    // returns the integer directly. A negative return is the shim's error signal, so it falls
    // through to the fork rather than being mistaken for a volume of -1.
    if (vol_ctl_is_shim_control()) {
        const int direct = cinder_codec_get_master_volume();
        if (direct >= 0) {
            if (direct < g_vol.min || direct > g_vol.max) return -1;
            return direct;
        }
    }
    if (g_vol.amixer) {
        char cmd[384];
        std::snprintf(cmd, sizeof cmd, "amixer -c %d cget name='%s' 2>/dev/null", g_vol.card, g_vol.control);
        FILE* p = popen(cmd, "r");
        if (!p) return -1;
        char line[256];
        while (std::fgets(line, sizeof line, p)) {
            const char* v = std::strstr(line, ": values=");
            if (v) { val = std::strtol(v + 9, nullptr, 10); break; }
        }
        pclose(p);
    } else {
        FILE* f = std::fopen(g_vol.path, "r");
        if (!f) return -1;
        char buf[32] = {0};
        if (std::fgets(buf, sizeof buf, f)) val = std::strtol(buf, nullptr, 10);
        std::fclose(f);
    }
    if (val < g_vol.min || val > g_vol.max) return -1;   // parse failed / out of range
    return val;
}

// Raw hardware value -> the UI's 0..120 step level. Guarded against a degenerate conf range
// (min == max), which would otherwise divide by zero.
int volume_hw_to_level(long val) {
    long span = g_vol.max - g_vol.min;
    if (span <= 0) return 0;
    return (int)((val - g_vol.min) * 120 / span);
}

void sync_volume_from_hw() {
    long val = read_volume_hw();
    if (val < 0) return;   // unreadable — keep the UI's default
    // UI level is the stock 0..120 scale; with the default backend (min 0, max 120) this is 1:1.
    int level = volume_hw_to_level(val);
    cinder_set_volume(level);
    char m[96];
    std::snprintf(m, sizeof m, "volume: hw %ld -> UI level %d/120", val, level);
    clog_(m);
}

// Re-assert the UI's volume level on the 3.5 mm mixer IF the hardware has drifted from it.
//
// Report: "Bluetooth volume can become disconnected after it reconnects." Cinder OWNS the
// hardware volume — Vol± writes the UI's 0..120 level to the CXD3778GF master control — but that
// was a one-shot write with nothing ever re-asserting it. When an output is torn down and
// re-opened (a headphone drops and reconnects, the panel wakes), the mixer no longer necessarily
// holds what the UI believes it holds, so the on-screen level is a lie and the first Vol± press
// either does nothing visible or jumps.
//
// VERIFY-FIRST is what makes this safe to call often: read the mixer back and only write when it
// disagrees with the UI. A resync can therefore never fight a level the user just set, and costs
// one read when everything is already in step.
//
// The read waits for the driver, which keeps its lock for most of a second after a plug or a wake
// (driver_read.h), so it is asked for here and compared in volume_resync_poll() once it is back.
static DriverRead g_vol_hw{[]() { return (int)read_volume_hw(); }};
static const char* g_vol_resync_why = nullptr;   // a check is wanted, or its read is out
static bool g_vol_resync_asked = false;
static bool g_vol_line_out_off = false;   // line out ended with the plug: write the lowered level too

void volume_resync_soon(const char* why) {
    if (!g_vol_read) load_vol_cfg();   // here, not on the reading thread
    g_vol_resync_why = why;
    g_vol_resync_asked = false;   // a read already out may be from before this
}

static void volume_resync(const char* why, long hw) {
    if (!g_vol.valid || hw < 0) return;
    int have = volume_hw_to_level(hw);
    int want = cinder_get_volume();
    if (have == want) return;   // already in step — nothing to do
    char m[128];
    std::snprintf(m, sizeof m, "volume: resync after %s — hw %d/120 != UI %d/120, re-applying",
                  why, have, want);
    clog_(m);
    // DROP THE DEDUPE FIRST, or this whole function is a log line and nothing else.
    //
    // apply_volume() skips the write when the level equals `g_vol_written`, its memory of what it
    // last sent. Every resync path arrives here with the UI level unchanged — that is the entire
    // point, the UI is right and the hardware drifted — so the dedupe matched every time and the
    // re-apply silently did nothing. MEASURED on device 2026-09-07: the same line, three times in
    // one boot, hardware still wrong after each.
    //     volume: resync after screen wake — hw 63/120 != UI 94/120, re-applying   (t=587s)
    //     volume: resync after screen wake — hw 63/120 != UI 94/120, re-applying   (t=802s)
    //     volume: resync after jack change — hw 63/120 != UI 94/120, re-applying   (t=1131s)
    // The mixer read 63 throughout. We have just read the hardware and it disagrees with the cache,
    // which makes the cache provably stale — so it goes, and the write happens.
    volume_forget_last_write();
    apply_volume();
}

// Every pass of the frame loop.
static void volume_resync_poll() {
    if (!g_vol_resync_why) return;
    if (!g_vol_resync_asked) { g_vol_resync_asked = g_vol_hw.ask(); return; }
    if (g_vol_hw.busy()) return;
    if (g_vol_line_out_off) run_guarded("jack: line out off", 4, apply_volume);
    g_vol_line_out_off = false;
    run_guarded("volume: resync the 3.5 mm level", 8,
                []() { volume_resync(g_vol_resync_why, g_vol_hw.last()); });
    g_vol_resync_why = nullptr;
}

// Apply the UI's 0..120 volume level to the device via the configured backend (1:1 with the
// default amixer 'master volume' 0..120; rescaled only for a conf-overridden range). No-op if
// unconfigured. Called guarded (system()/sysfs write). Read-on-first-use.
// Volume writes are COALESCED. The rocker auto-repeats a step every 120 ms while held, and the
// amixer backend costs a fork+exec of /bin/sh AND of amixer per step — on a single-core ARMv7 that
// is tens of milliseconds, eight times a second, competing with the render thread for the only
// core. During a ramp only the FINAL value matters, so a step marks the level pending and the
// actual write happens at most every VOL_WRITE_EVERY_MS, with a trailing flush so the value the
// user stopped on is always the one that lands.
const long VOL_WRITE_EVERY_MS = 150;
int  g_vol_pending = -1;      // level waiting to be written (-1 = nothing pending)
int  g_vol_written = -1;      // last level actually written (dedupe)
int  g_vol_svc_want = -1, g_vol_svc_sent = -1;   // Sony's copy of the jack level: see volume_flush

// Forget what we last wrote, so the next apply_volume() actually writes.
//
// The dedupe in apply_volume() is a claim about the HARDWARE, made from memory. `volume_resync`
// is the one caller that has just disproved that claim by reading the mixer back, so it drops the
// cache rather than arguing with it. Same shape as fx_cache_drop() for the effect chain.
void volume_forget_last_write() { g_vol_written = -1; }
long long g_vol_write_ms = 0;

#ifdef CINDER_DEV
#include "volume_trace.h"
#endif

// Do the write. Split out so both the rate-limited path and the trailing flush share it.
void volume_write_now(int level) {
    if (!g_vol.valid) return;
    int val = g_vol.min + (g_vol.max - g_vol.min) * level / 120;
    // ONE IOCTL INSTEAD OF TWO fork+execs. The comment above this function has always costed the
    // amixer backend at "tens of milliseconds, eight times a second, competing with the render
    // thread for the only core" — and the replacement was already written, already shipped in the
    // binary and already declared in a header this file includes. It was simply never called.
    // `cinder_codec_set_master_volume` is a single SNDRV_CTL_IOCTL_ELEM_WRITE on an fd it opens
    // and closes; no /bin/sh, no amixer, no PATH lookup, no page-in of two executables.
    //
    // Falls through to the fork on ANY failure, so a unit where /dev/snd/controlC0 will not open
    // behaves exactly as it did before — this can make volume faster, never absent.
#ifdef CINDER_DEV
    const long long started = now_ms();
    const char* via = "ioctl";
    bool ok = true;
#endif
    if (vol_ctl_is_shim_control() && cinder_codec_set_master_volume(val) == 0) {
        // done — the ioctl took it
    } else if (g_vol.amixer) {
        char cmd[384];
        std::snprintf(cmd, sizeof cmd, "amixer -c %d cset name='%s' %d >/dev/null 2>&1",
                      g_vol.card, g_vol.control, val);
#ifdef CINDER_DEV
        via = "amixer";
        ok = std::system(cmd) == 0;
#else
        std::system(cmd);
#endif
    } else {
        FILE* f = std::fopen(g_vol.path, "w");
#ifdef CINDER_DEV
        via = "file";
        ok = f && std::fprintf(f, "%d", val) > 0;
        if (f && std::fclose(f)) ok = false;
#else
        if (f) { std::fprintf(f, "%d", val); std::fclose(f); }
#endif
    }
    g_vol_written = level;
    g_vol_write_ms = now_ms();
    g_vol_svc_want = level;
#ifdef CINDER_DEV
    voltrace::written(level, g_vol_write_ms - started, via, ok);
#endif
}

// Sony's AVLS threshold, cached for the session. -2 = not asked yet, -1 = the service has no
// usable number. Re-read on demand rather than at boot: the condition reports `adapt=1`, so the
// cap belongs to whatever output is live, and asking is one cheap binder round trip.
static int g_avls_cap = -2;

void volume_limit_forget_cap() { g_avls_cap = -2; }

int volume_limit_cap() {
    if (!cinder_get_volume_limit()) return -1;      // the user's switch, not Sony's
    if (g_avls_cap == -2) {
        g_avls_cap = cinder_volume_avls_threshold();
        char m[96];
        std::snprintf(m, sizeof m, "volume: AVLS cap = %d/120 (%s)", g_avls_cap,
                      g_avls_cap > 0 ? "limit available" : "service has no usable threshold");
        clog_(m);
    }
    return g_avls_cap;
}

// Cinder's own Bluetooth stack (Phase 4a, cinder-home/tools/btsource.c) has the headphones while it
// keeps /tmp/cinder_a2dp_target fresh. Sony's stack is off then, so its volume path goes nowhere:
// one step of 8 (16 across the range) from the headphones' own level (/tmp/cinder_bt_volume_now),
// written to /tmp/cinder_bt_volume, which btsource sends as AVRCP absolute volume. false = not
// active (or the headphones have no absolute volume): the usual paths run.
static bool own_bt_volume_step(bool up) {
    struct stat st;
    if (::stat("/tmp/cinder_a2dp_target", &st) != 0 || st.st_mtime < ::time(nullptr) - 5) return false;
    FILE* f = std::fopen("/tmp/cinder_bt_volume_now", "r");
    if (!f) return false;
    int now = -1;
    if (std::fscanf(f, "%d", &now) != 1) now = -1;
    std::fclose(f);
    if (now < 0 || now > 127) return false;
    // A held key steps from its own last target: the headphones' answer lags the presses.
    static int last_want = -1;
    static long long last_at = 0;
    if (last_want >= 0 && now_ms() - last_at < 2000) now = last_want;
    const int want = up ? std::min(127, now + 8) : std::max(0, now - 8);
    last_want = want;
    last_at = now_ms();
    if (FILE* o = std::fopen("/tmp/cinder_bt_volume", "w")) {
        std::fprintf(o, "%d\n", want);
        std::fclose(o);
    }
    char m[96];
    std::snprintf(m, sizeof m, "bt-vol: own stack %d -> %d/127", now, want);
    clog_(m);
    return true;
}

void apply_volume() {
    if (!g_vol_read) load_vol_cfg();
    if (!g_vol.valid) return;
    int level = cinder_get_volume();
    if (level < 0) level = 0;
    if (level > 120) level = 120;
    // THE VOLUME LIMIT, and it has to be enforced HERE rather than by switching Sony's flag on.
    //
    // AVLS is real and it does clamp — measured on device 2026-09-07: with it enabled, asking for
    // 91 came back 63 against a cap of 63. But it clamps inside `VolumeAdlerOut::SetVolume`, and
    // Cinder never calls that: the mixer is written directly, one ioctl, right below. Sony's
    // switch would therefore be a control that accepts a write and changes nothing we do — which
    // is precisely what "High gain output" turned out to be before it was cut (sound.rs).
    //
    // So Cinder reads Sony's number and does its own clamping. The cap is Sony's safe-listening
    // threshold for the CURRENT output device, which is a better default than a number invented
    // here. Clamped rather than refused, matching Sony's own behaviour ("limit volume to avls
    // threshold"): the rocker keeps working, it just stops going up.
    const int cap = volume_limit_cap();
    if (cap > 0 && level > cap) level = cap;
    if (level == g_vol_written) { g_vol_pending = -1; return; }   // nothing changed
    const bool due = now_ms() - g_vol_write_ms >= VOL_WRITE_EVERY_MS;
#ifdef CINDER_DEV
    voltrace::request(level, !due);
#endif
    if (due) {
        g_vol_pending = -1;
        volume_write_now(level);
    } else {
        g_vol_pending = level;   // flushed by volume_flush() below
    }
}

// Trailing flush: writes the level the user actually stopped on. Called every pump iteration, so
// the last step of a ramp lands within VOL_WRITE_EVERY_MS of the button coming up.
// SONY'S VOLUME SERVICE KEEPS ITS OWN COPY OF THE JACK LEVEL, and writes it back to the mixer on a
// screen wake and on every route change (RE_volume_service.md §7: mixer set to 40 behind its back,
// the service later put its 63 back). The owner's log, 2026-11-09: after every Bluetooth disconnect
// and every wake the mixer read 58 against Cinder's 37-40, and volume_resync put it right a
// fraction of a second later — a jump at the jack each time. So once a level has SETTLED (not on
// every step of a rocker ramp: the service runs amixer for each call) the service is told it too.
// Jack only: on Bluetooth the service's SetVolume is a stub and its jack copy is not the one live.
void volume_flush() {
    if (g_vol_pending >= 0 && now_ms() - g_vol_write_ms >= VOL_WRITE_EVERY_MS) {
        int level = g_vol_pending;
        g_vol_pending = -1;
        volume_write_now(level);
    }
    if (g_vol_pending < 0 && g_vol_svc_want >= 0 && g_vol_svc_want != g_vol_svc_sent
            && now_ms() - g_vol_write_ms >= 600 && cinder_get_bt_route() == 0) {
        g_vol_svc_sent = g_vol_svc_want;   // first, so a hung call is not retried every frame
        run_guarded("volume: tell Sony's volume service", 4,
                    []() { cinder_volume_service_set(g_vol_svc_sent); });
    }
}
