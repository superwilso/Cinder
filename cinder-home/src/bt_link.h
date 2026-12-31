// bt_link.h — Bluetooth: the link: codec, who is connected, paired devices, the reconnect ladder, scan results.
//
// Moved out of main.cpp (2026-12-01). Not self-contained: included once, inside main.cpp's
// anonymous namespace, in the order main.cpp lists the bt_* parts.
#pragma once

// ── Bluetooth codec ─────────────────────────────────────────────────────────────────────────
// The Settings codec row once only wrote a file and never told the radio. So picking LDAC changed a
// file and nothing else, which is the same shape of defect as the BT switch that never called
// SetRfOnOff.
//
// The codec toggles are three independent bools rather than one selector, so the exclusive choice
// the UI presents has to be expressed as "enable the chosen one, disable the others". SBC is the
// A2DP mandatory baseline and has no toggle — it is what is left when all three are off.
//
// Signatures are read, not guessed: `virtual bool ...SetLdac(const bool &)`,
// `SetAptxClassic(const bool &)`, `SetAptxHD(const bool &)`,
// `SetLdacSoundQuality(const IBtTransmitterService::BtLdacSoundQuality &)` all appear verbatim in
// the library's strings, and the marshalling matches (base 3×Alloc(4) plus one Alloc sized 1 for
// each bool, 4 for the quality enum).
// What this boot's Bluetooth stack offers beyond Sony's four, from the `bt-aac` component's library
// (cinder-aac): "aac" = AAC is offered (codec index 4), "sbc-xq" = SBC goes as XQ. The stack offers
// headphones four codecs, so AAC and aptX HD share a slot, filled each time Bluetooth starts:
// aptX HD when /data/cinder/bt_aptxhd exists (written below when aptX HD is the choice), AAC
// otherwise; "slot aac" / "slot aptxhd" says which it holds now. Either one is driven by Sony's
// aptX HD switch. The library writes the file when the Bluetooth service starts, before that
// service can answer apply_bt_codec. No file = no component, or the wrapper did not load it.
// With SBC XQ, "sbc now xq" / "sbc now std" says what this start's SBC endpoint is: plain SBC
// (codec index 6) holds XQ back, through /data/cinder/bt_sbc_std, at the next Bluetooth start.
static bool g_bt_aac = false;
static char g_bt_slot = 0;   // 'a' AAC, 'h' aptX HD, 0 = Bluetooth has not started yet
static char g_bt_sbc = 0;    // 'x' SBC XQ, 's' plain SBC, 0 = no SBC XQ, or not started yet
static void bt_read_codecs() {
    bool aac = false, xq = false;
    char slot = 0, sbc = 0;
    if (FILE* f = std::fopen("/tmp/cinder_aac_codecs", "r")) {
        char line[32];
        while (std::fgets(line, sizeof line, f)) {
            if (!std::strcmp(line, "aac\n")) aac = true;
            if (!std::strcmp(line, "sbc-xq\n")) xq = true;
            if (!std::strcmp(line, "slot aac\n")) slot = 'a';
            if (!std::strcmp(line, "slot aptxhd\n")) slot = 'h';
            if (!std::strcmp(line, "sbc now xq\n")) sbc = 'x';
            if (!std::strcmp(line, "sbc now std\n")) sbc = 's';
        }
        std::fclose(f);
    }
    g_bt_aac = aac;
    g_bt_slot = slot;
    g_bt_sbc = xq ? sbc : 0;
    cinder_set_bt_codecs(aac ? 1 : 0, xq ? 1 : 0);
}

// The chosen codec is AAC or aptX HD and the shared slot holds the other one, or the SBC
// endpoint is XQ and plain SBC is chosen (or the other way round): only a Bluetooth restart
// refills it. Read after apply_bt_codec, which refreshes g_bt_slot and g_bt_sbc.
static bool bt_slot_stale() {
    if (!cinder_get_bt_on()) return false;
    int ci = cinder_get_bt_codec();
    if (g_bt_sbc && (ci == 6) != (g_bt_sbc == 's')) return true;
    if (!g_bt_aac || !g_bt_slot) return false;
    return (ci == 1 && g_bt_slot != 'h') || ((ci == 4 || ci == 5) && g_bt_slot != 'a');
}

void apply_bt_codec() {
    enum { VIDX_SetLdacSoundQuality = 18, VIDX_SetLdac = 20,
           VIDX_SetAptxClassic = 21, VIDX_SetAptxHD = 22 };
    int ci = cinder_get_bt_codec();        if (ci < 0 || ci > 6) ci = 0;   // 0 ldac 1 aptxhd 2 aptx 3 sbc 4 aac 5 best 6 sbc (not XQ)
    int qi = cinder_get_bt_ldac_quality(); if (qi < 0 || qi > 3) qi = 0;   // 0 auto 1 990 2 660 3 330
    bt_read_codecs();
    // Which of AAC / aptX HD the shared slot gets at the next Bluetooth start (bt_read_codecs).
    if (g_bt_aac && ci == 1) {
        if (FILE* f = std::fopen("/data/cinder/bt_aptxhd", "w")) std::fclose(f);
    } else {
        std::remove("/data/cinder/bt_aptxhd");
    }
    // Plain SBC holds SBC XQ back at the next Bluetooth start (#44: headphones whose radio
    // cannot carry XQ drop packets, which plays fast).
    if (ci == 6) {
        if (FILE* f = std::fopen("/data/cinder/bt_sbc_std", "w")) std::fclose(f);
    } else {
        std::remove("/data/cinder/bt_sbc_std");
    }
    try {
        void* x = bt_xmit();
        if (!x) { clog_("bt-codec: BtTransmitterServiceClient unavailable"); return; }
        typedef int (*fnb)(void*, const bool*);
        // AAC (4) rides Sony's aptX HD switch; without the bt-aac library it falls back to SBC.
        // Best (5) turns every switch on and lets the link take what the headphones share; the
        // shared slot then holds AAC, or aptX HD without the library.
        const bool best = (ci == 5);
        bool ldac = (ci == 0 || best), aptxhd = (ci == 1 || (ci == 4 && g_bt_aac) || best),
             aptx = (ci == 2 || best);
        ((fnb)bt_slot(x, VIDX_SetLdac))(x, &ldac);
        ((fnb)bt_slot(x, VIDX_SetAptxHD))(x, &aptxhd);
        ((fnb)bt_slot(x, VIDX_SetAptxClassic))(x, &aptx);
        if (ldac) {
            // THE UI INDEX IS NOT THE WIRE VALUE. This used to send the row index straight through
            // on the assumption that Sony's enum was declared in menu order (Auto/990/660/330).
            // It is not, and the assumption cost the user glitching audio. Settled 2026-09-09,
            // from two independent pieces of evidence rather than a third guess:
            //
            //  1. `bt::BtAvSrcComponentIf::SetLdacQuality` (libBtCompIf.so, 0xdc90) bounds-checks
            //     its argument and accepts EXACTLY FOUR values — `cmp r1,#3 / bcc pass` lets 0,1,2
            //     through, `cmp r1,#255 / movne r1,#0` lets 0xFF through and CLAMPS EVERYTHING
            //     ELSE TO 0. Three tiers plus a 0xFF sentinel, which is the classic "automatic"
            //     encoding — and `libldacBTBC.so` exports `ldac_ABR_get_handle`/`ldac_ABR_Proc`,
            //     so an adaptive mode is really there to be selected.
            //  2. BtTransmitterService does NOT remap: with a headset connected, logcat showed
            //     `BtTransmitterService.cc:445] ldac quality:3` and `...:0` for exactly the values
            //     this function had just logged sending. What we put on the wire is what the
            //     bounds check above sees.
            //
            // Together those say the old mapping was wrong at BOTH ends: index 0 "Auto" sent 0,
            // which is a FIXED tier (the highest — hence the stutter on a marginal link), and
            // index 3 "330" sent 3, which is out of range and was silently clamped to that same
            // fixed tier. Two different rows, one bitrate, and neither of them adaptive.
            //
            // 0/1/2 are ordered highest-to-lowest, matching LDAC's own EQMID (HQ 990, SQ 660,
            // MQ 330), which is also the order Sony's menu lists them in.
            static const unsigned LDAC_WIRE[4] = { 0xFFu, 0u, 1u, 2u }; // Auto, 990, 660, 330
            unsigned q = LDAC_WIRE[qi];
            typedef int (*fne)(void*, const unsigned*);
            ((fne)bt_slot(x, VIDX_SetLdacSoundQuality))(x, &q);
        }
        char m[128];
        // BOTH numbers, because they are different number spaces and the confusion between them
        // was the bug. `quality` is the UI row; `wire` is what the BT stack bounds-checks, and it
        // is the one to compare against logcat's `ldac quality:%d`.
        static const unsigned LDAC_WIRE_LOG[4] = { 0xFFu, 0u, 1u, 2u };
        std::snprintf(m, sizeof m,
                      "bt-codec: choice=%d ldac=%d aptxhd=%d aptx=%d quality=%d wire=0x%02x slot=%c "
                      "(0=sbc baseline; slot: a=aac h=aptxhd)",
                      ci, (int)ldac, (int)aptxhd, (int)aptx, qi,
                      ldac ? LDAC_WIRE_LOG[qi] : 0u, g_bt_slot ? g_bt_slot : '-');
        clog_(m);
        // What we asked for is a PREFERENCE; go and read what the link actually agreed on, without
        // waiting out the poll's throttle. This is the whole point of GetSoundStatus existing.
        g_bt_sound_poll_now = 1;
    } catch (...) {
        clog_("bt-codec: apply threw");
    }
}

// ── who is connected ────────────────────────────────────────────────────────────────────────
// `GetConnectInformation` takes TWO out-params, both by reference:
//
//     bool GetConnectInformation(pst::base::vector<uint8_t>& addr, pst::base::string& name)
//
// Recovered from the stub's prologue (arg1 lands in sl, arg2 in r8) plus what each is used for: r8
// goes to TransactionParam::GetStr, while sl is walked as {begin,end,cap} and grown a byte at a time
// by a Get(1) loop counted by a preceding Get(4) — a MAC being push_back'd. Two earlier attempts
// passed a SINGLE pointer and crashed at an IDENTICAL address both times; that identity was the
// clue, because a merely-wrong buffer moves and a missing argument does not.
//
// `pst::base::vector`/`string` are typedefs for the libc++ containers (the mangled forms exist
// nowhere in the vendor tree, and the marshaller's own PLT entry names std::__1::basic_string), and
// this file is compiled against the libc++ 3.9.0 headers matching the device runtime — so real
// containers go straight across. Verified on device: returns a 6-byte MAC and the device name.
// Did the last read actually yield a device? The link comes up in stages — the service logs
// `AVSRC status change to` 3, then 4, then 5 — and `GetBtStatus` reaches 3 at the FIRST of those,
// while `GetConnectInformation` only has an address to give near the last. So the read that fires on
// the route change can legitimately come back empty, and something has to ask again.
static bool g_bt_have_name = false;
// The CONNECTED peer's BD address, or empty. Needed because "is the thing I just tapped the thing
// I am already listening to?" cannot be answered from the name alone — two headphones can share a
// model name, and the name is what the sink chose to advertise, not an identity.
static std::vector<unsigned char> g_bt_connected_addr;

