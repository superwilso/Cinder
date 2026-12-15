//! Dev-build entry points for driving playback without the screen.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// Assemble a play order: an optional leading URI (the track that is already audible), then the
/// rows behind it, dropping anything that did not resolve to a file.
///
/// NO TWO ADJACENT COPIES OF THE SAME FILE. `current` leads the list, so queueing the track you
/// are listening to produced `[A, A, …]` — and PlayerService moving from the first A to the second
/// does not change the URI, which is the only signal the shell reports a track start on.
/// `track_started` therefore never ran for the second copy, and the list and the service parted
/// ways: Up Next named one track as playing while the service was a row further on.
///
/// ONLY ADJACENT ones. Queueing the same song twice with something between them is a thing people
/// do deliberately, and there the URI does change at each boundary, so each copy is reported and
/// consumed exactly as it should be. Collapsing those would be silently refusing an instruction
/// rather than fixing a defect.
///
/// Pure, so the rule is testable without a framebuffer, a database or a device.
/// `np.repeat` for repeat album (see `Action::RepeatCycle`).
pub(crate) const REPEAT_ALBUM: u8 = cinder_ui::now_playing::REPEAT_ALBUM;

/// The repeat button's cycle: off → all → album → one → off (0 → 2 → 3 → 1 → 0), the order other
/// players use with album slotted between the two it sits between in size. Anything unknown is off.
/// Dev command channel (`tools/devctl.sh cmd repeat N`): step the repeat mode the way the button
/// does until it is `mode` (0 off, 1 one, 2 all, 3 album). Returns CINDER_ACT_REPEAT_CHANGED (23)
/// for the shell to carry out when it changed, else 0.
#[no_mangle]
pub extern "C" fn cinder_dev_set_repeat(mode: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let want = mode.clamp(0, REPEAT_ALBUM as libc::c_int) as u8;
    if r.np.repeat == want {
        return 0;
    }
    while r.np.repeat != want {
        let was = r.np.repeat;
        r.np.repeat = next_repeat(was);
        if was == REPEAT_ALBUM {
            r.queue_pending = true;
        }
    }
    r.album_lap_staged = false;
    r.dirty = true;
    23
}

/// Dev command channel (`cmd 'shuffle 0|1'`): press Now Playing's shuffle button if it is not
/// already `on`. Returns -1 when it already was, else the action left for the shell (often 0).
#[no_mangle]
pub extern "C" fn cinder_dev_shuffle(on: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    if r.np.shuffle == (on != 0) {
        return -1;
    }
    carry_action_now(r, &cinder_ui::nav::Action::ShuffleToggle).unwrap_or(0)
}

/// Dev command channel: play an album as a tap on its song would — `what` is an album id, or text
/// found in an album's name (the first match). `track` counts from 1 (0 = the first song). Returns the action for the
/// shell to carry out (the same as the tap's), or 0 when nothing matched. Replaces the queue.
#[no_mangle]
pub extern "C" fn cinder_dev_play_album(what: *const c_char, track: libc::c_int) -> libc::c_int {
    let what = unsafe { cstr(what) };
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let id: Option<i64> = what.trim().parse().ok();
    let needle = what.trim().to_lowercase();
    let rows = r
        .app
        .library()
        .album_groups
        .iter()
        .flat_map(|g| g.albums.iter())
        .find(|a| {
            id.map_or_else(
                || a.name.to_lowercase().contains(&needle),
                |i| a.album_id == i,
            )
        })
        .map(|a| a.track_list.clone());
    let Some(rows) = rows.filter(|v| !v.is_empty()) else {
        return 0;
    };
    let i = (track.max(1) as usize - 1).min(rows.len() - 1);
    r.app.set_play_context(rows, i);
    carry_action_now(r, &cinder_ui::nav::Action::PlayContextAt(i)).unwrap_or(0)
}

/// Dev command channel: albums whose name contains `what` (up to 12), one `id name — artist` a line.
#[no_mangle]
pub extern "C" fn cinder_dev_find(
    what: *const c_char,
    buf: *mut c_char,
    cap: libc::c_int,
) -> libc::c_int {
    if buf.is_null() || cap <= 0 {
        return -1;
    }
    let needle = unsafe { cstr(what) }.trim().to_lowercase();
    let out = {
        let guard = cell().lock().unwrap();
        let Some(r) = guard.as_ref() else { return -1 };
        r.app
            .library()
            .album_groups
            .iter()
            .flat_map(|g| g.albums.iter())
            .filter(|a| a.name.to_lowercase().contains(&needle))
            .take(12)
            .map(|a| {
                format!(
                    "{} {} — {} ({} songs)",
                    a.album_id,
                    a.name,
                    a.artist,
                    a.track_list.len()
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let n = out.len().min(cap as usize - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(out.as_ptr(), buf.cast(), n);
        *buf.add(n) = 0;
    }
    n as libc::c_int
}

/// Dev command channel: pick internet radio station `idx` (`cinder_take_radio` then plays it), or
/// set what FM's power switch says (`on` 0/1; `CINDER_ACT_FM_POWER` acts on it). 1 = done.
#[no_mangle]
pub extern "C" fn cinder_dev_radio(idx: libc::c_int) -> libc::c_int {
    let mut ok = false;
    write(|r| ok = r.app.pick_radio(idx.max(0) as usize));
    ok as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_dev_fm(on: libc::c_int) -> libc::c_int {
    write(|r| {
        r.app.fm_set_playing(on != 0);
        r.fm_power = on != 0;
    });
    1
}

/// Dev command channel: one line of what is playing, for `tools/devctl.sh cmd state`.
#[no_mangle]
pub extern "C" fn cinder_dev_state(buf: *mut c_char, cap: libc::c_int) -> libc::c_int {
    if buf.is_null() || cap <= 0 {
        return -1;
    }
    let line = {
        let guard = cell().lock().unwrap();
        let Some(r) = guard.as_ref() else { return -1 };
        format!(
            "song={:?} artist={:?} pos={}ms dur={}ms playing={} repeat={} shuffle={} live={}",
            r.np.title,
            r.np.artist,
            r.play_pos_ms,
            r.cur_duration_ms,
            r.np.playing as u8,
            r.np.repeat,
            r.np.shuffle as u8,
            r.live.map_or(0, |l| l.0)
        )
    };
    let n = line.len().min(cap as usize - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(line.as_ptr(), buf.cast(), n);
        *buf.add(n) = 0;
    }
    n as libc::c_int
}
