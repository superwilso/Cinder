//! Skip, previous, seek and scrub.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// How far into a track ◁ stops meaning "previous track" and starts meaning "rewind to the
/// start". 3 s is the near-universal convention (iPod, Walkman, phones).
pub(crate) const PREV_RESTART_MS: i64 = 3_000;

/// Does ◁ mean "restart this track" rather than "step to the previous one" at this position?
/// Pure, so the rule is unit-testable without a device or a framebuffer.
pub(crate) fn prev_means_restart(pos_ms: i64, dur_ms: i64) -> bool {
    dur_ms > 0 && pos_ms > PREV_RESTART_MS
}

/// Should the shell treat ◁ as a rewind-to-start instead of `PlayController::PrevTrack()`?
///
/// The reported bug: ◁ was an unconditional PrevTrack(), and at the HEAD of a sequence — a
/// single-track queue, or the first track of an album you just tapped — there is nowhere to step
/// back to, so the button did nothing at all. Mid-track it had the opposite problem: it jumped
/// away when the user meant "start this again". Both halves are handled: this decides the common
/// case up front, and the shell falls back to a seek(0) when PrevTrack itself reports failure.
#[no_mangle]
pub extern "C" fn cinder_prev_means_restart() -> libc::c_int {
    let guard = cell().lock().unwrap();
    let Some(r) = guard.as_ref() else { return 0 };
    prev_means_restart(r.play_pos_ms, r.cur_duration_ms) as libc::c_int
}

/// Populate the ordinary pending-play channel with a sequence beginning at the preceding track
/// Cinder observed. This deliberately does not use PlayerService's PrevTrack: queue edits replace
/// its sequence and reset that service-side history to the current item.
#[no_mangle]
pub extern "C" fn cinder_prepare_previous_play() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let Some(current) = r.last_track.clone() else {
        return 0;
    };
    let Some(target) = r.play_history.pop() else {
        return 0;
    };

    // Keep the remaining history before the target, then replay the target and current item,
    // followed by the rest of the list. The start index points at target, making repeated presses
    // walk backward through Cinder's history.
    let mut sequence: Vec<String> = r.play_history.iter().map(|t| t.filename.clone()).collect();
    let start = sequence.len();
    sequence.push(target.filename.clone());
    sequence.push(current.filename.clone());
    sequence.extend(
        play_order_uris(r, Some(&current.filename))
            .into_iter()
            .skip(1),
    );
    r.pending_play = sequence;
    r.pending_play_start = start;
    r.rewind_from = Some(current.object_id);
    // The list has to say the same thing, or Up Next names the wrong song as playing for the whole
    // replay: step back onto the target, or put it in front of the playing row if it came from a
    // list that has since been replaced.
    r.app.rewind_to(song_row_of(&target));
    r.dirty = true;
    1
}

