// bt_radio.h — Bluetooth: the radio switch, and the connect that follows it.
//
// Moved out of main.cpp (2026-12-01). Not self-contained: included once, inside main.cpp's
// anonymous namespace, in the order main.cpp lists the bt_* parts.
#pragma once

// ── Bluetooth: make the switch drive the RADIO ───────────────────────────────────────────────
//
// Until 2026-07-29 the Settings switch raised `Action::BtToggle`, cinder-ffi dropped it ("UI-only"),
// and nothing ever reached the hardware. So the switch and the radio were independent, and paired
// headphones never reconnected — which is what "Bluetooth doesn't connect automatically" actually
// was. Two clients are involved, and they are different services:
//
//   BtCommonServiceClient      slot 3 GetBtStatus, slot 4 SetRfOnOff(const bool*)   — the RADIO
//   BtTransmitterServiceClient slot 7 RequestLastDeviceConnection()  (genuinely zero-arg)
//
// THE STATUS ENUM: 7 means the radio is OFF. 2 is on/idle, 3 is connected.
//
// This was initially misread as "the stack is wedged", because a probe run saw 7, sent a connect,
// and watched it vanish. The device log settles it — turning the radio OFF makes the next read
// report 7:
//     bt: toggle OFF (GetBtStatus=2)          <- was on
//     bt: toggle ON  (GetBtStatus=7)          <- reads 7 immediately after being switched off
// So SetRfOnOff(false) PRODUCES 7. There was never a wedge: the radio was simply off, Cinder's
// switch claimed otherwise, and a connect against a powered-down radio is accepted and silently
// dropped (the service logs "last device found [MAC]" and nothing more — MTK's stack logs nothing
// to ANY logcat buffer, so there is no failure to observe). The original probe only called
// SetRfOnOff when status was 0, so it never powered the radio up at all.
//
// Hence: anything that is not 2 or 3 is off, and the fix is one SetRfOnOff(true) — no power cycle.
extern "C" void* _ZN3pst8services28BtCommonServiceClientFactory14CreateInstanceEv(void);
extern "C" void* _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv(void);

static void* g_bt_common = nullptr;
static void* g_bt_xmit   = nullptr;

static void* bt_slot(void* obj, int idx) {
    void** vptr = *reinterpret_cast<void***>(obj);
    return vptr[idx];
}

// Is this status a radio that is actually up? 2 = on/idle, 3 = connected; everything else (7 = off,
// 0 = unknown/error, -1 = no client) is not. Single definition so the toggle, the startup reconcile
// and the log all agree on what "on" means.
static bool bt_radio_up(int st) { return st == 2 || st == 3; }

// The device an EXPLICIT connect aimed at — an NFC tap, or a Devices-row tap. Empty means "no
// particular device", which is the only case where the zero-arg RequestLastDeviceConnection is the
// right retry. Declared here because bt_reconnect_tick (above the definition) needs both.
static std::vector<unsigned char> g_bt_target_addr;
// The device the last ACCEPTED connect was for, so a tap can tell the search for its own device from
// one for another. Empty = the zero-arg form, where the service picked. See bt_page_is_for.
static std::vector<unsigned char> g_bt_page_addr;
static int g_bt_zeroarg_fails = 0;   // consecutive zero-arg reconnects that produced no link
static int bt_request_connection(const std::vector<unsigned char>& addr, const char* who);

// Current radio status, or -1 if the client could not be built.
static int bt_status() {
    enum { VIDX_GetBtStatus = 3 };
    try {
        if (!g_bt_common) g_bt_common = _ZN3pst8services28BtCommonServiceClientFactory14CreateInstanceEv();
        if (!g_bt_common) return -1;
        typedef int (*fn0)(void*);
        return ((fn0)bt_slot(g_bt_common, VIDX_GetBtStatus))(g_bt_common);
    } catch (...) { return -1; }
}

static void bt_set_rf(bool on) {
    enum { VIDX_SetRfOnOff = 4 };
    if (!g_bt_common) return;
    typedef void (*fnb)(void*, const bool*);
    ((fnb)bt_slot(g_bt_common, VIDX_SetRfOnOff))(g_bt_common, &on);
}

// Apply the Settings switch to the radio. Run ONLY via run_guarded — every call here is Sony IPC.
// The radio was asked for and is on its way up; the second half of switching on waits for it, until
// this moment at the latest. 0 = nothing waits.
static long long g_bt_up_by = 0;
static void bt_switch_on_rest();