// The volume repair's memory of which sinks answer (see BT_VOLW_ANSWERS_PATH).
static std::string bt_volw_addr_hex() {
    std::string h;
    char b[3];
    for (unsigned char c : g_bt_connected_addr) { std::snprintf(b, sizeof b, "%02X", c); h += b; }
    return h;
}

static bool bt_volw_answered_before() {
    const std::string h = bt_volw_addr_hex();
    if (h.empty()) return false;
    char line[64];
    bool found = false;
    if (FILE* f = std::fopen(BT_VOLW_ANSWERS_PATH, "r")) {
        while (!found && std::fgets(line, sizeof line, f)) found = h == std::string(line, std::strcspn(line, "\n"));
        std::fclose(f);
    }
    return found;
}

static void bt_volw_note_answer() {
    if (g_bt_volw_marked) return;
    g_bt_volw_marked = true;
    if (bt_volw_answered_before() || g_bt_connected_addr.empty()) return;
    if (FILE* f = std::fopen(BT_VOLW_ANSWERS_PATH, "a")) {
        std::fprintf(f, "%s\n", bt_volw_addr_hex().c_str());
        std::fclose(f);
    }
}

// Auto-reconnect state. Declared here, beside the link state it reasons about, because the
// Disconnect path below runs before the reconnect logic further down. See bt_reconnect_tick.
static bool g_bt_user_disconnected = false;
// When to try next, and how long to wait after that. 0 = nothing scheduled.
static long long g_bt_reconnect_at = 0;
static int  g_bt_reconnect_wait_s = 0;
// Attempts made since this drop. Capped, so a sink that never answers stops costing paging.
static int  g_bt_reconnect_tries = 0;

// Was a peer linked at the last observation? -1 = nothing seen yet this boot, so the first read
// only seeds. Lives beside the address it summarises.
static int g_bt_link_last = -1;

static void refresh_bt_connected() {
    enum { VIDX_GetConnectInformation = 5 };
    bool drop = false;   // the link went away on this read: pause after the IPC, not inside it
    try {
        void* x = bt_xmit();
        if (!x) return;
        typedef int (*fn2)(void*, std::vector<unsigned char>*, std::string*);
        std::vector<unsigned char> addr;
        std::string name;
        ((fn2)bt_slot(x, VIDX_GetConnectInformation))(x, &addr, &name);
        // THE ADDRESS IS THE SIGNAL, NOT THE RETURN VALUE. Measured 2026-07-30 with a WH-1000XM4
        // connected and playing: `cinder-probe --btwho` reported
        //   GetBtStatus=3  AvSrc=5  Avrcp=2
        //   GetConnectInformation rc=0 addr=00:00:5E:00:53:01 name='WH-1000XM4'
        // — a filled address and name alongside a ZERO return. The client stub's int is a transaction
        // status (0 = OK), not the service method's `bool`. This code used to gate on
        // `rc && !addr.empty()`, so it threw away a perfectly good name on every real connection and
        // the Bluetooth screen stayed on "No device connected" while audio played.
        const std::vector<unsigned char> prev_addr = g_bt_connected_addr;
        cinder_set_bt_connected(!addr.empty() ? name.c_str() : "");
        g_bt_have_name = !addr.empty();
        g_bt_connected_addr = addr;

        // PAUSE ON DISCONNECT — the Bluetooth half of pause-on-unplug (see src/bt_edge.h).
        // Decided here rather than acted on here: a throw out of the pause would be caught by this
        // function's `catch (...)` and logged as "GetConnectInformation threw", which would send
        // the next reader looking at the wrong call entirely.
        drop = cinder_bt_should_pause(g_bt_link_last, addr.empty() ? 0 : 1, g_playing ? 1 : 0);
        if (g_bt_link_last < 0) {
            char m[96];
            std::snprintf(m, sizeof m, "bt: %s at startup",
                          addr.empty() ? "no device linked" : "a device is already linked");
            clog_(m);
        }
        g_bt_link_last = addr.empty() ? 0 : 1;

        // The negotiated codec is NOT read here. bt_poll_sound_status() already owns that call and
        // throttles it to 2 s with an event bypass; a second reader in this function meant two
        // synchronous IPC round trips for one fact, and two paths that could disagree about it.
        // A link coming up sets g_bt_sound_poll_now, so the throttle costs nothing here.
        // A peer we did not have last time is a NEW link, and the codec is negotiated during its
        // setup — so ask for a fresh read rather than waiting out the throttle.
        if (!addr.empty() && addr != prev_addr) g_bt_sound_poll_now = 1;
    } catch (...) {
        clog_("bt: GetConnectInformation threw");
        return;   // state unknown: never pause on a guess
    }

    if (drop) {
        // The log says which kind of drop it was, because they need different follow-ups: a user
        // disconnect is done, a link that fell over is what auto-reconnect exists for.
        clog_(g_bt_user_disconnected
                  ? "bt: disconnected by the user — pausing playback"
                  : "bt: link DROPPED (range, sink powered off, or stolen) — pausing playback");
        set_transport(false);
        run_guarded("bt: pause", 6, []() { cinder_audio_pause(); });
    }
}

// The user switched the radio off: forget the peer without asking the radio. For a second or so
// after SetRfOnOff(false) the service can still be mid-teardown, so a read there proves nothing;
// the switch is the evidence. Pauses like any other drop — audio that was going to the headphones
// must not carry on out of the jack.
static void bt_link_gone_by_switch() {
    if (!g_bt_have_name && g_bt_connected_addr.empty()) return;
    cinder_set_bt_connected("");
    g_bt_have_name = false;
    g_bt_connected_addr.clear();
    const bool drop = cinder_bt_should_pause(g_bt_link_last, 0, g_playing ? 1 : 0) != 0;
    g_bt_link_last = 0;
    if (drop) {
        clog_("bt: switched off by the user — pausing playback");
        set_transport(false);
        run_guarded("bt: pause", 6, []() { cinder_audio_pause(); });
    }
}

// Hang up on the current device, radio untouched. RequestDisconnection is slot 8 and takes no
// arguments (`virtual bool RequestDisconnection()` straight out of the library's own strings).
void apply_bt_disconnect() {
    enum { VIDX_RequestDisconnection = 8 };
    // The user said no. Park the auto-reconnect, or the link comes straight back and the button
    // looks broken.
    g_bt_user_disconnected = true;
    g_bt_target_addr.clear();   // a deliberate hang-up must not be re-dialled by the retry ladder
    g_bt_reconnect_at = 0;
    g_bt_reconnect_wait_s = 0;
    try {
        void* x = bt_xmit();
        if (!x) { clog_("bt: no transmitter client — cannot disconnect"); return; }
        typedef int (*fn0)(void*);
        int rc = ((fn0)bt_slot(x, VIDX_RequestDisconnection))(x);
        char m[96];
        std::snprintf(m, sizeof m, "bt: RequestDisconnection() rc=%d (radio stays on)", rc);
        clog_(m);
    } catch (...) { clog_("bt: RequestDisconnection threw"); }
    g_bt_peer_fast_until = now_ms() + BT_PEER_FAST_FOR_MS;
    refresh_bt_connected();
    refresh_bt_route();
}

// ── paired devices (the Devices screen) ──────────────────────────────────────────────────────
// `virtual bool GetPairedDeviceInfo(pst::base::vector<BtPairedDeviceInformation> &)` — slot 20 on
// BtCommonServiceClient. The element layout was recovered on device 2026-07-29 and then confirmed
// the hard way: the 10-char name arrived as a libc++ SSO string and the 14-char one as a heap
// string, and BOTH decoded through this one declaration, which is only possible if the container
// really is std::__1::string. `bytes/48` matched the typed count exactly for two real pairings.
struct BtPairedDeviceInformation {
    std::vector<unsigned char> addr;    // +0   BD address, 6 bytes, MSB first
    unsigned                   cod;     // +12  class of device
    std::vector<unsigned char> key;     // +16  link key (16 B)
    std::string                name;    // +28  friendly name
    unsigned char              f0, f1;  // +40  flags — 1,1 on both real pairings
    unsigned char              pad[6];  // +42 -> 48
};
// HOST SYNTAX CHECK: this is a fact about the DEVICE's 32-bit libc++ 3.9 layout (vector 12 B,
// string 12 B), so it cannot hold on a 64-bit libstdc++ host, where the same struct is 96 bytes.
// tools/host_syntax_check.sh defines CINDER_HOST_SYNTAX_ONLY to skip it; every real build — which
// is the only one whose answer means anything here — still asserts it.
#ifndef CINDER_HOST_SYNTAX_ONLY
static_assert(sizeof(BtPairedDeviceInformation) == 48, "paired-device stride is not 48");
#endif

// The BD addresses, in the SAME ORDER they were pushed into the UI. A row index is the only handle
// the UI ever holds, so this vector is the other half of that agreement: index in, address out.
static std::vector<std::vector<unsigned char>> g_bt_paired;

// ── AUTO-RECONNECT ──────────────────────────────────────────────────────────────────────────────
// Walk out of range and back and the link stayed down: nothing ever retried. The radio reconnects
// on a deliberate toggle (apply_bt_toggle) and when the sink itself initiates, but a link that
// DROPS — range, the headphones idling off, a competing host stealing them — left the player
// silently on the 3.5 mm jack until the user noticed and toggled Bluetooth off and on.
//
// THE FLAG IS THE WHOLE DESIGN. An auto-reconnect that ignores an explicit Disconnect is worse than
// none: the button would appear broken, because the link would come straight back. So a user
// disconnect (the Bluetooth screen's Disconnect, or a second NFC tap on the connected device) parks
// the retry until the user asks for a link again — a toggle, a Devices row, a tap, or a pairing.
// First wait after noticing a drop, and the ceiling. A failed attempt is not free — it occupies the
// radio and the MTK stack is the single most expensive thing on this device when it is busy (~13.5%
// of a core with a link up) — so this backs off hard rather than hammering. The cap is generous
// because the common case is the headphones being switched off deliberately, where the right
// behaviour is to cost nothing until they come back.
#define BT_RECONNECT_FIRST_S 10
#define BT_RECONNECT_MAX_S   300
// …and how many attempts before the ladder stops paging altogether. With the doubling above that
// is 10+20+40+80+160 s and then 300 s apiece — about 35 minutes of trying, which covers "I walked
// out of range and came back" without turning "the headphones are in a drawer" into a page every
// five minutes forever. Connect-wait stays armed after this, so an incoming link still lands.
#define BT_RECONNECT_MAX_TRIES 12
// Zero-arg attempts tolerated before naming a device instead. A REJECTED call is set straight to
// this — rejection is decisive and a second one would learn nothing.
#define BT_ZEROARG_GIVEUP 2

