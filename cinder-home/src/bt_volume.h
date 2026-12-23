// bt_volume.h — Bluetooth: the headphones' volume: listener, absolute or steps, the walk when an output switches.
//
// Moved out of main.cpp (2026-12-01). Not self-contained: included once, inside main.cpp's
// anonymous namespace, in the order main.cpp lists the bt_* parts.
#pragma once

// ── Bluetooth volume ────────────────────────────────────────────────────────────────────────
// The volume rocker has to go somewhere ELSE once audio leaves the jack. The 3.5 mm level is the
// CXD3778GF codec master (ALSA card0 'master volume', 0..120) — that attenuator is downstream of
// nothing the A2DP encoder touches, so turning it up while headphones are connected does exactly
// what the user reported: nothing.
//
// The Bluetooth attenuator lives at the far end, in the headphones, reached over AVRCP. Two ways to
// drive it, and the good one is conditional on the sink:
//
//   * ABSOLUTE — `SetCurrentVolume(const uint8_t&)` (slot 34), gated on `IsSupportedAbsoluteVolume()`
//     (slot 33). Preferred wherever it works, because it is CLOSED LOOP: the UI level is the level,
//     so a saved level restores exactly and repeated presses can't accumulate drift.
//   * STEPS — `SetVolumeUp` / `SetVolumeDown` (slots 17/16), one sink step per call. Open loop, the
//     fallback for a sink that doesn't do absolute volume. The UI count is then only a belief about
//     where the far end actually is.
//
// Signature safety (the rule from GetConnectInformation, which crashed twice on a bogus out-param):
// these libraries carry their own demangled signatures as __PRETTY_FUNCTION__ log literals, so they
// are READ, not inferred — `strings` gives `virtual bool ...SetVolumeUp()` and
// `virtual bool ...SetCurrentVolume(const uint8_t &)` outright. The marshalling agrees: every stub
// costs a base 3×Alloc(4), and the ARGUMENT shows up as extra Allocs sized to it — SetVolumeUp has
// exactly the base 3 (no args), SetCurrentVolume has a 4th of size 1 (the uint8_t). None of them
// call GetStr, so no std::string comes back and a plain scalar reply is safe.
static void* bt_xmit() {
    if (!g_bt_xmit) g_bt_xmit = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
    return g_bt_xmit;
}

// Tell the transmitter whether there is anything to send, which is what makes it open its socket.
// Under a guard, on the thread with the live framework.
static void bt_set_source(bool on) {
    enum { VIDX_SetCurrentSource = 12 };
    void* x = bt_xmit();
    if (!x) return;
    typedef int (*fnb)(void*, const bool*);
    ((fnb)bt_slot(x, VIDX_SetCurrentSource))(x, &on);
}

// Last answer we LOGGED, so the transition is reported once rather than on every press. It is not
// a cache — nothing reads it to make a decision (see bt_abs_volume_supported).
static int g_bt_abs_vol = -1;

// Ask GetSoundStatus on the NEXT frame rather than waiting out its throttle. Set on the two events
// that can actually change what A2DP has agreed on: a link coming up (it renegotiates) and a codec
// preference being written. Same pattern as g_np_poll_now — see bt_poll_sound_status.
static volatile sig_atomic_t g_bt_sound_poll_now = 0;

// ── Bluetooth listener: the sink's OWN volume ────────────────────────────────────────────────────
// The headphones are the authority on their own level, and until now Cinder never asked. It kept an
// absolute 0..CINDER_BT_VOL_MAX counter and assumed the sink followed it — which is only true while
// SetCurrentVolume is being accepted. On a link that refuses absolute volume (measured: CMF Buds
// Pro 2 refusing EVERY press) each press becomes a blind relative step, the counter and the sink
// drift apart, and the UI ends up reading mute while audio plays. That was the report.
//
// Recovered + PROVEN on device 2026-08-11 with `cinder-probe --btvollisten`:
//   * `AddListener` / `RemoveListener` are client slots 39 / 40 — immediately after the last
//     service method (38, SetEnableLowLatency), the same rule BtCommon and Nfc both follow.
//   * `OnNotifyChangeVolume(const uint8_t&)` is listener slot 10, after the virtual destructor and
//     eight earlier callbacks. Verified by instrumenting every slot and moving the volume: only 10
//     fired, carrying 19 -> 15 -> 19 -> 15 against two up and two down steps.
//   * Sony's own relative step is 4 units of AVRCP's 0..127.
//
// The callback runs on the FRAMEWORK LOOPER, so it only stores a byte; the render loop applies it.
static volatile sig_atomic_t g_bt_vol_notify = -1;   // 0..127 from the sink, -1 = nothing new

