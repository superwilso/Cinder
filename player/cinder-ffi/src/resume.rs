//! Resume: saving the play position and reading it back at boot.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// How often the position file may be rewritten. A resume that is up to this far behind the truth
/// is unnoticeable; a rewrite every second for years is not.
pub(crate) const RESUME_POS_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

// Persist the playing sequence IF it changed. Built and compared every housekeeping tick: the
// body is ~7 bytes a track, so even a whole-library shuffle context is a ~25 KB format + memcmp
// at 1 Hz, against a tick that already makes 400 ms IPC round trips. Best-effort, like settings.
pub(crate) fn save_resume(r: &mut Render) {
    let Some(path) = r.resume_path.clone() else {
        return;
    };
    let body = r.app.playback_encode();
    if body == r.resume_last_body {
        return;
    }
    if write_atomic(&path, &body).is_ok() {
        r.resume_last_body = body;
    }
}

// Persist "what was playing and where in it", rate-limited. `force` bypasses the timer for the
// moments that matter more than the cadence: a pause, or the shell shutting us down.
pub(crate) fn save_resume_pos(r: &mut Render, force: bool) {
    let Some(path) = r.resume_pos_path.clone() else {
        return;
    };
    let Some(object_id) = r.last_track.as_ref().map(|t| t.object_id) else {
        return;
    };
    if !force && r.resume_pos_at.elapsed() < RESUME_POS_EVERY {
        return;
    }
    record_book_pos(r);
    // Second granularity: the file is compared before it is written, so a paused player stops
    // writing entirely instead of rewriting the same millisecond count forever.
    let body = format!(
        "track={}\npos={}\n",
        object_id,
        (r.play_pos_ms.max(0) / 1000) * 1000
    );
    r.resume_pos_at = std::time::Instant::now();
    if body == r.resume_pos_last {
        return;
    }
    if write_atomic(&path, &body).is_ok() {
        r.resume_pos_last = body;
    }
}

