// bt_connect.h — Bluetooth: asking for a device (a Devices row or an NFC tap), forgetting one, and the output route.
//
// Moved out of main.cpp (2026-12-01). Not self-contained: included once, inside main.cpp's
// anonymous namespace, in the order main.cpp lists the bt_* parts.
#pragma once

// Ask the radio to bring up a link to `addr`. Shared by the Devices rows, the reconnect ladder and
// NFC, so this is the one place that knows the two things that must happen BEFORE the request:
//
//   * the service retry mode has to be OFF, or the request is rejected and nothing reaches the air
//     (measured 2026-08-26 — see bt_service_retry). This is the whole of the "connecting is hit and
//     more often miss" bug, and putting the disarm here rather than at each call site is what stops
//     the next caller re-introducing it;
//   * the codec preference has to be pushed, because A2DP negotiates during connection setup, so a
//     codec set afterwards applies to the next link and not this one.
//
// Returns the service's rc: **1 = accepted**, anything else is a refusal. Callers that can react to
// a refusal should; the ladder does.
static int bt_request_connection(const std::vector<unsigned char>& addr, const char* who) {
    enum { VIDX_RequestConnection = 6 };
    if (g_rx_active) { clog_("bt: receiver mode is on — not connecting"); return -1; }
    // Remember WHICH device this was for, so the retry ladder can keep asking for the same one.
    g_bt_target_addr = addr;
    // An inquiry running under a connect is the radio doing two jobs at once, and discovery is the
    // one that wins. The scan self-stops after its 30 s duration, so this only matters when the
    // user connects straight out of the Devices screen — which is the common case.
    if (cinder_get_bt_scanning()) {
        clog_("bt: stopping the scan before connecting — the radio cannot page and inquire at once");
        cinder_set_bt_scanning(0);
        apply_bt_scan();
    }
    bt_service_retry(false, false);
    int rc = -1;
    try {
        void* x = bt_xmit();
        if (!x) { clog_("bt: no transmitter client — cannot connect"); return -1; }
        apply_bt_codec();
        typedef int (*fna)(void*, const std::vector<unsigned char>*);
        rc = ((fna)bt_slot(x, VIDX_RequestConnection))(x, &addr);
        char m[160];
        std::snprintf(m, sizeof m, "%s: RequestConnection rc=%d (%s)", who, rc,
                      rc == 1 ? "accepted" : "REJECTED — nothing will reach the air for this one");
        clog_(m);
        if (rc == 1) g_bt_page_addr = addr;
    } catch (...) { clog_("bt: RequestConnection threw"); }
    return rc;
}

// A connect the USER asked for: a Devices row, or an NFC tap on bonded headphones. It never asks into
// a page already on the air (the ladder's rule, which these paths lacked) and never drops a refusal:
// either way the device becomes the ladder's target, asked for as soon as the radio is free. See
// bt_connect_when_free for the 2026-09-15 log that found this. A page for ANOTHER device is ended, not
// waited for (THE USER GOES FIRST, bt_link.h).
static void bt_user_connect(const std::vector<unsigned char>& addr, const char* who) {
    if (g_rx_active) { clog_("bt: receiver mode is on — not connecting"); return; }
    const bool busy = bt_avsrc_status() == BT_AVSRC_CONNECTING;
    // A repeat tap while the page is still up says nothing new, and must not put off the look that is
    // due. With the radio idle it asks again, at once: the ladder may be backing off from a refusal.
    if (busy && g_bt_user_pending && addr == g_bt_target_addr) return;
    bt_reconnect_rearm();   // an explicit connect re-arms the retry
    g_bt_pair_pending.clear();
    char m[160];
    if (busy) {
        const bool own = bt_page_is_for(addr);
        if (!own) bt_end_page(who, true);
        bt_connect_when_free(addr);
        if (!own) g_bt_reconnect_at = now_ms() + 500;   // a cancelled page is soon gone
        std::snprintf(m, sizeof m, "%s: a connect is already on the air%s — asking for this "
                      "device the moment it ends", who, own ? "" : " for another, ending it");
        clog_(m);
    } else if (bt_request_connection(addr, who) != 1) {
        bt_connect_when_free(addr);
        std::snprintf(m, sizeof m, "%s: refused — asking again once the radio is free", who);
        clog_(m);
    }
}