// ── The radio's OWN reconnect, which this app must NEVER arm ────────────────────────────────────
//
// `BtTransmitterService` slot 27, `SetConnectRetryMode(const bool&, const uint32_t&, const
// uint32_t&)`, arms the service's own `ConnectRetryWorkThread`. Cinder armed it on every drop from
// 2026-08-19 until 2026-08-26. **That was the "connecting is hit and more often miss" bug**, and it
// is not a subtle one: while the mode is armed, the transmitter REFUSES every connect we ask for.
//
// Measured on device 2026-08-26 — same address, minutes apart, HCI snoop running throughout
// (`--btlink hci on`, decoded with analysis/tools/btsnoop_decode.py):
//
//   retry OFF -> RequestConnection(00:00:5E:00:53:03) rc=1   CMD Create Connection -> 00:00:5E:…:03
//   retry ON  -> RequestConnection(00:00:5E:00:53:03) rc=0   nothing on the air at all
//   retry OFF -> RequestLastDeviceConnection()        rc=1   LINK IN 1.53 s
//
// **rc is accept/reject here, 1 = accepted** — the `Pairing` convention, not the
// transaction-status-0 convention `GetConnectInformation` taught. A rejected connect is otherwise
// completely silent, which is why this survived so long.
//
// And what the armed mode does instead is not a substitute: it pages `paired[0]` and nothing else,
// on a 25 s cycle (5 s page + 20 s gap — the earlier `interval + 10` reading came from too short a
// capture). Ask for any other paired device and the request cannot reach the air.
//
// The app's own log, captured while the user tapped a Devices row three times:
//
//   1417.857 bt-paired: row 0: RequestConnection rc=0        <- rejected
//   1418.575 bt: SetConnectRetryMode(true, 5, 20) rc=0
//   1420.631 bt-paired: row 0: RequestConnection rc=0        <- rejected
//   1421.592 bt: SetConnectRetryMode(true, 5, 20) rc=0
//   1421.770 bt-paired: row 0: RequestConnection rc=0        <- rejected
//
// Each tap re-armed the ladder, which re-armed the jam. The tick disarmed the mode only once a link
// existed — exactly when it was no longer needed.
//
// SO THIS FUNCTION EXISTS ONLY TO TURN THE MODE OFF. The mode is sticky and outlives the process
// (proved by setting it from cinder-probe and reading it back from a second run), so a Cinder that
// went away with it armed — or a probe session, or the version of this file before 2026-08-26 —
// comes back to a radio that will reject everything. Reconciling it off is the whole job. There is
// deliberately no live `true` call site; the `on` parameter survives so the reconcile below can
// still describe what it found, and so re-arming stays one edit away if a future capture ever shows
// a configuration where it does not jam.
//
// The other half of Sony's mechanism, `RequestStartConnectWait()` (slot 10), is kept and used: it
// makes the transmitter accept a headphone's own power-on page, it blocks nothing, and it is the
// one path that costs no paging at all.
#define BT_SVC_RETRY_INTERVAL_S 5u
#define BT_SVC_RETRY_COUNT      20u

// The service SILENTLY REJECTS a count below 5. Measured on device 2026-08-19, from a cleared mode
// each time: 1, 3 and 4 give rc=0 with GetConnectRetryMode staying 0 and not one page on the air;
// 5, 7, 10 and 20 give rc=1, flip it to 1, and page. The floor is on the count alone — (10, 7) is
// accepted — so it is not "count must cover the interval". Kept accurate for the disarm call, which
// passes the same numbers.
static_assert(BT_SVC_RETRY_COUNT >= 5, "SetConnectRetryMode silently ignores a count below 5");

static bool g_bt_svc_retry_on    = false;
static bool g_bt_svc_retry_known = false;   // has the cache been reconciled with the service yet?
static bool g_bt_connect_wait_on = false;

// Reconcile the service-side retry mode — in practice, turn it OFF. See the block above for why
// arming it is never right: it rejects every connect this app makes.
//
// The mode is SERVICE state, and it is STICKY — it outlives this process (proved by setting it from
// cinder-probe and reading it back from a second run). A Cinder that went away with the retry armed
// therefore comes back to a radio that will reject everything while this cache says "off", and the
// early-return below would never disarm it. So reconcile once on first use, and log loudly when the
// answer is "someone left it armed": that is a jammed radio, not a tidy-up.
static void bt_service_retry(bool on, bool force) {
    enum { VIDX_SetConnectRetryMode = 27, VIDX_GetConnectRetryMode = 28 };
    if (!g_bt_svc_retry_known) {
        try {
            void* xg = bt_xmit();
            if (xg) {
                typedef int (*fng)(void*);
                g_bt_svc_retry_on = ((fng)bt_slot(xg, VIDX_GetConnectRetryMode))(xg) != 0;
                g_bt_svc_retry_known = true;
                if (g_bt_svc_retry_on)
                    clog_("bt: the service retry mode was ALREADY ARMED at startup (a probe, or a "
                          "Cinder before 2026-08-26) — every connect would be rejected until it is "
                          "cleared. Clearing it.");
            }
        } catch (...) { clog_("bt: GetConnectRetryMode threw"); }
    }
    if (on == g_bt_svc_retry_on && !force) return;
    try {
        void* x = bt_xmit();
        if (!x) return;
        typedef int (*fnr)(void*, const bool*, const unsigned*, const unsigned*);
        const bool     b  = on;
        const unsigned iv = BT_SVC_RETRY_INTERVAL_S, cnt = BT_SVC_RETRY_COUNT;
        int rc = ((fnr)bt_slot(x, VIDX_SetConnectRetryMode))(x, &b, &iv, &cnt);
        g_bt_svc_retry_on = on;
        char m[128];
        std::snprintf(m, sizeof m, "bt: SetConnectRetryMode(%s, %u, %u) rc=%d",
                      on ? "true" : "false", iv, cnt, rc);
        clog_(m);
    } catch (...) { clog_("bt: SetConnectRetryMode threw"); }
}

// Accept an INCOMING connection (headphones switched on next to the player). Held open whenever the
// radio is up and nothing is linked; closed once a link exists, so a second device cannot walk in
// behind the one that is playing.
//
// NOTE what the HCI trace says this is NOT: the controller already sits at `Write Scan Enable 0x02`
// (page scan on, inquiry scan off) between connection attempts, so the baseband is connectable with
// or without this call. Whatever it changes is above the baseband — the A2DP/AVRCP accept path —
// and it is cheap, so it is called for the state it does own rather than for a scan-enable it does
// not. If a future capture shows it emitting no HCI at all AND no link ever arrives through it,
// delete it rather than leaving a call whose only effect is a log line.
static void bt_connect_wait(bool on) {
    enum { VIDX_RequestStartConnectWait = 10, VIDX_RequestStopConnectWait = 11 };
    // THE FIRST CALL OF A PROCESS ALWAYS TRANSMITS. `g_bt_connect_wait_on` starts false, which is a
    // GUESS about state that lives in the service, not in us — and `bt_service_retry` right above
    // documents why that guess is unsafe: its mode is sticky and outlives this process, proven by
    // setting it from cinder-probe and reading it back from a second run. Connect-wait is the same
    // kind of state with no getter to reconcile against, so a Cinder that went away (or was
    // respawned by the launcher's crash supervisor) with the service still in connect-wait would
    // early-return on the first `bt_connect_wait(false)` and leave it armed for good — a second
    // device able to walk in behind the one that is playing, which is the whole thing this call
    // exists to prevent. One extra IPC per boot is the honest price of not guessing.
    static bool known = false;
    if (known && on == g_bt_connect_wait_on) return;
    known = true;
    try {
        void* x = bt_xmit();
        if (!x) return;
        typedef int (*fn0)(void*);
        int rc = ((fn0)bt_slot(x, on ? VIDX_RequestStartConnectWait : VIDX_RequestStopConnectWait))(x);
        g_bt_connect_wait_on = on;
        char m[96];
        std::snprintf(m, sizeof m, "bt: Request%sConnectWait() rc=%d", on ? "Start" : "Stop", rc);
        clog_(m);
    } catch (...) { clog_("bt: connect-wait call threw"); }
}

// The A2DP source's own connection state machine — BtTransmitter slot 3,
// `GetAvSrcConnectionStatus()`, zero-arg, returns int. The probe has read it since 2026-07-30; the
// shell never did. MEASURED on device 2026-08-26, against a radio in each state:
//
//   0  radio down
//   1  disconnected (what a deliberate `--btlink drop` leaves behind)
//   2  idle — up, nothing in flight, nothing linked
//   3  CONNECTING — a page is on the air
//   4  connected, still setting up
//   5  linked
//
// Used for exactly one thing: "is the radio already trying?". NOT for the route — 4/5 arrive before
// `GetConnectInformation` has an address, and the address is the link (see refresh_bt_route). One
// value used for one question is what keeps this from becoming the next GetBtStatus.
#define BT_AVSRC_CONNECTING 3
static int bt_avsrc_status() {
    enum { VIDX_GetAvSrcConnectionStatus = 3 };
    try {
        void* x = bt_xmit();
        if (!x) return -1;
        typedef int (*fn0)(void*);
        return ((fn0)bt_slot(x, VIDX_GetAvSrcConnectionStatus))(x);
    } catch (...) { return -1; }
}

// How long the ladder will stand aside for an attempt that is already in flight before asking
// anyway. Bounded so a status wedged at 3 cannot silence the ladder for good — the same rule the
// rest of this file applies to any service state it cannot verify. A TIME rather than a count of
// skips (it was 6 skips at 5 s apiece): the ladder now looks every second while a user is waiting,
// and a count would have made the same wedge five times shorter for exactly that case.
#define BT_AVSRC_MAX_BUSY_MS 30000
// How soon the ladder looks again after a Devices tap it could not act on.
#define BT_RECONNECT_SOON_S 2