/// Restore the play sequence and the play position saved by the previous run,
/// and from here on keep both files up to date.
///
/// CALL AFTER `cinder_db_open`: the files hold object_ids, and the rows behind them come from the
/// library. Calling it earlier restores nothing and simply arms the saving half.
///
/// Returns 1 if a sequence was restored, 0 if there was nothing to restore (first boot, empty
/// context, or every id in the file has since left the library), -2 if the renderer isn't up.
///
/// This does NOT start playback and does not touch PlayerService. See `resume_pending`.
#[no_mangle]
pub extern "C" fn cinder_resume_load(
    seq_path: *const c_char,
    pos_path: *const c_char,
) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return -2 };
    let cstr = |p: *const c_char| -> Option<String> {
        if p.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(p) }
            .to_str()
            .ok()
            .map(str::to_string)
    };
    let (Some(seq_path), Some(pos_path)) = (cstr(seq_path), cstr(pos_path)) else {
        return -2;
    };

    let seq_body = std::fs::read_to_string(&seq_path).unwrap_or_default();
    let pos_body = std::fs::read_to_string(&pos_path).unwrap_or_default();

    let (mut ctx_ids, mut q_ids, mut pre) = (Vec::new(), Vec::new(), None);
    // PREVIOUSLY PLAYED, capped at `HISTORY_MAX` when it was written.
    let mut hist_ids: Vec<i64> = Vec::new();
    let mut idx = 0usize;
    // `q=` and `pick=` are only in a file written before the queue merged into the sequence
    // (2026-09-23): the picks still queued, and the one that was PLAYING. `App::playback_restore`
    // splices both back into the list where they would have played.
    let mut pick_id: Option<i64> = None;
    let mut glue: Vec<i64> = Vec::new();
    for (k, v) in conf_lines(&seq_body) {
        match k {
            "ctx" => ctx_ids = id_list(v),
            "q" => q_ids = id_list(v),
            "pre" => pre = Some(id_list(v)),
            "idx" => idx = v.parse::<usize>().unwrap_or(0),
            "pick" => pick_id = v.parse::<i64>().ok(),
            "hist" => hist_ids = id_list(v),
            "glue" => glue = id_list(v),
            _ => {}
        }
    }
    let (mut resume_id, mut resume_pos) = (0i64, 0i64);
    for (k, v) in conf_lines(&pos_body) {
        match k {
            "track" => resume_id = v.parse::<i64>().unwrap_or(0),
            "pos" => resume_pos = v.parse::<i64>().unwrap_or(0).max(0),
            _ => {}
        }
    }

    // Arm the saving half whatever happens below, so a first boot (or a library that has lost
    // every saved track) still starts persisting the moment the user plays something.
    r.resume_path = Some(seq_path);
    r.resume_pos_path = Some(pos_path);
    // The list as it is now (none) counts as saved: one whose songs are all missing (the card is
    // out, the library did not open) stays in the file until there is a new one to write.
    r.resume_last_body = r.app.playback_encode();
    r.resume_pos_last = pos_body;

    // Resolve ids → tracks in ONE QUERY FOR BOTH LISTS. A track that has left the library since
    // the last boot drops out silently; that is the whole reason ids are stored rather than rows.
    //
    // The old comment here claimed "ONE pass per list" and the code ran a full `object_body` scan
    // PER ID. It is bounded in practice — this device restored 17 rows — but the saved context is
    // whatever was playing, and after "Shuffle all songs" that is the entire library, on the boot
    // path. Resolving both lists from one scan removes the shape rather than relying on the bound.
    let Some(db) = r.db.as_ref() else { return 0 };
    let mut all_ids: Vec<i64> =
        Vec::with_capacity(ctx_ids.len() + q_ids.len() + hist_ids.len() + 1);
    all_ids.extend_from_slice(&ctx_ids);
    all_ids.extend_from_slice(&q_ids);
    all_ids.extend_from_slice(&hist_ids);
    all_ids.extend(pick_id);
    let by_id = db.tracks_by_object_ids(&all_ids).unwrap_or_default();
    let resolve = |ids: &[i64]| -> Vec<cinder_db::Track> {
        ids.iter().filter_map(|id| by_id.get(id).cloned()).collect()
    };
    let ctx = resolve(&ctx_ids);
    let queue = resolve(&q_ids);
    let history = resolve(&hist_ids);
    // A pick whose file has left the library is simply not restored; the context row under it
    // then becomes what resumes, which is where playback would have gone next anyway.
    let pick = pick_id.and_then(|id| by_id.get(&id).cloned());
    // The history is restored BEFORE the early return below. A device that was last playing
    // nothing still has a "previously played", and dropping it because there is no sequence to
    // resume would empty the list on exactly the reboot where the user wants to see what they
    // were listening to.
    r.app
        .history_restore(history.iter().map(song_row_of).collect());
    if ctx.is_empty() && queue.is_empty() && pick.is_none() {
        return 0;
    }

    // The index was recorded against the FULL list. If tracks vanished, follow the saved track's
    // object_id instead of the raw number — the number would now point at a different song.
    let saved_at = ctx_ids.get(idx).copied();
    let idx = saved_at
        .and_then(|id| ctx.iter().position(|t| t.object_id == id))
        .unwrap_or_else(|| idx.min(ctx.len().saturating_sub(1)));

    r.app.playback_restore(
        ctx.iter().map(song_row_of).collect(),
        idx,
        queue.iter().map(song_row_of).collect(),
        pre,
        pick.as_ref().map(song_row_of),
    );
    r.resume_last_body = seq_body;
    // Glued songs stay glued after a reboot (Up Next's shuffle reads these pairs).
    r.app.set_glue_pairs(
        glue.as_chunks::<2>()
            .0
            .iter()
            .map(|&[a, b]| (a, b))
            .collect(),
    );

    // What to show, and what the first ▶ will hand PlayerService: the App's list from its playing
    // row. Read back from the App rather than rebuilt here, because the App is what spliced an
    // old-format file's picks into place — assembling `pick`/`queue`/`ctx` a second time here
    // would be a second copy of that rule, free to disagree with the first.
    let (cur_id, rest_ids): (Option<i64>, Vec<i64>) = {
        let c = r.app.context();
        let i = r.app.context_idx();
        (
            c.get(i).map(|t| t.object_id),
            c.iter().skip(i + 1).map(|t| t.object_id).collect(),
        )
    };
    let Some(cur) = cur_id.and_then(|id| by_id.get(&id)) else {
        return 0;
    };
    // Through `play_order` for the NO-ADJACENT-DUPLICATES rule: two copies of one file side by
    // side never report a track start between them, so the list and the service would part ways.
    let uris: Vec<String> = play_order(
        Some(&cur.filename),
        rest_ids
            .iter()
            .map(|id| by_id.get(id).map(|t| t.filename.clone())),
    );
    // Only honour the saved position if it belongs to the track we are about to resume — the two
    // files are written independently, so a crash between them can leave them one track apart.
    let pos = if resume_id == cur.object_id {
        resume_pos
    } else {
        0
    };

    apply_track(&mut r.np, cur);
    r.np.liked = r.liked.contains(&cur.object_id);
    r.np.playing = false;
    r.cur_duration_ms = cur.duration_raw.unwrap_or(0).max(0);
    r.play_pos_ms = pos.min(r.cur_duration_ms.max(0));
    r.real_pos_ms = -1;
    set_progress(&mut r.np, r.play_pos_ms, r.cur_duration_ms);
    show_cover(r, cur.object_id);
    fill_track_info(r, cur, false);
    r.last_track = Some(cur.clone());
    r.resume_pending = Some((uris, 0, r.play_pos_ms));
    r.dirty = true;
    eprintln!(
        "cinder-ffi: resumed {} tracks{}, at index {} pos {} ms",
        r.app.context().len(),
        if pick.is_some() || !queue.is_empty() {
            " (old-format queue spliced in)"
        } else {
            ""
        },
        r.app.context_idx(),
        r.play_pos_ms
    );
    1
}

