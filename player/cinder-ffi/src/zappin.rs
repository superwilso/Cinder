//! Zappin: the preview-and-hand-off flow over a second source, and its C entry points.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// How close to 0:00 a fresh ordinary play must report before its handoff is confirmed.
pub(crate) const ZAPPIN_HANDOFF_START_WINDOW_MS: f64 = 2_500.0;

pub(crate) fn zappin_start(r: &mut Render, preview_ms: u32) {
    // A hold still on from an earlier pass (End not yet followed by Play, or a handoff not yet
    // confirmed) means last_track/play_pos_ms describe the last SAMPLE. Put the real track and
    // bookmark back first, so the origin captured below is the user's, never a sample's.
    zappin_release_hold(r);
    r.zappin_active = false;
    r.zappin_session = None;
    r.zappin_candidates.clear();
    r.zappin_preview_ms = if preview_ms == 15_000 { 15_000 } else { 4_000 };
    r.app.set_zappin_completed(false);
    r.app.set_zappin_source(None);
    r.zappin_resume_hold = true;
    r.zappin_handoff_uris.clear();
    r.zappin_handoff_restore_uri = None;
    r.zappin_generation = r.zappin_generation.wrapping_add(1).max(1);
    r.zappin_confirmed = None;
    let context = r.app.context();
    let idx = r.app.context_idx().min(context.len());
    let current_id = r.last_track.as_ref().map(|t| t.object_id);
    let start = current_id
        .and_then(|id| {
            context[idx..]
                .iter()
                .position(|row| row.object_id == id)
                .map(|offset| idx + offset)
        })
        .unwrap_or(idx);
    // `start` is a ROW of the context; the origin is the PLAYABLE list (unresolved rows dropped,
    // adjacent duplicates collapsed, capped). Map the row the same way zappin_prepare_queue does.
    let uri_map = uri_index(r);
    let prefix = play_order(
        None,
        context[..(start + 1).min(context.len())]
            .iter()
            .map(|row| uri_map.get(&row.object_id).cloned()),
    )
    .len();
    if prefix > MAX_PLAY_SEQUENCE {
        // Past the cap the current row is not in a list built from row 0: lead with it instead.
        r.zappin_origin_uris = context_uris(r, start);
        r.zappin_origin_start = 0;
    } else {
        r.zappin_origin_uris = context_uris(r, 0);
        r.zappin_origin_start = prefix
            .saturating_sub(1)
            .min(r.zappin_origin_uris.len().saturating_sub(1));
    }
    r.zappin_origin_pos_ms = r.play_pos_ms.max(0);
    r.zappin_origin_track = r.last_track.clone().or_else(|| {
        let uri = r.zappin_origin_uris.get(r.zappin_origin_start)?;
        r.db.as_ref()?.track_by_filename(uri).ok().flatten()
    });
    let ids: Vec<(usize, i64)> = context[start..]
        .iter()
        .enumerate()
        .map(|(offset, row)| (start + offset, row.object_id))
        .collect();
    let Some(db) = r.db.as_ref() else {
        r.zappin_resume_hold = false;
        return;
    };
    if ids.is_empty() {
        r.zappin_resume_hold = false;
        return;
    }
    let sensme = db.sensme();
    let mut last_uri: Option<String> = None;
    for &(context_index, object_id) in &ids {
        let Ok(Some(track)) = db.track_by_object_id(object_id) else {
            continue;
        };
        if books::is_audiobook(&track.filename) {
            continue;
        }
        if last_uri.as_deref() == Some(track.filename.as_str()) {
            continue; // match the live PlayerService sequence's adjacent-URI collapse
        }
        last_uri = Some(track.filename.clone());
        let duration_ms = track.duration_raw.filter(|d| *d > 0).map(|d| d as u64);
        let sabi_ms = sensme.get(&object_id).map(|s| i64::from(s.sabi_ms));
        let plan = cinder_ui::zappin::plan(duration_ms, sabi_ms, u64::from(r.zappin_preview_ms));
        let occurrence = ids
            .iter()
            .take_while(|(index, _)| *index <= context_index)
            .filter(|(_, id)| *id == object_id)
            .count()
            .saturating_sub(1);
        r.zappin_candidates.push(ZappinCandidate {
            object_id,
            context_index,
            occurrence,
            uri: track.filename,
            plan,
            duration_ms,
            sabi_ms,
        });
        if r.zappin_candidates.len() == MAX_PLAY_SEQUENCE {
            break; // PlayerService cannot receive more entries than this.
        }
    }
    r.zappin_session = cinder_ui::zappin::Session::start(
        r.zappin_generation,
        r.zappin_candidates.len(),
        0,
        u64::from(r.zappin_preview_ms),
    );
    r.zappin_active = r.zappin_session.is_some();
    if !r.zappin_active {
        r.zappin_resume_hold = false;
    }
    r.app.set_zappin_active(r.zappin_active);
}

