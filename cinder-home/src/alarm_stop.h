// alarm_stop.h — the alarm and Sleep > End of song (stop after this song).
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// ── ALARM (Settings ▸ Power ▸ Alarm, 2026-11-15) ────────────────────────────────────────────────
// Keeps the clock chip's wake alarm on the next time the alarm is due (`cinder-clock alarm`, setuid:
// /dev/rtc0 is root's), so a player asleep in suspend to RAM wakes for it — the alarm interrupt
// comes in through the PMIC, EINT 150, an armed wake source (memory: SPM wake sources). At the
// time the UI says what to play and how loud (cinder_alarm_fired). Runs in the 1 Hz housekeeping BEFORE the idle-suspend decision,
// so the tick a wake lands in starts the music before the player could sleep again. The time is
// the top bar's (local, mktime). An alarm missed by more than ten minutes (the player was off,
// say) does not play late.
// Is anything heard? g_playing alone is not it: it starts true and stays so on a boot with nothing
// to resume, and a paused stream's thread stays alive. `starting`: a press just made counts.
static bool alarm_heard(bool starting) {
    const Audible a = audible_now();
    return (starting ? amb_music_on() : a.library) || (g_rx_active && g_rx_phase == 3) || a.radio
        || a.usb_dac || a.ambient || (g_radio_alive && !g_radio_paused) || g_ap_out_open;
}

// Write the level the UI holds now. The jack's is a register; the headphones have no "set", so they
// are walked there (bt_volume.h), from `bt_was`, the level they are on if they have not said.
static void alarm_volume(int bt_was) {
    run_guarded("alarm: volume", 4, apply_volume);
    const int want = cinder_get_bt_volume();
    if (!cinder_get_bt_route() || want == bt_was) return;
    struct stat st;
    if (::stat("/tmp/cinder_a2dp_target", &st) == 0 && st.st_mtime >= ::time(nullptr) - 5) {
        // Cinder's own Bluetooth stack has them (see own_bt_volume_step): it takes a level.
        if (FILE* o = std::fopen("/tmp/cinder_bt_volume", "w")) {
            std::fprintf(o, "%d\n", want);
            std::fclose(o);
        }
        return;
    }
    const int seen = g_bt_vol_seen;
    bt_vol_walk_start(want);
    g_bt_vol_seen = seen >= 0 ? seen : bt_was;
    g_bt_vol_walk_alarm = true;
}

static void alarm_play(int act) {
    g_amb_hold_until = 0;
    g_alarm_carry = true;
    carry_out(act);
    g_alarm_carry = false;
}