// A TAP THE RADIO CANNOT TAKE IS HANDED TO THE LADDER, NOT DROPPED. Measured 2026-09-15 on the
// device, 24 taps on the headphones' row in 21 s:
//
//   377.557 bt-paired: row 1: RequestConnection rc=0 (REJECTED — nothing will reach the air …)
//     … 22 more like it …
//   394.696 bt-paired: row 1: RequestConnection rc=1 (accepted)
//   401.904 bt-vol: rocker now drives BLUETOOTH (GetBtStatus=3, peer named)   <- 7.2 s later
//
// rc=0 there is the busy refusal the ladder already stands aside for (see bt_reconnect_tick): a page
// was on the air, first the ladder's own earlier attempt and then the one tap that got through. The
// Devices-row path never asked, so each tap requested into the page, was refused, and nothing kept
// the device the user wanted — while every tap also re-armed the ladder and pushed its next look ten
// seconds out. The UI's spinner vanished with the list refresh each tap triggers, so nothing on
// screen said a connect was under way either; hence 24 taps.
//
// Now a tap during a page, or one refused for any other reason, makes that device the ladder's
// target, and the ladder looks every second until the radio is free and then asks for it.
static bool g_bt_user_pending = false;

// ── THE USER GOES FIRST ─────────────────────────────────────────────────────────────────────────
// A page for headphones that are switched off holds the radio for 42 s, and meanwhile the service
// refuses every connect and every pairing. MEASURED 2026-12-30 on an NW-ZX300, one pair of headphones
// paired and off, another being set up: Pairing came back with result byte 0 for 23 s, until the page
// ended; the ladder paged again 2 s after the pairing, and a Connect tapped 21 s into that waited 63 s
// more. So a tap ENDS a page for another device instead of waiting for it.
//
// Slot 9, zero-arg: the call BT Receiver mode makes for the same reason (rx_release_player, checklist
// 21.9). The source still reads CONNECTING until the page is really down, so nothing is asked for
// here; the ladder, or bt_pair_tick, asks once the radio is free. If it stays busy — in that log it was
// for the length of two pages after one request, and why is not known — the cancel is sent again, a few
// times only: after that the wait is what it was before.
//
// MEASURED the same day on that player: a Connect tapped 9 s into a page for the switched-off pair was
// asked for 0.5 s after one cancel, and linked 3 s later. A pairing, an NFC tap, a page that will not
// end, and any other model are DEVICE-UNVERIFIED (checklist 21.11).
#define BT_PAGE_CANCEL_TRIES    3
#define BT_PAGE_CANCEL_EVERY_MS 3000
static int g_bt_cancels = 0;              // sent for the user's last tap
static long long g_bt_cancel_next = 0;

static void bt_cancel_page(const char* who) {
    enum { VIDX_RequestCancelConnection = 9 };
    try {
        void* x = bt_xmit();
        if (!x) return;
        typedef int (*fn0)(void*);
        const int rc = ((fn0)bt_slot(x, VIDX_RequestCancelConnection))(x);
        char m[128];
        std::snprintf(m, sizeof m, "%s: RequestCancelConnection rc=%d (any headphone page)", who, rc);
        clog_(m);
    } catch (...) { clog_("bt: RequestCancelConnection threw"); }
}

// The user wants the radio for something else than this page. `first` = this is their tap, not the
// look that follows it.
static void bt_end_page(const char* who, bool first) {
    const long long now = now_ms();
    if (first) { g_bt_cancels = 0; g_bt_cancel_next = 0; }
    if (g_bt_cancels >= BT_PAGE_CANCEL_TRIES || now < g_bt_cancel_next) return;
    g_bt_cancels++;
    g_bt_cancel_next = now + BT_PAGE_CANCEL_EVERY_MS;
    bt_cancel_page(who);
}

// Is the page on the air for `addr`? Then it finds the device as soon as that is switched on, and
// ending it would only start over. The zero-arg connect does not say whom it pages, so its page
// counts as `addr`'s only when nothing else is paired.
static bool bt_page_is_for(const std::vector<unsigned char>& addr) {
    if (!g_bt_page_addr.empty()) return g_bt_page_addr == addr;
    return g_bt_paired.size() == 1 && g_bt_paired[0] == addr;
}

// The ladder pages nobody until then: a pairing the user started needs the radio, and so does what
// comes right after it, a Connect or the headphones' own. A connect the user is waiting for goes ahead.
#define BT_PAIR_HOLD_S 30
static long long g_bt_ladder_hold_until = 0;

// Called wherever the user asks for a link, so the retry stops being parked.
static void bt_reconnect_rearm() {
    g_bt_user_disconnected = false;
    g_bt_reconnect_at = 0;
    g_bt_reconnect_wait_s = 0;
    g_bt_reconnect_tries = 0;   // a user gesture buys a fresh set of attempts
    g_bt_user_pending = false;  // …and replaces whatever an earlier gesture was still waiting on
}

// The ladder takes over a connect the user asked for and the radio refused. It sets up what the
// ladder's own first notice of a drop would (retry mode off; connect-wait on, but not while a link is
// up, which would let a second device walk in), aims at `addr`, and schedules a look soon.
static void bt_connect_when_free(const std::vector<unsigned char>& addr) {
    g_bt_target_addr = addr;
    bt_service_retry(false, false);
    if (!g_bt_have_name) bt_connect_wait(true);
    g_bt_reconnect_wait_s = BT_RECONNECT_SOON_S;
    g_bt_reconnect_at = now_ms() + BT_RECONNECT_SOON_S * 1000L;
    g_bt_reconnect_tries = 0;
    g_bt_user_pending = true;
}

// Per frame while a volume step waits for its answer.
static void bt_volw_repair(void* x);
static void bt_volw_tick() {
    enum { VIDX_GetAvrcpConnectionStatus = 4 };
    const int r = cinder_bt_volw_tick(&g_bt_volw, now_ms());
    if (r == CINDER_BT_VOLW_NOTHING || !cinder_get_bt_route()) return;   // gone: nothing to repair
    void* x = bt_xmit();
    if (!x) return;
    typedef int (*fn0)(void*);
    // Evidence for the next time this happens: healthy reads AvSrc=5 Avrcp=2.
    char m[128];
    std::snprintf(m, sizeof m, "bt-vol: a step got no answer from the sink (%d in a row; AvSrc=%d Avrcp=%d)",
                  g_bt_volw.misses, bt_avsrc_status(), ((fn0)bt_slot(x, VIDX_GetAvrcpConnectionStatus))(x));
    clog_(m);
    if (r != CINDER_BT_VOLW_REPAIR || g_bt_volw_repaired || !bt_volw_answered_before()) return;
    bt_volw_repair(x);
}

// The hang-up and redial that brings AVRCP back (once per boot; the ladder redials).
static void bt_volw_repair(void* x) {
    enum { VIDX_RequestDisconnection = 8 };
    typedef int (*fn0)(void*);
    char m[96];
    g_bt_volw_repaired = true;
    g_bt_volw_redial = true;
    // The hang-up pauses playback like any drop; the connect edge plays it again.
    g_bt_volw_resume_until = g_playing ? now_ms() + 60000 : 0;
    clog_("bt-vol: volume is not reaching the headphones — reconnecting them (once this boot)");
    cinder_toast_key("Reconnecting headphones to restore volume");
    // Not apply_bt_disconnect: that is the USER hanging up, and parks the ladder this needs.
    std::snprintf(m, sizeof m, "bt-vol: RequestDisconnection() rc=%d", ((fn0)bt_slot(x, VIDX_RequestDisconnection))(x));
    clog_(m);
    g_bt_peer_fast_until = now_ms() + BT_PEER_FAST_FOR_MS;
}

// A link that came up with audio but without AVRCP (volume) — seen 2026-11-18 after the player
// redialled the headphones: AvSrc=5 Avrcp=1 for minutes. 15 s after each connect, read it once; the
// AVRCP watcher in Sony's Bluetooth service (cinder-btwatch.c, with `preload`) acts at 3 s, so still
// down here means nothing else will fix it: repair now, before anyone presses volume.
// docs/PLAN_hardware_first.md, Phase 0.
static long long g_bt_avrcp_check_at = 0;   // set on the connect edge; 0 = nothing to check
static void bt_avrcp_check_tick() {
    if (!g_bt_avrcp_check_at || now_ms() < g_bt_avrcp_check_at) return;
    g_bt_avrcp_check_at = 0;
    void* x = cinder_get_bt_route() ? bt_xmit() : nullptr;
    if (!x) return;
    enum { VIDX_GetAvrcpConnectionStatus = 4 };
    typedef int (*fn0)(void*);
    const int av = bt_avsrc_status(), rc = ((fn0)bt_slot(x, VIDX_GetAvrcpConnectionStatus))(x);
    char m[128];
    std::snprintf(m, sizeof m, "bt-vol: 15 s after connecting AvSrc=%d Avrcp=%d%s", av, rc,
                  av == 5 && rc == 1 ? " — volume has no channel" : "");
    clog_(m);
    if (av == 5 && rc == 1 && !g_bt_volw_repaired) bt_volw_repair(x);
}

