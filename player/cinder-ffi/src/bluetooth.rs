//! Bluetooth device lists, prompts, volume and route.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// Start a fresh paired-device list. Call this, then `cinder_bt_paired_add` once per device **in the
/// order the shell will index them** — the UI hands back a row index, never an address, so the two
/// orderings are the same object seen from two sides.
#[no_mangle]
pub extern "C" fn cinder_bt_paired_clear() {
    write(|r| r.app.bt_paired_clear());
}

/// Append one paired device. `kind` may be NULL/"" (the row then just says "TAP TO CONNECT").
/// `connected` != 0 marks the device the radio is currently linked to.
#[no_mangle]
pub extern "C" fn cinder_bt_paired_add(
    name: *const libc::c_char,
    kind: *const libc::c_char,
    connected: libc::c_int,
) {
    // A device with no readable name is still a device — showing its row as "(unnamed)" beats
    // dropping it, because the row is the only way to forget a bad pairing.
    let cstr = |p: *const libc::c_char| -> String {
        if p.is_null() {
            String::new()
        } else {
            unsafe { std::ffi::CStr::from_ptr(p) }
                .to_string_lossy()
                .into_owned()
        }
    };
    let mut name = cstr(name);
    if name.is_empty() {
        name = "(unnamed)".to_string();
    }
    let kind = cstr(kind);
    write(|r| r.app.bt_paired_add(&name, &kind, connected != 0));
}

/// Discovered-device list (the FOUND section). Cleared when a scan starts, then one _add per device
/// the listener reports — in the same order the shell keeps its addresses, because the UI hands back
/// a row index and nothing else. `kind` may be NULL.
#[no_mangle]
pub extern "C" fn cinder_bt_found_clear() {
    write(|r| r.app.bt_found_clear());
}

#[no_mangle]
pub extern "C" fn cinder_bt_found_add(name: *const libc::c_char, kind: *const libc::c_char) {
    let cstr = |p: *const libc::c_char| -> String {
        if p.is_null() {
            String::new()
        } else {
            unsafe { std::ffi::CStr::from_ptr(p) }
                .to_string_lossy()
                .into_owned()
        }
    };
    // A scan very often reports an address before the name resolves. Showing "(unnamed)" beats
    // dropping the row, because an unnamed device is still pairable — and the shell replaces the
    // whole list as better names arrive.
    let mut name = cstr(name);
    if name.is_empty() {
        name = "(unnamed)".to_string();
    }
    let kind = cstr(kind);
    write(|r| r.app.bt_found_add(&name, &kind));
}

/// Raise a pairing prompt on the Devices screen. `kind`: 1 = numeric comparison (yes/no),
/// 2 = passkey (display only — nothing to accept), 3 = SSP request. The shell pushes whatever the
/// listener reported; the UI answers with CONFIRM/CANCEL and never sees the address.
#[no_mangle]
pub extern "C" fn cinder_bt_prompt_set(
    kind: libc::c_int,
    name: *const libc::c_char,
    code: libc::c_uint,
) {
    let name = if name.is_null() {
        String::new()
    } else {
        unsafe { std::ffi::CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned()
    };
    write(|r| r.app.set_bt_prompt(kind as u8, &name, code));
}

#[no_mangle]
pub extern "C" fn cinder_bt_prompt_clear() {
    write(|r| r.app.set_bt_prompt(0, "", 0));
}

/// Scan state. The shell reads this after a CINDER_ACT_BT_SCAN_TOGGLE to know which way to drive
/// SetSearchMode, and writes it when the radio's own search window ends.
#[no_mangle]
pub extern "C" fn cinder_get_bt_scanning() -> libc::c_int {
    read(|r| r.app.bt_scanning() as libc::c_int)
}

#[no_mangle]
pub extern "C" fn cinder_set_bt_scanning(on: libc::c_int) {
    write(|r| r.app.set_bt_scanning(on != 0));
}

/// Drain the row index that came with the last CINDER_ACT_BT_CONNECT_DEVICE / _BT_FORGET_DEVICE.
/// Returns -1 when there is no pending request. Draining (rather than peeking) is deliberate: a
/// forget must never be replayed against whatever device later occupies that row.
#[no_mangle]
pub extern "C" fn cinder_pending_bt_device() -> libc::c_int {
    match cell().lock().unwrap().as_mut() {
        Some(r) => r.pending_bt_device.take().map_or(-1, |i| i as libc::c_int),
        None => -1,
    }
}

/// Read the UI's Bluetooth volume as a raw AVRCP step (0..30). Separate from `cinder_get_volume`
/// on purpose: that one is the 3.5 mm codec level and must not move while audio is on headphones.
#[no_mangle]
pub extern "C" fn cinder_get_bt_volume() -> libc::c_int {
    read(|r| r.app.bt_volume_level() as libc::c_int)
}

/// Seed the UI's Bluetooth volume (0..30 AVRCP steps) without popping the HUD.
#[no_mangle]
pub extern "C" fn cinder_set_bt_volume(level: libc::c_int) {
    let level = level.clamp(0, cinder_ui::overlay::BT_VOL_MAX as libc::c_int);
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.app.set_bt_volume(level as u8);
        // Persisted: this is the sink's own report, the only true reading of its level. Unsaved, the
        // next boot walked the headphones back to a level they had left long ago (43 vs 40,
        // 2026-10-24).
        save_settings(r);
    }
}

/// Tell the UI which output the volume rocker should drive: nonzero = Bluetooth, 0 = the 3.5 mm
/// jack. The shell owns this because only it can see the radio. Changing it never moves either
/// level — it just decides which one the next press touches and which one the HUD shows.
#[no_mangle]
pub extern "C" fn cinder_set_bt_route(on: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.app.set_bt_route(on != 0);
        // The route may have switched the live sound profile (R5): repaint and persist it. The
        // shell collects the re-apply with `cinder_take_profile_apply`.
        r.dirty = true;
        save_settings(r);
    }
}

/// 1 if the rocker is currently driving the Bluetooth route.
#[no_mangle]
pub extern "C" fn cinder_get_bt_route() -> libc::c_int {
    read(|r| r.app.bt_route() as libc::c_int)
}