pub(crate) fn zappin_stop(r: &mut Render, completed: bool) {
    r.zappin_active = false;
    r.app.set_zappin_active(false);
    r.app.set_zappin_completed(completed);
    if !completed {
        r.app.set_zappin_source(None);
    }
    if let Some(session) = r.zappin_session.as_mut() {
        session.cancel();
    }
    r.zappin_confirmed = None;
}

/// Generic abandonment never releases the persistence hold: it may only mean that playback is
/// changing source, USB is taking the volume, or a preview sequence is being replaced. A full-play
/// handoff is armed separately once an ordinary sequence has been explicitly prepared.
pub(crate) fn zappin_abandon_session(r: &mut Render) {
    zappin_stop(r, false);
    r.zappin_candidates.clear();
    r.zappin_session = None;
    r.zappin_handoff_uris.clear();
    r.zappin_handoff_restore_uri = None;
    r.zappin_internal_handoff_ready = false;
    r.zappin_handoff_confirmed = false;
}

/// Put the pre-preview track and bookmark back into the ordinary now-playing state.
pub(crate) fn zappin_restore_origin_state(r: &mut Render) {
    let Some(t) = r.zappin_origin_track.clone() else {
        r.play_pos_ms = r.zappin_origin_pos_ms.max(0);
        return;
    };
    apply_track(&mut r.np, &t);
    r.np.liked = r.liked.contains(&t.object_id);
    show_cover(r, t.object_id);
    r.cur_duration_ms = t.duration_raw.unwrap_or(0).max(0);
    r.play_pos_ms = if r.cur_duration_ms > 0 {
        r.zappin_origin_pos_ms.clamp(0, r.cur_duration_ms)
    } else {
        r.zappin_origin_pos_ms.max(0)
    };
    r.real_pos_ms = -1;
    set_progress(&mut r.np, r.play_pos_ms, r.cur_duration_ms);
    r.last_track = Some(t);
}