// Called from the render loop when a tap landed.
//
// A TAP IS NOT ALWAYS A PAIRING. This used to call `Pairing` unconditionally, which is right only
// for a device the player has never seen. Tapping headphones that are ALREADY BONDED re-runs the
// bond and does not bring up A2DP — so the feature looked like it worked while the audio link was
// actually the headphones' own auto-reconnect on power-up, arriving at the same moment by
// coincidence. Reported 2026-08-17: "the nfc turns the headphones on but i think they connect
// because they previously were, not because of the tap." Correct, and the log agreed:
//
//   nfc: tapped 00:00:5E:00:53:01 'WH-1000XM4' — pairing
//   nfc: Pairing rc=1                      <-- rc=1 IS success; the call was simply the wrong verb
//
// So the tap now dispatches on what the device actually is:
//
//   connected already  -> disconnect. Sony's own NFC behaviour on this hardware ("touch the device
//                         again to disconnect"), and the only way to make one gesture a toggle.
//   bonded, not linked -> RequestConnection. This is the common case and the one that was broken.
//   unknown            -> Pairing, then connect once the link key shows up (see the recheck loop).
static void nfc_service_tap() {
    enum { VIDX_RequestDisconnection = 8 };
    std::vector<unsigned char> addr;
    std::string name;
    nfc_take_tap(addr, name);
    if (addr.size() != 6) { clog_("nfc: tap with no usable address"); return; }
    if (g_rx_active) { clog_("nfc: receiver mode is on — tap ignored"); return; }
    char m[192];

    // A TAP IS A RACE AGAINST THE USER'S PATIENCE, so pay for reads only when they can change the
    // answer. This used to refresh the paired list AND the connected peer unconditionally — three
    // synchronous IPC round trips ahead of every tap — on the reasoning that "the tap may be the
    // first thing that has ever touched Bluetooth this session". That stopped being true when
    // `deferred_up` started seeding the pairing table at boot and the route poll started keeping
    // the peer address fresh: for headphones the player already knows, both reads return exactly
    // what is already in hand.
    //
    // The reads still happen when the address is UNRECOGNISED, because that is the case where a
    // stale "no" is expensive: it turns a connect into a redundant re-pair, which is the defect
    // this whole dispatch was written to fix.
    bool bonded = false;
    for (size_t i = 0; i < g_bt_paired.size(); i++)
        if (g_bt_paired[i] == addr) { bonded = true; break; }
    if (!bonded) {
        refresh_bt_paired();
        for (size_t i = 0; i < g_bt_paired.size(); i++)
            if (g_bt_paired[i] == addr) { bonded = true; break; }
        refresh_bt_connected();
    }
    const bool linked = (addr == g_bt_connected_addr);

    std::snprintf(m, sizeof m, "nfc: tapped %02X:%02X:%02X:%02X:%02X:%02X '%s' — %s",
                  addr[0], addr[1], addr[2], addr[3], addr[4], addr[5], name.c_str(),
                  linked ? "already linked, disconnecting" : bonded ? "bonded, connecting"
                                                                    : "unknown, pairing");
    clog_(m);

    if (linked) {
        // Same reasoning as the Disconnect button: a deliberate hang-up must not be undone by the
        // auto-reconnect a few seconds later.
        g_bt_user_disconnected = true;
    g_bt_target_addr.clear();   // a deliberate hang-up must not be re-dialled by the retry ladder
        g_bt_reconnect_at = 0;
        g_bt_reconnect_wait_s = 0;
        try {
            void* x = bt_xmit();
            if (!x) { clog_("nfc: no transmitter client — cannot disconnect"); return; }
            typedef int (*fn0)(void*);
            int rc = ((fn0)bt_slot(x, VIDX_RequestDisconnection))(x);
            std::snprintf(m, sizeof m, "nfc: RequestDisconnection rc=%d (radio stays on)", rc);
            clog_(m);
        } catch (...) { clog_("nfc: RequestDisconnection threw"); }
        refresh_bt_connected();
        refresh_bt_route();
        return;
    }

    if (bonded) {
        // SOMETHING ELSE IS ON THE LINK. The transmitter carries one sink at a time — one socket,
        // one encoder, one connected address (see the dual-output note in
        // docs/archive/AUDIT_2026-08-26_bluetooth.md) — so a connect aimed at a second device while the
        // first is up has nowhere to land. Tapping your other headphones is exactly the gesture
        // that hits this, and without the hang-up it reads as "NFC doesn't work" while the old
        // pair keeps playing. Drop the current one first, then dial.
        if (!g_bt_connected_addr.empty()) {
            enum { VIDX_RequestDisconnection8 = 8 };
            const std::vector<unsigned char>& c = g_bt_connected_addr;
            std::snprintf(m, sizeof m,
                          "nfc: %02X:%02X:%02X:%02X:%02X:%02X is on the link — hanging up before "
                          "connecting the tapped device",
                          c[0], c[1], c[2], c[3], c[4], c[5]);
            clog_(m);
            try {
                void* x = bt_xmit();
                if (x) {
                    typedef int (*fn0)(void*);
                    ((fn0)bt_slot(x, VIDX_RequestDisconnection8))(x);
                }
            } catch (...) { clog_("nfc: hang-up before switching threw"); }
            // Not a user disconnect: they asked for a DIFFERENT device, so the reconnect ladder
            // must stay armed — for the new one, which bt_request_connection is about to name.
            refresh_bt_connected();
        }
        bt_user_connect(addr, "nfc");
        // The link comes up asynchronously; the route poll notices it and refreshes the name.
        return;
    }

    // Genuinely new. Pair, and remember to connect once the link key appears — pairing alone leaves
    // you bonded and silent, which is not what someone who just tapped their headphones wanted.
    bt_reconnect_rearm();
    nfc_set_connect_after_pair(addr);
    bt_pair(addr, "nfc: Pairing");
    // Same recheck the scan flow uses: the callback runs ahead of the pairing table, so poll for
    // the side effect rather than trusting the return.
    // 300 ms x 20 rather than 700 ms x 8: the same ~6 s of patience, but the connect that follows a
    // tap-to-pair fires within 300 ms of the link key appearing instead of within 700.
    g_bt_paired_recheck_left = 20;
    g_bt_paired_recheck_at   = now_ms() + 300;
}

