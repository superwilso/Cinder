//! Device readouts the shell reports: spectrum, battery, temperatures, storage, toasts.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// Enable the built-in scrobbler, appending an Audioscrobbler/1.1 `.scrobbler.log` at `path`
/// (typically the storage root, e.g. "/contents/.scrobbler.log"). `client` is the
/// #CLIENT id. Call after `cinder_db_open`. Returns 0, or -2 if the renderer isn't up.
#[no_mangle]
pub extern "C" fn cinder_scrobble_open(path: *const c_char, client: *const c_char) -> libc::c_int {
    let p = unsafe { cstr(path) };
    let c = unsafe { cstr(client) };
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return -2 };
    let client = if c.is_empty() {
        "Cinder NW-A55".to_string()
    } else {
        c
    };
    scrobble::Scrobbler::reopen(&mut r.scrob, p, client);
    0
}

/// Feed PRE-COMPUTED spectrum bands (Sony's `AudioAnalyzerService::OnSpectrumUpdate` gives a
/// `vector<int>` of band magnitudes) for a real audio-reactive visualiser. This is the PREFERRED
/// real-data path: Sony already did the FFT, so there is no FFT cost on our side. We resample the
/// `n` source bands into the 36 bars the visualiser draws and auto-normalise (see
/// spectrum::from_bands). No-op on null/empty. The analyzer shim (cinder_analyzer.h) calls this
/// from its listener callback, behind the shell's guard.
#[no_mangle]
pub extern "C" fn cinder_set_spectrum(bands: *const libc::c_int, n: libc::c_int) {
    if bands.is_null() || n <= 0 {
        return;
    }
    let src = unsafe { std::slice::from_raw_parts(bands, n as usize) };
    if let Some(r) = cell().lock().unwrap().as_mut() {
        let cfg = r.app.viz_cfg();
        if !r.feed.from_bands(src, &cfg) {
            return;
        }
        // Only force a repaint when the visualiser is on screen (the analyzer streams continuously).
        if r.app.viz_visible() {
            r.dirty = true;
        }
    }
}

/// Push the battery percentage (0..100) for the status bar. Cheap; repaints only on a change.
/// (cinder-home reads it from sysfs periodically — battery moves slowly, so ~every 10s.)
#[no_mangle]
pub extern "C" fn cinder_set_battery(pct: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        let b = pct.clamp(0, 100) as u8;
        if b != r.np.battery {
            r.np.battery = b;
            r.dirty = true;
        }
    }
}

/// Push the full battery readout for Settings ▸ Battery.
///
/// Separate from `cinder_set_battery` on purpose. That one feeds the status-bar percentage and is
/// called often and cheaply; this carries everything the Battery screen shows and involves reading
/// several sysfs files plus forking the charger helper, so the shell paces it independently.
///
/// `status` and `health` are the sysfs strings VERBATIM (`Charging`, `Not charging`, `Good`, ...);
/// the screen prints them as it receives them rather than mapping them to friendlier words, since
/// `Not charging` and `Discharging` mean different things and only one of them is a cable problem.
/// A null pointer is an empty string, not a crash.
///
/// `mv` is millivolts and `mdeg` is millidegrees C; both take `i32::MIN` for "could not read".
/// `chg_state` / `chg_fault` are the bq24262 STATUS field and fault code, or -1 when the
/// `cinder-battery` helper is not installed. `raw` is the raw register line for the footer.
///
/// # Safety
/// Every pointer must be a valid NUL-terminated C string or null; they are only read here.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cinder_set_battery_detail(
    pct: libc::c_int,
    status: *const c_char,
    health: *const c_char,
    mv: libc::c_int,
    chg_state: libc::c_int,
    chg_fault: libc::c_int,
    raw: *const c_char,
) {
    let status = cstr(status);
    let health = cstr(health);
    let raw = cstr(raw);
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.app.set_battery_detail(
            pct.clamp(0, 100) as u8,
            &status,
            &health,
            mv,
            chg_state,
            chg_fault,
            &raw,
        );
        mark_device_dirty(r);
    }
}

/// Only the Device screen shows any of the pushed readings, so a repaint anywhere else is wasted —
/// and these tick every few seconds for the life of the device.
pub(crate) fn mark_device_dirty(r: &mut Render) {
    if r.app.current() == cinder_ui::nav::Screen::Device {
        r.dirty = true;
    }
}

