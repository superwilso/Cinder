// dev_channel.h — the dev command channel: drive playback over adb with no screen (CINDER_DEV builds only).
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

#ifdef CINDER_DEV
// ── the dev command channel: drive playback over adb with no screen (owner, 2026-11-19) ──────────
// `tools/devctl.sh cmd 'seek 210000' state` writes /tmp/cinder_cmd (one command a line) and reads the
// answers back from /tmp/cinder_cmd.out. Keyed on the file's mtime to the NANOSECOND, so two
// commands in the same second both run (the settings flag's whole-second key would drop one).
static void dev_command_tick() {
    static struct timespec seen = {0, 0};
    struct stat st{};
    if (::stat("/tmp/cinder_cmd", &st) != 0) return;
    if (st.st_mtim.tv_sec == seen.tv_sec && st.st_mtim.tv_nsec == seen.tv_nsec) return;
    const bool first = seen.tv_sec == 0;
    seen = st.st_mtim;
    if (first && st.st_mtime < ::time(nullptr) - 5) return;   // a file older than us is stale
    FILE* in = std::fopen("/tmp/cinder_cmd", "r");
    if (!in) return;
    std::string out;
    char line[256];
    while (std::fgets(line, sizeof line, in)) {
        char word[32] = "";
        long long n = 0;
        const int got = std::sscanf(line, "%31s %lld", word, &n);
        if (got < 1 || word[0] == '#') continue;
        char res[512];
        const std::string w = word;
        if (w == "state") {
            char s[400] = "";
            cinder_dev_state(s, sizeof s);
            char uri[300] = "";
            cinder_audio_current_uri(uri, sizeof uri);
            std::snprintf(res, sizeof res, "%s uri=%s", s, uri);
        } else if (w == "play" || w == "pause") {
            if (g_playing != (w == "play")) carry_out(CINDER_ACT_PLAYPAUSE);
            std::snprintf(res, sizeof res, "%s: ok", word);
        } else if (w == "next" || w == "prev") {
            carry_out(w == "next" ? CINDER_ACT_NEXT : CINDER_ACT_PREV);
            std::snprintf(res, sizeof res, "%s: ok", word);
        } else if (w == "seek" && got == 2) {
            g_seek_do_ms = (int)n;
            run_handed_over("dev: seek", 6, seek_do_fn);
            std::snprintf(res, sizeof res, "seek %lld: ok", n);
        } else if (w == "album" || w == "find") {
            // The rest of the line: `album 1234 [track]`, `album let it bleed`, `find rumours`.
            std::string rest = std::strstr(line, word) + std::strlen(word);
            while (!rest.empty() && (rest[0] == ' ' || rest[0] == '\t')) rest.erase(0, 1);
            while (!rest.empty() && (rest.back() == '\n' || rest.back() == '\r' || rest.back() == ' ')) rest.pop_back();
            if (w == "find") {
                char found[1600] = "";
                cinder_dev_find(rest.c_str(), found, sizeof found);
                out += found[0] ? found : "no album matches";
                out += '\n';
                continue;
            }
            int track = 0;
            const size_t sp = rest.find_last_of(' ');
            if (sp != std::string::npos && rest.find_first_not_of("0123456789", sp + 1) == std::string::npos && sp + 1 < rest.size()) {
                track = std::atoi(rest.c_str() + sp + 1);
                rest.erase(sp);
            }
            const int act = cinder_dev_play_album(rest.c_str(), track);
            if (act) carry_out(act);
            std::snprintf(res, sizeof res, "album %s from song %d: %s", rest.c_str(), track > 0 ? track : 1, act ? "playing" : "no match");
        } else if (w == "restore") {
            // Undo a test that replaced the queue (tools/devctl.sh queue restore DIR): copy the backup
            // from /tmp/cinder_restore_{queue,resume}.conf over the live files and reload them the way
            // boot does (paused; the next ▶ resumes). The copy happens HERE, on the thread that saves
            // the position each second; copied from adb, that save overwrote resume.conf first.
            if (g_playing) carry_out(CINDER_ACT_PLAYPAUSE);
            for (const char* f : {"queue", "resume"}) {
                const std::string src = std::string("/tmp/cinder_restore_") + f + ".conf";
                const std::string dst = std::string("/data/cinder/") + f + ".conf";
                FILE* s = std::fopen(src.c_str(), "r");
                if (!s) continue;
                std::string body;
                char b[1024];
                for (size_t k; (k = std::fread(b, 1, sizeof b, s)) > 0;) body.append(b, k);
                std::fclose(s);
                if (FILE* d = std::fopen(dst.c_str(), "w")) {
                    std::fwrite(body.data(), 1, body.size(), d);
                    std::fclose(d);
                }
                std::remove(src.c_str());
            }
            const int rr = cinder_resume_load("/data/cinder/queue.conf", "/data/cinder/resume.conf");
            if (rr == 1) g_playing = false;
            std::snprintf(res, sizeof res, "restore: %s", rr == 1 ? "queue reloaded, paused" : "nothing to restore");
        } else if (w == "shuffle" && got == 2) {
            const int act = cinder_dev_shuffle((int)n);
            if (act > 0) carry_out(act);
            std::snprintf(res, sizeof res, "shuffle %lld: %s", n, act < 0 ? "already" : "changed");
        } else if (w == "next_album" || w == "prev_album") {
            carry_out(w == "next_album" ? CINDER_ACT_NEXT_ALBUM : CINDER_ACT_PREV_ALBUM);
            std::snprintf(res, sizeof res, "%s: ok", word);
        } else if (w == "toggle") {
            // The Play key exactly (a live source takes it), whatever g_playing says.
            carry_out(CINDER_ACT_PLAYPAUSE);
            std::snprintf(res, sizeof res, "toggle: ok");
        } else if (w == "radio" && got == 2) {
            radio_act(CINDER_ACT_RADIO_OPEN);   // the list, as opening the page reads it
            const bool ok = n >= 0 && cinder_dev_radio((int)n);
            if (ok) radio_play();
            else radio_yield("");
            std::snprintf(res, sizeof res, "radio %lld: %s", n, ok ? "starting" : "stopped (no such station)");
        } else if (w == "fm" && got == 2) {
            cinder_dev_fm((int)n);
            carry_out(CINDER_ACT_FM_POWER);
            std::snprintf(res, sizeof res, "fm %lld: ok", n);
        } else if (w == "bt" && got == 2) {
            // Sony's Bluetooth through Cinder's own switch, so the reconnect ladder agrees with it
            // (Phase 4a tests stop Sony's stack while Cinder's own one has the radio).
            cinder_set_bt_on(n ? 1 : 0);
            carry_out(CINDER_ACT_BT_TOGGLE);
            std::snprintf(res, sizeof res, "bt %lld: asked", n);
        } else if (w == "wifi" && got == 2) {
            wifi_act(n ? CINDER_ACT_WIFI_ON : CINDER_ACT_WIFI_OFF);
            std::snprintf(res, sizeof res, "wifi %lld: asked", n);
        } else if (w == "reload") {
            library_reload_async();
            std::snprintf(res, sizeof res, "reload: started in the background");
        } else if (w == "rescan") {
            carry_out(CINDER_ACT_LIBRARY_RESCAN);   // Settings ▸ Database's row; the log says how it goes
            std::snprintf(res, sizeof res, "rescan: asked");
        } else if (w == "repeat" && got == 2) {
            const int act = cinder_dev_set_repeat((int)n);
            if (act) carry_out(act);
            std::snprintf(res, sizeof res, "repeat %lld: %s", n, act ? "changed" : "already");
        } else {
            std::snprintf(res, sizeof res, "unknown: %s (state, play, pause, next, prev, seek MS, repeat 0-3, shuffle 0|1, find TEXT, album ID|TEXT [SONG], restore, reload, rescan, toggle, next_album, prev_album, radio N (-1 stops), fm 0|1, wifi 0|1, bt 0|1)", word);
        }
        out += res;
        out += '\n';
    }
    std::fclose(in);
    if (FILE* o = std::fopen("/tmp/cinder_cmd.out", "w")) {
        std::fputs(out.c_str(), o);
        std::fclose(o);
    }
}
#endif