static void alarm_tick() {
    static long long armed = -1;      // what the chip holds: epoch, 0 = nothing, -1 = not yet set
    static long long fired_for = 0;
    const int m = cinder_alarm_minutes();
    const time_t now = time(nullptr);
    // What the alarm plays waits for the headphones to get to its level: never louder first.
    static int waiting = 0;
    if (waiting && !(g_bt_vol_walk_alarm && g_bt_vol_walk_target >= 0)) {
        const int act = waiting;
        waiting = 0;
        if (!alarm_heard(true)) alarm_play(act);
    }
    const int bt_was = cinder_get_bt_volume();
    if (cinder_alarm_watch(alarm_heard(false) ? 1 : 0)) {
        clog_("alarm: over — the volume it replaced is back");
        alarm_volume(bt_was);
    }
    if (armed > 0 && now >= armed && now - armed < 600 && fired_for != armed) {
        fired_for = armed;
        screen_auto_wake();
        const bool heard = alarm_heard(true);
        const int before = cinder_get_bt_volume();
        const int act = cinder_alarm_fired(heard ? 1 : 0);
        char msg[128];
        if (!act) {
            std::snprintf(msg, sizeof msg, "alarm: it is time — %s",
                          heard ? "something is playing, left as it is" : "nothing to do");
        } else {
            const bool bt = cinder_get_bt_route() != 0;
            std::snprintf(msg, sizeof msg, "alarm: it is time — playing %s at %d/%d",
                          act == CINDER_ACT_AMBIENT_CHANGED ? "the soundscape"
                          : act == CINDER_ACT_PLAY_INDEX    ? "a new list"
                                                            : "the last song",
                          bt ? cinder_get_bt_volume() : cinder_get_volume(), bt ? CINDER_BT_VOL_MAX : 120);
        }
        clog_(msg);
        if (act) {
            // A stale "playing" would turn Play into Pause.
            g_playing = false;
            // A paused stream holds the output and the Play key: it lets go.
            radio_yield("Stopped: other audio started");
            alarm_volume(before);
            if (g_bt_vol_walk_alarm && g_bt_vol_walk_target >= 0) {
                waiting = act;
                g_amb_hold_until = now_ms() + 15000;
            } else {
                alarm_play(act);
            }
        }
    }
    long long next = 0;
    if (m >= 0) {
        struct tm lt;
        localtime_r(&now, &lt);
        lt.tm_hour = m / 60;
        lt.tm_min = m % 60;
        lt.tm_sec = 0;
        time_t t = mktime(&lt);
        if (t <= now) {
            lt.tm_mday += 1;
            t = mktime(&lt);
        }
        next = (long long)t;
    }
    if (next == armed) return;
    char cmd[96];
    std::snprintf(cmd, sizeof cmd, "/system/vendor/cinder/bin/cinder-clock alarm %lld", next);
    const int rc = std::system(cmd);
    char msg[128];
    if (next) std::snprintf(msg, sizeof msg, "alarm: set for %02d:%02d (in %lld min) -> rc=%d",
                            m / 60, m % 60, (next - (long long)now) / 60, rc);
    else std::snprintf(msg, sizeof msg, "alarm: off -> rc=%d", rc);
    clog_(msg);
    armed = next;   // also on failure: a helper that fails keeps failing, logged once, not each second
}

static void dsd_native_tick(long long now) {
    static long long next_ms = 0;
    static CinderDsdNative dsd;   // what to send, and why "off" is not always 2: dsd_native.h
    if (now < next_ms) return;
    next_ms = now + 2000;
    const int want = cinder_get_dsd_native() ? 1 : 0;
    if (!dsd.due(want)) return;
    if (dsd.ask_start()) {
        dsd.start = sound_service_number("builtin_dsd_process_mode");
        dsd.se_start = se_jack_dsd_native();
    }
    char kv[48];
    std::snprintf(kv, sizeof kv, "builtin_dsd_process_mode=%d", dsd.mode(want));
    const int a = sound_service_setting(kv);
    const int se = dsd.se(want);
    const int b = se < 0 ? 0 : sound_service_setting(se ? "se_hp_dsd_native_enabled=1" : "se_hp_dsd_native_enabled=0");
    char m[192];
    std::snprintf(m, sizeof m, "sound: native DSD %s (settings rc %d %d; mode %d, %d at start; 3.5 mm %d, %d at start)",
                  want ? "on" : "off, as the player started", a, b, dsd.mode(want), dsd.start, se, dsd.se_start);
    clog_(m);
    if (a == 0 && b == 0) dsd.sent = want;   // otherwise the service is not up yet: again in 2 s
}

static void sd_watch_tick(long long now) {
    static long long next_ms = 0;
    if (now < next_ms || g_msc_active) return;
    next_ms = now + 5000;

    static int  last = -1;              // -1 not yet seen, 0 no card, 1 in the slot but unmounted, 2 mounted
    static long long unmounted_since = 0;
    static bool said_late = false;
    char type[32] = {0};
    static int card_seen = 0;
    int total = 0, free = 0;
    const int card = cinder_card_space(&total, &free);
    const int state = !sd_card_present() ? 0 : (sd_card_mounted(type, sizeof type) ? 2 : 1);
    if (state != last) {
        char m[160];
        if (state == 2)
            std::snprintf(m, sizeof m, "storage: SD card mounted at /contents_ext (%s)", type);
        else
            std::snprintf(m, sizeof m, "storage: %s", state == 0 ? "no SD card in the slot"
                                                          : "SD card in the slot but NOT mounted");
        clog_(m);
        // The first sighting too: deferred_up's own report can land before the card is mounted
        // (4.45 s against 4.65 s on 2026-11-11), and then nothing told the Storage screen.
        report_storage();
        // The card's playlists: the library was opened before the card was mounted, so the ones
        // synced into its MUSIC folder are read now (cinder_playlists_reload has the measurement).
        if (state == 2) {
            const int n = cinder_playlists_reload();
            if (n >= 0) {
                std::snprintf(m, sizeof m, "playlists: re-read with the card mounted -> %d", n);
                clog_(m);
            }
            // The index too: the boot scan runs before the card is mounted (line 124 against 147 of
            // the 2026-12-02 log), so the card's songs never reached it. Not before the library
            // opens: the scan takes MTPDB's ids by path, and without them every song gets a new id.
            if (g_db_ready && adv_on("own_index")) cinder_index_scan();
        }
        last = state;
        unmounted_since = now;
        said_late = false;
    } else if (card != card_seen) {
        report_storage();       // the card answered after the last report
    }
    card_seen = card;
    if (state == 1 && !said_late && now - unmounted_since >= 60000) {
        said_late = true;
        clog_("storage: the SD card is still not mounted a minute later — its albums cannot play, "
              "and a library scan now would drop them");
    }
}