struct CinderBtVolListener {
    // Virtual destructor first: Itanium ABI puts D1/D0 in slots 0/1 and the callbacks at 2+.
    virtual ~CinderBtVolListener() {}
    virtual void OnNotifyAvSrcConnectionStatus(const void*, const void*, const void*) {}
    virtual void OnNotifyAvrcpConnectionStatus(const void*, const void*, const void*) {}
    virtual void OnNotifyConnectInformation(const void*, const void*, const void*) {}
    virtual void OnNotifyAvrcpGetPlayStatus(const void*, const void*, const void*) {}
    virtual void OnNotifyAvrcpGetMediaAttribute(const void*, const void*, const void*) {}
    virtual void OnNotifyError(const void*, const void*, const void*) {}
    virtual void NotifyConfigiration(const void*, const void*, const void*) {}
    virtual void OnNotifySoundStatus(const void*, const void*, const void*) {}
    // Slot 10 — the one that matters. Everything above is a placeholder whose only job is to put
    // this at the right index; none of them dereference their arguments, because their real
    // signatures carry containers and a wrong guess would be a crash rather than a no-op.
    virtual void OnNotifyChangeVolume(const unsigned char& v) {
        g_bt_vol_notify = (sig_atomic_t)v;
    }
    virtual void OnNotifyUpdateCapabilities(const void*, const void*, const void*) {}
};
// MUST be static: AddListener stores a RAW, unowned pointer (see CinderBtListener above).
static CinderBtVolListener g_bt_vol_listener;
static bool g_bt_vol_listener_on = false;

// Subscribe once. Cheap to call repeatedly — it no-ops after the first success.
static void bt_vol_listener_start() {
    enum { VIDX_AddListener = 39 };
    if (g_bt_vol_listener_on) return;
    try {
        void* x = bt_xmit();
        if (!x) return;
        typedef int (*fnadd)(void*, void*, const std::string*);
        std::string key;                    // "" — a NotifyListeners FILTER KEY, not a label
        int rc = ((fnadd)bt_slot(x, VIDX_AddListener))(x, (void*)&g_bt_vol_listener, &key);
        g_bt_vol_listener_on = (rc == 0);
        char m[96];
        std::snprintf(m, sizeof m, "bt-vol: volume listener AddListener rc=%d (%s)", rc,
                      rc == 0 ? "registered" : "FAILED — the UI level stays a belief");
        clog_(m);
    } catch (...) { clog_("bt-vol: AddListener threw"); }
}

// The level the sink last told us it was at, in UI steps. -1 = it has never said. This is the ONLY
// truth about the sink's volume that exists — there is no getter, and `SetCurrentVolume` is inert
// on this hardware (measured — see the SetCurrentVolume block below) — so the connect-time restore below closes its
// loop on this value rather than on any return code.
static int g_bt_vol_seen = -1;
static int  g_bt_vol_walk_target = -1;   // UI level to reach, -1 = not walking
// The walk is the alarm's (alarm_stop.h): what the sink says on the way is the walk's own, not a
// level the listener chose, and a step gets longer to be answered before the sink counts as stuck.
static bool g_bt_vol_walk_alarm  = false;

// ── VOLUME THAT NEVER ARRIVES: the post-boot fault, noticed and repaired ─────────────────────────
// Rarely, right after a boot, the rocker moves the bar and not the headphones; a disconnect and
// reconnect fixes it (owner, 2026-10-24). src/bt_vol_watch.h decides when steps have gone unanswered
// for long enough; bt_volw_tick hangs up and the reconnect ladder redials.
//
// Two guards it cannot see live here. A sink is only ever repaired if it has ANSWERED a step on some
// earlier link — remembered by address in BT_VOLW_ANSWERS_PATH, because the fault is at boot, before
// this session has heard from it — so headphones that never send volume reports are never hung up
// on. And it repairs at most once per boot: a link that comes back just as deaf gets left alone.
static const char* const BT_VOLW_ANSWERS_PATH = "/data/cinder/bt_vol_answers";
static cinder_bt_volw g_bt_volw;
static bool g_bt_volw_marked = false;          // this link's address is already in the file
static bool g_bt_volw_repaired = false;        // once per boot
static bool g_bt_volw_redial = false;          // the ladder's next first wait is short
static long long g_bt_volw_resume_until = 0;   // play again if the link is back before this