static void seek_do_fn() {
    int rc = cinder_audio_seek_ms(g_seek_do_ms);
    char m[80];
    std::snprintf(m, sizeof m, "touch: seek -> %d ms (sent=%s)", g_seek_do_ms, rc == 0 ? "yes" : "NO CONTROLLER");
    clog_(m);
}

// The banked half of the two above, run after the drain alongside transport_tick(). Order matters
// only in the frame where both are owed: a drag is a single deliberate gesture and a backlog is
// not, so the gesture goes first rather than queueing behind up to 8 skips.
//
// The seek is GUARDED where it was not before. It is a ~700 ms Sony round trip on the render
// thread, which is precisely the shape run_guarded exists for; it was previously bare, so a
// PlayController that faulted or hung inside SeekTime took the whole app with it. 10 s covers the
// measured 700 ms with an order of magnitude of headroom.
static void scrub_carry();
static void scrub_tick() {
    if (g_scrub_apply_pending) {
        g_scrub_apply_pending = false;
        scrub_carry();
    }
    if (g_seek_pending_ms >= 0) {
        g_seek_do_ms = g_seek_pending_ms;
        g_seek_pending_ms = -1;
        if (g_zappin.owns_sequence) {
            // The drag was measured against the preview SAMPLE's duration, so its target means
            // nothing in the restored song: hand the pre-preview queue back at its bookmark (with
            // the confirmation that releases the hold) and drop the seek.
            g_seek_do_ms = -1;
            run_guarded("ZAPPIN: restore normal queue instead of a sample seek", 12, []() {
                zappin_restore_origin("ZAPPIN seek hand-over");
            });
            if (g_screen_on) cinder_render_tick();
            return;
        }
        // The bar is already on the target (cinder_scrub_end re-anchored it), so painting first
        // puts the finger's own result on the glass before the engine is asked for it. ~16 ms.
        if (g_screen_on) cinder_render_tick();
        run_handed_over("touch: seek", 10, seek_do_fn);
    }
}