/// Drop the persistence hold WITHOUT waiting for a PlayerService confirmation, leaving the FFI in
/// the state the user's intent describes: a fresh play (Full, a picked row, an internal queue
/// mutation) owns the new track from zero; anything else (no handoff, or a restore) is the
/// pre-preview track at its bookmark. Every abandon, cancel and timeout ends here, so no path can
/// leave resume saves, play counts and scrobbles silently suppressed.
pub(crate) fn zappin_release_hold(r: &mut Render) {
    if !r.zappin_resume_hold {
        return;
    }
    let fresh = !r.zappin_handoff_restore && !r.zappin_handoff_uris.is_empty();
    if fresh {
        let track = r
            .last_track
            .clone()
            .filter(|t| r.zappin_handoff_uris.contains(&t.filename));
        if let Some(t) = track {
            let length_s = (t.duration_raw.unwrap_or(0).max(0) / 1000) as u32;
            r.listen.restart_track(&t.filename, length_s);
            if let Some(scrob) = r.scrob.as_mut() {
                let (artist, title) =
                    lyrics::scrobble_names(&t.filename, &t.artist, &t.album_artist, &r.np.title);
                scrob.restart_track(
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
            r.play_pos_ms = 0;
            set_progress(&mut r.np, 0, r.cur_duration_ms);
        }
    } else {
        zappin_restore_origin_state(r);
    }
    r.zappin_resume_hold = false;
    r.zappin_handoff_uris.clear();
    r.zappin_handoff_restore = false;
    r.zappin_handoff_restore_uri = None;
    r.zappin_internal_handoff_ready = false;
    r.zappin_handoff_confirmed = false;
    r.dirty = true;
}

pub(crate) fn zappin_arm_handoff(r: &mut Render, restore: bool) {
    r.zappin_handoff_uris.clear();
    r.zappin_handoff_restore = restore;
    r.zappin_handoff_restore_uri = None;
    r.zappin_handoff_confirmed = false;
    if !r.zappin_resume_hold {
        return;
    }
    if restore {
        // A restored queue may immediately receive Next/Prev before the first now-playing poll.
        // Accept any URI in that normal queue, but the shell still requires a real live position
        // and the FFI still checks that the callback URI belongs to this exact sequence.
        r.zappin_handoff_uris.extend(r.pending_play.iter().cloned());
        r.zappin_handoff_restore_uri = r.pending_play.get(r.pending_play_start).cloned();
    } else if let Some(uri) = r.pending_play.get(r.pending_play_start) {
        r.zappin_handoff_uris.push(uri.clone());
    }
}

/// Confirm an ordinary-play handoff only from an explicit post-metadata service callback. The
/// metadata setter below deliberately cannot release the hold: a stale/wrong-position URI update
/// is still useful for the screen, but must not enable resume, listen, or scrobble persistence.
pub(crate) fn zappin_confirm_handoff(
    r: &mut Render,
    uri: &str,
    progress: f32,
    playing: bool,
) -> bool {
    if r.zappin_active
        || !r.zappin_resume_hold
        || !playing
        || !progress.is_finite()
        || !(0.0..=1.0).contains(&progress)
        || !r.zappin_handoff_uris.iter().any(|expected| expected == uri)
    {
        return false;
    }
    let Some(track) = r
        .last_track
        .as_ref()
        .filter(|track| track.filename == uri)
        .cloned()
    else {
        return false;
    };
    let duration_ms = track.duration_raw.unwrap_or(0).max(0) as f64;
    if duration_ms <= 0.0 {
        return false;
    }
    let position_ms = duration_ms * f64::from(progress);
    let same_restore_uri =
        r.zappin_handoff_restore && r.zappin_handoff_restore_uri.as_deref() == Some(uri);
    let position_ready = if same_restore_uri {
        (position_ms - r.zappin_origin_pos_ms.max(0) as f64).abs() <= 1_500.0
    } else {
        // New Full and a different URI reached by Next/Prev in a restored sequence must start at
        // the beginning. Never let the previous sample offset become that track's checkpoint.
        // An absolute window, the same 2.5 s the shell uses: position callbacks come about once a
        // second, so a percentage would leave no sample inside it on a short track.
        position_ms <= ZAPPIN_HANDOFF_START_WINDOW_MS
    };
    if !position_ready {
        return false;
    }

    let length_s = (duration_ms as u64 / 1_000) as u32;
    let (artist, title) = lyrics::scrobble_names(
        &track.filename,
        &track.artist,
        &track.album_artist,
        &r.np.title,
    );
    let meta = scrobble::Track {
        artist,
        album: track.album.clone(),
        title,
        track_no: track.track_no.max(0) as u32,
        length_s,
    };
    if r.zappin_handoff_restore {
        r.listen.set_track(uri, length_s);
        if let Some(scrob) = r.scrob.as_mut() {
            if !scrob.is_current(&meta) {
                scrob.set_track(meta, now_unix());
            }
        }
    } else {
        r.listen.restart_track(uri, length_s);
        if let Some(scrob) = r.scrob.as_mut() {
            scrob.restart_track(meta, now_unix());
        }
        // The samples never entered the ◁ history (see cinder_set_now_playing_uri); the track the
        // user was listening to before the preview is what ◁ should return to.
        if let Some(origin) = r.zappin_origin_track.clone() {
            if origin.object_id != track.object_id {
                r.play_history.push(origin);
                if r.play_history.len() > 256 {
                    r.play_history.remove(0);
                }
            }
        }
        r.app.complete_zappin_full_play();
    }
    r.zappin_resume_hold = false;
    r.zappin_handoff_uris.clear();
    r.zappin_handoff_restore = false;
    r.zappin_handoff_restore_uri = None;
    r.zappin_internal_handoff_ready = false;
    r.zappin_handoff_confirmed = true;
    r.dirty = true;
    true
}

pub(crate) fn zappin_prepare_origin_queue(r: &mut Render) -> bool {
    if r.zappin_origin_uris.is_empty() {
        return false;
    }
    r.pending_play = r.zappin_origin_uris.clone();
    r.pending_play_start = r.zappin_origin_start.min(r.pending_play.len() - 1);
    r.queue_flush = false;
    r.queue_pending = false;
    r.play_pos_ms = r.zappin_origin_pos_ms;
    true
}

pub(crate) fn zappin_prepare_queue(r: &mut Render) -> bool {
    let Some(index) = r.zappin_session.map(|s| s.index()) else {
        return false;
    };
    let Some(context_index) = r.zappin_candidates.get(index).map(|c| c.context_index) else {
        return false;
    };
    if r.app.set_context_index(context_index) {
        let ctx = r.app.context();
        let uri_map = uri_index(r);
        let prefix = play_order(
            None,
            ctx[..=context_index]
                .iter()
                .map(|row| uri_map.get(&row.object_id).cloned()),
        );
        r.pending_play_start = prefix.len().saturating_sub(1);
        r.pending_play = context_uris(r, 0);
        r.queue_flush = false;
        r.queue_pending = false;
        return !r.pending_play.is_empty();
    }
    false
}

/// A Rust-internal queue mutation cannot be preceded by a Shell action. Preserve the candidate
/// identity before that mutation, then rebuild a complete normal sequence from the changed UI
/// context and arm an explicit full-play handoff at position zero.
pub(crate) fn zappin_prepare_mutated_queue(
    r: &mut Render,
    candidate: Option<(i64, usize)>,
) -> bool {
    let context = r.app.context();
    if context.is_empty() {
        r.pending_play.clear();
        r.pending_play_start = 0;
        r.queue_flush = false;
        r.queue_pending = false;
        return false;
    }
    let start = candidate
        .and_then(|(id, occurrence)| {
            context
                .iter()
                .enumerate()
                .filter(|(_, row)| row.object_id == id)
                .nth(occurrence)
                .map(|(index, _)| index)
        })
        .unwrap_or(0);
    let uri_map = uri_index(r);
    let prefix = play_order(
        None,
        context[..=start]
            .iter()
            .map(|row| uri_map.get(&row.object_id).cloned()),
    );
    r.pending_play = context_uris(r, 0);
    if r.pending_play.is_empty() {
        r.pending_play_start = 0;
        r.queue_flush = false;
        r.queue_pending = false;
        return false;
    }
    r.pending_play_start = prefix.len().saturating_sub(1).min(r.pending_play.len() - 1);
    r.app.set_context_index(start);
    r.play_pos_ms = 0;
    r.zappin_origin_pos_ms = 0;
    r.queue_pending = false;
    r.queue_flush = true;
    zappin_arm_handoff(r, false);
    r.zappin_internal_handoff_ready = !r.zappin_handoff_uris.is_empty();
    true
}

/// Pending play request (set when a CINDER_ACT_PLAY_INDEX action was returned): how many track
/// URIs are queued. The shell reads them with cinder_pending_play_uri and starts playback at
/// cinder_pending_play_start. The list stays until the next PlayIndex replaces it.
#[no_mangle]
pub extern "C" fn cinder_pending_play_count() -> libc::c_int {
    read(|r| r.pending_play.len() as libc::c_int)
}

/// Snapshot metadata for the active ZAPPIN pass. Call order: START action -> generation/count ->
/// candidate data -> start URI and seek -> confirm only after the shell observes the matching URI.
#[no_mangle]
pub extern "C" fn cinder_zappin_preview_ms() -> u32 {
    cell()
        .lock()
        .unwrap()
        .as_ref()
        .map_or(4_000, |r| r.zappin_preview_ms)
}

#[no_mangle]
pub extern "C" fn cinder_zappin_generation() -> u64 {
    read(|r| r.zappin_generation)
}

#[no_mangle]
pub extern "C" fn cinder_zappin_candidate_count() -> libc::c_int {
    read(|r| r.zappin_candidates.len() as libc::c_int)
}

/// Read candidate `i`: URI buffer plus object id, preview start/length, optional full duration
/// (`-1` means unknown), and source (1=SABI, 2=fixed fallback, 3=unknown-duration start).
#[no_mangle]
pub extern "C" fn cinder_zappin_candidate(
    i: libc::c_int,
    uri: *mut c_char,
    cap: libc::c_int,
    object_id: *mut i64,
    start_ms: *mut i64,
    length_ms: *mut i64,
    duration_ms: *mut i64,
    source: *mut libc::c_int,
) -> libc::c_int {
    if uri.is_null()
        || cap <= 0
        || object_id.is_null()
        || start_ms.is_null()
        || length_ms.is_null()
        || duration_ms.is_null()
        || source.is_null()
    {
        return -1;
    }
    let guard = cell().lock().unwrap();
    let Some(candidate) = guard
        .as_ref()
        .and_then(|r| r.zappin_candidates.get(i as usize))
    else {
        return -1;
    };
    let result = unsafe { copy_str_into(&candidate.uri, uri, cap) };
    if result < 0 || result >= cap {
        return -2;
    }
    unsafe {
        *object_id = candidate.object_id;
        *start_ms = candidate.plan.start_ms.min(i64::MAX as u64) as i64;
        *length_ms = candidate
            .plan
            .length_ms
            .map_or(-1, |v| v.min(i64::MAX as u64) as i64);
        *duration_ms = candidate
            .duration_ms
            .map_or(-1, |v| v.min(i64::MAX as u64) as i64);
        *source = match candidate.plan.source {
            cinder_ui::zappin::StartSource::Sabi => 1,
            cinder_ui::zappin::StartSource::FixedFallback => 2,
            cinder_ui::zappin::StartSource::UnknownDurationFromStart => 3,
        };
    }
    result
}

#[no_mangle]
pub extern "C" fn cinder_zappin_current_index() -> libc::c_int {
    cell()
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|r| r.zappin_session.map(|s| s.index() as libc::c_int))
        .unwrap_or(-1)
}

/// Confirm that an asynchronous URI callback belongs to the still-active pass and candidate.
#[no_mangle]
pub extern "C" fn cinder_zappin_confirm_candidate(
    generation: u64,
    index: libc::c_int,
    object_id: i64,
    uri: *const c_char,
) -> libc::c_int {
    if uri.is_null() {
        return 0;
    }
    let Ok(current_uri) = (unsafe { std::ffi::CStr::from_ptr(uri) }).to_str() else {
        return 0;
    };
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let i = index.max(0) as usize;
    let valid = r.zappin_session.is_some_and(|s| s.accepts(generation, i))
        && r.zappin_candidates
            .get(i)
            .is_some_and(|c| c.object_id == object_id && c.uri == current_uri)
        && r.zappin_confirmed != Some((generation, i));
    if valid {
        r.zappin_confirmed = Some((generation, i));
    }
    valid as libc::c_int
}

/// Publish the confirmed candidate source to the Menu. The supplied enum must match the active
/// candidate, so a stale shell callback cannot label a newer preview with an earlier source.
#[no_mangle]
pub extern "C" fn cinder_zappin_set_source(source: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let Some(candidate) = r
        .zappin_session
        .filter(|session| session.active())
        .and_then(|session| r.zappin_candidates.get(session.index()))
    else {
        return 0;
    };
    let expected = match candidate.plan.source {
        cinder_ui::zappin::StartSource::Sabi => 1,
        cinder_ui::zappin::StartSource::FixedFallback => 2,
        cinder_ui::zappin::StartSource::UnknownDurationFromStart => 3,
    };
    if source != expected {
        return 0;
    }
    r.app.set_zappin_source(Some(candidate.plan.source));
    r.app.set_zappin_start_ms(Some(candidate.plan.start_ms));
    r.dirty = true;
    1
}

/// Clear the last candidate's source and start position while PlayerService resolves a new URI.
/// This is a real runtime state transition: the page must show Waiting instead of stale metadata.
#[no_mangle]
pub extern "C" fn cinder_zappin_waiting() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    r.app.set_zappin_source(None);
    r.app.set_zappin_start_ms(None);
    r.app
        .set_zappin_progress(0, 0, 0, r.zappin_candidates.len() as u32);
    r.dirty = true;
    1
}

