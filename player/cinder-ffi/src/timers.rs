//! Timed work: night and clock ticks, stop-after, sleep, scrobble ticks.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// Night on a schedule (Settings ▸ Display ▸ Night schedule): call ~1x/sec. Returns
/// CINDER_ACT_THEME_CHANGED when Night just came on or went off, for the shell to set the
/// backlight as it does for the switch; CINDER_ACT_NONE otherwise.
#[no_mangle]
pub extern "C" fn cinder_night_tick() -> libc::c_int {
    let minute = unsafe {
        let mut t: libc::time_t = 0;
        libc::time(&mut t);
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return 0;
        }
        (tm.tm_hour * 60 + tm.tm_min) as u16
    };
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let actions = r.app.night_schedule_tick(minute);
    let mut code = 0;
    for a in &actions {
        if let Some(c) = carry_action(r, a) {
            code = c;
        }
    }
    if !actions.is_empty() {
        r.night = r.app.night;
        r.dirty = true;
    }
    code
}

/// Refresh the status-bar / lock-screen clock from the system's local time (call ~1x/sec from
/// the pump). Only repaints when the minute actually changes (dirty-flag friendly).
#[no_mangle]
pub extern "C" fn cinder_clock_tick() {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        // Settings ▸ Wi-Fi ▸ Options ▸ Fetch missing lyrics: the song playing has none — ask.
        if r.app.opt(Opt::WifiLyrics)
            && r.app.wifi_connected()
            && !r.app.has_lyrics()
            && r.cue.is_none()
        {
            if let Some(t) = r.last_track.as_ref() {
                let len = (t.duration_raw.unwrap_or(0).max(0) / 1000) as u32;
                lyrics_fetch(&t.filename, &t.artist, &t.title, &t.album, len);
            }
        }
        // Sound ▸ Advanced ▸ Crossfeed: the sound service's library reads this flag.
        mono_flags::crossfeed(r.app.opt(Opt::Crossfeed));
        // Sound ▸ Advanced ▸ ReplayGain: catches a change of mode (a song change is caught as
        // it happens, below).
        replaygain_flag(r);
        // Settings ▸ Wi-Fi ▸ Speakers: a search's result, and a cast's state.
        net_tick(r);
        // Settings ▸ Wi-Fi ▸ Options ▸ Fetch missing album art: the song playing has no cover.
        if r.app.opt(Opt::WifiArt) && r.app.wifi_connected() {
            let none = *COVER_NONE.lock().unwrap();
            if let (Some(db), Some(t)) = (r.db.as_ref(), r.last_track.as_ref()) {
                if none == Some(t.object_id) {
                    art_fetch(db, t);
                }
            }
        }
        let done = ART_DONE.lock().unwrap().take();
        if let Some(oid) = done {
            if r.last_track.as_ref().is_some_and(|t| t.object_id == oid) {
                request_cover(r, oid);
            }
        }
        // Lyrics just fetched for the song still playing: show them now, not at its next start.
        let done = LYRICS_DONE.lock().unwrap().take();
        if let Some(path) = done {
            if r.last_track.as_ref().is_some_and(|t| t.filename == path) {
                r.app.set_lyrics(lyrics::load_for(&path));
                r.dirty = true;
            }
        }
        let hhmm = cinder_core::current_hhmm();
        if !hhmm.is_empty() && hhmm != r.np.clock {
            r.np.clock = hhmm;
            r.dirty = true;
        }
        // The Settings ▸ Date & time row shows the wall clock and the editor seeds from it, so the
        // epoch rides the same 1 Hz tick the status-bar string already does rather than making the
        // shell own a second cadence for the same fact. `set_clock_epoch` no-ops while the editor
        // is open, so this cannot move a field the user is editing.
        if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            r.app.set_clock_epoch(d.as_secs() as i64);
        }
        // Advance the now-playing position estimate by REAL elapsed time (rate-independent: this is
        // called from the pump's ~1x/sec housekeeping, but the cadence varies, so we use a wall-clock
        // delta rather than a fixed +1s). We re-anchor every tick so paused time isn't counted; only
        // add the delta while playing. Moves the bar + elapsed/remaining; stops at the track end.
        let now = std::time::Instant::now();
        let dt = now.saturating_duration_since(r.last_pos).as_millis() as i64;
        r.last_pos = now;
        advance_position(r, now, dt);
        // Keep the resume files current. The sequence write is body-compared, so it costs a
        // format + memcmp on a tick where nothing changed and a write only when it did; the
        // position write is additionally rate-limited (RESUME_POS_EVERY). Forced while paused —
        // a pause is exactly when the user is about to walk away or power off, and it is also the
        // moment the position stops moving, so the compare makes it a single write.
        if !r.zappin_resume_hold {
            save_resume(r);
            save_resume_pos(r, !r.np.playing);
            flush_books(r, false);
        }

        // A queue edit goes to the shell on the next pass, while the song plays. The shell edits
        // the sequence PlayerService pulls from in place (cinder_audio_edit_sequence): nothing is
        // reopened, so there is no cost to hide near the boundary, on the jack or on Bluetooth.
        //
        // It used to wait for the last 2.5 s (the jack) or the boundary itself (Bluetooth),
        // because the only way in was SetTrackSequence, a pause/seek/play round trip. Waiting is
        // what broke it once the edit was in place: PlayerService picks its next track before
        // then, so the old next song started and was corrected a second or two in (owner,
        // 2026-10-12). analysis/RE_queue_edit.md.
        //
        // If the shell reports the in-place edit refused (`queue_edit_refused`), the edit falls
        // back to the old timing, so the reopen never lands in the middle of the song: the last
        // 2.5 s on the jack; on Bluetooth the boundary, or the last 2.5 s of the final track,
        // which has no boundary after it.
        const QUEUE_REBUILD_LEAD_MS: i64 = 2_500;
        let near_end = r.cur_duration_ms > 0
            && r.cur_duration_ms.saturating_sub(r.play_pos_ms) <= QUEUE_REBUILD_LEAD_MS;
        let last_in_sequence = match (r.last_track.as_ref(), r.pending_play.last()) {
            (Some(t), Some(last)) => *last == t.filename,
            _ => false,
        };
        let now = if r.queue_edit_refused {
            near_end && (!r.app.bt_route() || last_in_sequence)
        } else {
            true
        };
        // Not while a preview holds the service: the playing URI is a sample, not the queue.
        if r.queue_pending && !r.zappin_resume_hold && r.np.playing && r.play_pos_ms > 0 && now {
            if let Some(current) = r.last_track.as_ref().map(|t| t.filename.clone()) {
                r.queue_pending = false;
                r.pending_play = play_order_uris(r, Some(&current));
                r.pending_play_start = 0;
                r.queue_flush = r.pending_play.len() > 1;
            }
        }
        // REPEAT ALBUM. PlayerService has no album loop, and the list it holds runs on past the album
        // into whatever follows it in Up Next. So on the LAST song of the album's run, inside the
        // same lead the queue rebuild uses, hand it `[current] + the run from its first song`:
        // the current song carries on where it is (the shell restores the position into whatever
        // the flush leads with) and the run follows it, so the lap is an ordinary track boundary.
        // `track_started` then finds the run's first song behind `context_idx` and moves back to
        // it. Every lap re-stages here, so the sequence never holds more than one lap.
        //
        // Not for a run of ONE song: `play_order` drops an adjacent duplicate (a URI that does not
        // change has no boundary to report), so `[A, A]` would hand over `[A]` and simply stop.
        // That is repeat one's job, and with shuffle on a run of one is the usual case.
        //
        // Also on Bluetooth, unlike the queue rebuild: there the trade is a brief A2DP disruption
        // against the album not repeating at all, and the setting's whole promise is the second.
        if r.np.repeat == REPEAT_ALBUM
            && !r.zappin_resume_hold
            && !r.album_lap_staged
            && r.np.playing
            && r.cur_duration_ms > 0
            && r.play_pos_ms > 0
            && r.cur_duration_ms.saturating_sub(r.play_pos_ms) <= QUEUE_REBUILD_LEAD_MS
        {
            if let (Some((start, end)), Some(current)) = (
                r.app.album_run(),
                r.last_track.as_ref().map(|t| t.filename.clone()),
            ) {
                if r.app.context_idx() + 1 == end && end - start >= 2 {
                    r.album_lap_staged = true;
                    let index = uri_index(r);
                    let rows = &r.app.context()[start..end];
                    let uris = play_order(
                        Some(&current),
                        rows.iter().map(|row| index.get(&row.object_id).cloned()),
                    );
                    if uris.len() > 1 {
                        eprintln!(
                            "cinder-ffi: repeat album — lapping {} songs",
                            uris.len() - 1
                        );
                        r.pending_play = uris;
                        r.pending_play_start = 0;
                        r.queue_flush = true;
                        r.queue_pending = false;
                    }
                }
            }
        }
        // Rescan label deadline. The scan runs inside a Sony service with no completion channel we
        // subscribe to, so this is the backstop that stops "Rescanning…" outliving a scan which
        // found nothing to change (and therefore never triggered a library reload).
        if r.rescan_left_ms > 0 {
            r.rescan_left_ms = (r.rescan_left_ms - dt).max(0);
            if r.rescan_left_ms == 0 && r.app.rescanning() {
                r.app.set_rescanning(false);
                r.dirty = true;
            }
        }
        // Sleep timer: count down in wall-clock (regardless of play/pause). Push the remaining
        // minutes (ceil) to the nav for the Settings row; repaint only when the displayed minute
        // changes. On reaching 0, raise sleep_fire (the shell pauses) and clear the display.
        if r.sleep_remaining_ms > 0 {
            r.sleep_remaining_ms = (r.sleep_remaining_ms - dt).max(0);
            let rem_min = ((r.sleep_remaining_ms + 59_999) / 60_000) as u32;
            if rem_min != r.app.sleep_min() {
                r.app.set_sleep_min(rem_min);
                r.dirty = true;
            }
            if r.sleep_remaining_ms == 0 {
                r.sleep_fire = true;
                r.app.set_sleep_min(0);
                r.dirty = true;
            }
        }
    }
}