static void scrub_carry() {
    int act = cinder_scrub_action();
    if (act == CINDER_ACT_NONE) return;
    if (g_scrub_active && g_touch_down) {
        const long long now = now_ms();
        if (now - g_scrub_last_apply_ms < SCRUB_APPLY_MS) return;   // release will re-emit it
        g_scrub_last_apply_ms = now;
    }
    carry_out(act);
}

// The left-edge Back swipe: it must START within EDGE_BACK_W of the left edge and travel
// EDGE_BACK_TRAVEL rightward. 38 px (about 3 mm of glass) and 120 px were hard to hit on Now
// Playing (owner, 2026-11-03): a thumb that lands a few millimetres in starts on the artwork,
// where a rightward swipe turns the page, or below it, where it skips back a track. 56 px is about
// 5 mm. The live row swipe below never starts inside the band, so the two cannot both claim it.
// 100 px was still too far: 14 Back swipes in four minutes started at 10 to 17 px, stopped at 70 to
// 98 and did nothing (the owner's log, 12-24). 60 is what every other sideways swipe needs.
static const int SWIPE_TRAVEL = 60;
static const int TAP_SLOP = 26;   // sloppy thumbs drift this far and still mean a tap
static const int EDGE_BACK_W = 56, EDGE_BACK_TRAVEL = SWIPE_TRAVEL;