/// Push live sample timing to the preview page. The shell supplies elapsed playing time, so pauses
/// remain frozen and delayed UI paints do not invent progress.
#[no_mangle]
pub extern "C" fn cinder_zappin_set_progress(
    elapsed_ms: libc::c_uint,
    length_ms: libc::c_uint,
    current: libc::c_uint,
    total: libc::c_uint,
) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    r.app
        .set_zappin_progress(elapsed_ms, length_ms, current, total);
    r.dirty = true;
    1
}

/// Advance the finite queue. Returns the new candidate index, or -1 at either endpoint. At either
/// endpoint the session remains active; the shell ends the pass with cinder_zappin_end() only when
/// the final preview has completed. A manual Previous at index zero therefore leaves playback live.
#[no_mangle]
pub extern "C" fn cinder_zappin_advance(forward: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return -1 };
    let Some(s) = r.zappin_session.as_mut() else {
        return -1;
    };
    if s.advance(forward != 0) {
        r.zappin_confirmed = None;
        s.index() as libc::c_int
    } else {
        -1
    }
}

/// Mark the finite pass complete after the shell has stopped the final preview sample.
#[no_mangle]
pub extern "C" fn cinder_zappin_end() {
    let mut guard = cell().lock().unwrap();
    if let Some(r) = guard.as_mut() {
        zappin_stop(r, true);
    }
}

