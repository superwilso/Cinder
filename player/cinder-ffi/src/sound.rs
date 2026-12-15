//! Sound-chain state the shell reports: DSP flags, receiver, volume curve, FM, Clear Bass, noise cancelling.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// Read the UI's Sound-effect toggles as a bitmask (bit0 DSEE · bit1 Vinyl · bit2 VPT ·
/// bit3 DC-Phase · bit4 Normalizer · bit5 ClearAudio+). The shell calls this after a
/// CINDER_ACT_SOUND_CHANGED action and applies each bit via the effect shim. 0 if renderer not up.
#[no_mangle]
pub extern "C" fn cinder_get_sound_flags() -> libc::c_int {
    read(|r| r.app.sound_flags() as libc::c_int)
}

/// Read the Sound screen's A/B compare state (1 = B / chain bypassed, 0 = A / active). The shell
/// calls this after a CINDER_ACT_SOUND_BYPASS action and applies it via cinder_effects_set_bypass.
#[no_mangle]
pub extern "C" fn cinder_get_sound_bypass() -> libc::c_int {
    read(|r| r.app.sound_bypass()) as libc::c_int
}

/// Which VPT room is selected, 0..=3 — the value to hand Sony's `SetVptMode`. Read alongside
/// `cinder_get_sound_flags` after a CINDER_ACT_SOUND action: the flags carry VPT's on/off, this
/// carries which room. Separate because the device has separate SetVpt/SetVptMode calls and
/// `sound_flags` is a u8 of booleans. Clamped in the navigator, so this is always in range.
#[no_mangle]
pub extern "C" fn cinder_get_vpt_mode() -> libc::c_int {
    read(|r| r.app.vpt_mode() as libc::c_int)
}

/// Which DC Phase filter type is selected, 0..=5 — the value for
/// `cinder_effects_set_dc_phase_type()`. Companion to `cinder_get_vpt_mode`; the sound flags carry
/// DC Phase's on/off, this carries which filter. Clamped in the navigator.
#[no_mangle]
pub extern "C" fn cinder_get_dc_type() -> libc::c_int {
    read(|r| r.app.dc_type() as libc::c_int)
}

/// Sound ▸ Advanced, packed: bit0 Source Direct, bit1 Clear Phase, bit2 DSEE AI,
/// bit3 DSEE HX Custom, bit4 Tone Control. Read after CINDER_ACT_SOUND_CHANGED alongside
/// cinder_get_sound_flags.
#[no_mangle]
pub extern "C" fn cinder_get_adv_flags() -> libc::c_int {
    read(|r| r.app.adv_flags() as libc::c_int)
}

/// DSEE HX Custom mode, 0..=4 — for cinder_effects_set_dsee_hx_mode().
#[no_mangle]
pub extern "C" fn cinder_get_dsee_mode() -> libc::c_int {
    read(|r| r.app.dsee_mode() as libc::c_int)
}

/// Vinylizer character, 0..=3 — for cinder_effects_set_vinylizer_type(). Worth sending even with
/// the Vinyl Processor off: the device read back type=7, outside a four-value enum, because
/// nothing had ever set it.
/// Copy the Tone Control band gains (RAW half-decibels, Sony order BASS/MIDDLE/TREBLE) into
/// `out`, which must have room for `cinder_ui::tone::BANDS` bytes. Returns how many were written,
/// or 0 if the renderer is not up.
///
/// A pointer-out rather than a packed int for the same reason the EQ uses one: three signed gains
/// do not fit a flag word, and packing them would put a decode step between the UI's value and the
/// DSP's — which is exactly where the 10-band's "labelled +6, applied +3" bug lived.
#[no_mangle]
pub extern "C" fn cinder_get_tone_bands(out: *mut libc::c_schar) -> libc::c_int {
    if out.is_null() {
        return 0;
    }
    match cell().lock().unwrap().as_ref() {
        Some(r) => {
            let b = r.app.tone_bands();
            unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), out, b.len()) };
            b.len() as libc::c_int
        }
        None => 0,
    }
}

/// Copy the DAC EQ band gains (RAW half-decibels, -24..=12, helper argument order) into `out`,
/// which must have room for `cinder_ui::dac_eq::BANDS` bytes. Returns how many were written, or 0
/// if the renderer is not up. These are the STORED values: the shell holds the EQ flat while
/// Source Direct (adv flag bit 0) is on.
/// BT Receiver: 1 while the switch is on and its page is still in the stack (`App::rx_on`).
#[no_mangle]
pub extern "C" fn cinder_get_rx_on() -> libc::c_int {
    read(|r| r.app.rx_on() as libc::c_int)
}

/// Receiver-only codec preference: 0 Auto, 1 LDAC, 2 AAC, 3 SBC. Independent of BT transmit.
/// The shell reads this on `CINDER_ACT_RX_CODEC_CHANGED` and when it opens receiver mode.
#[no_mangle]
pub extern "C" fn cinder_get_rx_codec_pref() -> libc::c_int {
    read(|r| r.app.rx_codec_pref() as libc::c_int)
}