// Runs from the 1 Hz housekeeping. Cheap: the common paths are two boolean tests.
static void bt_reconnect_tick() {
    if (g_rx_active) return;   // the radio is a receiver right now; headphones wait
    if (!cinder_get_bt_on() || g_bt_user_disconnected) {
        // A deliberate hang-up (or a radio the user switched off) must not leave the player
        // connectable, or the headphones simply walk back in and the Disconnect button reads as
        // broken.
        bt_connect_wait(false);
        bt_service_retry(false, false);
        g_bt_user_pending = false;
        return;
    }
    if (g_bt_have_name) {                     // connected — reset so the next drop starts fresh
        bt_connect_wait(false);               // one link at a time; a second device can wait
        bt_service_retry(false, false);       // nothing to retry while it is up
        g_bt_target_addr.clear();             // reached it; a later drop retries the ordinary way
        g_bt_zeroarg_fails = 0;
        g_bt_reconnect_tries = 0;
        g_bt_user_pending = false;
        if (g_bt_reconnect_wait_s) {
            clog_("bt-reconnect: link is up again — ladder disarmed");
            g_bt_reconnect_at = 0;
            g_bt_reconnect_wait_s = 0;
        }
        return;
    }
    // Nothing to reconnect TO is not a failure; it is a device that has never been paired.
    if (g_bt_paired.empty()) return;
    // The radio itself has to be up. If it is not, apply_bt_toggle owns that, not us.
    if (!g_bt_radio_seen_up) return;

    const long long now = now_ms();
    if (g_bt_reconnect_at == 0) {             // first notice of the drop
        // The service's own retry mode is NOT armed here. It jams us — see bt_service_retry.
        // Disarm it instead, so the connects below can actually reach the air, and take the one
        // half of Sony's mechanism that costs nothing and blocks nothing: connect-wait, which lets
        // a headphone's own power-on page land without us paging at all.
        bt_service_retry(false, false);
        bt_connect_wait(true);
        // A volume repair hung up on purpose and wants the same headphones straight back.
        g_bt_reconnect_wait_s = g_bt_volw_redial ? BT_RECONNECT_SOON_S : BT_RECONNECT_FIRST_S;
        g_bt_volw_redial = false;
        g_bt_reconnect_at = now + (long)g_bt_reconnect_wait_s * 1000;
        g_bt_reconnect_tries = 0;
        char m[128];
        std::snprintf(m, sizeof m, "bt-reconnect: link is down — connectable, first attempt in %ds",
                      g_bt_reconnect_wait_s);
        clog_(m);
        return;
    }
    if (now < g_bt_reconnect_at) return;
    if (now < g_bt_ladder_hold_until && !g_bt_user_pending) return;   // a pairing has the radio
    // GIVE UP EVENTUALLY. Every attempt pages, and paging is the most expensive thing this radio
    // does (~13.5% of a core). Headphones left in a drawer used to cost one page every 5 minutes
    // for the life of the battery, because the ladder capped its INTERVAL and never its count.
    // Stopping does not make the player unreachable: connect-wait stays armed, so switching the
    // headphones on still lands a link, and any user gesture re-arms the whole ladder.
    if (g_bt_reconnect_tries >= BT_RECONNECT_MAX_TRIES) {
        if (g_bt_reconnect_tries == BT_RECONNECT_MAX_TRIES) {
            g_bt_reconnect_tries++;           // log the hand-over exactly once
            clog_("bt-reconnect: nothing answered — no longer paging. Still connectable, so "
                  "switching the headphones on will connect them.");
        }
        return;
    }

    // DON'T ASK WHILE THE RADIO IS ALREADY ASKING. A connect request issued while a page is on the
    // air comes back rc=0 — measured on the new build:
    //
    //   25.220 bt-reconnect: RequestLastDeviceConnection rc=1 — next retry in 20s
    //   45.317 bt-reconnect: RequestLastDeviceConnection rc=0 — next retry in 40s
    //
    // …with the first attempt still paging. That refusal means "busy", not "wrong device", and
    // without this the ladder both wastes the attempt and mis-reads it: `g_bt_zeroarg_fails` treats
    // any non-1 as decisive and jumps to naming a device, on evidence that says nothing about which
    // device is right. Standing aside costs one scalar IPC and keeps the two refusals apart.
    {
        static long long avsrc_busy_since = 0;
        const int avsrc = bt_avsrc_status();
        if (avsrc == BT_AVSRC_CONNECTING) {
            if (avsrc_busy_since == 0) avsrc_busy_since = now;
            if (now - avsrc_busy_since < BT_AVSRC_MAX_BUSY_MS) {
                // A page for a device that is switched off runs 42 s. Look again in 5, or in 1 while a
                // user is waiting on a tap, so the device they asked for is asked for the moment the
                // radio is free — and it is theirs, so a page for another device does not get to finish.
                if (g_bt_user_pending && !bt_page_is_for(g_bt_target_addr))
                    bt_end_page("bt-reconnect", false);
                g_bt_reconnect_at = now + (g_bt_user_pending ? 1000 : 5000);
                return;
            }
            clog_("bt-reconnect: AvSrc has said 'connecting' for 30 s without a link — asking anyway");
        }
        avsrc_busy_since = 0;
    }
    g_bt_reconnect_tries++;

    // WHICH device to ask for. The zero-arg form lets the service look up the last device itself,
    // which is what Sony's own reconnect does and needs no guess about which of several paired
    // devices the user meant. Measured 2026-08-26 with the retry mode disarmed: rc=1 and a link in
    // **1.53 s**. It is the right first choice.
    //
    // An earlier round of this code believed the service held no last-device record, because the
    // zero-arg call returned 0 and produced nothing forever. That was this function arming the
    // retry mode a second earlier — see bt_service_retry. The record was fine all along.
    enum { VIDX_RequestLastDeviceConnection = 7 };
    // The retry mode is sticky and survives this process, so a stale armed one would silently
    // reject everything below. This early-returns once the cache knows it is off.
    bt_service_retry(false, false);
    int rc = -1;
    // Fall back to naming a device only when the zero-arg form is REJECTED. rc is accept/reject
    // here (1 = accepted, the `Pairing` convention), so a rejection is decisive and there is no
    // reason to spend a second attempt on it. An ACCEPTED call that produced no link is a
    // different thing — usually headphones that are switched off — and naming a device would not
    // help, so that only counts once. paired[0] IS most recent: measured across a pairing,
    // [CMF, WONDERBOOM] became [XM4, CMF, WONDERBOOM].
    if (g_bt_target_addr.empty() && g_bt_zeroarg_fails >= BT_ZEROARG_GIVEUP && !g_bt_paired.empty()) {
        g_bt_target_addr = g_bt_paired[0];
        clog_("bt-reconnect: the zero-arg connect is getting nowhere — aiming at the most "
              "recently paired device instead.");
    }
    if (!g_bt_target_addr.empty()) {
        rc = bt_request_connection(g_bt_target_addr, "bt-reconnect: retry");
    } else {
        apply_bt_codec();   // A2DP negotiates during setup, so the preference must precede the link
        try {
            void* x = bt_xmit();
            if (x) {
                typedef int (*fn0)(void*);
                rc = ((fn0)bt_slot(x, VIDX_RequestLastDeviceConnection))(x);
            }
        } catch (...) { clog_("bt-reconnect: RequestLastDeviceConnection threw"); }
        if (rc != 1) g_bt_zeroarg_fails = BT_ZEROARG_GIVEUP;   // rejected: decisive
        else         { g_bt_zeroarg_fails++; g_bt_page_addr.clear(); }
    }
    if (rc == 1) g_bt_user_pending = false;   // on the air now; the ordinary backoff takes over

    if (g_bt_reconnect_wait_s < BT_RECONNECT_MAX_S) {
        g_bt_reconnect_wait_s *= 2;
        if (g_bt_reconnect_wait_s > BT_RECONNECT_MAX_S) g_bt_reconnect_wait_s = BT_RECONNECT_MAX_S;
    }
    g_bt_reconnect_at = now + (long)g_bt_reconnect_wait_s * 1000;
    char m[160];
    // Name the call that actually ran. This line said RequestLastDeviceConnection unconditionally,
    // which after the fallback above was simply untrue and made the log read as if the zero-arg
    // form were still being used when it had been abandoned two retries earlier.
    std::snprintf(m, sizeof m, "bt-reconnect: %s rc=%d — next retry in %ds",
                  g_bt_target_addr.empty() ? "RequestLastDeviceConnection" : "RequestConnection(target)",
                  rc, g_bt_reconnect_wait_s);
    clog_(m);
}


static void* bt_common() {
    if (!g_bt_common) g_bt_common = _ZN3pst8services28BtCommonServiceClientFactory14CreateInstanceEv();
    return g_bt_common;
}


// A short, honest descriptor from the class-of-device word. Only the major class is trusted plus the
// handful of audio minor classes that are unambiguous — a wrong-but-specific label ("Speaker" on a
// pair of headphones) is worse than none, and an empty string simply draws nothing.
static const char* bt_kind_from_cod(unsigned cod) {
    unsigned major = (cod >> 8) & 0x1F;
    unsigned minor = (cod >> 2) & 0x3F;
    if (major == 4) {                       // Audio / Video
        switch (minor) {
            case 1: case 2: return "Headset";
            case 5:         return "Speaker";
            case 6:         return "Headphones";
            case 7:         return "Portable audio";
            case 8:         return "Car audio";
            case 0x0A:      return "Hi-Fi audio";
            default:        return "Audio device";
        }
    }
    if (major == 2) return "Phone";
    if (major == 1) return "Computer";
    return "";
}

// Read the radio's pairing table and push it into the UI. Run ONLY via run_guarded.
void refresh_bt_paired() {
    enum { VIDX_GetPairedDeviceInfo = 20, VIDX_GetConnectInformation = 5 };
    std::vector<BtPairedDeviceInformation> list;
    // Which one is live, so the row can say CONNECTED instead of offering to connect it again.
    std::vector<unsigned char> live;
    try {
        void* x = bt_xmit();
        if (x) {
            typedef int (*fn2)(void*, std::vector<unsigned char>*, std::string*);
            std::string nm;
            // Same rule as refresh_bt_connected: the filled address decides, not the return value,
            // which is 0 even on a live link. Clearing `live` on a zero return marked NOTHING as
            // connected in this list, every time.
            ((fn2)bt_slot(x, VIDX_GetConnectInformation))(x, &live, &nm);
        }
    } catch (...) { clog_("bt-paired: GetConnectInformation threw"); live.clear(); }

    try {
        void* c = bt_common();
        if (!c) { clog_("bt-paired: no BtCommonServiceClient — list stays empty"); return; }
        typedef int (*fnv)(void*, std::vector<BtPairedDeviceInformation>*);
        int rc = ((fnv)bt_slot(c, VIDX_GetPairedDeviceInfo))(c, &list);
        // THE FILLED CONTAINER DECIDES, not the return value — the same rule
        // `refresh_bt_connected` had to learn when `GetConnectInformation` came back 0 with a live
        // address. This one does return the service's bool today (measured: a populated list comes
        // with a non-zero rc), so the `!rc` test still means something and is kept. But it is the
        // last place in the file that trusts an rc, and the cost of it being wrong is severe and
        // silent: an empty `g_bt_paired` makes `bt_reconnect_tick` return at its `empty()` check,
        // so Bluetooth stops reconnecting for the session with one log line to show for it.
        if (!rc && list.empty()) { clog_("bt-paired: GetPairedDeviceInfo gave nothing"); return; }
    } catch (...) {
        clog_("bt-paired: GetPairedDeviceInfo threw — list left as it was");
        return;
    }

    // Only replace what is on screen once the read succeeded: a failed poll must not blank the list
    // the user is looking at, because the FORGET rows are the only way out of a bad pairing.
    g_bt_paired.clear();
    cinder_bt_paired_clear();
    for (size_t i = 0; i < list.size(); i++) {
        const BtPairedDeviceInformation& d = list[i];
        bool connected = !live.empty() && d.addr == live;
        cinder_bt_paired_add(d.name.c_str(), bt_kind_from_cod(d.cod), connected ? 1 : 0);
        g_bt_paired.push_back(d.addr);
    }
    char m[96];
    std::snprintf(m, sizeof m, "bt-paired: %u device(s)%s", (unsigned)list.size(),
                  live.empty() ? "" : ", one connected");
    clog_(m);
}

