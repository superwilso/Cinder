//! Touch entry points: taps, swipes, holds, reorder and scrollbar drags.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// A touchscreen TAP at UI coordinates (0..480, 0..800). The NW-A55 has no d-pad — this is the
/// primary navigation. Mirrors cinder_input: routes the tap through the navigator, applies internal
/// state, persists, and returns the first cinder_action_t for the shell to carry out (0 = nothing).
#[no_mangle]
pub extern "C" fn cinder_tap(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    // Keep receiver taps observable even when navigation consumes them without a shell action.
    // A radio-off gate, an overlay, and a failed Sony call otherwise look identical on the device.
    let receiver_tap = r.app.current() == cinder_ui::nav::Screen::Receiver;
    let receiver_before = (
        r.app.bt_on(),
        r.app.rx_on(),
        r.app.locked,
        r.app.modal_open(),
        r.app.quick_is_open(),
        r.app.shelf_is_open(),
    );
    let actions = r.app.tap(x, y);
    if receiver_tap {
        eprintln!(
            "cinder-ffi: receiver tap ({x},{y}) radio={} rx={} locked={} modal={} quick={} shelf={} -> rx={} actions={actions:?}",
            receiver_before.0, receiver_before.1, receiver_before.2, receiver_before.3,
            receiver_before.4, receiver_before.5, r.app.rx_on(),
        );
    }
    r.dirty = true;
    r.night = r.app.night;
    save_settings(r);
    for a in &actions {
        if let Some(code) = carry_action(r, a) {
            return code;
        }
    }
    0
}

/// A horizontal touch SWIPE (dir: negative = leftward, else rightward) with the gesture's START
/// point in UI coordinates, classified by the shell. Onboarding pages through (left = next/finish,
/// right = back); Now Playing skips track; a RIGHTWARD swipe on a Library/Album song row queues
/// that song (the start y picks the row). Returns the action code for the shell to carry out.
#[no_mangle]
pub extern "C" fn cinder_swipe(dir: libc::c_int, x: libc::c_int, y: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let actions = r.app.swipe(if dir < 0 { -1 } else { 1 }, x, y);
    r.dirty = true;
    r.night = r.app.night;
    save_settings(r);
    for a in &actions {
        if let Some(code) = carry_action(r, a) {
            return code;
        }
    }
    0
}

/// LIVE horizontal drag on a list row: `dx_px` is total travel from the gesture's start point,
/// `y` that start point (UI coords). The row under `y` slides with the finger and reveals the
/// action behind it. Returns 1 if a track row took the gesture, so the shell can commit the
/// contact to the swipe instead of still weighing it against a vertical scroll.
///
/// Nothing is queued here — that still happens on release, in `cinder_swipe`. This is purely the
/// feedback the gesture never had.
#[no_mangle]
pub extern "C" fn cinder_swipe_track(dx_px: libc::c_int, y: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let took = r.app.swipe_track(dx_px, y);
    r.dirty = true;
    took as libc::c_int
}

/// The finger came off a live row swipe: the row animates back to rest. Safe to call for any
/// contact — it is a no-op if no row was moving.
#[no_mangle]
pub extern "C" fn cinder_swipe_release() {
    repaint(|r| r.app.swipe_release());
}

/// Does a vertical drag starting at `(x, y)` pick up an Up Next queue row for reordering?
///
/// Asked ONCE, at the moment the shell classifies a contact as mostly-vertical. A non-zero return
/// means the row owns this contact for the rest of its life: the shell must stream it to
/// [`cinder_reorder_track`] instead of to the scroll, and end it with [`cinder_reorder_release`].
#[no_mangle]
pub extern "C" fn cinder_reorder_begin(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let took = r.app.reorder_begin(x, y);
    r.dirty = true;
    took as libc::c_int
}

/// The same pick-up from ANYWHERE on a queue row. The shell calls this only for a contact it has
/// already established is a LONG PRESS — held past the hold interval without moving — which is what
/// makes it unambiguous against a scroll. The grab-handle entry point above stays immediate.
#[no_mangle]
pub extern "C" fn cinder_reorder_begin_hold(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let took = r.app.reorder_begin_hold(x, y);
    if took {
        r.dirty = true;
    }
    took as libc::c_int
}

/// A long press that lifted nothing: Play next on a song row (`App::hold`). -1 when nothing was
/// queued, else the first action code for the shell (0 when the UI handled it alone).
#[no_mangle]
pub extern "C" fn cinder_hold(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return -1 };
    let Some(actions) = r.app.hold(x, y) else {
        return -1;
    };
    r.dirty = true;
    for a in &actions {
        if let Some(code) = carry_action(r, a) {
            return code;
        }
    }
    0
}

/// Stream a reorder drag: `dy_px` is TOTAL travel from the gesture's start point.
#[no_mangle]
pub extern "C" fn cinder_reorder_track(dy_px: libc::c_int) {
    repaint(|r| r.app.reorder_track(dy_px));
}

/// Drop the dragged row where it now sits. No-op if no drag was in progress. The reorder is
/// recorded in-process (`Action::QueueChanged` → `queue_pending`) and flushed to PlayerService at
/// the next track boundary, for the same reason a swipe-to-queue is.
#[no_mangle]
pub extern "C" fn cinder_reorder_release() {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return };
    let actions = r.app.reorder_release();
    r.dirty = true;
    for a in &actions {
        carry_action(r, a);
    }
}

/// Does a vertical drag starting at `(x, y)` grab the SCROLLBAR? Same contract as
/// [`cinder_reorder_begin`], and asked right after it — a queue row's grab handle wins where the
/// two strips would overlap. The content then tracks the THUMB, not the finger.
#[no_mangle]
pub extern "C" fn cinder_sbar_begin(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let took = r.app.sbar_begin(x, y);
    r.dirty = true;
    took as libc::c_int
}

/// Stream a scrollbar drag: `dy_px` is TOTAL travel from the gesture's start point.
#[no_mangle]
pub extern "C" fn cinder_sbar_track(dy_px: libc::c_int) {
    repaint(|r| r.app.sbar_track(dy_px));
}

/// The finger came off the scrollbar. No-op if no drag was in progress.
#[no_mangle]
pub extern "C" fn cinder_sbar_release() {
    repaint(|r| r.app.sbar_release());
}

/// LIVE drag-scroll: move the current list by `dy_px` pixels (positive = show later rows).
/// The shell calls this every pump tick while a vertical drag is in progress, so the list
/// tracks the finger 1:1.
#[no_mangle]
pub extern "C" fn cinder_touch_drag(dy_px: libc::c_int) {
    #[cfg(feature = "dev")]
    scroll_timing::moved();
    repaint(|r| r.app.scroll_px(dy_px));
}

/// Momentum fling at drag release: `velocity_px_s` in px/s (same sign as cinder_touch_drag).
/// The UI integrates + decays it each frame until it stops (frames stay dirty meanwhile).
#[no_mangle]
pub extern "C" fn cinder_touch_fling(velocity_px_s: libc::c_int) {
    repaint(|r| r.app.fling(velocity_px_s as f32));
}

/// A new finger contact: kill any in-flight fling so the list stops under the finger.
#[no_mangle]
pub extern "C" fn cinder_touch_down() {
    write(|r| r.app.stop_fling());
}