/// BT Receiver status, from the shell's once-a-second read of BtPlayerService.
#[no_mangle]
pub extern "C" fn cinder_set_rx_status(
    phase: libc::c_int,
    peer: *const c_char,
    codec: libc::c_uint,
    freq: libc::c_uint,
    bitrate: libc::c_uint,
) {
    let peer = if peer.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(peer) }
            .to_string_lossy()
            .into_owned()
    };
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.app
            .set_rx_status(phase.clamp(0, 3) as u8, &peer, codec, freq, bitrate);
        r.dirty = true;
    }
}

#[no_mangle]
pub extern "C" fn cinder_get_dac_eq(out: *mut libc::c_schar) -> libc::c_int {
    if out.is_null() {
        return 0;
    }
    match cell().lock().unwrap().as_ref() {
        Some(r) => {
            let b = r.app.dac_eq();
            unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), out, b.len()) };
            b.len() as libc::c_int
        }
        None => 0,
    }
}

/// Sound ▸ Advanced ▸ Volume curve: writes the seven points (Sony's step at volume 0, 20 … 120)
/// into `out` and returns 7 while the owner's curve is in use; 0 when it is not (the installer's
/// curve applies) or before the renderer is up.
#[no_mangle]
pub extern "C" fn cinder_get_vol_curve(out: *mut libc::c_uchar) -> libc::c_int {
    if out.is_null() {
        return 0;
    }
    match cell()
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|r| r.app.vol_curve())
    {
        Some(p) => {
            unsafe { std::ptr::copy_nonoverlapping(p.as_ptr(), out, p.len()) };
            p.len() as libc::c_int
        }
        None => 0,
    }
}

/// 0: `cinder-voltable` is not installed, and the Volume curve screen explains and edits nothing.
/// 1: it is (the conf not read yet). 2: it is, and `/contents/cinder_voltable.conf` holds the
/// owner's curve. 3: it is, and the conf holds another one: an Update chose it, so the screen's
/// switch goes off.
#[no_mangle]
pub extern "C" fn cinder_set_vol_curve_available(ok: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.app.set_vol_curve_available(ok != 0);
        if ok == 3 && r.app.vol_curve().is_some() {
            let (p, _) = r.app.vol_curve_points();
            r.app.restore_vol_curve(p, false);
            save_settings(r);
        }
        r.dirty = true;
    }
}

/// ── FM radio ────────────────────────────────────────────────────────────────────────────────
#[no_mangle]
pub extern "C" fn cinder_fm_khz() -> libc::c_int {
    read(|r| r.app.fm_khz())
}

#[no_mangle]
pub extern "C" fn cinder_fm_seek_dir() -> libc::c_int {
    match cell().lock().unwrap().as_ref() {
        Some(r) => r.fm_seek_dir,
        None => 1,
    }
}

#[no_mangle]
pub extern "C" fn cinder_fm_playing() -> libc::c_int {
    read(|r| r.fm_power as libc::c_int)
}

#[no_mangle]
pub extern "C" fn cinder_fm_bt_out() -> libc::c_int {
    read(|r| r.fm_bt as libc::c_int)
}

/// Did the user just ask to start (1) or stop (0) a recording? Valid right after CINDER_ACT_FM_RECORD.
#[no_mangle]
pub extern "C" fn cinder_fm_record() -> libc::c_int {
    read(|r| r.fm_rec as libc::c_int)
}

/// The recorder is installed: the FM screen shows REC.
#[no_mangle]
pub extern "C" fn cinder_fm_set_rec_available(on: libc::c_int) {
    repaint(|r| r.app.fm_set_rec_available(on != 0));
}

/// Seconds recorded so far, or -1 when not recording. Redraws only when the value changes.
#[no_mangle]
pub extern "C" fn cinder_fm_report_rec(secs: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        if r.app.fm_rec_secs() != secs.max(-1) {
            r.app.fm_set_rec_secs(secs);
            r.dirty = true;
        }
    }
}

#[no_mangle]
pub extern "C" fn cinder_fm_report_bt_out(on: libc::c_int) {
    repaint(|r| r.app.fm_set_bt_out(on != 0));
}

#[no_mangle]
pub extern "C" fn cinder_fm_report_khz(khz: libc::c_int) {
    repaint(|r| r.app.fm_report_khz(khz));
}

#[no_mangle]
pub extern "C" fn cinder_fm_report_playing(on: libc::c_int) {
    repaint(|r| r.app.fm_set_playing(on != 0));
}

#[no_mangle]
pub extern "C" fn cinder_fm_report_antenna(present: libc::c_int) {
    repaint(|r| r.app.fm_set_antenna(present != 0));
}