// Connect one specific paired device (Devices ▸ row). `RequestConnection` takes the BD address by
// const reference — unlike RequestLastDeviceConnection, which takes nothing and picks for itself.
void apply_bt_connect_device() {
    int i = cinder_pending_bt_device();
    if (i < 0 || (size_t)i >= g_bt_paired.size()) { clog_("bt-paired: connect for an unknown row"); return; }
    const std::vector<unsigned char> addr = g_bt_paired[(size_t)i];
    char who[48];
    std::snprintf(who, sizeof who, "bt-paired: row %d", i);
    bt_user_connect(addr, who);
    // The connection completes asynchronously; the 3 s route poll notices it and refreshes the name.
    refresh_bt_paired();
}

// Drop a device's link key. Nothing here is recoverable from Cinder — re-pairing needs a scan, which
// waits on the BtCommonService listener — so the UI confirms with a second tap before we get here.
void apply_bt_forget_device() {
    enum { VIDX_DeleteLinkkey = 15 };
    int i = cinder_pending_bt_device();
    if (i < 0 || (size_t)i >= g_bt_paired.size()) { clog_("bt-paired: forget for an unknown row"); return; }
    const std::vector<unsigned char> addr = g_bt_paired[(size_t)i];
    try {
        void* c = bt_common();
        if (!c) { clog_("bt-paired: no common client — cannot forget"); return; }
        typedef int (*fna)(void*, const std::vector<unsigned char>*);
        int rc = ((fna)bt_slot(c, VIDX_DeleteLinkkey))(c, &addr);
        char m[96];
        std::snprintf(m, sizeof m, "bt-paired: DeleteLinkkey(row %d) rc=%d", i, rc);
        clog_(m);
    } catch (...) { clog_("bt-paired: DeleteLinkkey threw"); }
    refresh_bt_paired();
    refresh_bt_connected();
}