// Defined after g_bt_connected_addr, below.
static bool bt_volw_answered_before();
static void bt_volw_note_answer();

// Apply whatever the sink last reported. Render-thread only. Returns true if the UI changed.
static bool bt_vol_drain_notify() {
    int v = g_bt_vol_notify;
    if (v < 0) return false;
    g_bt_vol_notify = -1;
    cinder_bt_volw_report(&g_bt_volw);
    bt_volw_note_answer();
    if (v > 127) v = 127;
    // 0..127 -> 0..CINDER_BT_VOL_MAX (an identity map now the two are both 127), rounded rather
    // than truncated so the top of the sink's scale
    // reaches the top of ours instead of stopping one step short.
    int lvl = (v * CINDER_BT_VOL_MAX + 63) / 127;
    g_bt_vol_seen = lvl;             // recorded even when the UI does not move — the walk needs it
    if (g_bt_vol_walk_alarm && g_bt_vol_walk_target >= 0) return false;
    if (lvl == cinder_get_bt_volume()) return false;
    cinder_set_bt_volume(lvl);
    char m[96];
    std::snprintf(m, sizeof m, "bt-vol: sink reports %d/127 -> UI level %d", v, lvl);
    clog_(m);
    return true;
}

// Does the CONNECTED sink accept absolute volume right now? ASKED EVERY TIME, never cached.
//
// Both directions of caching have now been wrong on real hardware:
//   * Caching the first answer cached a NO. GetBtStatus hits 3 at the START of connection setup,
//     before the sink's AVRCP capabilities are readable, so the first ask reliably said "no" and
//     the session then used the step path forever.
//   * Caching only the YES was just as wrong. Measured 2026-08-11 on CMF Buds Pro 2 inside one
//     session: IsSupportedAbsoluteVolume read 1, then 0, on the same unbroken link (and
//     IsAvrcpTgVolumeSupported with it). With the YES sticky, Cinder kept calling SetCurrentVolume
//     into a service that refuses it — the call returns false and transmits nothing — and never
//     fell back. The UI level moved and the headphones did not, which is what was reported.
//
// So there is no cacheable answer here: support is a property of the AVRCP session, which
// renegotiates. It is one cheap IPC read per volume press, which is a rounding error next to the
// press itself, and `apply_bt_volume` treats even a YES as provisional.
static bool bt_abs_volume_supported() {
    enum { VIDX_IsSupportedAbsoluteVolume = 33 };
    int sup = 0;
    try {
        void* x = bt_xmit();
        if (!x) return false;
        typedef int (*fn0)(void*);
        sup = ((fn0)bt_slot(x, VIDX_IsSupportedAbsoluteVolume))(x) ? 1 : 0;
    } catch (...) { clog_("bt-vol: IsSupportedAbsoluteVolume threw"); return false; }
    if (sup != g_bt_abs_vol) {                   // log the transition, not every press
        g_bt_abs_vol = sup;
        clog_(sup ? "bt-vol: sink takes ABSOLUTE volume (SetCurrentVolume)"
                  : "bt-vol: sink is step-only (SetVolumeUp/Down)");
    }
    cinder_set_bt_enhanced_supported(sup == 1);
    return sup == 1;
}

// Absolute volume needs BOTH: a sink that supports it, and Sony's "Use Enhanced Mode" preference
// set — the service checks the preference itself before transmitting.
static bool bt_use_absolute_volume() {
    return cinder_get_bt_enhanced() != 0 && bt_abs_volume_supported();
}