/// Drain a restored sequence into `cinder_pending_play_*`. The shell calls this on the FIRST ▶
/// after a boot; 1 means "there is now a sequence to hand PlayerService, and
/// `cinder_play_position_ms()` is where to seek afterwards" (i.e. call `play_pending_sequence`
/// with restore_position). 0 means nothing was pending and the press is an ordinary play.
///
/// One-shot: anything the user starts by hand replaces the context anyway, and a stale resume
/// firing later would drag playback back to where the last boot left off.
#[no_mangle]
pub extern "C" fn cinder_resume_take_pending() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let Some((uris, start, pos)) = r.resume_pending.take() else {
        return 0;
    };
    // Anything the user did between the boot and this press — swipe-queued a song, reordered the
    // queue, pressed shuffle — happened to `App`, not to this snapshot. Rebuild from the live
    // state when that is so; the current track still leads, so the press still resumes the same
    // song at the same offset.
    let uris = if r.resume_stale {
        r.resume_stale = false;
        match r.last_track.as_ref().map(|t| t.filename.clone()) {
            Some(current) => {
                r.queue_pending = false;
                play_order_uris(r, Some(&current))
            }
            None => uris,
        }
    } else {
        uris
    };
    if uris.is_empty() {
        return 0;
    }
    r.pending_play = uris;
    r.pending_play_start = start;
    r.play_pos_ms = pos;
    1
}

/// Drop a pending resume without using it. The shell calls this whenever the user starts
/// something themselves before pressing ▶, so the sequence they chose is not overwritten by the
/// one the last boot left behind.
#[no_mangle]
pub extern "C" fn cinder_resume_cancel() {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.resume_pending = None;
        r.resume_stale = false;
    }
}

/// The shell closed PlayerService's player (USB mass storage, USB-DAC, FM) and has just re-opened
/// it: the service no longer holds any sequence, but the Up Next list and the position are still
/// here. Arm them as a pending resume, so the next ▶ hands the live list back at the saved offset —
/// exactly what the first ▶ after a boot does. Without this that press reached a service with
/// nothing loaded and did nothing (device, 2026-09-28: `ChangePlayState` in, no `GapPlayer_play`),
/// until a song was tapped. A resume already pending from boot is left alone.
#[no_mangle]
pub extern "C" fn cinder_resume_rearm() {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        if r.resume_pending.is_some() {
            return;
        }
        let Some(current) = r.last_track.as_ref().map(|t| t.filename.clone()) else {
            return;
        };
        // SNAPSHOT NOW, not at the press. The USB-MSC exit reloads the library straight after
        // this, and `cinder_db_open` drops `last_track` (so the cover is re-read) — a rebuild
        // deferred to the press found no current track and gave up, and ▶ still did nothing
        // (device, 2026-09-28, first cut of this fix). An edit made before the press still wins:
        // `mark_queue_pending` sets `resume_stale`, and `take_pending` rebuilds when it can.
        let uris = play_order_uris(r, Some(&current));
        if uris.is_empty() {
            return;
        }
        r.resume_pending = Some((uris, 0, r.play_pos_ms));
        r.resume_stale = false;
    }
}

/// Flush the resume files now — the shell calls this before a deliberate power-off or reboot, so
/// the position is current rather than up to `RESUME_POS_EVERY` stale.
#[no_mangle]
pub extern "C" fn cinder_resume_flush() {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        if !r.zappin_resume_hold {
            save_resume(r);
            save_resume_pos(r, true);
            flush_books(r, true);
        }
    }
}