// ── Bluetooth listener: scan results ─────────────────────────────────────────────────────────────
// Recovered + PROVEN on device 2026-07-30 (analysis/G_bt_nfc/RE_findings.md round b, and
// `cinder-probe --btscan`). Three facts this code depends on, each measured rather than assumed:
//
//   * We do NOT implement `IBinderObject`. `AddListener` (client vtable slot 30) allocates the binder
//     proxy itself and stores a RAW pointer to our object, so a plain C++ class is the whole listener.
//     Because the pointer is raw and unowned, the listener MUST have static storage duration — see
//     `g_bt_listener` below. A stack or heap listener would be a use-after-free on the next
//     notification.
//   * `AddListener(listener, name)` returns **0 on success** (1 = bad argument, 4 = no service). It
//     does not return an id, which is why unregistering takes the LISTENER POINTER as its `unsigned`
//     handle — verified with a negative control: an identical stimulus fired callbacks while
//     registered and was silent after `RemoveListener`.
//   * The `name` argument is a `NotifyListeners` FILTER KEY, not a label. `""` works; a wrong key
//     would give a listener that never fires while looking perfectly healthy.
//
// Everything here runs on the framework looper, NOT the render thread. So the callbacks only append to
// a mutex-guarded list and set a flag; the main loop is what pushes anything into the UI.
struct BtFound {
    std::vector<unsigned char> addr;
    unsigned                   cod;
    std::string                name;
};
static pthread_mutex_t g_bt_found_mx = PTHREAD_MUTEX_INITIALIZER;
static std::vector<BtFound> g_bt_found;                 // guarded by g_bt_found_mx
static volatile sig_atomic_t g_bt_found_dirty  = 0;
static volatile sig_atomic_t g_bt_pairing_done = 0;
// The result byte OnNotifyPairingComplete carries. -1 = nothing seen yet. Recorded, not yet acted
// on — see the callback for why the polarity has to be measured before it can gate anything.
static volatile sig_atomic_t g_bt_pairing_result = -1;
// The radio says its connection state moved. Set from the listener, drained by the render loop,
// which then re-reads the route on the NEXT FRAME instead of waiting out the 3 s poll.
//
// This is why Sony connects visibly faster than Cinder did. The link itself is the MTK stack's and
// takes exactly as long either way — what differed is how long we took to NOTICE. Cinder learned
// about a connection only from `refresh_bt_route`'s `GetBtStatus` poll, which runs every 3 s (and
// every 15 s while the radio reads down), so on average ~1.5 s and at worst 3 s of doing nothing
// before the route flipped — and everything that hangs off the connect edge (the device name, the
// volume re-assert, the codec apply, the EQ chain) queues up behind that. Stock is event-driven.
//
// Polling faster is the wrong fix: each poll is a synchronous IPC round trip on the render thread.
// The listener costs nothing until something happens.
static volatile sig_atomic_t g_bt_state_dirty  = 0;
// The addresses actually PUSHED to the UI, in UI row order — see flush_bt_found for why this is not
// the same list as g_bt_found. Main-loop thread only, so it needs no lock.
static std::vector<std::vector<unsigned char>> g_bt_found_ui;
// A pairing we asked for, and the re-read schedule that waits for the radio to admit it happened.
// `OnNotifyPairingComplete` fires BEFORE the link key is visible to GetPairedDeviceInfo (measured
// 2026-07-30: the read right after the callback still returned the old count), so one immediate
// refresh is not enough — the device only appeared when the user tapped PAIR a second time.
static std::vector<unsigned char> g_bt_pairing_addr;
// A pairing prompt the radio is waiting on. Recovered by hand 2026-07-30 (round e): these three
// callbacks carry real arguments, so unlike the placeholder versions this code DOES dereference them —
// which is only safe because each signature was read off the handler that builds the stack objects.
//   slot 3  OnNotifyNumericComparison(const vector<uint8_t>&, const uint32_t&, const uint32_t&, const string&)
//   slot 5  OnNotifyPasskey(const vector<uint8_t>&, const uint32_t&, const string&)
//   slot 14 OnNotifySspRequest(const vector<uint8_t>&, const string&, const uint32_t&, const uint32_t&, const uint32_t&)
//
// SSPVARIANT IS SETTLED (2026-08-11): the service's own range check says so. In
// `FireOnNotifySspRequest` (libBtCommonService.so @0x86f4) the incoming variant is tested
// `if (v > 3) log "NotifySspRequest : SspVariant value out of range!!"` and otherwise passed through
// a 4-entry `tbb` jump table that maps 0->0, 1->1, 2->2, 3->3. So the enum has exactly four
// enumerators, 0..3, and Sony's own translation is the identity. Echoing back the value we were
// handed — which is what RequestSspReply does below — is therefore provably correct rather than a
// guess, and no name table is needed to be right about it.
enum { BT_PROMPT_NONE = 0, BT_PROMPT_NUMERIC = 1, BT_PROMPT_PASSKEY = 2, BT_PROMPT_SSP = 3 };
struct BtPrompt {
    int                        kind = BT_PROMPT_NONE;
    std::vector<unsigned char> addr;
    std::string                name;
    unsigned                   code = 0;          // the digits to show the user
    unsigned                   v1 = 0, v2 = 0;    // the other raw values, echoed back on reply
};
static pthread_mutex_t g_bt_prompt_mx = PTHREAD_MUTEX_INITIALIZER;
static BtPrompt g_bt_prompt;                        // guarded by g_bt_prompt_mx
static volatile sig_atomic_t g_bt_prompt_dirty = 0;
static long long g_bt_paired_recheck_at   = 0;
static int  g_bt_paired_recheck_left = 0;

struct CinderBtListener {
    // Virtual destructor FIRST: with the Itanium ABI that puts D1/D0 in slots 0/1 and the methods
    // below at 2..17, which is the layout the library dispatches through.
    virtual ~CinderBtListener() {}
    // Stash a prompt for the main loop to show. Runs on the framework looper, so it touches nothing
    // but the guarded struct.
    static void push_prompt(int kind, const std::vector<unsigned char>& addr, const std::string& name,
                            unsigned code, unsigned v1, unsigned v2) {
        pthread_mutex_lock(&g_bt_prompt_mx);
        g_bt_prompt.kind = kind;
        g_bt_prompt.addr = addr;
        g_bt_prompt.name = name;
        g_bt_prompt.code = code;
        g_bt_prompt.v1   = v1;
        g_bt_prompt.v2   = v2;
        pthread_mutex_unlock(&g_bt_prompt_mx);
        g_bt_prompt_dirty = 1;
    }
    // The three callbacks that mean "the link changed". Each only raises a flag — the arguments are
    // deliberately left uninterpreted (the render loop re-reads GetBtStatus, which is the value
    // refresh_bt_route already trusts), so this needs no argument RE to be correct. Whatever these
    // carry, the fact that they FIRED is the whole signal.
    virtual void OnNotifyBtStatus(const void*, const void*, const void*) { g_bt_state_dirty = 1; }
    virtual void OnNotifyNumericComparison(const std::vector<unsigned char>& addr,
                                           const unsigned& a, const unsigned& b,
                                           const std::string& name) {
        // Which of the two words is the six digits the other device shows is still not settled, but
        // the field list now is. libBtCompIf.so keeps demangled prototypes for the layer below:
        //
        //   BtCommonComponentIfReceiver::NotifyNumericComparison(btmw_bdaddr_t*, unsigned int,
        //                                unsigned char, unsigned char*, unsigned int)
        //   BtCommonComponentIfReceiver::NotifySspRequest(btmw_bdaddr_t*, unsigned char,
        //                                unsigned char*, unsigned int, btmw_ssp_variant_t,
        //                                unsigned int)
        //
        // The `unsigned char*` is the device name and the `unsigned char` its length, which leaves
        // exactly two uint32s here: a class-of-device word and the comparison value. That is what
        // the test below actually discriminates — a CoD is a packed 24-bit field (0x240404 for
        // headphones, i.e. 2360324) while a numeric comparison value is six decimal digits, so
        // "under a million" separates them. Both are still logged, and getting it wrong shows the
        // wrong number without being able to corrupt the pairing, because the reply is a yes/no.
        char m[128];
        std::snprintf(m, sizeof m, "bt-scan: NumericComparison '%s' a=%u b=%u", name.c_str(), a, b);
        clog_(m);
        unsigned shown = (a && a < 1000000u) ? a : b;
        push_prompt(BT_PROMPT_NUMERIC, addr, name, shown, a, b);
    }
    // Slot 4. Read by hand 2026-08-26, the same way `OnNotifySearchedDevice` was
    // (analysis/G_bt_nfc/RE_findings.md, "The one signature needed first"): find the vtable
    // dispatch, then read how the handler BUILDS the objects it passes rather than trusting any
    // declaration. libBtCommonService.so:
    //
    //   c75e: ldr.w r0, [r9, #0x24]   ; the listener we registered
    //   c762: sub.w r2, r7, #49       ; arg2 -> a single stack BYTE
    //   c766: add   r3, sp, #16       ; arg3 -> a 48-byte struct
    //   c768: ldr   r1, [r0]
    //   c76a: ldr   r4, [r1, #16]     ; vtable[4] = OnNotifyPairingComplete
    //   c76c: add   r1, sp, #72       ; arg1 -> a {begin,end,cap} byte vector
    //   c76e: blx   r4
    //
    // (The read is anchored: the same pass finds `cb44: ldr r4, [r1, #24]` for slot 6, which is
    // the dispatch RE_findings.md already documents verbatim.)
    //
    // Unpack order on the wire, above the call: `Get(1)` for one byte -> stored at r7-49; then
    // `Get(4)` for a count; then a `Get(1)` push_back loop of that many bytes into sp+72. So:
    //
    //   arg1  const std::vector<uint8_t>&   a byte string — the address, or the link key
    //   arg2  const uint8_t&                THE RESULT, and the whole point of this read
    //   arg3  a 48-byte struct with a vector at +0, a vector at +16 and a std::string at +28 —
    //         the layout of BtPairedDeviceInformation (its destructor runs on sp+44 = +28, and
    //         sp+32 = +16 is freed). Taken as const void* and NOT dereferenced: nothing needs it
    //         yet, and a struct read on a guess is how this file has crashed before.
    //
    // WHAT THE RESULT BYTE MEANS IS NOT YET KNOWN — `btmw_ret_code_t` one layer down
    // (`bt::BtCommonComponentIfReceiver::NotifyPairingComplete(btmw_ret_code_t, btmw_bdaddr_t*,
    // btmw_linkkey_t*, unsigned, unsigned char, unsigned char*)`) would make 0 = OK, but pst may
    // have reduced it to a bool where 1 = OK. So this does NOT gate on it yet. It records the
    // value, and the paired-list recheck below logs it beside the ground truth it establishes by
    // polling GetPairedDeviceInfo — one real pairing settles the polarity, and then the gate is a
    // one-line change. Guessing it now would either drop good pairings or keep pretending failed
    // ones worked, and the second is what we already have.
    virtual void OnNotifyPairingComplete(const std::vector<unsigned char>& /*bytes*/,
                                         const unsigned char& result,
                                         const void* /*info*/) {
        g_bt_pairing_result = (int)result;
        g_bt_pairing_done = 1;
    }
    virtual void OnNotifyPasskey(const std::vector<unsigned char>& addr,
                                 const unsigned& passkey, const std::string& name) {
        char m[112];
        std::snprintf(m, sizeof m, "bt-scan: Passkey '%s' %06u", name.c_str(), passkey);
        clog_(m);
        // Display only: this is the code the REMOTE device asks its user to enter, so there is nothing
        // for Cinder to reply. The panel is dismissable and pairing completes on its own.
        push_prompt(BT_PROMPT_PASSKEY, addr, name, passkey, 0, 0);
    }
    virtual void OnNotifySearchedDevice(const std::vector<unsigned char>& addr,
                                        const unsigned& cod,
                                        const std::string& name) {
        if (addr.size() != 6) return;                   // not an address we can do anything with
        pthread_mutex_lock(&g_bt_found_mx);
        bool dup = false, renamed = false;
        for (size_t i = 0; i < g_bt_found.size(); i++) {
            if (g_bt_found[i].addr == addr) {
                // A device is reported repeatedly during a scan, and the name often arrives empty the
                // first time and filled later. Keep the better one rather than adding a second row —
                // and mark the list dirty for that too, or the row stays "(unnamed)" for the whole
                // scan even though the radio told us the name a moment later.
                if (g_bt_found[i].name.empty() && !name.empty()) {
                    g_bt_found[i].name = name;
                    renamed = true;
                }
                dup = true;
                break;
            }
        }
        if (!dup) {
            BtFound f;
            f.addr = addr;
            f.cod  = cod;
            f.name = name;
            g_bt_found.push_back(f);
        }
        pthread_mutex_unlock(&g_bt_found_mx);
        if (!dup || renamed) g_bt_found_dirty = 1;
    }
    virtual void OnNotifyDisconnectEnd(const void*, const void*, const void*) { g_bt_state_dirty = 1; }
    virtual void OnNotifyCoexistenceBtWifiRatio(const void*, const void*, const void*) {}
    virtual void OnNotifyUpdateSupportProfile(const void*, const void*, const void*) {}
    virtual void OnNotifyUpdateOSInfo(const void*, const void*, const void*) {}
    virtual void OnNotifyRssi(const void*, const void*, const void*) {}
    virtual void OnNotifyStartSwitchDevice(const void*, const void*, const void*) {}
    virtual void OnNotifyAclStateChanged(const void*, const void*, const void*) { g_bt_state_dirty = 1; }
    virtual void OnNotifySspRequest(const std::vector<unsigned char>& addr, const std::string& name,
                                   const unsigned& x, const unsigned& y, const unsigned& z) {
        char m[144];
        std::snprintf(m, sizeof m, "bt-scan: SspRequest '%s' x=%u y=%u z=%u", name.c_str(), x, y, z);
        clog_(m);
        // `RequestSspReply(addr, SspVariant, bool accept, uint32)` wants the variant and value back, so
        // keep the raw words rather than interpreting them — echoing what arrived is the one choice
        // that cannot be wrong about an enum we have not decoded.
        push_prompt(BT_PROMPT_SSP, addr, name, y, x, z);
    }
    virtual void OnNotifyServiceUuids(const void*, const void*, const void*) {}
    virtual void OnNotifyServiceResume(const void*, const void*, const void*) {}
    virtual void OnNotifyError(const void*, const void*, const void*) {
        clog_("bt-scan: OnNotifyError from BtCommonService");
    }
};