// ── "Use Enhanced Mode" (Sony's name; message 230077, help text 230079) ─────────────────────────
// The AVRCP absolute-volume switch. Sony's own SetCurrentVolume refuses to transmit unless this
// preference is set — libBtTransmitterService.so logs "Not control absolute volume mode" and
// returns — so IsSupportedAbsoluteVolume() alone was never enough: Cinder's absolute path was a
// no-op whenever stock had last left the preference off.
//
// The radio does not carry the preference across a link, so this is re-applied on every connect.
static void bt_apply_enhanced_mode(const char* why) {
    enum { VIDX_SetControlAbsoluteVolume = 31, VIDX_GetControlAbsoluteVolume = 32 };
    try {
        void* x = bt_xmit();
        if (!x) { clog_("bt-enh: BtTransmitterServiceClient unavailable"); return; }
        const bool want = cinder_get_bt_enhanced() != 0;
        typedef void (*fnb)(void*, const bool*);
        typedef int  (*fn0)(void*);
        ((fnb)bt_slot(x, VIDX_SetControlAbsoluteVolume))(x, &want);
        // Judge by side effect, not by the setter's return: read it straight back.
        const bool got = ((fn0)bt_slot(x, VIDX_GetControlAbsoluteVolume))(x) != 0;
        char buf[128];
        std::snprintf(buf, sizeof buf, "bt-enh: enhanced mode %s (%s) -> readback %s",
                      want ? "ON" : "OFF", why, got ? "ON" : "OFF");
        clog_(buf);
    } catch (...) { clog_("bt-enh: SetControlAbsoluteVolume threw"); }
}

// Push the UI's Bluetooth level at the sink, as an AVRCP step. See the block below for why a step
// is the whole path on this hardware and the absolute call is not made at all.

static void apply_bt_volume(bool up) {
    enum { VIDX_SetVolumeDown = 16, VIDX_SetVolumeUp = 17 };
    cinder_bt_volw_step(&g_bt_volw, now_ms(),
                        cinder_bt_volw_can_move(cinder_get_bt_volume(), CINDER_BT_VOL_MAX, up));
    try {
        void* x = bt_xmit();
        if (!x) { clog_("bt-vol: BtTransmitterServiceClient unavailable"); return; }
        // THE STEP, UNCONDITIONALLY — and NOTHING may be allowed to skip it.
        //
        // This used to send SetCurrentVolume first and step only `if (!sent)`. That read as a
        // fallback and was not one: the absolute sender returned true the moment it had
        // TRANSMITTED (deliberately — see its comment: the return value carries nothing, so it
        // reports the only thing it honestly can). So `sent` was true on every press where the
        // sink claimed absolute support, the step became unreachable, and on a sink where absolute
        // is inert the rocker did nothing at all.
        //
        // That is exactly this hardware. Measured 2026-08-26 on a live LDAC link whose three
        // capability bits ALL say yes: three SetCurrentVolume calls produced no notification and
        // no audible change, four step calls produced four notifications. The block above this
        // function had already written down the consequence — "the rocker has been working purely
        // by always falling through to a step" — and then the change that removed the return-value
        // check closed the very fall-through it was describing. Reported as Bluetooth volume being
        // dead while the 3.5 mm jack was fine.
        //
        // So the step is now the whole path. It is the call this device answers, every step comes
        // back as an OnNotifyChangeVolume carrying the sink's real level (which is what keeps the
        // bar honest), and AVRCP key events are the universally implemented half of the profile —
        // which is why steps-only is also the behaviour that was working before the regression.
        //
        // SetCurrentVolume is NOT sent alongside it. Sending both would double-move a sink that
        // honours absolute: the absolute call puts it at the UI level, the step then adds ~4 units
        // of 127, and since the bar re-syncs from the sink's own notification the pair would walk
        // each other up the scale a press at a time. Re-enabling absolute needs evidence that a
        // given sink honours it — a notification arriving from an absolute write and nothing else
        // — and there is no such probe yet. Precision is the only thing given up: a step is ~4
        // units where absolute would have been 1.
        typedef int (*fn0)(void*);
        ((fn0)bt_slot(x, up ? VIDX_SetVolumeUp : VIDX_SetVolumeDown))(x);
    } catch (...) {
        clog_("bt-vol: volume call threw");
    }
}