/// The three die temperatures, in millidegrees C: SoC, power IC, analog block. `i32::MIN` for a
/// zone that could not be read. These are DIE temperatures — there is no cell thermistor on this
/// device, so none of them is a battery temperature and the screen does not label them as one.
#[no_mangle]
pub extern "C" fn cinder_set_device_temps(cpu: libc::c_int, pmic: libc::c_int, abb: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.app.set_device_temps(cpu, pmic, abb);
        mark_device_dirty(r);
    }
}

/// Current clock and maximum in kHz, cores online out of the package total, and the cpufreq
/// governor name. `i32::MIN` for an unreadable clock.
///
/// # Safety
/// `gov` must be a valid NUL-terminated C string or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_device_cpu(
    khz: libc::c_int,
    max_khz: libc::c_int,
    online: libc::c_int,
    total: libc::c_int,
    gov: *const c_char,
) {
    let gov = cstr(gov);
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.app.set_device_cpu(khz, max_khz, online, total, &gov);
        mark_device_dirty(r);
    }
}

/// Memory from /proc/meminfo in kB, then the music volume total and free and the app-data free, all
/// in MB. `i32::MIN` for anything unreadable.
#[no_mangle]
pub extern "C" fn cinder_set_device_storage(
    mem_total_kb: libc::c_int,
    mem_avail_kb: libc::c_int,
    music_total_mb: libc::c_int,
    music_free_mb: libc::c_int,
    data_free_mb: libc::c_int,
) {
    // The card too: the shell calls this whenever storage is reported, which is the first time
    // anyone knows it is mounted. Its answer comes later, and the shell then reports again.
    cinder_core::card::ask();
    let (sd_total, sd_free) = cinder_core::card::space();
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.app.set_device_storage(
            mem_total_kb,
            mem_avail_kb,
            music_total_mb,
            music_free_mb,
            data_free_mb,
        );
        if r.app.set_sd_space(sd_total, sd_free) {
            r.dirty = true;
        }
        mark_device_dirty(r);
    }
}

pub(crate) use cinder_core::net::{base_firmware, is_walkman_one};

/// Seconds since boot and the kernel release string.
///
/// # Safety
/// `kernel` must be a valid NUL-terminated C string or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_device_system(uptime_s: libc::c_int, kernel: *const c_char) {
    let kernel = cstr(kernel);
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.app.set_device_system(uptime_s, &kernel);
        r.app.set_device_base_fw(base_firmware());
        mark_device_dirty(r);
    }
}

/// Is the Device screen the one on display?
///
/// The shell asks before doing the expensive half of the readings — forking the `cinder-battery`
/// helper, walking cpufreq, calling statvfs on both volumes. Same idiom as the visualiser's
/// analyzer gate: this is only ever looked at by one screen, and doing it every few seconds for
/// pixels nobody is looking at is exactly the kind of waste that costs runtime on a device whose
/// whole job is to play music for a long time on one charge.
#[no_mangle]
pub extern "C" fn cinder_device_wants_detail() -> libc::c_int {
    read(|r| r.app.current() == cinder_ui::nav::Screen::Device) as libc::c_int
}

/// Raise the ordinary bottom toast — the same one queue and Shelf feedback use.
///
/// For the shell to say something the user has to see (a low battery, an imminent shutdown) without
/// inventing a second notification surface for a message that appears twice in the life of a
/// charge. NULL or empty is a no-op rather than an empty bar.
#[no_mangle]
pub extern "C" fn cinder_toast(msg: *const c_char) {
    if msg.is_null() {
        return;
    }
    let Ok(s) = (unsafe { CStr::from_ptr(msg) }).to_str() else {
        return;
    };
    if s.is_empty() {
        return;
    }
    repaint(|r| r.app.notify_raw(s));
}

/// Raise an ordinary UI toast whose argument is an English localization key. Unlike
/// `cinder_toast`, this uses App::notify so the current UI language is applied at render time.
#[no_mangle]
pub extern "C" fn cinder_toast_key(key: *const c_char) {
    if key.is_null() {
        return;
    }
    let Ok(s) = (unsafe { CStr::from_ptr(key) }).to_str() else {
        return;
    };
    if s.is_empty() {
        return;
    }
    repaint(|r| r.app.notify(s));
}