// What the UI is told from inside the poll's Sony guard. The UI may read the song's tags from the SD
// card here while it holds a lock (ReplayGain; in v0.4 the lyrics too), and a card being scanned can
// take longer than the guard's 8 s (#83). Unwound there, the lock stayed taken for good and the next
// frame hung. So these are never unwound: a slow card is a pause that ends.
static struct { const char* uri; float progress; int cur, tot, playing, rc; } g_tell;
static int tell_now_playing(const char* uri, float progress, int playing) {
    g_tell.uri = uri; g_tell.progress = progress; g_tell.playing = playing; g_tell.rc = 0;
    run_watchdog_only("now playing: tell the UI", 30, []() {
        g_tell.rc = cinder_set_now_playing_uri(g_tell.uri, g_tell.progress, g_tell.playing,
                                               battery_level());
    });
    return g_tell.rc;
}
static void tell_position(int cur, int tot, int playing) {
    g_tell.cur = cur; g_tell.tot = tot; g_tell.playing = playing;
    run_watchdog_only("position: tell the UI", 30, []() {
        cinder_set_play_position(g_tell.cur, g_tell.tot, g_tell.playing);
    });
}

// Poll the now-playing URI; on change, push it to the UI (cinder-ffi resolves title/artist/
// codec from the library DB). Then push the REAL position/duration/state from the
// PlayEventListener every tick — that is what drives the progress bar, and unlike the old local
// estimate it survives seeks, mid-track starts and wrong tag durations.
// Set when the user has just started something, to make the very next poll ask the service
// immediately instead of waiting for the listener to tick. See g_np_poll_now's use below.
bool g_np_poll_now = false;  // fwd-declared above

// How fast the audio shim's Framework::Pump() loop spins. It exists to deliver binder replies, so
// the right rate is "as slow as the thing waiting on a reply can tolerate".
//   awake                 20 ms — the UI shows a moving progress bar and answers presses.
//   dark, just pressed   100 ms — a transport press while the screen is off still wants its reply
//                                 promptly; bounded by TRANSPORT_GRACE_MS.
//   dark, otherwise      250 ms — nothing is waiting on it faster than that. Measured 2026-08-11:
//                                 the pump thread was the joint-largest source of cinder-home's
//                                 standby wakeups (10.2 ctxt/s of 20.9 total), and it is the half
//                                 the render loop's poll() change does not touch.
//
// DARK + PLAYING USED TO BE 100 ms, and that was the wrong rate for the longest-lived state a music
// player has — screen off, in a pocket, playing for hours. The pump exists only to deliver binder
// REPLIES to our own client calls; the audio is decoded by SoundServiceFw and does not ride on it at
// all. What does ride on it is the position callback (~1/s) and the track boundary, both consumed by
// 1 Hz housekeeping — so a 250 ms delivery window is invisible to every consumer, and it drops 6
// wakeups a second in the state the device spends most of its life in.
static void apply_pump_interval() {
    // g_playing is INTENT and it starts `true`, so on a boot where nothing has been played it
    // stays true forever and the pump never backed off at all (measured: 10.3 ctxt/s on a dark,
    // idle device that had played nothing). Hence the grace window rather than the intent flag.
    const bool just_pressed = now_ms() - g_transport_at < TRANSPORT_GRACE_MS;
    // 500, NOT 250. The paragraph above already contains the argument: the only things riding
    // this pump are the position callback (~1/s) and the track boundary, and both are consumed
    // by 1 Hz housekeeping — so 250 ms was four times finer than anything downstream can
    // observe, and the panel is dark, so nothing is displaying position anyway (audit B7).
    // Responsiveness after a keypress is covered separately by the `just_pressed` window.
    //
    // Halves the remaining pump wakeups in the pocket-playing state, 4/s to 2/s. NOT 1000 ms:
    // that would put the pump and the 1 Hz housekeeping tick on the same period, where they
    // can alias — a boundary event could then wait a whole second for the tick that consumes
    // it, every time, instead of half a period on average.
    cinder_audio_pump_set_interval(g_screen_on ? 20 : (just_pressed ? 100 : 500));
    cpu_floor_update();   // every screen change passes through here
}