/// Prepare the full saved queue around the selected preview occurrence. The shell should hand
/// `cinder_pending_play_*` to PlayerService with restore-position=true before an ordinary transport
/// action; this keeps Next/Prev and later queue edits aligned with the UI after a cancel/End.
#[no_mangle]
pub extern "C" fn cinder_zappin_prepare_normal_queue() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let prepared = zappin_prepare_origin_queue(r);
    zappin_stop(r, false);
    if prepared {
        zappin_arm_handoff(r, true);
    }
    prepared as libc::c_int
}

/// Abandon preview bookkeeping without touching a pending sequence that another FFI action has
/// just constructed (PlayIndex, queue edits, SensMe, books, etc.). Releases the persistence hold
/// at once (see `zappin_release_hold`): the pre-preview track and bookmark are put back, so a
/// resume re-armed after FM/USB, or flushed at power-off, names the real track and position.
/// A no-op (returns 0) when no preview state exists, so non-preview paths are untouched.
#[no_mangle]
pub extern "C" fn cinder_zappin_abandon() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let had_state = r.zappin_resume_hold || r.zappin_active;
    if !had_state {
        return 0;
    }
    zappin_release_hold(r);
    zappin_abandon_session(r);
    1
}

/// 1 while preview persistence is held (resume saves, play counts and scrobbles suppressed). The
/// shell arms its bounded confirmation poll only when there is a hold left to release.
#[no_mangle]
pub extern "C" fn cinder_zappin_hold_active() -> libc::c_int {
    read(|r| r.zappin_resume_hold) as libc::c_int
}