/// The user pressed the skip button. Populate the pending-play channel with a sequence that starts
/// at the list's NEXT row, or return 0 to let the shell use `PlayController::NextTrack()`.
///
/// THE REPORTED BUG. Skipping "jumps to what would be the next song excluding the queue, only to
/// skip it and go to the queue". A queue edit is not handed to PlayerService when it is made — that
/// costs a pause/seek/play round trip, which restarts the music — so it is deferred to a moment
/// where the re-issue is free: 2.5 s before the track ends, or the track boundary itself. Both of
/// those are things that happen when a track RUNS OUT.
///
/// A skip is neither. It changes the track immediately, nowhere near the 2.5 s window, so the
/// deferred edit is still sitting there and PlayerService advances inside the sequence it was given
/// LAST time — the one with no queue in it. The user gets the album's next track, which is exactly
/// the track the queue was meant to come before, and the queue only takes over at the boundary
/// after it.
///
/// So a skip has to consult the list itself. This is the one press where re-issuing the sequence
/// is free for the same reason a track boundary is: the current track is being abandoned on
/// purpose, so there is no playback to protect.
///
/// Returns 0 whenever the live sequence is already correct — `queue_pending` false means
/// PlayerService has the list — so an ordinary skip through an album still costs one `NextTrack`
/// and no sequence rebuild.
#[no_mangle]
pub extern "C" fn cinder_prepare_skip_play() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    // Nothing deferred => PlayerService's sequence already leads with whatever the queue holds.
    //
    // `queue_flush` counts as deferred too. The early rebuild stages a sequence and raises that
    // flag; the shell issues it on the next housekeeping pass. A skip landing inside that window
    // would otherwise call NextTrack against the sequence PlayerService still holds — the one
    // WITHOUT the queue — and the staged flush would then be issued on top, starting at index 0,
    // which is the track we had just skipped away from. Playback would jump backwards.
    //
    // Past the list's end PlayerService goes back to the top of what it holds. After a resume, a
    // shuffle or an edit that is where the list was handed over, not its first song (12-01), so ▷
    // on the last song hands the whole list over; nothing to do when the service holds it already.
    let last = r.app.context().len() > 1 && r.app.context_idx() + 1 == r.app.context().len();
    // A list restored after a boot waits for the first ▶ (`resume_pending`), so the service holds
    // nothing to skip through: ▷ hands the list over from the next song (12-15: ▷ while paused
    // after a restart stayed on the song).
    let resumed = r.resume_pending.is_some();
    if !resumed && !r.queue_pending && !r.queue_flush && !last {
        return 0;
    }
    if last {
        let uris = context_uris(r, 0);
        if uris.is_empty() || (!resumed && uris == r.pending_play) {
            return 0;
        }
        (r.resume_pending, r.resume_stale) = (None, false);
        r.queue_pending = false;
        r.queue_flush = false;
        r.pending_play = uris;
        r.pending_play_start = 0;
        r.dirty = true;
        return 1;
    }
    // `Action::ShuffleToggle` defers exactly like a queue edit: it reorders the list and raises
    // `queue_pending`, leaving PlayerService holding the sequence it was given BEFORE the shuffle.
    // Skipping then has to go to the list's next row, not the service's.
    //
    // Lead with NOTHING, which is what makes this different from every other caller:
    // `play_order_uris(r, None)` is `context[idx + 1..]`, so index 0 is the list's next track in
    // whatever order it holds NOW rather than the track being skipped away from.
    let uris = play_order_uris(r, None);
    if uris.is_empty() {
        return 0; // nothing after this resolved to a playable file; fall through to NextTrack
    }
    (r.resume_pending, r.resume_stale) = (None, false);
    r.queue_pending = false;
    r.queue_flush = false; // this IS the flush; do not let the boundary re-issue it again
    r.pending_play = uris;
    r.pending_play_start = 0;
    r.dirty = true;
    1
}

/// Position is maintained from PlayerService events when available and falls back to Cinder's
/// local clock. It is the best point to resume after an immediate queue sequence rebuild.
#[no_mangle]
pub extern "C" fn cinder_play_position_ms() -> libc::c_int {
    cell().lock().unwrap().as_ref().map_or(0, |r| {
        let pos = if r.zappin_resume_hold {
            r.zappin_origin_pos_ms
        } else {
            r.play_pos_ms
        };
        pos.clamp(0, i32::MAX as i64) as libc::c_int
    })
}

/// How far into the first chapter to seek, in ms, for the sequence a play of an audiobook just
/// handed over; 0 when there is nothing to seek to. One-shot: reading it clears it, so it cannot
/// leak into the next thing played. The shell calls it straight after starting the sequence.
#[no_mangle]
pub extern "C" fn cinder_take_play_seek_ms() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let ms = std::mem::take(&mut r.book_seek_ms);
    ms.clamp(0, i32::MAX as i64) as libc::c_int
}

/// Tell the UI that playback jumped to `ms` because the SHELL seeked on its own (the ◁ rewind
/// paths). Re-anchors the position interpolator exactly as `cinder_scrub_end` does, so the bar
/// snaps to the new position instead of extrapolating from the pre-seek anchor for ~1 s.
#[no_mangle]
pub extern "C" fn cinder_notify_seek_ms(ms: libc::c_int) {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return };
    let target = (ms.max(0) as i64).min(r.cur_duration_ms.max(0));
    r.play_pos_ms = target;
    r.real_pos_ms = target;
    r.real_pos_at = std::time::Instant::now();
    let dur = r.cur_duration_ms;
    set_progress(&mut r.np, target, dur);
    cue_title(r);
    r.dirty = true;
}

/// With a CUE sheet, Now Playing names the CUE track under the playhead rather than the file, and
/// the scrobbler logs each CUE track as a song of its own.
pub(crate) fn cue_title(r: &mut Render) {
    let Some(s) = &r.cue else { return };
    let i = s.index_at(r.play_pos_ms);
    let e = &s.entries[i];
    if r.np.title == e.title {
        return;
    }
    r.np.title = e.title.clone();
    if !e.performer.is_empty() {
        r.np.artist = e.performer.clone();
    }
    r.dirty = true;
    let end = s
        .entries
        .get(i + 1)
        .map_or(r.cur_duration_ms, |n| n.start_ms);
    // A CUE track's performer: no file tags of its own, so only the credit's own "feat." splits.
    let (artist, title) = {
        let (a, guests) = scrobble::main_artist(&[], &r.np.artist, "");
        (a, scrobble::with_guests(&e.title, &guests))
    };
    let meta = scrobble::Track {
        artist,
        album: r
            .last_track
            .as_ref()
            .map(|t| t.album.clone())
            .unwrap_or_default(),
        title,
        track_no: i as u32 + 1,
        length_s: ((end - e.start_ms).max(0) / 1000) as u32,
    };
    if !r.zappin_resume_hold {
        if let Some(sc) = r.scrob.as_mut() {
            sc.set_track(meta, now_unix());
        }
    }
}