void poll_now_playing() {
    // A start or a skip is still running: what the service would say is the last song's, and asking
    // would wait for it. player_worker_tick() has this run as soon as it is done.
    if (worker::busy()) return;
    static char last[1024];
    static unsigned last_events = 0;
    static int  last_cur = -1, last_tot = -1;
    static long long last_uri_ms = 0;

    // ── EVERYTHING FREE, FIRST ──────────────────────────────────────────────────────────────
    // `cinder_audio_position` / `_is_playing` / `_listener_events` are atomic loads of values the
    // PlayEventListener already pushed to us — ZERO IPC (see player_shim.cpp). `current_uri` is the
    // only call here that costs a binder round trip, so it is the only one worth gating.
    int cur = -1, tot = -1;
    const bool have_pos = cinder_audio_position(&cur, &tot) != 0;

    // A TRACK BOUNDARY IS VISIBLE WITHOUT ASKING. The URI can only change at one, and a boundary
    // always shows in the two numbers already in hand: the duration changes, and/or the position
    // jumps backwards. So the round trip is spent when something might have changed rather than
    // once a second to discover that nothing did.
    //
    // This was the single largest sustained cost of a Bluetooth session with the panel dark — one
    // IPC per second, for hours, to detect an event that happens about once every four minutes
    // (docs/BATTERY_BT.md). The comment this replaces was right that idle costs zero; it just did
    // not notice that PLAYING is the state a music player is actually in.
    bool boundary = false;
    if (have_pos) {
        // `tot != last_tot` deliberately fires on the FIRST read too (last_tot starts -1), so a
        // resumed sequence or a track that starts without a transport press still names itself
        // immediately instead of waiting for the backstop.
        if (tot != last_tot) boundary = true;
        if (last_cur >= 0 && cur < last_cur - 1500) boundary = true;
        last_cur = cur;
        last_tot = tot;
    }

    // The URI read is a BINDER ROUND TRIP into hagodaemon (GetCurrentStatus, plus a std::string
    // copied out). The PlayEventListener tells us when something happened: onPlayTimeUpdated fires
    // ~1x/sec while playing and not at all while stopped, so a moved counter is still the outer
    // gate — idle costs zero IPC, exactly as before.
    unsigned events = cinder_audio_listener_events();
    // …EXCEPT right after the user pressed play. The listener has not necessarily fired yet at that
    // point, so waiting for it means the screen keeps showing the previous track — for up to a
    // second on the housekeeping tick, plus however long the first callback takes. That delay is
    // most of what "playing a song from the library feels laggy" actually is: the audio starts, and
    // the UI just sits there.
    const bool moved = (events != last_events);
    last_events = events;
    const long long np_now = now_ms();
    if (g_zappin_handoff.pending && np_now - g_zappin_handoff.armed_ms >= 15000) {
        // A lost PlayerService callback must not create an unbounded binder poll loop, nor leave
        // persistence held with nothing left to release it. Release instead of waiting for a later Play: the FFI puts the intended state in place
        // (the restored bookmark, or the fresh track from zero) and persistence resumes.
        clog_("ZAPPIN: normal-play handoff not confirmed in 15 s — released to the intended track");
        cinder_zappin_abandon();
        g_zappin_handoff = ZappinHandoff{};
    }
    bool force = g_np_poll_now || g_zappin.waiting_uri || g_zappin_handoff.pending;
    g_np_poll_now = false;
    // A slow backstop, for the one case the free signals cannot see: two consecutive tracks of
    // EXACTLY the same length, where the reset also lands between two samples. 30 s of staleness in
    // that corner costs 0.03 IPC/s against the 1.0/s it replaces.
    const bool stale = np_now - last_uri_ms >= 30000;

    if (force || (moved && (boundary || stale))) {
        last_uri_ms = np_now;
        char uri[1024];
        // GetCurrentStatus is a binder round trip, unguarded, reached from housekeeping at every
        // track boundary. Refused after a recovery for the same reason as display_backlight.
        int n = g_ipc_dead ? -1 : cinder_audio_current_uri(uri, sizeof uri);
        if (n > 0) {
            const bool changed = std::strcmp(uri, last) != 0;
            const bool had_track = last[0] != 0;
            if (changed) {
                std::strncpy(last, uri, sizeof last - 1);
                last[sizeof last - 1] = 0;
            }
            // Without a preview this is main's call exactly: a track change reported at 0 with
            // the transport intent (g_playing and its grace window), and no extra binder read.
            const bool preview_poll = g_zappin.active || g_zappin.owns_sequence
                || g_zappin_handoff.pending;
            const bool service_playing = preview_poll && cinder_audio_is_playing() != 0;
            // A fresh play must report near 0:00 before it confirms. An absolute window, as
            // zappin_new_request_position_ready uses: callbacks arrive about once a second, so a
            // 1 % rule left no sample inside it on a track shorter than ~100 s.
            const bool near_start = have_pos && cur >= 0 && tot > 0 && cur <= 2500;
            const bool expected_handoff_uri = g_zappin_handoff.pending
                && (g_zappin_handoff.restore
                    || std::strcmp(uri, g_zappin_handoff.uri) == 0);
            const bool restore_same_uri = g_zappin_handoff.restore
                && std::strcmp(uri, g_zappin_handoff.uri) == 0;
            const long long position_error = have_pos
                ? std::llabs((long long)cur - g_zappin_handoff.target_ms) : 0x7fffffffLL;
            const bool handoff_position_ready = restore_same_uri
                ? position_error <= 1500 : near_start;
            const bool handoff_confirmable = expected_handoff_uri && have_pos && tot > 0
                && service_playing && handoff_position_ready;
            // Pass the service's measured position. In particular, same-URI Full confirmation
            // waits for a real near-zero PlayerService report; no synthetic progress=0 can release
            // the FFI persistence hold.
            float progress = 0.0f;
            if (have_pos && tot > 0 && cur >= 0)
                progress = std::max(0.0f, std::min(1.0f, (float)cur / (float)tot));
            int notify_rc = 0;
            if (!preview_poll) {
                if (changed) tell_now_playing(uri, 0.0f, g_playing ? 1 : 0);
            } else if (changed || handoff_confirmable) {
                notify_rc = tell_now_playing(uri, progress, service_playing ? 1 : 0);
            }
            if (g_zappin_handoff.pending && handoff_confirmable && notify_rc == 0) {
                cinder_zappin_confirm_handoff(uri, progress, service_playing ? 1 : 0);
                if (cinder_zappin_take_handoff_confirmed() == 1)
                    g_zappin_handoff = ZappinHandoff{};
            }
            // A seek is allowed only after PlayerService reports the expected URI. The identity
            // and generation check rejects a delayed callback from a prior candidate or session.
            if (g_zappin.active && g_zappin.waiting_uri && std::strcmp(uri, g_zappin.uri) == 0
                && zappin_new_request_position_ready(have_pos, cur)
                && cinder_zappin_confirm_candidate(g_zappin.generation, g_zappin.index,
                                                   g_zappin.object_id, uri)) {
                g_zappin.waiting_uri = false;
                g_zappin.seek_rc = 0;
                const int seek_guard_rc = g_zappin.start_ms > 0
                    ? run_guarded("ZAPPIN: seek to planned preview start", 8, []() {
                        g_zappin.seek_rc = cinder_audio_seek_ms((int)g_zappin.start_ms);
                        if (g_zappin.seek_rc == 0) cinder_notify_seek_ms((int)g_zappin.start_ms);
                    })
                    : 0;
                if (!zappin_seek_was_sent(seek_guard_rc, g_zappin.seek_rc)) {
                    clog_("ZAPPIN: planned seek could not be sent — skipping this candidate");
                    zappin_advance(true, true);
                    return;
                }
                cinder_zappin_set_source(g_zappin.source);
                g_zappin.started = true;
                g_zappin.last_tick_ms = np_now;
                g_zappin.elapsed_ms = 0;
                cinder_zappin_set_progress(0, (unsigned)std::max(0LL, g_zappin.length_ms),
                                           (unsigned)(g_zappin.index + 1),
                                           (unsigned)g_zappin.count);
                // A Pause pressed while the URI was in flight is still authoritative when the
                // delayed callback arrives; confirmation must never silently resume playback.
                if (zappin_resume_after_confirmation(g_user_paused)) set_transport(true);
                // The preview page shows the source and start position persistently. Candidate
                // changes must not cover its transport controls with a repeated source toast.
            }
            // STOP AFTER THIS SONG, the late case. stop_after_tick() pauses just BEFORE the end,
            // from an extrapolated position; if that missed — a callback that stalled, a song
            // shorter than its reported length — the next song has begun, and the best left is to
            // pause it and put it back to 0:00. Not after a transport press (`force`, or inside the
            // grace window): a song the user skipped to or picked is not the song that ended, and
            // the setting then applies to it instead.
            if (changed && had_track && !force && np_now - g_transport_at > TRANSPORT_GRACE_MS
                && !g_zappin.owns_sequence && cinder_get_stop_after()) {
                clog_("stop-after: the next song began before the pause landed — pausing it at 0:00");
                set_transport(false);
                run_guarded("stop-after: pause the next song", 8, []() {
                    cinder_audio_seek_ms(0);   // seek first: it wraps itself in a pause/resume
                    cinder_audio_pause();
                });
                cinder_stop_after_done();
            }
        }
    }
    if (g_zappin.active && g_zappin.waiting_uri && np_now - g_zappin.waiting_since_ms >= 10000) {
        clog_("ZAPPIN: URI confirmation timed out — skipping this candidate once");
        zappin_advance(true, true);
    }
    // The service is the authority on position, and eventually on whether it is really playing —
    // which is how a track ending, or PlayerService pausing for its own reasons, reaches the UI.
    //
    // But cinder_audio_is_playing() is derived from the position having MOVED recently, and that
    // lags a transport command in both directions: just after Play the position hasn't moved yet
    // (~1 s until the next onPlayTimeUpdated), and just after Pause it looks like it moved 2.5 s ago.
    // Adopting it immediately therefore flickered the transport glyph back to the old state right
    // after every press. So for a short grace window our own intent wins; after that the service's
    // view takes over.
    if (have_pos) {
        if (np_now - g_transport_at > TRANSPORT_GRACE_MS)
            g_playing = cinder_audio_is_playing() != 0;
        tell_position(cur, tot, g_playing ? 1 : 0);
    }

    // Count only actual playing time. The housekeeping cadence is low-frequency and continues
    // while the panel is dark; paused/buffering wall time is excluded and no render tick owns this.
    if (g_zappin.active && g_zappin.started) {
        const long dt = (long)std::max(0LL, std::min(2000LL, np_now - g_zappin.last_tick_ms));
        g_zappin.last_tick_ms = np_now;
        const bool service_playing = cinder_audio_is_playing() != 0;
        if (g_playing && service_playing) g_zappin.elapsed_ms += dt;
        cinder_zappin_set_progress((unsigned)std::max(0LL, g_zappin.elapsed_ms),
                                   (unsigned)std::max(0LL, g_zappin.length_ms),
                                   (unsigned)(g_zappin.index + 1),
                                   (unsigned)g_zappin.count);
        const bool natural_end = !g_user_paused && !service_playing && have_pos && tot > 0
            && cur >= tot - 1000;
        if (natural_end || g_zappin.length_ms <= 0 || g_zappin.elapsed_ms >= g_zappin.length_ms)
            zappin_advance(true, true);
    }

    // ── REPEAT-ALL ──────────────────────────────────────────────────────────────────────────────
    // PlayerService has no loop-the-queue primitive, so the boundary is watched for instead. It is
    // unmistakable and was measured rather than guessed (2026-08-26, DEVICE_TESTS.md 3f): at the
    // end of a queue the position PINS at the duration, `playing` goes 1 -> 0, and the URI does not
    // change. Nothing else in normal playback looks like that — a track boundary moves the URI, and
    // a pause mid-track leaves the position short of the duration.
    //
    // Deliberately reading cinder_audio_is_playing() rather than g_playing: g_playing is held at
    // the user's last intent for TRANSPORT_GRACE_MS after a press, which is exactly the wrong
    // answer here — the queue ending is the service's news, not ours.
    //
    // The latch matters. Without it this fires every frame for as long as the player sits at the
    // end, which would re-issue the sequence ~60 times a second. It clears as soon as the position
    // leaves the end, so the next lap re-arms it.
    static bool repeat_all_fired = false;
    if (!g_zappin.owns_sequence && have_pos && tot > 0 && cinder_get_repeat_all()) {
        // 1500 ms of slack: the last onPlayTimeUpdated before the end need not land exactly on the
        // duration, and a track can stop a beat short of its own reported length.
        //
        // TWO GATES THE ORIGINAL DID NOT HAVE, because "position pinned at the duration and
        // `playing` gone to 0" is not unique to the end of a queue:
        //
        //   * `cinder_on_last_track()` — a PAUSE inside the last 1.5 s of ANY track makes exactly
        //     this shape. Without this, pausing a second before the end of track 3 of 12 restarted
        //     the whole queue from track 1. Only the final entry of the sequence PlayerService was
        //     given can be a queue end.
        //   * `!g_user_paused` — and on that final track, a pause is still a pause. `g_playing` is
        //     no help (the poll above has already overwritten it with the service's view, which is
        //     0 either way), so the user's own last intent is tracked separately.
        const bool at_end = cur >= tot - 1500 && cinder_audio_is_playing() == 0
                            && cinder_on_last_track() && !g_user_paused;
        if (at_end && !repeat_all_fired) {
            repeat_all_fired = true;
            clog_("repeat-all: queue ended — restarting it from the first track");
            // CINDER'S CONTEXT, NOT THE SHIM'S LAST URI LIST. `cinder_audio_restart_sequence`
            // replays what was last handed over, and a queue flush hands over
            // `[current] + queue + context[idx+1..]` — so after swipe-queueing one song at track 5
            // of an album, every lap played 5-12 and tracks 1-4 never came back. The fallback is
            // kept for the case where the UI has no context to rebuild from (a sequence started
            // before a library reload), where replaying the tail beats stopping.
            run_guarded("repeat-all: restart sequence", 8, []() {
                if (cinder_repeat_all_prepare()) play_pending_sequence("repeat-all", PendingSequenceMode::StartNew);
                else cinder_audio_restart_sequence();
            });
        } else if (!at_end) {
            repeat_all_fired = false;
        }
    } else {
        repeat_all_fired = false;
    }
}