/// Is Sleep ▸ End of song armed (1/0)? The shell reads this every frame while playing and, when the
/// song's extrapolated position reaches its end, pauses and calls `cinder_stop_after_done`.
#[no_mangle]
pub extern "C" fn cinder_get_stop_after() -> libc::c_int {
    read(|r| r.app.stop_after() as libc::c_int)
}

/// The shell paused at the end of the song: disarm, and put the sleep row back to Off.
#[no_mangle]
pub extern "C" fn cinder_stop_after_done() {
    repaint(|r| r.app.stop_after_done());
}

/// Has the sleep timer just expired? Returns 1 once (then clears), so the shell can pause playback.
/// Polled ~1x/sec by the pump.
#[no_mangle]
pub extern "C" fn cinder_sleep_should_pause() -> libc::c_int {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        if r.sleep_fire {
            r.sleep_fire = false;
            // A sleep timer means silence: the soundscape stops with the music. Switched OFF, not
            // paused — the next night starts from the switch, not from a timer that already ran.
            // The shell re-reads cinder_get_ambient() after it pauses.
            if r.app.ambient_on() {
                r.app.set_ambient_on(false);
                r.dirty = true;
                save_settings(r);
            }
            return 1;
        }
    }
    0
}

/// Advance the scrobbler's play clock by one second (call ~1x/sec from the pump). `playing`
/// is 0 (paused) / non-zero (playing) — paused time doesn't accrue listen credit. No-op if
/// the scrobbler isn't enabled.
#[no_mangle]
pub extern "C" fn cinder_scrobble_tick(playing: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        // Measure the REAL gap since the last tick here rather than trusting the caller to arrive
        // exactly once a second. The shell's housekeeping fires when *at least* 1000 ms have
        // passed, and its loop runs at 10 Hz while the panel is dark, so the true interval there is
        // 1000-1100 ms. Deriving it means the scrobble clock can't drift when the loop rate changes
        // — and the C ABI stays the same, so the shell can't get it wrong.
        let now = std::time::Instant::now();
        let dt = now.saturating_duration_since(r.last_scrob).as_millis() as u64;
        r.last_scrob = now;
        scrobble_tick(r, playing != 0, dt);
    }
}