static void touch_release() {
    if (g_touch_down && g_scrub_active) {
        // Drag-to-seek ends: ask cinder-ffi where the finger left the rail and seek there.
        // -1 means "not the rail" (a settings slider) OR "no controller"; either way, no seek.
        int ms = cinder_scrub_end();
        g_scrub_last_apply_ms = 0;   // the FINAL value must never be the one the throttle drops
        g_scrub_apply_pending = true;
        if (ms >= 0) {
            // BANKED, NOT CALLED HERE — see scrub_tick. cinder_scrub_end has already re-anchored
            // the bar on the target, so the UI is correct the moment the finger lifts; what the
            // deferral buys is that the ~700 ms the engine needs is spent with the frame loop
            // running (it paints, it reads input, it keeps its 1 Hz housekeeping) instead of
            // stopped dead inside the drain.
            g_seek_pending_ms = ms;
        }
    } else if (g_touch_down && g_quickpull_active) {
        // A pull that stopped short of QUICK_TRAVEL opens nothing — and must not fall through to the
        // classifier below, which would read a short pull from the status bar as a TAP on it.
    } else if (g_touch_down && g_sbar_active) {
        // Scrollbar drag ends. Its own branch for the same reason the reorder has one: falling
        // through would re-read a short bar drag as a TAP on the A-Z rail and jump to a letter.
        cinder_sbar_release();
    } else if (g_touch_down && g_reorder_active) {
        // Queue reorder ends: drop the row where it sits. Must be its OWN branch — falling through
        // to the classifier below would re-read the gesture as a tap (a short drag) or a swipe and
        // start playing the track the user was only trying to move.
        cinder_reorder_release();
    } else if (g_touch_down && g_hold_queued) {
        // A long press already queued the song. Falling through would read the lift as a tap and
        // start playing the song the user only asked to hear next.
    } else if (g_touch_down && g_drag_active) {
        // Live drag ends. On Now Playing a swipe up or down may open what Settings picked (#51);
        // Now Playing has no scroll, so taking it costs nothing. Otherwise hand the measured
        // velocity to the fling (unless the finger held still before lifting — stale velocity
        // must not fling).
        int dy = (g_touch_cur_y >= 0 ? touch_ui_y(g_touch_cur_y) : 0) - touch_ui_y(g_touch_start_y);
        int took = g_touch_cur_y >= 0 ? cinder_np_swipe(dy) : 0;
        if (took) {
            if (took != 1) carry_out_input(took);   // Bluetooth asks for its paired list
        } else if (now_ms() - g_drag_last_ms <= 120 && (g_drag_vel > 220.0f || g_drag_vel < -220.0f))
            cinder_touch_fling((int)g_drag_vel);
    } else if (g_touch_down && g_touch_start_x >= 0) {
        int sx = touch_ui_x(g_touch_start_x), cx = touch_ui_x(g_touch_cur_x);
        int sy = (g_touch_start_y >= 0) ? touch_ui_y(g_touch_start_y) : 0;
        int cy = (g_touch_cur_y >= 0) ? touch_ui_y(g_touch_cur_y) : sy;
        int dx = cx - sx, dy = cy - sy;
        int adx = dx < 0 ? -dx : dx, ady = dy < 0 ? -dy : dy;
#ifdef CINDER_DEV
        // Near misses, to tune the band from real thumbs: a rightward swipe that began close to
        // the edge but not inside it, or inside it and fell short.
        if (dx >= SWIPE_TRAVEL / 2 && adx > ady && sx <= EDGE_BACK_W + 40 && !(sx <= EDGE_BACK_W && dx >= EDGE_BACK_TRAVEL)) {
            char m[96];
            std::snprintf(m, sizeof m, "input: edge-back near miss: start x=%d (band %d), travel %d (need %d)",
                          sx, EDGE_BACK_W, dx, EDGE_BACK_TRAVEL);
            clog_(m);
        }
#endif
        if (sx <= EDGE_BACK_W && dx >= EDGE_BACK_TRAVEL) {   // left-edge → rightward = Back
            int act = cinder_input(CINDER_BTN_BACK);
            if (act != CINDER_ACT_NONE) carry_out_input(act);
        } else if (adx < TAP_SLOP && ady < TAP_SLOP) {
            // ~stationary = tap, but only if it never went further: a swipe taken back to where it
            // began is a change of mind, and as a tap it played the row it had been queueing.
            int act = g_touch_travelled ? CINDER_ACT_NONE : cinder_tap(cx, cy);
            if (act != CINDER_ACT_NONE) carry_out_input(act);
        } else if (adx > ady && adx >= SWIPE_TRAVEL) {
            // Horizontal swipe: onboarding pages, NP skip, rightward-on-a-song-row = add to queue
            // (start point picks the row). A rightward one from the edge band was Back, above: it
            // must never queue the row under the thumb, which did not follow it there.
            int act = cinder_swipe(dx < 0 ? -1 : 1, sx, sy);
            if (act != CINDER_ACT_NONE) carry_out_input(act);
        }
        // (vertical drags never reach here — they became a live drag at ~12px of movement)
    }
    // Whatever the classification decided, a row that was following the finger has to be let go:
    // this animates it home. Ordered AFTER cinder_swipe so the queue action (and its toast) is
    // already in flight when the row starts travelling back.
    if (g_hswipe_active) cinder_swipe_release();
    g_touch_down = false; g_touch_start_x = -1; g_touch_start_y = -1;
    touch_contact_reset();
}