// ── STOP AFTER THIS SONG (Sleep ▸ End of song) ────────────────────────────────────────────────
// PlayerService has no "stop at the end of this track" call, and the position arrives only ~1x/s
// (onPlayTimeUpdated), so waiting for the boundary would let up to a second of the NEXT song out
// before the pause landed. Instead the position is EXTRAPOLATED between callbacks — last value
// plus the time since it changed, capped so a stalled callback cannot run the estimate away — and
// the pause goes in STOP_AFTER_LEAD_MS before the end. Resuming then plays that sliver and carries
// on into the next song, which is what "stop after this one" means.
//
// Runs every frame of the render loop (60 Hz lit, 10 Hz dark), not on the 1 Hz housekeeping tick:
// at 1 Hz the pause could land anywhere in the last second. Costs one FFI read per frame while
// armed, and nothing else. The late case — the next song began anyway — is caught in
// poll_now_playing at the URI change.
static const long STOP_AFTER_LEAD_MS = 150;

static void stop_after_tick() {
    // A ZAPPIN pass temporarily owns track boundaries; the user's one-shot stop-after setting
    // must remain armed for ordinary playback after the preview hand-off.
    if (g_zappin.owns_sequence) return;
    if (worker::busy()) return;   // the position is the last song's
    static int  last_cur = -1;
    static long long cur_at = 0;
    if (!cinder_get_stop_after()) {
        last_cur = -1;
        return;
    }
    int cur = -1, tot = -1;
    if (cinder_audio_position(&cur, &tot) == 0 || tot <= 0 || cur < 0) return;
    const long long now = now_ms();
    if (cur != last_cur) {
        last_cur = cur;
        cur_at = now;
    }
    // Paused (by the user, or the service): the song is not advancing, so neither is the estimate.
    if (g_user_paused || cinder_audio_is_playing() == 0) {
        cur_at = now;
        return;
    }
    const long ahead = (long)(now - cur_at < 1500 ? now - cur_at : 1500);
    if ((long)cur + ahead < (long)tot - STOP_AFTER_LEAD_MS) return;
    clog_("stop-after: end of the song — pausing");
    set_transport(false);
    run_guarded("stop-after: pause", 6, []() { cinder_audio_pause(); });
    cinder_stop_after_done();
    last_cur = -1;
}

