//! The shell's `cinder_zappin_*` calls (cinder.h, "ZAPPIN"). Call order: START action ->
//! generation and count -> each candidate -> the shell plays its URI and, once the service
//! reports it, confirms it and seeks; the finished pass ends with `cinder_zappin_end`.

use super::{with, Release};
use crate::backend::Cmd;
use std::ffi::c_char;

/// The install option: Places shows the Preview row.
#[no_mangle]
pub extern "C" fn cinder_set_preview_enabled(on: libc::c_int) {
    super::set_on(on != 0);
    crate::cinder_force_dirty();
}

/// Tell the backend the player is back to ordinary music: the song `uri` is named, and its listen
/// starts (from zero for a kept clip, where it was for the old queue).
fn settle(released: Option<Release>, uri: Option<String>) {
    let Some(r) = released else { return };
    let uri = uri.or_else(|| {
        let s = crate::backend().snapshot();
        let q = crate::queue();
        match r {
            Release::Fresh => q.pending.get(q.start).cloned(),
            Release::Origin => q.now().and_then(|id| s.files.path.get(&id).cloned()),
        }
    });
    if let Some(uri) = uri {
        crate::backend().send(Cmd::Handoff {
            uri,
            fresh: r == Release::Fresh,
        });
    }
    crate::cinder_force_dirty();
}

#[no_mangle]
pub extern "C" fn cinder_zappin_preview_ms() -> libc::c_uint {
    with(|e| e.preview_ms)
}

#[no_mangle]
pub extern "C" fn cinder_zappin_generation() -> u64 {
    with(|e| e.generation)
}

#[no_mangle]
pub extern "C" fn cinder_zappin_candidate_count() -> libc::c_int {
    with(|e| e.candidates.len() as libc::c_int)
}

/// Candidate `i`: URI, object id, clip start and length (`-1` = unknown: the shell uses the
/// preview length), the song's duration (`-1` unknown) and the start's source (1 to 3).
///
/// # Safety
/// Each pointer is NULL or valid for what it names (`uri` for `cap` bytes).
#[no_mangle]
pub unsafe extern "C" fn cinder_zappin_candidate(
    i: libc::c_int,
    uri: *mut c_char,
    cap: libc::c_int,
    object_id: *mut i64,
    start_ms: *mut i64,
    length_ms: *mut i64,
    duration_ms: *mut i64,
    source: *mut libc::c_int,
) -> libc::c_int {
    if object_id.is_null() || start_ms.is_null() || length_ms.is_null() || duration_ms.is_null() {
        return -1;
    }
    if source.is_null() {
        return -1;
    }
    let Some(c) = with(|e| e.candidates.get(i.max(0) as usize).cloned()).filter(|_| i >= 0) else {
        return -1;
    };
    let n = c.uri.len() as libc::c_int;
    // A cut URI would name another file: refuse it, as v0.4 does.
    if crate::put(&c.uri, uri, cap) < 0 || n >= cap {
        return -2;
    }
    let ms = |v: u64| v.min(i64::MAX as u64) as i64;
    *object_id = c.id;
    *start_ms = ms(c.plan.start_ms);
    *length_ms = c.plan.length_ms.map_or(-1, ms);
    *duration_ms = c.duration_ms.map_or(-1, ms);
    *source = c.plan.source.code();
    n
}

#[no_mangle]
pub extern "C" fn cinder_zappin_current_index() -> libc::c_int {
    with(|e| e.session.map_or(-1, |s| s.index() as libc::c_int))
}

/// The service's URI callback belongs to the running pass and clip.
///
/// # Safety
/// `uri` is NULL or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_zappin_confirm_candidate(
    generation: u64,
    index: libc::c_int,
    object_id: i64,
    uri: *const c_char,
) -> libc::c_int {
    if uri.is_null() {
        return 0;
    }
    let uri = crate::words(uri);
    with(|e| e.confirm_candidate(generation, index.max(0) as usize, object_id, &uri)) as libc::c_int
}

/// The confirmed clip's source, for the card; it must be the running clip's, so a late callback
/// cannot label a newer clip.
#[no_mangle]
pub extern "C" fn cinder_zappin_set_source(source: libc::c_int) -> libc::c_int {
    let ok = with(|e| {
        let Some(c) = e.session.filter(|s| s.active()).and_then(|_| e.current()) else {
            return false;
        };
        if c.plan.source.code() != source {
            return false;
        }
        (e.source, e.start_ms) = (Some(c.plan.source), Some(c.plan.start_ms));
        true
    });
    crate::cinder_force_dirty();
    ok as libc::c_int
}