// Called on every touch position update while the contact is down: promote a mostly-vertical
// move past a small slop into a LIVE DRAG, then stream pixel deltas + track velocity.
static void touch_drag_motion() {
    if (!g_touch_down || g_touch_start_x < 0 || g_touch_start_y < 0 || g_touch_cur_y < 0) return;
    int uy = touch_ui_y(g_touch_cur_y);
    if (std::abs(uy - touch_ui_y(g_touch_start_y)) >= TAP_SLOP ||
        std::abs(touch_ui_x(g_touch_cur_x) - touch_ui_x(g_touch_start_x)) >= TAP_SLOP)
        g_touch_travelled = true;
    // Classify ONCE per contact, on the first motion after both coordinates are known (X and Y
    // arrive as separate events, so finger-down alone doesn't have a position yet). The hit test
    // uses the START point: a scrub only begins if the finger LANDED on the rail, so a list drag
    // that happens to pass over the rail is unaffected.
    if (!g_scrub_tested) {
        g_scrub_tested = true;
        if (cinder_scrub_hit(touch_ui_x(g_touch_start_x), touch_ui_y(g_touch_start_y))) {
            g_scrub_active = true;
        }
    }
    // A finger that went down on a slider and then moves up or down is scrolling the page: from here
    // on it is any other drag, measured from where it went down.
    if (g_scrub_active && cinder_scrub_to(touch_ui_x(g_touch_cur_x), touch_ui_y(g_touch_cur_y)) == CINDER_SCRUB_LET_GO)
        g_scrub_active = false;
    if (g_scrub_active) {
        // The control owns this contact. Never promote to a list drag — wander during a scrub must
        // not start scrolling the screen underneath, and that matters MORE now that some sliders
        // are vertical: an EQ band drag is a vertical gesture over a screen that does not scroll,
        // and without this it would read as a list drag the moment it left the field.
        g_scrub_apply_pending = true;
        return;
    }
    if (g_hswipe_active) {
        // The row owns this contact: stream its travel so it keeps tracking the finger.
        cinder_swipe_track(touch_ui_x(g_touch_cur_x) - touch_ui_x(g_touch_start_x),
                           touch_ui_y(g_touch_start_y));
        return;
    }
    if (g_reorder_active) {
        // Same deal vertically: the lifted queue row follows the finger, the list does not scroll.
        cinder_reorder_track(uy - touch_ui_y(g_touch_start_y));
        return;
    }
    if (g_sbar_active) {
        cinder_sbar_track(uy - touch_ui_y(g_touch_start_y));
        return;
    }
    if (!g_drag_active) {
        int dyt = uy - touch_ui_y(g_touch_start_y);
        int dxt = touch_ui_x(g_touch_cur_x) - touch_ui_x(g_touch_start_x);
        int adyt = dyt < 0 ? -dyt : dyt, adxt = dxt < 0 ? -dxt : dxt;
        if (adyt > 12 && adyt > adxt) {
            // BOTTOM-EDGE SWIPE UP = the Shelf. Claimed here, before the list drag, because a
            // vertical contact is committed to a scroll at this same 12 px and never reaches the
            // release classifier — which is why the left-edge Back gesture can be decided at
            // release and this one cannot.
            //
            // Decided on the START point, the same ownership rule the scrub rail and the reorder
            // handle use: a gesture that begins in the band owns the contact even if it wanders
            // out, and one that begins above the band keeps scrolling even if it ends inside it.
            //
            // The band is deliberately thin. Everything below SHELF_EDGE_Y on a library screen is
            // the Now Playing bar, whose only gesture is a TAP — and a tap is stationary, so it
            // never reaches this code. The cost of the band is that a scroll started in the last
            // few pixels of the screen opens the Shelf instead; the cost of a wider one is that it
            // starts happening on purpose.
            static const int SHELF_EDGE_Y  = 800 - 28;   // the UI is 800 tall (see touch_ui_y)
            static const int SHELF_TRAVEL  = 90;                     // and lift at least this far
            if (!g_shelfswipe_tested && touch_ui_y(g_touch_start_y) >= SHELF_EDGE_Y && dyt < 0) {
                g_shelfswipe_tested = true;
                g_shelfswipe_active = true;   // owns the contact from here, scroll or not
            }
            if (g_shelfswipe_active) {
                // Opened on TRAVEL, not on release: the Shelf animates in, and waiting for the
                // finger to lift would make a long deliberate drag feel like nothing happened
                // until the end. Once opened the contact is spent — `tested` keeps it from firing
                // twice as the finger keeps moving.
                if (-dyt >= SHELF_TRAVEL) {
                    if (cinder_shelf_swipe()) {
                        g_shelfswipe_active = false;   // consumed; the overlay owns the screen now
                    } else {
                        // The UI declined (locked, onboarding, already open). Release the contact
                        // rather than swallowing it — but do NOT hand it to the scroll mid-gesture,
                        // which would jump the list by the distance already travelled.
                        g_shelfswipe_active = false;
                    }
                }
                return;
            }
            // TOP-EDGE PULL DOWN = the quick-settings panel. The mirror of the Shelf's bottom-edge
            // swipe above, with one difference: the UI is asked at CLAIM time rather than at open
            // time, because the panel is optional (Settings, default OFF) — and with it off the
            // contact must never be claimed, so it scrolls exactly as it did before the panel
            // existed. Decided on the START point, like every other owner here.
            static const int QUICK_TRAVEL = 60;
            if (!g_quickpull_tested) {
                g_quickpull_tested = true;
                if (dyt > 0)
                    g_quickpull_active = cinder_quick_pull_begin(touch_ui_x(g_touch_start_x),
                                                                 touch_ui_y(g_touch_start_y)) != 0;
            }
            if (g_quickpull_active) {
                // Opened on TRAVEL, like the Shelf. Once opened the contact is spent; whatever the
                // finger does next reaches a list that the open panel keeps still.
                if (dyt >= QUICK_TRAVEL) {
                    cinder_quick_pull_open();
                    g_quickpull_active = false;
                }
                return;
            }
            // A vertical drag that STARTED on an Up Next grab handle reorders that row instead of
            // scrolling the list. Offered before the scroll, and decided on the START point — the
            // same ownership rule as the scrub rail, so a drag begun elsewhere keeps scrolling even
            // when it wanders across the handle column.
            if (cinder_reorder_begin(touch_ui_x(g_touch_start_x), touch_ui_y(g_touch_start_y))) {
                g_reorder_active = true;
                cinder_reorder_track(dyt);
                return;
            }
            // Then the scrollbar, at the right edge. AFTER the reorder, so where the two strips
            // overlap on Up Next the queue's grab handle wins.
            if (cinder_sbar_begin(touch_ui_x(g_touch_start_x), touch_ui_y(g_touch_start_y))) {
                g_sbar_active = true;
                cinder_sbar_track(dyt);
                return;
            }
            g_drag_active = true;
            // CATCH UP THE SLOP. The 12 px that classified this contact as a drag are real finger
            // movement, and anchoring the drag at the CURRENT position threw them away: every
            // delta after this was measured from here, so the list sat a constant 12 px behind the
            // finger for the whole gesture and never recovered. Reported 2026-08-19 as the library
            // feeling laggy under a drag — the frame rate was fine (78 fps pipelined, measured),
            // it was the content trailing the finger by a fixed offset the entire time.
            //
            // Dispatching the accumulated delta once, here, makes the list track the finger 1:1
            // from the point it went down. The classification threshold is untouched, so nothing
            // changes about which contacts become taps.
            {
                const int catch_up = uy - touch_ui_y(g_touch_start_y);
                if (catch_up != 0) cinder_touch_drag(-catch_up);
            }
            g_drag_last_uy = uy;
            g_drag_last_ms = now_ms();
            g_drag_vel = 0.0f;
            return;
        }
        // Mostly-horizontal past the same 12px slop: offer it to the UI as a live row swipe. The
        // left-edge Back gesture is NOT offered — it starts at x<=EDGE_BACK_W and owns that strip, and a row
        // that slid under an edge-back would promise a queue that release never performs.
        if (adxt > 12 && adxt > adyt && touch_ui_x(g_touch_start_x) > EDGE_BACK_W) {
            g_hswipe_active = cinder_swipe_track(dxt, touch_ui_y(g_touch_start_y)) != 0;
        }
        return;
    }
    int delta = uy - g_drag_last_uy;
    if (delta == 0) return;
    cinder_touch_drag(-delta);   // finger up (delta<0) = show later rows (positive scroll)
    long long now = now_ms();
    long dt = (long)(now - g_drag_last_ms);
    if (dt > 0) {
        float inst = (float)(-delta) * 1000.0f / (float)dt;
        g_drag_vel = 0.75f * g_drag_vel + 0.25f * inst;   // EMA smooths sensor jitter
    }
    g_drag_last_uy = uy;
    g_drag_last_ms = now;
}