// ── SetCurrentVolume does nothing on this hardware ──────────────────────────────
//
// MEASURED 2026-08-26, on a live LDAC link to a sink whose capability bits ALL say yes
// (`IsAvrcpTgVolumeSupported=1  GetControlAbsoluteVolume=1  IsSupportedAbsoluteVolume=1`).
// `cinder-probe --btvollisten` registers a volume listener and prints what the sink reports back:
//
//   4x SetVolumeUp / SetVolumeDown   ->  *a=43  *a=39  *a=43  *a=39     <- every step reported
//   3x SetCurrentVolume(39, 30, 39)  ->  nothing, from either listener  <- inert
//
// Three absolute writes, one of which would have moved the sink by nine units, produced not one
// notification and no audible change. Four step calls produced four notifications. So on this
// firmware the absolute-volume path is a NO-OP, and the three capability reads that gate it are all
// lying.
//
// The return value is no help either: `SetCurrentVolume` returned **0 for all three**, including
// the one that would have been a real change. It is not a success flag, and not the state-changed
// flag `SetConnectRetryMode` uses — it carries nothing at all. `apply_bt_volume` gates its step
// fallback on `!= 0`, so that test has always been false and the rocker has been working purely by
// always falling through to a step. Which is why nobody noticed.
//
// WHAT WAS REMOVED BECAUSE OF THIS. "Push the level the user last used on connect, so a session
// resumes where it left off" is NOT IMPLEMENTABLE against a sink like this: there is no way to
// command a level, only to step, and stepping toward a target needs a starting point the sink only
// volunteers when it feels like it. A deferred-and-retried push was written earlier the same day on
// the theory that the refusal meant "AVRCP is not up yet". It retried four times over 12 s and was
// refused every time, because there was never anything to be up for:
//
//   1946.617 bt-vol: the sink kept refusing the saved level after 4 tries — keeping its own instead
//
// It is gone. The sink keeps its own level across a reconnect — which is what earbuds do anyway,
// and what their own buttons set — and `bt_vol_drain_notify` adopts whatever it reports, so the bar
// follows the headphones instead of pretending to command them.
//
// THE SENDER IS GONE, along with the call. It used to be kept on the theory that the absolute write
// was "one cheap IPC, correct on a sink that honours it" — but paired with a step it double-moves
// such a sink (absolute puts it at the UI level, the step then adds ~4 units of 127, and the bar
// re-syncs from the sink's own notification, so the two walk each other up the scale), and it was
// keeping it that produced the regression above: a helper that always returned true made the step
// unreachable and Bluetooth volume did nothing at all. Re-enabling it needs evidence that a given
// sink honours absolute — a notification arriving from an absolute write and nothing else — and
// there is no such probe. A function that only makes sense once that probe exists is better absent
// than sitting here looking callable.

// ── each output restores its OWN level when the output switches ─────────────────────────────
//
// The two attenuators are genuinely separate and are meant to hold different numbers: 3.5 mm is the
// CXD3778GF codec master (ALSA card0 'master volume', 0..120) and Bluetooth is the sink's own, over
// AVRCP. Nothing here tries to make them agree. What it does is make each one come back to the
// level THAT output was last left at, whenever the output changes.
//
// The jack half is easy — its level is a number we own, and `volume_resync` re-asserts it on the
// disconnect edge (see refresh_bt_route).
//
// The Bluetooth half cannot be done the obvious way. `SetCurrentVolume` is inert on this hardware
// (measured — see above), so there is no "set it to 39". But the STEP calls work and, crucially,
// every step comes back as an `OnNotifyChangeVolume` carrying the sink's real level:
//
//   SetVolumeUp   -> *a=43        SetVolumeDown -> *a=39
//   SetVolumeUp   -> *a=43        SetVolumeDown -> *a=39
//
// So the sink can be WALKED to a target: step toward it, read where it actually landed, repeat. The
// loop closes on the notification rather than on a return value, which is the only thing on this
// interface that has ever been trustworthy. One measured step is 4 units of 127, so the walk stops
// as soon as it is within half a step — closer than that is unreachable, and a loop that insists on
// an exact match would oscillate forever.
#define BT_VOL_WALK_MAX_STEPS 24     // ~96 units of 127; more than the full scale, bounded anyway
#define BT_VOL_WALK_EVERY_MS  180    // a step, then time for the sink to answer before the next
#define BT_VOL_WALK_WAIT_MS   6000   // how long to wait for the sink to volunteer a starting point
#define BT_VOL_WALK_CLOSE     2      // within half a measured step: as close as stepping can get