/// The shell received the cancellation action emitted by an FFI-internal queue mutation. Preserve
/// the already rebuilt full queue and its exact URI handoff; generic source/USB abandonment must
/// continue to clear that handoff and leave persistence held.
#[no_mangle]
pub extern "C" fn cinder_zappin_abandon_internal_mutation() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let had_state = r.zappin_resume_hold || r.zappin_active;
    if r.zappin_internal_handoff_ready && r.zappin_resume_hold {
        zappin_stop(r, false);
        r.zappin_candidates.clear();
        r.zappin_session = None;
    } else {
        zappin_abandon_session(r);
    }
    had_state as libc::c_int
}

/// Abandon preview after an explicit normal-play action has already built its pending sequence.
/// Preserve the persistence hold until PlayerService confirms that exact pending URI.
#[no_mangle]
pub extern "C" fn cinder_zappin_abandon_for_normal_play() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let had_state = r.zappin_resume_hold || r.zappin_active;
    if !had_state {
        return 0; // no preview: an ordinary selection is left exactly as it was
    }
    zappin_abandon_session(r);
    if r.zappin_resume_hold {
        // An explicit selection starts a fresh listen even when the chosen URI is the same as
        // the preview source. Restore-old-track uses prepare_normal_queue() instead.
        zappin_arm_handoff(r, false);
    }
    had_state as libc::c_int
}

/// Consume the confirmation event emitted only when a live PlayerService URI/position callback
/// released the persistence hold. Metadata resolution alone is not a handoff confirmation.
#[no_mangle]
pub extern "C" fn cinder_zappin_take_handoff_confirmed() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    std::mem::take(&mut r.zappin_handoff_confirmed) as libc::c_int
}

/// Explicitly confirm ordinary playback after `cinder_set_now_playing_uri` has updated metadata.
/// Returns 1 only when this live callback satisfies the prepared handoff and its exact position.
/// Metadata updates alone never release resume/scrobble persistence.
#[no_mangle]
pub extern "C" fn cinder_zappin_confirm_handoff(
    uri: *const c_char,
    progress: f32,
    playing: libc::c_int,
) -> libc::c_int {
    let u = unsafe { cstr(uri) };
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    zappin_confirm_handoff(r, &u, progress, playing != 0) as libc::c_int
}