#include "input_pump.h"   // volume rocker repeat, Power button, input_pump()

// Battery percent from sysfs (best-effort; 100 if unavailable).
int read_battery() {
    static const char* paths[] = {
        "/sys/class/power_supply/battery/capacity",
        "/sys/class/power_supply/Battery/capacity",
        "/sys/class/power_supply/bat/capacity",
    };
    for (const char* p : paths) {
        FILE* f = std::fopen(p, "r");
        if (!f) continue;
        char buf[16] = {0};
        size_t got = std::fread(buf, 1, sizeof buf - 1, f);
        std::fclose(f);
        if (got > 0) {
            int v = (int)std::strtol(buf, nullptr, 10);
            if (v < 0) v = 0;
            if (v > 100) v = 100;
            return v;
        }
    }
    return 100;
}

// THE LEVEL THIS DEVICE REPORTS IS A VOLTAGE READING, AND IT MOVES WITH THE LOAD.
//
// There is no fuel gauge on this platform (`analysis/RE_battery.md`): no coulomb counter, no
// `current_now`, no `charge_full`. The kernel has every MediaTek state-of-charge source disabled
// (`CONFIG_MTK_SMART_BATTERY`, `SOC_BY_{HW,SW,EXT_HW,AUXADC}_FG` all unset) and the capacity comes
// from Sony's own `bq24262_wmport` charger driver, which has nothing but terminal voltage to work
// from. The 123-sample log in `artifacts/session/battery_track.tsv` shows what that means:
// `capacity` tracks `voltage_now` with **r = 0.96**, at about **4.65 mV per percentage point** near
// the top of the charge — and the mid-range of this chemistry is flatter still, so a point there is
// worth two or three millivolts.
//
// Two things move terminal voltage without the charge moving at all, and on a voltage-derived gauge
// both are worth tens of percentage points:
//
//   * LOAD. A cell driving the amp, the screen and a Bluetooth radio sags by tens of millivolts the
//     moment the load arrives, and recovers when it goes.
//   * THE CHARGER. Plug one in and the terminal voltage is the charger's regulation voltage minus
//     the drop across the cell's own resistance — immediately, before any charge has gone in. The
//     gauge reads that as a fuller battery the instant the cable lands.
//
// Reported 2026-09-18 by the owner: 22%, then 58% seconds after PLUGGING IN, then 61%. That is the
// second case, on top of whatever sag the first had already produced — and 36 points of it arrived
// in the time it takes to push a plug in, which no battery does.
//
// So the level is SLEW-LIMITED: at most one point per ~10 s of REAL TIME toward whatever sysfs
// says. That is 6 points a minute, roughly thirty times faster than this device can really
// discharge, so nothing true is ever hidden — while a sag that moves the raw reading 36 points in
// ten seconds moves what the user sees by one. It is not a cosmetic filter: `battery_guard` below
// switches the player OFF at 3%, and before this a single sagged sample could do that in the middle
// of a track.
//
// The RAW value is still what the log and the Device screen's voltage line carry, so the sag stays
// visible to anyone looking for it.
// The step rule itself is in src/batt_slew.h, with the reasoning: one point per POLL INTERVAL OF
// REAL TIME upward, so a charge that happened while the screen was off is not walked back at 6
// points a minute, and a plain one point per reading downward, so the sagged first sample after a
// resume can never hand `battery_guard` a reason to switch the player off mid-track.
static const int BATT_MAX_STEP = 1;
static const long BATT_POLL_MS = 10000;   // the gauge's own interval; one step is one poll of this
static int g_batt_level = -1;      // the slew-limited level; -1 until the first reading seeds it
static int g_batt_raw   = -1;      // what sysfs last said, for the log

// Take one reading and move the reported level toward it. `elapsed_ms` is the real time since the
// last call, which sets how far it may move UP. Returns the level to report. Called from the ~10 s
// gauge ONLY: everything else reads `g_batt_level`, or the rate would depend on which screen
// happened to be open.
static int battery_sample(long elapsed_ms) {
    const int raw = read_battery();
    g_batt_raw = raw;
    if (g_batt_level < 0) {
        g_batt_level = raw;        // first reading of the session: nothing to smooth against
        return g_batt_level;
    }
    g_batt_level = cinder_batt_step(g_batt_level, raw, elapsed_ms, BATT_POLL_MS, BATT_MAX_STEP);
    return g_batt_level;
}

// The level as last reported. Used by every caller that is not the gauge itself.
static int battery_level() {
    return g_batt_level < 0 ? read_battery() : g_batt_level;
}