static long long g_bt_vol_walk_at     = 0;    // when the next step may go out
static long long g_bt_vol_walk_until  = 0;    // give up waiting for a starting point after this
static int  g_bt_vol_walk_steps  = 0;    // steps spent, bounded by BT_VOL_WALK_MAX_STEPS
static int  g_bt_vol_walk_last   = -1;   // the level the previous step produced

// Start walking the sink to `target`. Called on the connect edge with the level BT was last left
// at — read before the sink's own first report can overwrite it.
static void bt_vol_walk_start(int target) {
    g_bt_vol_walk_target = target;
    g_bt_vol_walk_at     = 0;
    g_bt_vol_walk_until  = now_ms() + BT_VOL_WALK_WAIT_MS;
    g_bt_vol_walk_steps  = 0;
    g_bt_vol_walk_last   = -1;
    g_bt_vol_seen        = -1;   // this link's report, not the last one's
    g_bt_vol_walk_alarm  = false;
}

static void bt_vol_walk_stop(void) { g_bt_vol_walk_target = -1; }

static void bt_vol_walk_tick(void) {
    if (g_bt_vol_walk_target < 0) return;
    // The link went away mid-walk. Nothing to step.
    if (!cinder_get_bt_route()) { bt_vol_walk_stop(); return; }
    const long long now = now_ms();
    // No starting point yet. The sink volunteers one within a second of connecting on every link
    // seen so far, but a sink that never reports cannot be walked at all — there is no way to know
    // which direction is "toward".
    if (g_bt_vol_seen < 0) {
        if (now >= g_bt_vol_walk_until) {
            clog_("bt-vol: the sink never reported its level — leaving it where it is");
            bt_vol_walk_stop();
        }
        return;
    }
    if (now < g_bt_vol_walk_at) return;

    const int cur = g_bt_vol_seen;
    const int diff = cur - g_bt_vol_walk_target;
    if (diff <= BT_VOL_WALK_CLOSE && diff >= -BT_VOL_WALK_CLOSE) {
        char m[128];
        std::snprintf(m, sizeof m, "bt-vol: walked the sink to %d/%d (wanted %d) in %d step(s)",
                      cur, CINDER_BT_VOL_MAX, g_bt_vol_walk_target, g_bt_vol_walk_steps);
        clog_(m);
        bt_vol_walk_stop();
        return;
    }
    // STOPPED MOVING. A sink at its own ceiling or floor answers every step with the same number,
    // and without this the walk would spend its whole budget discovering that. One repeat is
    // enough: the previous step produced no change at all.
    if (g_bt_vol_walk_steps > 0 && cur == g_bt_vol_walk_last) {
        char m[128];
        std::snprintf(m, sizeof m, "bt-vol: the sink stopped moving at %d/%d (wanted %d) — its own "
                      "limit, not ours", cur, CINDER_BT_VOL_MAX, g_bt_vol_walk_target);
        clog_(m);
        bt_vol_walk_stop();
        return;
    }
    if (g_bt_vol_walk_steps >= BT_VOL_WALK_MAX_STEPS) {
        char m[128];
        std::snprintf(m, sizeof m, "bt-vol: gave up walking at %d/%d after %d steps (wanted %d)",
                      cur, CINDER_BT_VOL_MAX, g_bt_vol_walk_steps, g_bt_vol_walk_target);
        clog_(m);
        bt_vol_walk_stop();
        return;
    }
    enum { VIDX_SetVolumeDown = 16, VIDX_SetVolumeUp = 17 };
    const bool up = diff < 0;
    try {
        void* x = bt_xmit();
        if (!x) { bt_vol_walk_stop(); return; }
        typedef int (*fn0)(void*);
        ((fn0)bt_slot(x, up ? VIDX_SetVolumeUp : VIDX_SetVolumeDown))(x);
    } catch (...) { clog_("bt-vol: a walk step threw"); bt_vol_walk_stop(); return; }
    g_bt_vol_walk_last  = cur;
    g_bt_vol_walk_steps++;
    g_bt_vol_walk_at    = now + (g_bt_vol_walk_alarm ? 3 : 1) * BT_VOL_WALK_EVERY_MS;
}