// What the player's thread (player_worker.h) has to say. Every frame; a few atomic loads.
static void player_worker_tick() {
    if (worker::stuck() && !g_ipc_dead) ipc_died("the player's thread");
    static bool was_busy = false;
    const bool busy = worker::busy();
    if (was_busy && !busy) g_np_poll_now = g_house_due = true;   // name the new song on this frame
    was_busy = busy;
    const int failed = worker::take_failure();
    if (failed == worker::kStartFailed) {
        clog_("transport: the player refused the sequence");
        g_last_play_started_uri[0] = 0;
        g_transport_at = 0;   // the service's own view of play/pause, from the poll below
    } else if (failed == worker::kPrevFailed) {
        clog_("transport: PrevTrack failed (head of sequence) -> restart");
        cinder_notify_seek_ms(0);
        run_handed_over("transport: restart at the head", 10, []() { cinder_audio_seek_ms(0); });
    }
}

// Concrete app. The pure virtual destructor (slots 0,1) is satisfied by ~CinderApp.
// We override every lifecycle hook ONLY to trace it (each calls the base default), so the
// device log shows exactly how far the appmgr/easel handshake progresses.
class CinderApp : public easel::ApplicationBase {
public:
    ~CinderApp() override = default;
    void OnInitialize() override     { clog_("app:OnInitialize");     easel::ApplicationBase::OnInitialize(); }
    void OnPostInitialize() override { clog_("app:OnPostInitialize"); easel::ApplicationBase::OnPostInitialize(); }
    void OnActivate() override       { clog_("app:OnActivate");       easel::ApplicationBase::OnActivate(); }
    void OnForeground() override     { clog_("app:OnForeground");     g_foreground = true; render_up(); easel::ApplicationBase::OnForeground(); }
    void OnBackground() override     { clog_("app:OnBackground");     stop_analyzer(); easel::ApplicationBase::OnBackground(); }
    void OnInactivate() override     { clog_("app:OnInactivate");     easel::ApplicationBase::OnInactivate(); }
    void OnFinalize() override       { clog_("app:OnFinalize");       stop_analyzer(); cinder_render_shutdown(); easel::ApplicationBase::OnFinalize(); }
    // THROTTLED AT THE PRINT, NOT AT THE CALLER. The call is cheap and WANTS to be frequent — the
    // boot animation is stubborn and init can respawn it — but this used to write a line every
    // time, which welded the kill rate to the log rate. Trying to fix the log by calling less is
    // exactly what let the animation sit on top of the Cinder UI on 2026-09-04 (reported from the
    // device). Same rule as every other retry log in this file: the throttle belongs at the print.
    void StopBootAnimation() override {
        static int said = 0;
        if (said < 5) { ++said; clog_("app:StopBootAnimation"); }
        else if (said == 5) { ++said; clog_("app:StopBootAnimation (killing it repeatedly; further calls not logged)"); }
        easel::ApplicationBase::StopBootAnimation();
    }
};