/// A new clip's URI is being resolved: nothing of the last one is true.
#[no_mangle]
pub extern "C" fn cinder_zappin_waiting() -> libc::c_int {
    with(|e| {
        (e.source, e.start_ms) = (None, None);
        e.progress = super::Progress {
            total: e.candidates.len() as u32,
            ..Default::default()
        };
    });
    crate::cinder_force_dirty();
    1
}

/// Live clip timing; the shell counts only time spent playing, so a pause stands still.
#[no_mangle]
pub extern "C" fn cinder_zappin_set_progress(
    elapsed_ms: libc::c_uint,
    length_ms: libc::c_uint,
    current: libc::c_uint,
    total: libc::c_uint,
) -> libc::c_int {
    with(|e| {
        e.progress = super::Progress {
            elapsed_ms,
            length_ms,
            current,
            total,
        }
    });
    crate::cinder_force_dirty();
    1
}

/// The next (or previous) clip's index, or -1 at an end; the pass stays active there, and the
/// shell ends it with `cinder_zappin_end` only when the last clip has finished.
#[no_mangle]
pub extern "C" fn cinder_zappin_advance(forward: libc::c_int) -> libc::c_int {
    with(|e| e.advance(forward != 0).map_or(-1, |i| i as libc::c_int))
}

/// The last clip is done and stopped.
#[no_mangle]
pub extern "C" fn cinder_zappin_end() {
    with(|e| e.stop(true));
    crate::cinder_force_dirty();
}

/// Put the queue you had back in the pending list: the shell hands it to the service at the
/// bookmark (`cinder_play_position_ms`, which Preview never moved) and arms the confirmation.
#[no_mangle]
pub extern "C" fn cinder_zappin_prepare_normal_queue() -> libc::c_int {
    let files = crate::backend().snapshot().files.clone();
    let ready = {
        let mut q = crate::queue();
        // The same first-play-after-a-restart path: the list from its playing song.
        q.rearm();
        q.take_resume(&files)
    };
    let q = crate::queue();
    with(|e| {
        e.stop(false);
        if ready {
            e.arm_handoff(&q.pending, q.start, true);
        }
    });
    crate::cinder_force_dirty();
    ready as libc::c_int
}

/// Abandon without touching a pending list another action has just made. Lets the hold go at once:
/// Up Next never moved, so the old song is simply the player's again.
#[no_mangle]
pub extern "C" fn cinder_zappin_abandon() -> libc::c_int {
    let (had, released) = with(|e| {
        let had = e.held() || e.active();
        let released = e.release_hold();
        e.abandon_session();
        (had, released)
    });
    settle(released, None);
    had as libc::c_int
}

/// 1 while clips hold the reporting: the shell polls for the handoff only then.
#[no_mangle]
pub extern "C" fn cinder_zappin_hold_active() -> libc::c_int {
    with(|e| e.held()) as libc::c_int
}

/// v0.4 sends this when Rust itself rebuilt the queue under a running pass. v0.5's queue edits
/// wait for the end of the pass (`stop_after_tick`'s sibling in the shell), so the pass only goes.
#[no_mangle]
pub extern "C" fn cinder_zappin_abandon_internal_mutation() -> libc::c_int {
    with(|e| {
        let had = e.held() || e.active();
        e.abandon_session();
        had as libc::c_int
    })
}

/// A row was picked and its list is pending: the hold waits for that song to start from zero.
#[no_mangle]
pub extern "C" fn cinder_zappin_abandon_for_normal_play() -> libc::c_int {
    let q = crate::queue();
    with(|e| {
        let had = e.held() || e.active();
        if had {
            e.abandon_session();
            e.arm_handoff(&q.pending, q.start, false);
        }
        had as libc::c_int
    })
}

/// The service reports `uri` at `progress`: is it the song the handoff expects, in its place?
///
/// # Safety
/// `uri` is NULL or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_zappin_confirm_handoff(
    uri: *const c_char,
    progress: f32,
    playing: libc::c_int,
) -> libc::c_int {
    let uri = crate::words(uri);
    let s = crate::backend().snapshot();
    // The library's length: a whole second, far inside the 1.5 s and 2.5 s windows' margin.
    let duration_ms = s
        .files
        .id
        .get(&uri)
        .and_then(|id| s.song(*id))
        .and_then(|r| cinder_ui::song_lists::dur_secs(&r.dur))
        .map_or(0, |d| u64::from(d) * 1000);
    let bookmark = i64::from(crate::queue().position_ms());
    let released = with(|e| e.confirm_handoff(&uri, progress, playing != 0, duration_ms, bookmark));
    let confirmed = released.is_some();
    settle(released, confirmed.then_some(uri));
    confirmed as libc::c_int
}

/// Once: a live report released the hold.
#[no_mangle]
pub extern "C" fn cinder_zappin_take_handoff_confirmed() -> libc::c_int {
    with(|e| e.take_handoff_confirmed()) as libc::c_int
}