// STATIC on purpose — the binder proxy keeps a raw pointer to this object for as long as the
// registration lives. Never make this a local or a `new` that anything can free.
static CinderBtListener g_bt_listener;
static bool g_bt_listener_on = false;
// Read by the poll-interval rule (src/bt_poll.h): a relaxed interval is only safe while something
// is actually pushing link changes at us, and this is the real registration result rather than an
// assumption that it worked.
bool bt_listener_is_on() { return g_bt_listener_on; }

// Register once and stay registered for the life of the process. Churning registration per screen
// would buy nothing and add a window where a notification races the removal.
static bool bt_listener_register() {
    enum { VIDX_AddListener = 30 };
    if (g_bt_listener_on) return true;
    void* c = bt_common();
    if (!c) return false;
    try {
        std::string key("");     // the filter key — "" is the one measured to work
        typedef int (*fnadd)(void*, void*, const std::string*);
        int rc = ((fnadd)bt_slot(c, VIDX_AddListener))(c, (void*)&g_bt_listener, &key);
        g_bt_listener_on = (rc == 0);
        char m[112];
        std::snprintf(m, sizeof m, "bt-scan: AddListener rc=%d (%s)", rc,
                      g_bt_listener_on ? "registered" : "FAILED — 1 = bad arg, 4 = no service");
        clog_(m);
    } catch (...) { clog_("bt-scan: AddListener threw"); }
    return g_bt_listener_on;
}

// How long the radio searches for, and when the current search started (0 = not scanning). The
// duration is the second argument to SetSearchMode; the radio stops on its own when it expires, so
// the UI switch has to be put back or it lies for the rest of the session.
#define BT_SCAN_DURATION_S 30
static long long g_bt_scan_started_at = 0;

// Start/stop discovery. Run ONLY via run_guarded.
void apply_bt_scan() {
    enum { VIDX_SetSearchMode = 14 };
    bool want = cinder_get_bt_scanning() != 0;
    if (want && !bt_listener_register()) {
        // Without the listener a scan is a lie: the radio would search and nothing would ever arrive.
        clog_("bt-scan: no listener, so refusing to pretend — scan switched back off");
        cinder_set_bt_scanning(0);
        return;
    }
    if (want) {
        pthread_mutex_lock(&g_bt_found_mx);
        g_bt_found.clear();
        pthread_mutex_unlock(&g_bt_found_mx);
        cinder_bt_found_clear();
    }
    try {
        void* c = bt_common();
        if (!c) return;
        // `SetSearchMode(const bool&, const uint16_t&)`. The second argument is a duration; 30 is a
        // guess at seconds that behaves sensibly, and the radio stopping on its own is harmless
        // because the UI's scan state is reconciled from the found-list poll, not from this call.
        bool on = want;
        unsigned short dur = BT_SCAN_DURATION_S;
        typedef int (*fnsearch)(void*, const bool*, const unsigned short*);
        int rc = ((fnsearch)bt_slot(c, VIDX_SetSearchMode))(c, &on, &dur);
        // Remember WHEN, so the housekeeping tick can put the UI switch back when the radio's own
        // duration expires. The comment here used to claim "the UI's scan state is reconciled from
        // the found-list poll" — nothing did that, so leaving the Devices screen mid-scan left the
        // switch reading SCANNING for the rest of the session while the radio had long since
        // stopped. Same class of defect as the Bluetooth switch that never re-read the radio.
        g_bt_scan_started_at = want ? now_ms() : 0;
        char m[96];
        std::snprintf(m, sizeof m, "bt-scan: SetSearchMode(%s, %u) rc=%d", want ? "on" : "off", dur, rc);
        clog_(m);
    } catch (...) { clog_("bt-scan: SetSearchMode threw"); }
}

// Push whatever the listener has collected into the UI. Called from the main loop — never from a
// callback, which runs on the looper thread.
//
// Devices that are ALREADY PAIRED are dropped here rather than shown twice. A scan reports them like
// anything else, so without this the just-paired device sat in the FOUND section still offering "TAP
// TO PAIR" while also appearing under PAIRED — which is exactly what made a working pairing look
// broken on 2026-07-30, because the obvious response is to tap PAIR again.
//
// The filtering is why `g_bt_found_ui` exists: the UI's row index must address the FILTERED list, or
// row 2 on screen would pair with whatever the unfiltered list happens to hold at index 2.
static void flush_bt_found() {
    g_bt_found_dirty = 0;
    pthread_mutex_lock(&g_bt_found_mx);
    std::vector<BtFound> snap = g_bt_found;
    pthread_mutex_unlock(&g_bt_found_mx);
    g_bt_found_ui.clear();
    cinder_bt_found_clear();
    unsigned hidden = 0;
    for (size_t i = 0; i < snap.size(); i++) {
        bool paired = false;
        for (size_t j = 0; j < g_bt_paired.size(); j++)
            if (g_bt_paired[j] == snap[i].addr) { paired = true; break; }
        if (paired) { hidden++; continue; }
        cinder_bt_found_add(snap[i].name.c_str(), bt_kind_from_cod(snap[i].cod));
        g_bt_found_ui.push_back(snap[i].addr);
    }
    char m[112];
    std::snprintf(m, sizeof m, "bt-scan: %u device(s) found%s", (unsigned)g_bt_found_ui.size(),
                  hidden ? " (already-paired ones hidden)" : "");
    clog_(m);
}