/// ◁ (`dir` < 0) or ▷ inside a file with a CUE sheet: the position to seek to, in ms, or -1 to
/// skip as usual (no sheet, the first track for ◁, the last for ▷). The shell seeks with
/// cinder_audio_seek_ms and reports it with cinder_notify_seek_ms.
#[no_mangle]
pub extern "C" fn cinder_cue_skip(dir: libc::c_int) -> libc::c_int {
    let guard = cell().lock().unwrap();
    let Some(r) = guard.as_ref() else { return -1 };
    match r.cue.as_ref().and_then(|s| s.skip(live_pos_ms(r), dir)) {
        Some(ms) => ms.clamp(0, i32::MAX as i64) as libc::c_int,
        None => -1,
    }
}

/// Move an in-progress scrub to UI (x, y). Returns the seek target in ms (>= 0) when the gesture
/// is the Now Playing rail, or -1 for every other slider (they apply live and report nothing).
///
/// `y` arrived 2026-08-17 with the EQ and Tone Control band fields, which are VERTICAL: the rail,
/// the UI-scale slider and the balance slider are all horizontal, so the parameter did not exist
/// and the band columns could only be TAPPED. Passing both means one entry point covers sliders of
/// either orientation instead of the shell needing to know which is which.
#[no_mangle]
pub extern "C" fn cinder_scrub_to(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return -1 };
    if !r.app.scrub_is_rail() {
        // A settings slider: applies live as the finger moves. No seek target to report, but it may
        // have work for the shell (the balance slider writes the codec's two attenuators on every
        // step), so the action is parked for `cinder_scrub_action` to hand over.
        let acts = r.app.scrub_move(x, y);
        stash_scrub_action(r, &acts);
        r.dirty = true;
        return -1;
    }
    let dur = seek_length(r);
    if dur <= 0 {
        return -1;
    }
    // nav knows where the rail is in every style, the Winamp skin's landscape seek bar included.
    r.app.scrub_move(x, y);
    let frac = r.app.scrub_permille() as f32 / 1000.0;
    let target = (dur as f32 * frac) as i64;
    r.scrub_ms = Some(target);
    if !casting(r) {
        r.play_pos_ms = target;
    }
    set_progress(&mut r.np, target, dur);
    r.dirty = true;
    target as libc::c_int
}

/// Holding a side key to seek is v0.5's: 0 makes the shell skip on the press, as before.
#[no_mangle]
pub extern "C" fn cinder_hold_seek(_delta_ms: libc::c_int) -> libc::c_int {
    0
}

#[no_mangle]
pub extern "C" fn cinder_hold_seek_end(_seek: libc::c_int) -> libc::c_int {
    -1
}

/// Finish a drag-to-seek. Returns the target ms the shell should SeekTime to, or -1 if no scrub
/// was active. Clears the scrub so position updates resume; the bar keeps showing the target
/// until the service reports a position (which it does within ~1 s of the seek landing).
#[no_mangle]
pub extern "C" fn cinder_scrub_end() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return -1 };
    if !r.app.scrub_is_rail() {
        let acts = r.app.scrub_end();
        stash_scrub_action(r, &acts);
        r.dirty = true;
        save_settings(r); // sliders are persisted, so they survive the next boot
        return -1;
    }
    r.app.scrub_end(); // release nav's claim; the ms target below is this layer's business
    match r.scrub_ms.take() {
        // The speaker has the music: the seek is its, and the paused player is left where it is.
        Some(target) if casting(r) => {
            cast::send(cast::Cmd::Seek(target));
            r.dirty = true;
            -1
        }
        Some(target) => {
            // Re-anchor the interpolator on the seek target. Without this, clock_tick would keep
            // extrapolating from the pre-seek anchor and the bar would jump backwards for the
            // ~1 s until the next onPlayTimeUpdated lands.
            r.real_pos_ms = target;
            r.real_pos_at = std::time::Instant::now();
            r.dirty = true;
            target as libc::c_int
        }
        None => -1,
    }
}