// Which output owns the rocker. GetBtStatus == 3 is the measured "connected" value (see
// reference_bt_radio_wedge: 7 = off, 2 = on/idle, 3 = connected), and a connected transmitter is
// where the audio is going, so that is the whole test. Pushed into the UI, which uses it to pick
// WHICH of its two stored levels the next press moves — it never moves either one by itself.
// Last radio state this poll observed (7 = off). Read by the render loop to decide how often to
// come back — see the back-off there. Starts `true` so a first poll always happens promptly.
bool g_bt_radio_seen_up = true;

// How often to re-ask WHICH device is on the other end, once one is known. Every read is a
// synchronous IPC round trip on the render thread, so this is a throttle rather than a per-frame
// poll; 2 s is well inside the time a user takes to notice headphones dropping.
#define BT_LINK_POLL_MS 2000

// When the user last worked the Settings switch. The reconcile below leaves the switch alone for a
// few seconds afterwards: `apply_bt_toggle` polls for the radio only ~0.9 s before proceeding, so a
// radio that is still powering up would otherwise be read as "off" and slam the switch back under
// the finger that just moved it — the exact "the switch doesn't work" failure apply_bt_toggle's own
// comment describes.
long long g_bt_toggle_at = 0;
#define BT_TOGGLE_SETTLE_MS 6000