void apply_bt_toggle() {
    bool want = cinder_get_bt_on() != 0;
    // Tell the route poll's reconcile to keep its hands off for a few seconds: powering the radio
    // up is asynchronous and nothing waits for it (bt_up_tick, 3 s at most), so the next
    // poll can legitimately still read "not up" on a switch the user just turned ON.
    g_bt_toggle_at = now_ms();
    // Either direction is the user taking charge of the radio: ON obviously re-arms, and OFF should
    // not leave a stale "they disconnected on purpose" latch to suppress the reconnect after the
    // next ON.
    bt_reconnect_rearm();
    int st = bt_status();
    char m[160];
    std::snprintf(m, sizeof m, "bt: toggle %s (GetBtStatus=%d%s)",
                  want ? "ON" : "OFF", st, bt_radio_up(st) ? " up" : " off");
    clog_(m);
    if (st < 0) { clog_("bt: BtCommonServiceClient unavailable — switch is UI-only this session"); return; }

    g_bt_up_by = 0;
    if (!want) {
        bt_connect_wait(false);
        bt_service_retry(false, false);
        bt_set_rf(false);
        // The link is gone by the user's own hand — say so NOW, not on some later poll. Measured
        // 2026-09-16: switched off and on again 0.6 s apart, nothing re-read the peer in between
        // (the name was still set, so the steady-state throttle skipped the read), the headphones
        // were back before anyone looked, and the route never saw a drop. So the connect edge did
        // not run on the new link — no volume listener, no volume walk, no enhanced mode — and
        // the rocker stopped reaching the headphones. The next toggle then reported the OLD link as
        // "DROPPED" after the radio was already back on.
        bt_link_gone_by_switch();
        refresh_bt_route();
        return;
    }

    // Power the radio up if it is not already, and NEVER WAIT FOR IT HERE: this is the render
    // thread. It polled for up to 5 s once ("the switch doesn't work": the second tap turned
    // Bluetooth back off), then for 0.9 s, and "Turn off when idle" spends those on every screen-on
    // after ten idle minutes (a 998 ms frozen screen, 11-30). bt_up_tick goes on from here.
    if (!bt_radio_up(st)) {
        bt_set_rf(true);
        g_bt_up_by = now_ms() + 3000;   // the radio took 0.75 and 1.47 s (12-01)
        return;
    }
    bt_switch_on_rest();
}

// Every frame: the radio is up, or its time is out — the connect is asynchronous either way, and
// the reconcile on the next Settings entry shows the true state.
static void bt_up_tick() {
    if (!g_bt_up_by) return;
    if (cinder_get_bt_on() == 0) { g_bt_up_by = 0; return; }
    static long long next = 0;
    const long long now = now_ms();
    if (now < next && now < g_bt_up_by) return;
    next = now + 150;
    const int st = bt_status();
    if (!bt_radio_up(st) && now < g_bt_up_by) return;
    g_bt_up_by = 0;
    char m[128];
    std::snprintf(m, sizeof m, "bt: radio after SetRfOnOff(true) = %d%s", st,
                  bt_radio_up(st) ? "" : "  (not up yet — connect may be dropped)");
    clog_(m);
    bt_switch_on_rest();
}

// Switching on, with the radio up: the codec, then the connect.
static void bt_switch_on_rest() {
    // Receiver mode was switched on while the radio was still coming up: no connect, and no
    // transmit codec over the receiver's settings.
    if (g_rx_active) return;
    // Codec BEFORE the connect, not after: A2DP negotiates the codec during connection setup, so a
    // preference applied to an already-established link doesn't take until the next one.
    apply_bt_codec();

    // CLEAR THE JAM FIRST. A retry mode left armed by anything — a probe, a Cinder from before
    // 2026-08-26, this app's own previous session — makes the connect below return 0 and put
    // nothing on the air. Disarming is idempotent and early-returns once the cache knows.
    bt_service_retry(false, false);

    // Radio is up — reconnect whatever was last paired. Zero-arg: the service looks the address up
    // itself (confirmed both by decompiling the stub, which makes no TransactionParam::Set* call,
    // and by its own log line naming the MAC). Measured with the jam cleared: rc=1, link in 1.53 s.
    enum { VIDX_RequestLastDeviceConnection = 7 };
    try {
        if (!g_bt_xmit) g_bt_xmit = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
        if (g_bt_xmit) {
            typedef int (*fn0)(void*);
            int rc = ((fn0)bt_slot(g_bt_xmit, VIDX_RequestLastDeviceConnection))(g_bt_xmit);
            char r[96];
            // rc is accept/reject (1 = accepted). Say so, rather than logging "sent" for a request
            // the service threw away — that wording is what made the jam invisible for a week.
            std::snprintf(r, sizeof r, "bt: RequestLastDeviceConnection() rc=%d (%s)", rc,
                          rc == 1 ? "accepted" : "REJECTED — the ladder will try again");
            clog_(r);
            if (rc == 1) g_bt_page_addr.clear();
            // …and accept the headphones' own attempt too. Costs no paging and blocks nothing.
            bt_connect_wait(true);
        }
    } catch (...) {
        clog_("bt: RequestLastDeviceConnection threw");
    }
    refresh_bt_route();
}