/// Time the song being heard, for the scrobble log and the play counter.
pub(crate) fn scrobble_tick(r: &mut Render, mut playing: bool, dt: u64) {
    // Preview time is never listen credit, irrespective of duration, pauses, or how many
    // times the user samples a candidate. Refresh the anchor so exiting cannot accrue it.
    if r.zappin_resume_hold {
        return;
    }
    // While a speaker has the music the player is paused: the cast's song is the listen.
    if casting(r) {
        let st = cast::status();
        playing = st.on && st.playing;
        let id = r.cast_ids.get(st.index).copied();
        if id.is_some() && id != r.cast_listen {
            let track = id.and_then(|id| r.db.as_ref()?.track_by_object_id(id).ok().flatten());
            if let Some(t) = track {
                time_track(r, &t);
                r.cast_listen = id;
            }
        }
    } else if playing && r.cast_listen.take().is_some() {
        // The cast is over and the player plays again: back to its own song.
        if let Some(t) = r.last_track.clone() {
            time_track(r, &t);
        }
    }
    if let Some(s) = r.scrob.as_mut() {
        // Clamp: a long stall (deferred init, USB-MSC) must not credit minutes of listening
        // that never happened.
        s.tick_ms(playing, dt.min(5000));
    }
    // The play counter, by the same rule and the same clock, whether or not the scrobble log
    // is being written. The shell does not call this while the volume is with a PC, so the
    // write below never lands on a volume that is not ours.
    if let Some(path) = r.listen.tick_ms(playing, dt.min(5000)).map(str::to_string) {
        let st = r.stats.count_play(&path, now_unix() as i64);
        r.stats_changed = std::time::Instant::now();
        let id = r.cast_listen.or_else(|| {
            let t = r.last_track.as_ref().filter(|t| t.filename == path)?;
            Some(t.object_id)
        });
        if let Some(id) = id {
            r.app.set_track_stat(id, st);
            r.dirty = true;
        }
    }
    flush_stats(r, false);
}

/// Point both listen clocks at `t`; the same song again is not a new listen.
pub(crate) fn time_track(r: &mut Render, t: &cinder_db::Track) {
    let length_s = (t.duration_raw.unwrap_or(0).max(0) / 1000) as u32;
    let (artist, title) = lyrics::scrobble_names(&t.filename, &t.artist, &t.album_artist, &t.title);
    r.listen.set_track(&t.filename, length_s);
    if let Some(s) = r.scrob.as_mut() {
        s.set_track(
            scrobble::Track {
                artist,
                album: t.album.clone(),
                title,
                track_no: t.track_no.max(0) as u32,
                length_s,
            },
            now_unix(),
        );
    }
}