void refresh_bt_route() {
    int st = bt_status();
    g_bt_radio_seen_up = bt_radio_up(st);

    // ── RECONCILE THE RADIO SWITCH ──────────────────────────────────────────────────────────────
    //
    // `cinder_set_bt_on` had exactly ONE call site in the whole shell: a single, un-retried read in
    // `deferred_up`, on the boot path, inside a run_guarded that swallows failure. `bt_status()`
    // returns -1 when BtCommonServiceClient cannot be built and 0 for "unknown" — both of which a
    // hagodaemon still coming up will produce — and `bt_radio_up()` calls those OFF.
    //
    // Nothing ever asked again. This function has re-read the very same GetBtStatus every 3 s for
    // the whole session and used it only for the volume route, so the app could sit there KNOWING
    // the radio was up while `cinder_get_bt_on()` said otherwise. And that flag is not passive:
    //
    //   * `bt_reconnect_tick` takes its "radio off" branch, which does not merely return — it calls
    //     bt_connect_wait(false) and bt_service_retry(false, false), actively telling the radio to
    //     STOP its own retry and stop accepting incoming links;
    //   * the NFC reader is never armed (`want_nfc = cinder_get_bt_on() != 0`);
    //   * the Settings switch shows Bluetooth off while the radio is on.
    //
    // So one unlucky boot read disabled Bluetooth and NFC for the entire session, with no way back
    // except the user toggling the switch by hand. `deferred_up` already has a retry ladder for the
    // DB for exactly this class of race ("a transient mount or PlayerService race must not
    // permanently leave the app without a library"); the radio never got one. This poll IS that
    // ladder — it runs every 3 s and already has the answer in `st`.
    //
    // THE RADIO IS THE TRUTH, NOT THE SWITCH. If the two disagree outside the settle window the
    // switch is what moves, in either direction — including a switch the user turned OFF against a
    // radio that stayed up, because `bt_set_rf(false)` returning is not evidence the radio went
    // down. Same rule the project already applies to the mixer: a control accepting a write is not
    // proof the hardware did anything.
    // The decision itself is in src/bt_switch.h, host-tested by tools/btswitch_selftest.cpp: which
    // statuses count as evidence, why UP wins on one read while OFF has to be seen repeatedly, and
    // why a user toggle buys a settle window.
    {
        static int down_reads = 0;
        const int believed = cinder_get_bt_on() != 0;
        const int settling = (g_bt_toggle_at != 0)
                          && (now_ms() - g_bt_toggle_at < BT_TOGGLE_SETTLE_MS);
        const int want = cinder_bt_switch_reconcile(st, believed, settling, &down_reads);
        if (want != CINDER_BT_SWITCH_LEAVE) {
            cinder_set_bt_on(want);
            char m[128];
            std::snprintf(m, sizeof m, "bt: switch was %s but GetBtStatus=%d — reconciled to %s",
                          believed ? "ON" : "OFF", st, want ? "ON" : "OFF");
            clog_(m);
            if (want == CINDER_BT_SWITCH_ON) {
                // The radio is up after all, so everything the "off" branch tore down has to be
                // reachable again: clear the schedule so the very next reconnect tick treats this
                // as a fresh drop, re-opens the connect-wait and starts the attempts over.
                g_bt_reconnect_at = 0;
                g_bt_reconnect_wait_s = 0;
                g_bt_reconnect_tries = 0;
                // And the pairing table may never have been read — deferred_up reads it in the same
                // guarded block as the status read that has just been proved wrong, and
                // bt_reconnect_tick does nothing at all without it.
                refresh_bt_paired();
            }
        }
    }

    // ── WHO IS ON THE OTHER END — asked FIRST, because it is what decides the route ─────────────
    //
    // This used to be `int on = (st == 3)`. GetBtStatus does NOT mean "a device is connected":
    // measured 2026-08-26, 0.61 s after powering an idle radio with nothing paired to it and
    // nothing in range,
    //
    //   btwho: GetBtStatus=3  AvSrc=2  Avrcp=1
    //   btwho: GetConnectInformation rc=0 addr=(none) name=''
    //
    // so the route flipped to BLUETOOTH the moment the radio came up. Both halves of that were
    // wrong, in one boot:
    //
    //   * with no peer, the volume rocker left the 3.5 mm jack, `IsSupportedAbsoluteVolume` was
    //     asked of a sink that did not exist, a volume "nudge" went out over AVRCP to nobody, and
    //     the whole reconnect-edge cascade below (enhanced mode, volume listener, resync,
    //     fx_cache_drop, re-apply EQ, re-apply sound) ran against thin air;
    //   * and when the real headphones connected 5 minutes later the route was ALREADY 1, so none
    //     of that cascade ran on the actual link — the exact case it was written for
    //     ("Bluetooth volume can become disconnected after it reconnects").
    //
    // The ADDRESS is the link. `refresh_bt_connected` already knows that and is the only thing that
    // can answer it, so it runs before the decision rather than inside one branch of it.
    //
    // Except just after the user switched the radio OFF: the service can still name the old peer
    // while it tears down, and believing that read would put back the link apply_bt_toggle has
    // just dropped. Inside the settle window the switch is the answer; after it, the reconcile
    // above has had its say and the radio is asked again.
    const bool switched_off = cinder_get_bt_on() == 0 && g_bt_toggle_at != 0
                           && now_ms() - g_bt_toggle_at < BT_TOGGLE_SETTLE_MS;

    // THE CODEC PREFERENCE, EVERY TIME THE RADIO COMES UP — however it came up. deferred_up applies
    // it at boot, but on a boot that restores the radio that read lands while the radio is still
    // OFF (2026-09-16: `bt-codec: … wire=0xff` at 3.3 s, radio powered at 9.5 s), and nothing sent it
    // again: the headphones connected themselves at 16.3 s, before the ladder's first attempt (which
    // is what applies it), and the link stuttered all the way to the first manual toggle. The toggle
    // path applies it after power-up, and that link was clean. A fixed top LDAC tier on a marginal
    // link is exactly that stutter (see apply_bt_codec), so the radio gets the preference whenever
    // it is seen coming up. Sending it twice to an up radio costs four IPC calls; not sending it
    // costs the session.
    {
        // Starts "not up": the first poll can land after the boot restore, and a radio first seen
        // already up has had nothing sent to it since it powered either.
        static int was_up = 0;
        const int up = bt_radio_up(st) ? 1 : 0;
        if (up && was_up == 0) apply_bt_codec();
        was_up = up;
    }
    if (switched_off) {
        bt_link_gone_by_switch();
    } else if (bt_radio_up(st)) {
        static long long bt_link_last = 0;
        const long long now = now_ms();
        // While a peer is named AND the listener is up, re-asking WHICH peer every 2 s learns
        // nothing — the name changes only with the link, and the link is pushed. While the name is
        // MISSING, ask every time: the address becomes readable a couple of stages into connection
        // setup, so an early empty read must not become the answer for the session.
        const long peer_every = cinder_bt_link_steady(
            bt_listener_is_on() ? 1 : 0, 1, g_bt_have_name ? 1 : 0)
            ? CINDER_BT_POLL_STEADY_MS : BT_LINK_POLL_MS;
        if (!g_bt_have_name || g_bt_peer_read_now || now < g_bt_peer_fast_until
            || now - bt_link_last >= peer_every) {
            bt_link_last = now;
            g_bt_peer_read_now = false;
            refresh_bt_connected();
            if (!g_bt_have_name) g_bt_peer_fast_until = 0;   // gone: back to the ordinary pace
        }
    } else if (g_bt_have_name) {
        // Radio down: nothing can be linked to it, and leaving the name behind strands the
        // reconnect logic — `bt_reconnect_tick` reads that same flag as "we are connected".
        refresh_bt_connected();
    }

    const int on = g_bt_have_name ? 1 : 0;
    if (on == cinder_get_bt_route()) return;      // no change: don't log every poll
    cinder_set_bt_route(on);
    // EACH OUTPUT COMES BACK TO ITS OWN SOUND PROFILE (R5), as it comes back to its own level
    // below. The UI swapped the live profile inside the call above if Bluetooth and the jack use
    // different ones. Done on BOTH edges: the connect edge re-asserts the chain further down
    // anyway, but the DISCONNECT edge never did, and that is the one where the jack would
    // otherwise go on playing the headphones' tuning.
    apply_profile_if_switched(on ? "bt connect" : "bt disconnect");
    // A new link renegotiates the codec, so the previous answer is stale the moment this fires. Read
    // it on the next frame rather than up to 2 s later — a connect is exactly when the USB-DAC panel
    // is being looked at.
    g_bt_sound_poll_now = 1;
    // Absolute-volume support is a property of the SINK, so a new connection has to re-ask. Clearing
    // it here rather than caching once is what makes swapping between two different pairs of
    // headphones pick the right mechanism for each.
    g_bt_abs_vol = -1;   // re-log the sink's answer on the new link
    char m[128];
    std::snprintf(m, sizeof m, "bt-vol: rocker now drives %s (GetBtStatus=%d, peer %s)",
                  on ? "BLUETOOTH" : "the 3.5 mm jack", st, on ? "named" : "gone");
    clog_(m);
    // ── EACH OUTPUT COMES BACK TO ITS OWN LEVEL ─────────────────────────────────────────────
    // The two attenuators hold different numbers on purpose and nothing here makes them agree.
    // This edge is where each one is put back to where THAT output was last left.
    //
    // Re-assert "Use Enhanced Mode" first: the radio does not carry the preference across a link,
    // and Sony's volume path checks it before transmitting anything.
    if (on) bt_apply_enhanced_mode("bt connect");
    // Subscribe to the sink's own volume reports. Done on CONNECT because that is when there is a
    // sink to report — and it is the only channel that ever says what the sink's level really is.
    if (on) run_guarded("bt: volume listener", 6, bt_vol_listener_start);
    if (on) {
        cinder_bt_volw_link(&g_bt_volw);
        g_bt_volw_marked = false;
        g_bt_avrcp_check_at = now_ms() + 15000;
        if (g_bt_volw_resume_until && now_ms() < g_bt_volw_resume_until) {
            clog_("bt-vol: headphones are back after the volume repair — playing again");
            set_transport(true);
            run_guarded("bt: resume after volume repair", 6, []() { cinder_audio_play(); });
        }
        g_bt_volw_resume_until = 0;
    }
    if (on) {
        // BLUETOOTH: walk the sink back to the level Bluetooth was last left at. Read the target
        // NOW, before the sink's own first report lands and overwrites the persisted value with
        // whatever the headphones happen to remember. `SetCurrentVolume` cannot do this — it is
        // inert here — so bt_vol_walk_tick steps, reads the notification, and steps again.
        // Not guarded: this only sets local state. The IPC is in bt_vol_walk_tick, which is.
        const int want = cinder_get_bt_volume();
        bt_vol_walk_start(want);
        char w[112];
        std::snprintf(w, sizeof w, "bt-vol: Bluetooth was last at %d/%d — walking the sink back to it",
                      want, CINDER_BT_VOL_MAX);
        clog_(w);
    } else {
        // 3.5 mm: the jack becomes live again. Its level lives in the ALSA codec master, which
        // nothing on the Bluetooth path touches, so this is a verify-and-repair rather than a
        // change — the resync compares hardware against the UI and only writes on a
        // mismatch. It used to run on the CONNECT edge, which is the one moment the jack is not
        // the output; the disconnect edge is when it matters.
        bt_vol_walk_stop();
        volume_resync_soon("bt disconnect");
    }

    // ── RECONNECT EDGE: re-assert everything a re-opened output can have reset ────────────────
    // Report: "Bluetooth volume can become disconnected after it reconnects." Cinder pushes the
    // volume, the codec preference and the DSP chain when the USER changes them — which meant
    // exactly twice per boot for most of them. Tearing the sink down and bringing it back up is
    // the one event that can undo all three behind our back, and nothing was watching for it.
    //
    // This is the right place to watch from: `GetBtStatus`/`GetConnectInformation` are the only
    // link source this firmware has. There is no /sys/class/bluetooth, no hcitool and no
    // /var/lib/bluetooth on it (checked on device 2026-08-10 — all three absent), so a sysfs or
    // BlueZ-shaped detector would simply never fire here.
    //
    // …AND ON THE DISCONNECT EDGE, for the same reason (#43). Losing the sink moves the sound
    // service back to the jack, which builds the jack's chain again, and nothing re-sent what
    // Cinder had set on it: the warm caches still said "already sent". Reported on Walkman One
    // with Clear Bass on (the six-band, patched into its chain): after Bluetooth, no sound on the
    // jack, and the stock player silent too once the Bluetooth services had flushed the settings.
    // The read-back afterwards puts what the service really holds in the log, so the next report
    // shows it either way.
    // Guarded individually: each is either a shell-out or a Sony IPC call, on the render thread.
    // NOT the volume — that is the walk / resync above.
    fx_cache_drop();   // an output change is exactly when the service may have moved under us
    run_guarded(on ? "bt: re-apply EQ after reconnect" : "jack: re-apply EQ after Bluetooth", 6,
                apply_eq_fn);
    run_guarded(on ? "bt: re-apply sound after reconnect" : "jack: re-apply sound after Bluetooth", 6,
                apply_sound_fn);
    if (!on) {
        g_fx_verify_why = "bt disconnect";
        run_guarded("jack: read the chain back", 6, fx_verify_thunk);
    }
}