// Answer a pairing prompt. `accept` false = decline, which is also what a Cancel tap sends.
//
// Both replies pass the SAME address the notification carried, not anything the UI chose — the UI only
// ever says yes or no. Signatures come from the library's own strings:
//   bool SetNumericComparison(const pst::base::vector<uint8_t>&, const bool&)                   slot 9
//   bool RequestSspReply(const pst::base::vector<uint8_t>&, const SspVariant&, const bool&,
//                        const uint32_t&)                                                      slot 28
void apply_bt_prompt_reply(bool accept) {
    enum { VIDX_SetNumericComparison = 9, VIDX_CancelPairing = 8, VIDX_RequestSspReply = 28 };
    BtPrompt p;
    pthread_mutex_lock(&g_bt_prompt_mx);
    p = g_bt_prompt;
    g_bt_prompt = BtPrompt();
    pthread_mutex_unlock(&g_bt_prompt_mx);
    cinder_bt_prompt_clear();
    if (p.kind == BT_PROMPT_NONE || p.addr.size() != 6) return;
    try {
        void* c = bt_common();
        if (!c) return;
        char m[128];
        if (p.kind == BT_PROMPT_NUMERIC) {
            typedef int (*fnn)(void*, const std::vector<unsigned char>*, const bool*);
            int rc = ((fnn)bt_slot(c, VIDX_SetNumericComparison))(c, &p.addr, &accept);
            std::snprintf(m, sizeof m, "bt-scan: SetNumericComparison(%s) rc=%d", accept ? "yes" : "no", rc);
            clog_(m);
        } else if (p.kind == BT_PROMPT_SSP) {
            // v1 = the variant word as received, code = the value word. Echoed back rather than
            // interpreted, because `SspVariant`'s enumerators are not decoded.
            unsigned variant = p.v1, value = p.code;
            typedef int (*fns)(void*, const std::vector<unsigned char>*, const unsigned*, const bool*,
                              const unsigned*);
            int rc = ((fns)bt_slot(c, VIDX_RequestSspReply))(c, &p.addr, &variant, &accept, &value);
            std::snprintf(m, sizeof m, "bt-scan: RequestSspReply(variant=%u, %s, value=%u) rc=%d",
                          variant, accept ? "yes" : "no", value, rc);
            clog_(m);
        } else if (!accept) {
            // A passkey panel has nothing to confirm, so Cancel is the only meaningful answer and it
            // means "stop trying".
            typedef int (*fn0)(void*);
            int rc = ((fn0)bt_slot(c, VIDX_CancelPairing))(c);
            std::snprintf(m, sizeof m, "bt-scan: CancelPairing() rc=%d", rc);
            clog_(m);
        }
    } catch (...) { clog_("bt-scan: prompt reply threw"); }
}

// Push a pending prompt into the UI. Main loop only.
static void flush_bt_prompt() {
    g_bt_prompt_dirty = 0;
    pthread_mutex_lock(&g_bt_prompt_mx);
    BtPrompt p = g_bt_prompt;
    pthread_mutex_unlock(&g_bt_prompt_mx);
    if (p.kind == BT_PROMPT_NONE) { cinder_bt_prompt_clear(); return; }
    cinder_bt_prompt_set(p.kind, p.name.c_str(), p.code);
    // A pairing request from another device has a deadline on THAT device (Windows gives up after
    // about 30 s). Light an idle-dark panel so the prompt can be seen; a Power blank stays dark.
    screen_auto_wake();
}

// A pairing that waits for a page to end first (see THE USER GOES FIRST). Empty = none.
static std::vector<unsigned char> g_bt_pair_pending;
static long long g_bt_pair_look_at = 0;    // when bt_pair_tick looks next
static long long g_bt_pair_ask_by  = 0;    // …and when it asks anyway

static void bt_pair_send(const std::vector<unsigned char>& addr, const char* who) {
    enum { VIDX_Pairing = 7 };
    g_bt_ladder_hold_until = now_ms() + BT_PAIR_HOLD_S * 1000L;
    try {
        void* c = bt_common();
        if (!c) return;
        typedef int (*fna)(void*, const std::vector<unsigned char>*);
        int rc = ((fna)bt_slot(c, VIDX_Pairing))(c, &addr);
        char m[96];
        std::snprintf(m, sizeof m, "%s rc=%d (1 = accepted)", who, rc);
        clog_(m);
    } catch (...) { clog_("bt: Pairing threw"); }
}

// Receiver mode takes the radio: whatever was still waiting for it is dropped, or it would go out
// into receiver mode (a Pair) or after leaving it (a Connect). A phone pairing TO the player does
// not come through here.
static void bt_drop_queued() {
    g_bt_pair_pending.clear();          // a Pair waiting for a page to end
    nfc_set_connect_after_pair({});     // a tap's connect, waiting for its pairing
    g_bt_ladder_hold_until = 0;
    if (g_bt_user_pending) {            // a Connect waiting for the radio
        g_bt_user_pending = false;
        g_bt_target_addr.clear();
        g_bt_reconnect_at = 0;          // the ladder starts over, as after any drop
        g_bt_reconnect_wait_s = 0;
    }
}

// Pair with `addr`: a scan row, or an NFC tap on headphones the player has never seen.
static void bt_pair(const std::vector<unsigned char>& addr, const char* who) {
    if (g_rx_active) { clog_("bt: receiver mode is on — not pairing"); return; }
    if (addr == g_bt_pair_pending) return;     // a repeat tap; it is already next
    g_bt_pairing_addr = addr;
    g_bt_pair_pending.clear();
    g_bt_user_pending = false;                 // the newest tap is the one that counts
    g_bt_ladder_hold_until = now_ms() + BT_PAIR_HOLD_S * 1000L;
    if (bt_avsrc_status() != BT_AVSRC_CONNECTING) { bt_pair_send(addr, who); return; }
    bt_end_page(who, true);
    g_bt_pair_pending = addr;
    g_bt_pair_look_at = now_ms() + 500;
    g_bt_pair_ask_by  = now_ms() + BT_AVSRC_MAX_BUSY_MS;
}

// From the main loop, every pass while a pairing waits.
static void bt_pair_tick() {
    const long long now = now_ms();
    // The wait for the new device to be listed starts with the pairing, not with the tap.
    if (g_bt_paired_recheck_left > 0) g_bt_paired_recheck_at = now + 300;
    if (now < g_bt_pair_look_at) return;
    g_bt_pair_look_at = now + 500;
    if (!cinder_get_bt_on()) { g_bt_pair_pending.clear(); return; }
    if (bt_avsrc_status() == BT_AVSRC_CONNECTING && now < g_bt_pair_ask_by) {
        bt_end_page("bt-scan", false);
        return;
    }
    const std::vector<unsigned char> addr = g_bt_pair_pending;
    g_bt_pair_pending.clear();
    bt_pair_send(addr, "bt-scan: the radio is free, Pairing");
}

// Pair with a device the scan turned up (Devices ▸ a SCAN row).
void apply_bt_pair_device() {
    int i = cinder_pending_bt_device();
    // Index into the list the UI was SHOWN (g_bt_found_ui), not the raw scan list — they differ
    // whenever an already-paired device was filtered out.
    std::vector<unsigned char> addr;
    if (i >= 0 && (size_t)i < g_bt_found_ui.size()) addr = g_bt_found_ui[(size_t)i];
    if (addr.size() != 6) { clog_("bt-scan: pair for an unknown row"); return; }
    char who[48];
    std::snprintf(who, sizeof who, "bt-scan: Pairing(row %d)", i);
    bt_pair(addr, who);
}

// ── the codec that was actually NEGOTIATED ──────────────────────────────────────────────────────
//
// Everything the UI shows today is the user's PREFERENCE — SetLdac / SetAptxHD / SetAptxClassic,
// applied before RequestConnection. But A2DP negotiates, so a sink that cannot do LDAC lands on SBC
// while the screen still says LDAC. `BtTransmitterServiceClient` slot 26 is the only call that
// knows:
//
//     virtual void GetSoundStatus(BtSoundCodec&, BtSoundFrequency&, BtSoundChannel&, bool&)
//
// Four OUT params, all scalars, which is what makes it safe to call blind — unlike GetCapabilities
// (takes a pst::base::vector) or GetConnectInformation (holds a std::string), the two that crashed
// before the container layout was recovered. Exercised with the radio off via `--btwho`: all four
// were written, so the ABI is right.
//
// THE ENUMERATORS ARE NOT MAPPED, and this does not guess them — the rule BtLdacSoundQuality earned.
// With nothing connected every field reads 0, so 0 means "none/unset", not SBC. What this does is
// publish the raw word and log all four whenever they change, in the service's own format: one
// session with a known headphone connected settles the map for free. Until then the UI shows a
// neutral "BLUETOOTH" rather than a codec name it cannot stand behind.
static void bt_poll_sound_status() {
    enum { VIDX_GetSoundStatus = 26 };
    static unsigned last = 0xffffffffu;
    // THROTTLED, and it has to be. This is a synchronous IPC round trip on the RENDER thread, and the
    // call site gates it only on the route being Bluetooth — so before this it ran on EVERY FRAME,
    // ~60 a second, for as long as headphones were connected. The comment there claimed it was
    // "self-limiting"; that was wrong. The `key == last` test below suppresses the LOG, not the call,
    // and the call is the entire cost. This is exactly the shape of the poll storm that caused the
    // audio stutter (docs/DEVICE_TESTS.md section 7).
    //
    // A2DP negotiates once per link, so the answer changes on the order of once a session. 2 s is
    // still far more often than it can move, and the two events that CAN move it (a link coming up,
    // a codec preference being written) set g_bt_sound_poll_now and skip the wait entirely — so the
    // throttle costs nothing in responsiveness.
    static long long last_ms = 0;
    const long long now = now_ms();
    // Interval from src/bt_poll.h. The comment above is right that this changes about once a
    // session — so once the link is steady and the listener is watching it, 60 s is still far more
    // often than it can move, and the two events that CAN move it still skip the wait entirely.
    const long every = cinder_bt_codec_poll_ms(
        bt_listener_is_on() ? 1 : 0, 1, g_bt_have_name ? 1 : 0);
    if (!g_bt_sound_poll_now && now - last_ms < every) return;
    g_bt_sound_poll_now = 0;
    last_ms = now;
    void* x = bt_xmit();
    if (!x) return;
    unsigned codec = 0, freq = 0, chan = 0;
    bool ok = false;
    try {
        typedef void (*fn4)(void*, unsigned*, unsigned*, unsigned*, bool*);
        ((fn4)bt_slot(x, VIDX_GetSoundStatus))(x, &codec, &freq, &chan, &ok);
    } catch (...) { return; }
    // An AAC link (the `bt-aac` component) reaches Sony's side dressed as SBC, so Sony reports SBC;
    // the library that does the dressing says what the link really is.
    if (codec && g_bt_aac) {
        char st[8] = "";
        if (FILE* f = std::fopen("/tmp/cinder_aac_status", "r")) {
            if (!std::fgets(st, sizeof st, f)) st[0] = 0;
            std::fclose(f);
        }
        if (!std::strncmp(st, "AAC ", 4)) codec = 0x03;   // BtSoundCodec AAC (bluetooth.rs)
    }
    const unsigned key = (codec & 0xff) | ((freq & 0xff) << 8) | ((chan & 0xff) << 16)
                       | ((unsigned)ok << 24);
    if (key == last) return;
    last = key;
    char m[192];
    std::snprintf(m, sizeof m, "bt-sound: codec:0x%02x channel:0x%02x frequency:0x%02x flag:%d "
                  "(enumerators still unmapped — this line is the map)", codec, chan, freq, ok);
    clog_(m);
    cinder_set_bt_negotiated_codec((int)codec);
}
