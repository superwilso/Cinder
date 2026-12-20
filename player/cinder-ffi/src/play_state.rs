//! The play position and the now-playing URI the shell reports.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

#[no_mangle]
pub extern "C" fn cinder_set_play_position(
    cur_ms: libc::c_int,
    total_ms: libc::c_int,
    playing: libc::c_int,
) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return -2 };
    // A cast has the music: Now Playing follows the speaker (speakers_tick), not the paused player.
    // A live source has it the same way (live_np).
    if casting(r) || r.live.is_some() {
        return 0;
    }
    // A restored queue waits for its first Play (`resume_pending`); until then a paused service's
    // position belongs to whatever it last held, and saving it would move the restored place (seen
    // 11-22 after `devctl.sh queue restore`: the resume point jumped to the old track's 1:41).
    if r.resume_pending.is_some() && playing == 0 {
        return 0;
    }
    let was_playing = r.np.playing;
    r.np.playing = playing != 0;
    if total_ms > 0 {
        // SELF-CHECK for the one remaining unverified assumption in the metadata path: the library
        // DB's `duration_raw` is *assumed* to be milliseconds (fmt_time, and every track length the
        // Library lists, depend on it). PlayerService reports the true duration, so the first time
        // the two disagree materially, say so — one line in the boot log settles a guess that has
        // otherwise been carried since the DB was first read. Logged once, not per second.
        if let Some(db_ms) = r.last_track.as_ref().and_then(|t| t.duration_raw) {
            if db_ms > 0 && !r.duration_checked {
                r.duration_checked = true;
                let ratio = total_ms as f64 / db_ms as f64;
                if !(0.95..1.05).contains(&ratio) {
                    eprintln!(
                        "cinder-ffi: DURATION UNIT MISMATCH — service says {total_ms} ms, DB says                          {db_ms} (ratio {ratio:.3}); duration_raw is not milliseconds"
                    );
                }
            }
        }
        r.cur_duration_ms = total_ms as i64;
    }
    // A drag-to-seek owns the bar until the finger lifts: applying the service's (pre-seek)
    // position here would yank the rail out from under the finger every second.
    if r.scrub_ms.is_some() {
        return 0;
    }
    if cur_ms >= 0 {
        r.real_pos_ms = cur_ms as i64;
        r.real_pos_at = std::time::Instant::now();
        r.play_pos_ms = (cur_ms as i64).min(r.cur_duration_ms.max(0));
        let (pos, dur) = (r.play_pos_ms, r.cur_duration_ms);
        set_progress(&mut r.np, pos, dur);
        cue_title(r);
    }
    // Repaint when the bar is on screen, or whenever play/pause flipped (the transport glyph
    // changes on every screen that shows it).
    if r.app.is_now_playing() || was_playing != r.np.playing {
        r.dirty = true;
    }
    0
}

/// Play or pause, the moment the shell decides it. `cinder_set_play_position` confirms it, but waits
/// while the player thread is busy: a pause right after a skip showed up to 3 s late (12-20).
#[no_mangle]
pub extern "C" fn cinder_set_playing(playing: libc::c_int) {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return };
    if casting(r) || r.live.is_some() || r.np.playing == (playing != 0) {
        return;
    }
    r.np.playing = playing != 0;
    r.dirty = true;
}