/// The live signal meter, straight off the Si4708's `STATUS_RSSI` register.
///
/// `rssi` < 0 means there is no register path (the setuid helper is missing, or the kernel's
/// regmon node is not there) — the screen then draws no meter at all rather than a bar backed by
/// Sony's `GetSignalLevel`, which is a constant 1 at every frequency in the band.
///
/// Marked dirty only when something actually moved: this is polled while the FM screen is open, and
/// RSSI wanders by a count or two at rest, so repainting on every sample would keep the panel busy
/// for no visible reason.
#[no_mangle]
pub extern "C" fn cinder_fm_report_signal(rssi: libc::c_int, stereo: libc::c_int, hw: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        let changed = r.app.fm_signal() != rssi
            || r.app.fm_stereo() != (stereo != 0)
            || r.app.fm_hw() != (hw != 0);
        r.app.fm_set_signal(rssi);
        r.app.fm_set_stereo(stereo != 0);
        r.app.fm_set_hw(hw != 0);
        if changed {
            r.dirty = true;
        }
    }
}

#[no_mangle]
pub extern "C" fn cinder_fm_report_scan_progress(pct: libc::c_int) {
    repaint(|r| r.app.fm_set_scan_progress(pct.clamp(0, 100) as u8));
}

/// # Safety
/// `khz` must point to `n` readable ints.
#[no_mangle]
pub unsafe extern "C" fn cinder_fm_report_stations(khz: *const libc::c_int, n: libc::c_int) {
    let list: Vec<i32> = if khz.is_null() || n <= 0 {
        Vec::new()
    } else {
        std::slice::from_raw_parts(khz, n as usize).to_vec()
    };
    repaint(|r| r.app.fm_set_stations(&list));
}

/// Clear Bass gain for the six-band's band 0, 0 (off) to 10. Always 0 until the shell has
/// reported the six-band EQ present with `cinder_set_clear_bass_available`.
#[no_mangle]
pub extern "C" fn cinder_get_clear_bass() -> libc::c_int {
    read(|r| r.app.clear_bass() as libc::c_int)
}

/// The shell's report that a ClearAudio+ write did not take: this firmware has none.
#[no_mangle]
pub extern "C" fn cinder_set_clearaudio_supported(on: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        if r.app.set_clearaudio_supported(on != 0) {
            r.dirty = true;
        }
    }
}

/// The shell's report that this player runs Walkman One's sound library: no `vpt`, `clearphase`
/// or `dseeai` in its chain, so those rows draw as not on this player.
#[no_mangle]
pub extern "C" fn cinder_set_w1_chain(on: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        if r.app.set_w1_chain(on != 0) {
            r.dirty = true;
        }
    }
}

/// Read the playlist files again, after the SD card mounts. The library is opened about 2 s into
/// a boot and the card is mounted about 10 s in, so the playlists on it were never seen at boot:
/// measured 2026-10-19, nine synced playlists in `/contents_ext/MUSIC` and "playlists: 0 of your
/// own". (Sony's own index of them is empty on a card Cinder's scan built — its rows carry storage
/// 0, and Sony resolves playlist entries only to tracks with a real storage number.) Returns how
/// many playlists Cinder now has, or -1 before the library is open.
#[no_mangle]
pub extern "C" fn cinder_playlists_reload() -> libc::c_int {
    let mut store = open_playlists();
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else {
        return -1;
    };
    let Some(db) = r.db.as_ref() else {
        return -1;
    };
    store.relink(|| db.tracks(cinder_db::Sort::Title).unwrap_or_default());
    let n = store.lists.len() as libc::c_int;
    r.plists = store;
    refresh_playlists(r);
    n
}

/// The shell's report of the jack: `plug` = Sony NC earphones (the codec reads `5pin`),
/// `ambient_ok` = Sony's ambient-sound filter is on this player.
#[no_mangle]
pub extern "C" fn cinder_set_nc_plug(plug: libc::c_int, ambient_ok: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        if r.app.set_nc_plug(plug != 0, ambient_ok != 0) {
            r.dirty = true;
        }
    }
}

/// What noise cancelling should be, while the earphones are in: the `noise cancel mode` and
/// `noise cancel headphone type` items, written NUL-terminated into `mode` and `model` (`n` bytes
/// each). Returns 1, or 0 with nothing written when no NC earphones are in.
///
/// # Safety
/// `mode` and `model` must each point to `n` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn cinder_get_nc(
    mode: *mut libc::c_char,
    model: *mut libc::c_char,
    n: libc::c_int,
) -> libc::c_int {
    let Some((m, t)) = cell()
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|r| r.app.nc_items())
    else {
        return 0;
    };
    if mode.is_null() || model.is_null() || (n as usize) <= m.len().max(t.len()) {
        return 0;
    }
    for (dst, src) in [(mode, m), (model, t)] {
        std::ptr::copy_nonoverlapping(src.as_ptr(), dst.cast(), src.len());
        *dst.add(src.len()) = 0;
    }
    1
}

/// The shell's report that this player's sound library has the six-band EQ in its chain.
#[no_mangle]
pub extern "C" fn cinder_set_clear_bass_available(on: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        if r.app.set_clear_bass_available(on != 0) {
            r.dirty = true;
        }
    }
}

#[no_mangle]
pub extern "C" fn cinder_get_vinyl_type() -> libc::c_int {
    read(|r| r.app.vinyl_type() as libc::c_int)
}