/// Set now-playing from the track URI PlayerService reports (PlayStatus.uri): resolves
/// title/artist/codec/duration from the library DB and derives elapsed/remaining from
/// `progress` (0..1). Returns 0 if the track resolved, -1 if not (falls back to the
/// filename as title so the screen isn't blank), -2 if the renderer isn't initialised.
#[no_mangle]
pub extern "C" fn cinder_set_now_playing_uri(
    uri: *const c_char,
    progress: f32,
    playing: libc::c_int,
    battery: libc::c_int,
) -> libc::c_int {
    let u = unsafe { cstr(uri) };
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return -2 };
    r.np.battery = battery.clamp(0, 100) as u8;
    if casting(r) || r.live.is_some() {
        return 0; // the speaker's song (speakers_tick) or the live source (live_np) stays on Now Playing
    }
    r.np.playing = playing != 0;
    r.dirty = true; // now-playing changed -> repaint
    let track =
        r.db.as_ref()
            .and_then(|db| db.track_by_filename(&u).ok().flatten());
    match track {
        Some(t) => {
            // Reset the local play-clock only on a genuine track change; seed it from the passed
            // progress hint (usually 0; >0 once the shell can supply a real PlayStatus position).
            let changed = r
                .last_track
                .as_ref()
                .is_none_or(|p| p.object_id != t.object_id);
            apply_track(&mut r.np, &t);
            if changed {
                r.cue = cue::load_for(&t.filename);
                if r.tape_tried && r.app.style() == cinder_ui::style::Style::Cassette {
                    tape_follow(r, Some(&t.filename));
                }
            }
            if changed {
                // A preview's samples are not listening history: while the hold is on, ◁ must
                // not learn them (the confirmed Full play pushes the pre-preview track instead).
                if let Some(previous) = r.last_track.as_ref().filter(|_| !r.zappin_resume_hold) {
                    if r.rewind_from == Some(previous.object_id) {
                        r.rewind_from = None;
                    } else {
                        r.play_history.push(previous.clone());
                        // Bound metadata retained for rewind just as the UI bounds navigation
                        // history. A long unattended session must not grow without limit.
                        if r.play_history.len() > 256 {
                            r.play_history.remove(0);
                        }
                    }
                }
                // Decode the album cover ONCE per track change (never on same-track re-polls:
                // art_key remembers the object we last decoded for). Pre-scale to the two draw
                // sizes so render is a plain blit. Failure → gradient fallback stays.
                if r.art_key != Some(t.object_id) {
                    // DO NOT DECODE HERE. art_load::load plus the two rescales measures ~365 ms on
                    // device, and this runs on the RENDER THREAD holding the global lock — so every
                    // track change froze the whole UI for a third of a second, which is most of
                    // what "playing a song from the library is laggy" was.
                    //
                    // Show the gradient immediately and let the decoder thread replace it when it
                    // lands. art_key is claimed NOW, so a re-poll of the same track does not queue
                    // the work twice; the decoder re-checks it before installing, so a fast run of
                    // skips cannot paint an earlier track's cover over a later one.
                    r.art_full = None;
                    r.art_thumb = None;
                    bake_gradient_art(r);
                    r.art_key = Some(t.object_id);
                    request_cover(r, t.object_id);
                }
                // Move the list's index onto the track that just started. The rule is one function,
                // in cinder-ui, where it is unit-testable: see App::track_started.
                //
                // `owed` is whether an edit was still not live in the sequence PlayerService was
                // running when it chose this track. PLAYERSERVICE GETS THERE FIRST over Bluetooth,
                // where an edit is not issued mid-track (it cuts the end of the song) and waits for
                // this boundary: by then the service has chosen the next track from the OLD
                // sequence. With a Play next owed, that is the track the user asked to hear AFTER
                // the one they queued — reported 2026-09-11 as "it plays the next in the album,
                // then the queue". `track_started` then steps the list onto its own next row, and
                // this re-issues from there at position ~0, the same near-invisible reset every
                // boundary flush already relies on. The track that started early is not skipped:
                // it is still in the list, behind the row put in front of it.
                let owed = r.queue_pending || r.queue_flush;
                // Preview candidates are samples, not ordinary queue transitions: keep the
                // user's playback cursor and pending queue identity unchanged.
                let preempt = if r.zappin_active {
                    false
                } else {
                    r.app.track_started(t.object_id, owed)
                };
                // Sound ▸ Sound for this album. Raises profile_apply; the shell collects it with
                // cinder_take_profile_apply after this call.
                if !r.zappin_active && r.app.album_sound_follow() {
                    save_settings(r);
                }
                r.album_lap_staged = false;
                let was_refused = std::mem::take(&mut r.queue_edit_refused);
                if preempt {
                    r.pending_play = context_uris(r, r.app.context_idx());
                    r.pending_play_start = 0;
                    r.queue_flush = !r.pending_play.is_empty();
                    r.queue_pending = false;
                    eprintln!(
                        "cinder-ffi: queue — PlayerService moved on before the edit was issued; \
                         starting the list's next track instead ({} tracks)",
                        r.pending_play.len()
                    );
                }
                // TRACK BOUNDARY — the one moment a queue change is free. The new track has just
                // begun, so re-issuing the sequence resets a position that is already ~0 and the
                // reset is invisible. Doing it any other time restarts the music (device-measured;
                // see Action::QueueChanged).
                // `queue_flush` matters here as much as `queue_pending`, and leaving it out was a
                // defect: THE EARLY REBUILD CAN LEAVE A SEQUENCE LED BY THE TRACK THAT JUST ENDED.
                //
                // It fires 2.5 s before the end, consumes `queue_pending`, and stages
                // `[current] + …` with `queue_flush` raised for the shell to issue. If the track
                // runs out before the shell gets to it — a slow housekeeping pass, a Sony round
                // trip in the way — then at THIS boundary `queue_pending` is already false, so the
                // old code skipped the block entirely and left the stale sequence standing. The
                // shell then handed PlayerService a list starting at index 0: the track that had
                // just finished. Playback jumped backwards and replayed it from the top.
                //
                // Re-deriving it here costs nothing when it was already right — the `already_live`
                // test below drops a re-issue that changes nothing — and when it was stale this is
                // the only place that can still catch it.
                // Never while a preview holds the service: a sample is not a queue boundary, and
                // re-deriving here would replace the one-URI preview (or the full queue a preview
                // cancel has just staged) with `[sample] + tail`.
                if !preempt && !r.zappin_resume_hold && (r.queue_pending || r.queue_flush) {
                    r.queue_pending = false;
                    let uris = play_order_uris(r, Some(&t.filename));
                    // A RE-ISSUE THAT CHANGES NOTHING IS STILL A PAUSE/SEEK/PLAY. The early rebuild
                    // 2.5 s before the end usually got there first, so the sequence PlayerService is
                    // running already has exactly this remainder after the track that just began.
                    // Re-handing it produced an audible restart at the front of the track, for no
                    // change at all.
                    //
                    // `pending_play` is the last sequence handed to the shell, so if what we would
                    // send is already its tail from the current track onward, PlayerService has it.
                    // …but only once it has actually been HANDED OVER. With a flush still
                    // staged, `pending_play` is a sequence PlayerService has never seen, and
                    // matching against it would drop this queue edit on the floor.
                    let already_live = !r.queue_flush
                        && !was_refused // that sequence was staged but never handed over
                        && r.pending_play
                            .iter()
                            .position(|u| *u == t.filename)
                            .is_some_and(|i| r.pending_play[i..] == uris[..]);
                    if uris.len() > 1 && !already_live {
                        eprintln!(
                            "cinder-ffi: queue flush at track boundary — {} tracks",
                            uris.len()
                        );
                        r.pending_play = uris;
                        r.pending_play_start = 0;
                        r.queue_flush = true;
                    }
                }
                r.np.liked = r.liked.contains(&t.object_id);
                r.cur_duration_ms = t.duration_raw.unwrap_or(0).max(0);
                r.play_pos_ms = (r.cur_duration_ms as f32 * progress.clamp(0.0, 1.0)) as i64;
                // The shell restores THIS position into whatever the flush leads with, and after a
                // preempt that is the list's next row, which must start from the top.
                if preempt {
                    r.play_pos_ms = 0;
                }
                // Drop the previous track's service-position anchor: interpolating the new track's
                // bar from the old track's position would show a wrong (often near-full) bar until
                // the next onPlayTimeUpdated lands.
                r.real_pos_ms = -1;
                // NOTE: do NOT reset `last_pos` here — it's the shared clock_tick anchor used for
                // BOTH the position estimate and the sleep-timer countdown. Resetting it on a track
                // change would make the sleep timer lose the sub-second gap each track change (drift
                // long). Resetting only play_pos_ms is enough; the next tick adds a normal ~1 s dt.
            }
            set_progress(&mut r.np, r.play_pos_ms, r.cur_duration_ms);
            // The metadata callback never releases a ZAPPIN persistence hold. The shell calls the
            // separate `cinder_zappin_confirm_handoff` API only after its measured URI/position
            // predicate passes; that API repeats the FFI-side contract before starting clocks.
            if !r.zappin_active {
                let length_s = (t.duration_raw.unwrap_or(0).max(0) / 1000) as u32;
                let (artist, title) =
                    lyrics::scrobble_names(&t.filename, &t.artist, &t.album_artist, &r.np.title);
                let meta = scrobble::Track {
                    artist,
                    album: t.album.clone(),
                    title,
                    track_no: t.track_no.max(0) as u32,
                    length_s,
                };
                if !r.zappin_resume_hold {
                    r.listen.set_track(&t.filename, length_s);
                    // A file with a CUE sheet is scrobbled a CUE track at a time (`cue_title`).
                    if let Some(s) = r.scrob.as_mut().filter(|_| r.cue.is_none()) {
                        if !s.is_current(&meta) {
                            s.set_track(meta, now_unix());
                        }
                    }
                }
            }
            // The Track information screen is filled HERE, on the track change, rather than when
            // the screen opens: it is ~10 short strings, the DB row is already in hand, and doing
            // it on entry would mean a query on the render thread the first time you tapped.
            //
            // Lyrics likewise: at most three stats for the `.lrc` spellings, then the tag headers —
            // a few seeks and a read of the Vorbis comment block or `USLT` frame, never the pictures
            // or the audio. The row sits with the other links, not below the file facts.
            fill_track_info(r, &t, true);
            r.last_track = Some(t);
            // Now, not at the next second: the new song's first notes are already on their way.
            replaygain_flag(r);
            // After `last_track`: the CUE track's scrobble names this file's album.
            cue_title(r);
            0
        }
        None => {
            r.np.title = u.rsplit('/').next().unwrap_or(&u).to_string();
            r.np.artist.clear();
            r.cue = None;
            // Unknown track → unknown duration: no estimated bar. And no cover.
            r.cur_duration_ms = 0;
            r.play_pos_ms = 0;
            set_progress(&mut r.np, 0, 0);
            r.last_track = None;
            // No path to look beside, and the last song's words must not stay up for this one.
            r.app.set_lyrics(None);
            // A URI the library doesn't know still shows a gradient, and it was being recomputed
            // per frame here exactly as it was for a track with no artwork. Bake it once for this
            // state; the sentinel key keeps a re-poll of the same unresolved URI from rebuilding
            // it, and any real track that follows replaces the key with its object_id.
            if r.art_key != Some(ART_KEY_UNRESOLVED) {
                r.art_full = None;
                r.art_thumb = None;
                bake_gradient_art(r);
                r.art_key = Some(ART_KEY_UNRESOLVED);
            }
            -1
        }
    }
}
