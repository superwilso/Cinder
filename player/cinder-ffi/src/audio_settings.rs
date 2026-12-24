//! Audio and output settings the shell reads and writes: EQ, Bluetooth codec, USB DAC, mono, brightness, volume.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// Copy the current 10-band EQ gains (dB) into `out` (must point to >= 10 `int8`). The shell
/// calls this after a CINDER_ACT_EQ_CHANGED action and applies the bands to the device DSP via
/// the effect shim. No-op on a null pointer / uninitialised renderer.
#[no_mangle]
pub extern "C" fn cinder_get_eq_bands(out: *mut i8) {
    if out.is_null() {
        return;
    }
    // ALWAYS WRITE ALL TEN, even when there is no renderer to read them from. The caller is
    // `apply_eq_fn`, which declares `signed char bands[10]` on the stack and hands the result
    // straight to `cinder_effects_set_eq` — so returning early here left ten bytes of
    // uninitialised stack being marshalled into the DSP. Values outside ±20 do not clamp inside
    // the service, they ZERO the band, so the visible result would have been an EQ with bands
    // randomly flat. Not reachable today (apply_eq_fn only runs after render init, so the lock
    // always yields Some), which is exactly why it would have gone on not being reachable until
    // one day it was. Flat is the correct answer for "no EQ state yet".
    let bands = cell()
        .lock()
        .unwrap()
        .as_ref()
        .map(|r| r.app.eq_bands_for_dsp())
        .unwrap_or([0i8; 10]);
    unsafe {
        for (i, b) in bands.iter().enumerate() {
            *out.add(i) = *b;
        }
    }
}

/// Sync the UI's "Battery care" toggle to the device's REAL state. The shell reads
/// PowerMgrServiceClient::IsItawariChargingEnabled() at boot and pushes it here (1 = on, 0 = off);
/// values < 0 (service unavailable) are ignored. Repaints only on a change.
#[no_mangle]
pub extern "C" fn cinder_set_battery_care(on: libc::c_int) {
    if on < 0 {
        return;
    }
    if let Some(r) = cell().lock().unwrap().as_mut() {
        let b = on != 0;
        if b != r.app.battery_care() {
            r.app.set_battery_care(b);
            r.dirty = true;
        }
    }
}

/// Push the real storage usage label (e.g. "12.4 / 58 GB") for the Settings Storage row. The shell
/// formats it from statvfs of the music mount; NULL/empty leaves the neutral placeholder.
#[no_mangle]
pub extern "C" fn cinder_set_storage(label: *const c_char) {
    let s = unsafe { cstr(label) };
    if let Some(r) = cell().lock().unwrap().as_mut() {
        if s != r.app.storage_label() {
            r.app.set_storage(&s);
            r.dirty = true;
        }
    }
}

/// v0.5's: v0.4 has its own "Rescanning…" (`rescan_left_ms`).
#[no_mangle]
pub extern "C" fn cinder_set_rescan(_on: libc::c_int) {}

/// The shell declined a Settings ▸ Database scan — the SD card is in the slot but not mounted, and
/// a scan then records every album on it as deleted. The action already put the row into
/// "Rescanning…" with a 60 s deadline; clear both, so the row does not claim a scan that is not
/// happening.
#[no_mangle]
pub extern "C" fn cinder_rescan_refused() {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.rescan_left_ms = 0;
        if r.app.rescanning() {
            r.app.set_rescanning(false);
            r.dirty = true;
        }
    }
}

/// Read the UI's current "Battery care" desired value (1 = on, 0 = off). The shell calls this after
/// a CINDER_ACT_BATTERY_CARE_CHANGED action and applies it via PowerMgrServiceClient. Returns 0 if
/// the renderer isn't up.
#[no_mangle]
pub extern "C" fn cinder_get_battery_care() -> libc::c_int {
    read(|r| r.app.battery_care()) as libc::c_int
}

/// Is night theme currently active? (1 = night, 0 = day.) The shell reads this after a
/// CINDER_ACT_THEME_CHANGED action (and at boot) to set the panel backlight: night = minimal light.
/// Did a queue flush become ready at the last track boundary? Clears on read. When it returns 1 the
/// shell drains `cinder_pending_play_*` and hands the result to PlayerService exactly as it does
/// for a normal play request — the sequence is rebuilt with the track that just started at index 0
/// followed by the rest of the list.
/// Is the track playing right now the LAST entry of the sequence the shell handed PlayerService?
///
/// The queue-end signal repeat-all watches for — the position pinned at the duration with
/// `playing` gone 1 → 0 — is the same shape a PAUSE inside the final seconds of ANY track makes.
/// Without this the shell could not tell the two apart, so pausing 1 s before the end of track 3
/// of 12 restarted the whole queue from track 1.
///
/// `pending_play` is the sequence as HANDED OVER and is not rewritten as playback advances, so its
/// last entry is the final track PlayerService was given. Two entries sharing a filename make this
/// answer true early; the cost is a lap that could have waited, not a missed one.
#[no_mangle]
pub extern "C" fn cinder_on_last_track() -> libc::c_int {
    let guard = cell().lock().unwrap();
    let Some(r) = guard.as_ref() else { return 0 };
    match (r.last_track.as_ref(), r.pending_play.last()) {
        (Some(t), Some(last)) => (*last == t.filename) as libc::c_int,
        _ => 0,
    }
}

/// Build the sequence a REPEAT-ALL lap should play, into the ordinary pending-play channel.
/// 1 = there is one, 0 = nothing to repeat.
///
/// The shim's own `cinder_audio_restart_sequence` replays the URI list it last handed over, and
/// that is NOT the list whenever an edit has been flushed: a flush hands over `context[idx..]`, so
/// after queueing one song at track 5 of an album, repeat-all looped tracks 5-12 for ever and
/// tracks 1-4 never played again. Cinder holds the whole list; a lap is that, from the top.
#[no_mangle]
pub extern "C" fn cinder_repeat_all_prepare() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    if r.app.context().is_empty() {
        return 0;
    }
    let uris = context_uris(r, 0);
    if uris.is_empty() {
        return 0;
    }
    r.pending_play = uris;
    r.pending_play_start = 0;
    // A lap replaces the sequence outright, so nothing is owed against the old one.
    r.queue_pending = false;
    1
}

/// The shell's in-place queue edit was refused. 1 = held back to the end of the song, so the
/// shell does nothing now; 0 = it was already held back, and the shell issues it the old way.
#[no_mangle]
pub extern "C" fn cinder_queue_edit_refused() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    if r.queue_edit_refused {
        return 0;
    }
    r.queue_edit_refused = true;
    r.queue_pending = true;
    r.queue_flush = false;
    1
}

#[no_mangle]
pub extern "C" fn cinder_take_queue_flush() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let f = r.queue_flush;
    r.queue_flush = false;
    f as libc::c_int
}

/// Repeat-ALL on/off (1/0). Read after a CINDER_ACT_REPEAT_CHANGED action. PlayerService has no
/// primitive for this, so the shell implements it: watch for the queue boundary and re-issue.
#[no_mangle]
pub extern "C" fn cinder_get_repeat_all() -> libc::c_int {
    read(|r| r.np.repeat == 2) as libc::c_int
}

/// Repeat-one on/off (1/0) — the OneTrackMode half. Repeat-ALL is cinder_get_repeat_all.
#[no_mangle]
pub extern "C" fn cinder_get_repeat_one() -> libc::c_int {
    read(|r| r.np.repeat == 1) as libc::c_int
}

/// The Bluetooth fine-volume trim, in HALF-dB units and never positive.
///
/// The shell adds this to every EQ band before pushing the curve to the DSP, which is how a volume
/// press finer than AVRCP's ~2 dB step is made at all: `SetCurrentVolume` is inert on this firmware
/// (measured on two sinks, one of them Sony's own), so the sink can only be stepped, and anything
/// between two steps has to come from the source. 0 whenever fine volume is off, the route is the
/// jack, or the user's EQ has no headroom left to attenuate into.
#[no_mangle]
pub extern "C" fn cinder_get_bt_trim_half_db() -> libc::c_int {
    read(|r| r.app.bt_trim_half_db() as libc::c_int)
}

/// The analyzer emit rate the user picked, in Hz (Settings ▸ Visualiser ▸ Frame rate). The shell
/// passes it to `cinder_analyzer_start`; it is also the visualiser's share of the render budget,
/// which is why the row tops out well short of the panel's refresh.
#[no_mangle]
pub extern "C" fn cinder_viz_analyzer_rate_hz() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 20 };
    r.app.viz_analyzer_params().0 as libc::c_int
}

/// The detector window the user picked, in MILLISECONDS, or 0 for "leave the service's default".
/// The shell converts it to samples — the sample rate is a property of the stream, and the shell
/// is the side that knows one. Paired with `cinder_viz_analyzer_rate_hz`; the shell polls both in
/// its housekeeping tick and restarts the analyzer when either changes, so editing the row does
/// not have to interrupt anything.
#[no_mangle]
pub extern "C" fn cinder_viz_analyzer_window_ms() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    r.app.viz_analyzer_params().1 as libc::c_int
}

/// Does the visualiser want the analyzer streaming right now? 1 when the user has it enabled, the
/// Now Playing screen is showing, something is actually playing, and the PCM tap is not already
/// drawing it (library playback). The analyzer is the fallback: FM, USB-DAC, any format the tap
/// refuses.
///
/// The shell polls this and starts/stops Sony's AudioAnalyzerService to match, so the service only
/// runs while its output is on screen. Combined with the shell's own screen-on check that means no
/// filter bank, no IPC and no wakeups while the panel is dark or while you are browsing the
/// library — which is most of the time a music player is switched on.
#[no_mangle]
pub extern "C" fn cinder_viz_wants_analyzer() -> libc::c_int {
    let guard = cell().lock().unwrap();
    let Some(r) = guard.as_ref() else { return 0 };
    (r.app.viz_visible() && r.np.playing && !r.feed.tap_fresh()) as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_get_night() -> libc::c_int {
    read(|r| r.app.night) as libc::c_int
}

/// Read the device-wide BT transmit codec preference (index: 0 LDAC, 1 aptX HD, 2 aptX, 3 SBC) and
/// the LDAC sound-quality tier (index: 0 Auto, 1 990, 2 660, 3 330). The shell reads these after a
/// CINDER_ACT_BT_CODEC_CHANGED action (and at boot) and applies them via BtTransmitterService; the
/// same values feed the USB-DAC→LDAC bridge so the codec choice is consistent everywhere.
#[no_mangle]
pub extern "C" fn cinder_get_bt_codec() -> libc::c_int {
    read(|r| r.app.bt_codec() as libc::c_int)
}

#[no_mangle]
pub extern "C" fn cinder_get_bt_ldac_quality() -> libc::c_int {
    read(|r| r.app.bt_ldac_quality() as libc::c_int)
}

/// "Use Enhanced Mode" (1/0) — Sony's name for AVRCP absolute volume. The shell reads this after
/// CINDER_ACT_BT_ENHANCED_CHANGED *and* after every reconnect, and hands it to
/// `BtTransmitterServiceClient::SetControlAbsoluteVolume` (slot 31). Sony's service gates
/// `SetCurrentVolume` on this preference internally, so leaving it unset makes absolute volume a
/// silent no-op.
#[no_mangle]
pub extern "C" fn cinder_get_bt_enhanced() -> libc::c_int {
    match cell().lock().unwrap().as_ref() {
        Some(r) => r.app.bt_enhanced() as libc::c_int,
        None => 1,
    }
}

/// Report whether the CONNECTED sink accepts absolute volume (`IsSupportedAbsoluteVolume`, slot
/// 33). Returns 1 if the Bluetooth screen needs a repaint.
#[no_mangle]
pub extern "C" fn cinder_set_bt_enhanced_supported(on: libc::c_int) -> libc::c_int {
    let mut g = cell().lock().unwrap();
    let r = match g.as_mut() {
        Some(r) => r,
        None => return 0,
    };
    if r.app.set_bt_enhanced_supported(on != 0) {
        r.dirty = true;
        1
    } else {
        0
    }
}

/// Top of the Bluetooth volume scale, mirroring CINDER_BT_VOL_MAX in cinder.h.
pub(crate) const VOL_BT_MAX: u8 = cinder_ui::overlay::BT_VOL_MAX;

/// Is USB-DAC mode engaged? (1/0). The shell reads this after a CINDER_ACT_USBDAC_LDAC action to
/// start/stop the LDAC bridge (and switch the USB gadget to UAC) without disconnecting Bluetooth.
#[no_mangle]
pub extern "C" fn cinder_get_usb_dac() -> libc::c_int {
    read(|r| r.app.usb_dac_on()) as libc::c_int
}

/// Is THIS DEVICE ▸ Debug log switched on? (1/0). Read after CINDER_ACT_BT_DEBUG_LOG.
/// Bluetooth ▸ Sound quality ▸ "Turn off when idle" (1/0). Polled by the shell's 1 Hz housekeeping,
/// which switches the radio off after ten minutes of a dark screen with nothing playing over it.
#[no_mangle]
pub extern "C" fn cinder_get_bt_idle_off() -> libc::c_int {
    read(|r| r.app.bt_idle_off() as libc::c_int)
}

#[no_mangle]
pub extern "C" fn cinder_get_bt_debug_log() -> libc::c_int {
    read(|r| r.app.bt_debug_log() as libc::c_int)
}

/// The shell stopped the HCI capture at its size limit and saved it: the switch goes off and the
/// user is told.
/// v0.4 has no Save a bug report row: nothing to say, and nothing it cleans.
#[no_mangle]
pub extern "C" fn cinder_report_done(_result: libc::c_int) {}

#[no_mangle]
pub extern "C" fn cinder_report_clean(
    _src: *const std::ffi::c_char,
    _dst: *const std::ffi::c_char,
    _kernel_lines: libc::c_int,
) -> libc::c_int {
    0
}

#[no_mangle]
pub extern "C" fn cinder_bt_debug_log_stopped() {
    repaint(|r| r.app.bt_debug_log_stopped());
}

/// Is the Bluetooth switch on? (1/0). The shell reads this after a CINDER_ACT_BT_TOGGLE action to
/// decide whether to power the radio up (and reconnect the last device) or down.
#[no_mangle]
pub extern "C" fn cinder_get_bt_on() -> libc::c_int {
    read(|r| r.app.bt_on()) as libc::c_int
}

/// Force the Bluetooth switch to match the radio's real state (from GetBtStatus). Sets state only;
/// raises no action. Called at startup so the switch cannot claim the radio is on when it is not.
#[no_mangle]
pub extern "C" fn cinder_set_bt_on(on: libc::c_int) {
    write(|r| r.app.set_bt_on(on != 0));
}

/// `hold_play_next` from cinder_advanced.conf, set by the shell before every hold: Play next on a
/// song row needs it; a folder row's "Add to playlist" (#56) does not.
#[no_mangle]
pub extern "C" fn cinder_set_hold_play_next(on: libc::c_int) {
    write(|r| r.app.set_hold_play_next(on != 0));
}

/// Library search is an opt-in component. The shell calls this at startup when the installer left
/// `/data/cinder/search_on`; without it the Library header draws no search button.
#[no_mangle]
pub extern "C" fn cinder_set_search_enabled(on: libc::c_int) {
    repaint(|r| r.app.set_search_enabled(on != 0));
}

/// SensMe channels are an opt-in component. The shell calls this at startup when the installer
/// left `/data/cinder/sensme_on`; without it the Menu has no SensMe row.
///
/// It gates the ROW, not the reading: the channel data is built at every library open whether or
/// not this was called, because it costs one query and because a library that turns out to be
/// analysed should be one install option away, not one rescan away.
#[no_mangle]
pub extern "C" fn cinder_set_sensme_enabled(on: libc::c_int) {
    repaint(|r| r.app.set_sensme_enabled(on != 0));
}

/// The installer's opt-in Preview option left `/data/cinder/preview_on`; without it the Menu has no
/// Preview row, and nothing else starts a preview pass.
#[no_mangle]
pub extern "C" fn cinder_set_preview_enabled(on: libc::c_int) {
    repaint(|r| r.app.set_preview_enabled(on != 0));
}

/// Force the USB-DAC toggle to match the gadget's real mode. The shell calls this at startup with
/// the result of reading `sys.sony.config`, so a mode set outside Cinder (a probe, a crash between
/// the property write and our state, a stock-side change) cannot leave Settings reporting the
/// opposite of the hardware. Sets state only — it raises no action, because the gadget is already
/// there and re-applying would switch USB mode for real.
#[no_mangle]
pub extern "C" fn cinder_set_usb_dac(on: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.app.set_usb_dac(on != 0);
        // The route may have switched the live sound profile (R5): repaint and persist it.
        r.dirty = true;
        save_settings(r);
    }
}

/// Did a ROUTE CHANGE switch the live sound profile since the last call? 1 once, then 0.
///
/// A profile is remembered per output (jack, Bluetooth, USB-DAC), and the navigator swaps the live
/// one inside `cinder_set_bt_route` / `cinder_set_usb_dac` and on the USB-DAC switch. Those are
/// state pushes, not taps, so there is no action code to return: the shell asks here straight
/// after each of them and, on 1, re-applies the EQ and the effect chain exactly as it does for
/// `CINDER_ACT_SOUND_CHANGED`.
#[no_mangle]
pub extern "C" fn cinder_take_profile_apply() -> libc::c_int {
    match cell().lock().unwrap().as_mut() {
        Some(r) => r.app.take_profile_apply() as libc::c_int,
        None => 0,
    }
}

/// Which output the live profile was chosen for: 0 = the jack, 1 = Bluetooth, 2 = USB-DAC.
#[no_mangle]
pub extern "C" fn cinder_get_profile_output() -> libc::c_int {
    read(|r| r.app.live_output().idx() as libc::c_int)
}

/// Publish the host's live USB stream format for the USB-DAC panel: rate in Hz, bit depth, channel
/// count, straight from Sony's `stream_info_t` (the same three words `GetStatus` fills in). Rate 0
/// means "the host is not streaming" and clears the panel back to its generic line.
///
/// State only — it raises no action. The panel is a readout of what the hardware is doing; nothing
/// the user can do on that screen changes the format.
#[no_mangle]
pub extern "C" fn cinder_set_usb_dac_format(
    rate: libc::c_uint,
    bits: libc::c_uint,
    chans: libc::c_uint,
) {
    write(|r| r.app.set_usb_dac_format(rate, bits, chans));
}

/// What is making the sound when it is not the library, once a second from the shell: `kind` is a
/// `CINDER_LIVE_*` (0 = the library), `playing` 0 while that source is paused. Now Playing follows it.
#[no_mangle]
pub extern "C" fn cinder_set_live_source(kind: libc::c_int, playing: libc::c_int) {
    write(|r| live_np(r, kind.clamp(0, 255) as u8, playing != 0));
}

/// llusbdac (the `llusbdac` component): `avail` = the module is installed, `loaded` = it is in the
/// kernel (only while low-latency DAC mode is on).
#[no_mangle]
pub extern "C" fn cinder_set_usb_dac_low_latency(avail: libc::c_int, loaded: libc::c_int) {
    write(|r| r.app.set_usb_dac_low_latency(avail != 0, loaded != 0));
}

/// llusbdac's `/proc/llusbdac` line, read by the shell while the module is loaded; null or empty
/// clears the panel's stats.
#[no_mangle]
pub extern "C" fn cinder_set_usb_dac_ll_stats(line: *const c_char) {
    let line = unsafe { cstr(line) };
    if let Some(r) = cell().lock().unwrap().as_mut() {
        if r.app.set_usb_dac_ll_stats(&line) {
            r.dirty = true;
        }
    }
}

/// 1 if engaging USB-DAC should load llusbdac.
#[no_mangle]
pub extern "C" fn cinder_get_usb_dac_low_latency() -> libc::c_int {
    read(|r| r.app.usb_dac_low_latency() as libc::c_int)
}

/// Publish the codec A2DP actually negotiated, as the raw `BtSoundCodec` word from
/// `GetSoundStatus`. 0 means "nothing connected / not known".
///
/// The enumerators are deliberately NOT decoded here: with nothing connected every field reads 0,
/// so a mapping would be a guess, and this screen has already shipped two claims about its output
/// that turned out to be false. The UI shows a neutral label until the raw value can be tied to a
/// real headphone. Sets state only.
#[no_mangle]
pub extern "C" fn cinder_set_bt_negotiated_codec(raw: libc::c_int) {
    write(|r| r.app.set_bt_negotiated_codec(raw as u32));
}

/// What this boot's Bluetooth stack offers beyond Sony's four codecs, from the `bt-aac`
/// component: `aac` = AAC (codec index 4), `xq` = SBC goes as SBC XQ. Sets state only.
/// Settings ▸ Playback ▸ Play DSD natively. 1 = on: the shell asks Sony's sound service for 1-bit
/// output on the headphone jack.
#[no_mangle]
pub extern "C" fn cinder_get_dsd_native() -> libc::c_int {
    read(|r| r.app.opt(Opt::DsdNative) as libc::c_int)
}

/// Settings ▸ Hold locks the buttons: while Hold is on, the shell drops the player's own side keys
/// (not Power, not headphone buttons). 1 = on.
#[no_mangle]
pub extern "C" fn cinder_get_hold_buttons() -> libc::c_int {
    read(|r| r.app.opt(Opt::HoldButtons) as libc::c_int)
}

#[no_mangle]
pub extern "C" fn cinder_set_bt_codecs(aac: libc::c_int, xq: libc::c_int) {
    write(|r| r.app.set_bt_codecs(aac != 0, xq != 0));
}

/// Leave the transient backlight-off state (brightness 0) and return to the last visible level.
/// Returns 1 if it changed, so the shell only rewrites the backlight node when it must.
///
/// Level 0 turns the panel's backlight fully off while the app keeps running — useful in the dark,
/// and it costs nothing to leave because ANY input restores it. That is what makes a setting the
/// Settings screen itself cannot be read at safe to offer: it is not persisted, it does not
/// survive a reboot, and the next thing you touch undoes it.
#[no_mangle]
pub extern "C" fn cinder_brightness_wake() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    if r.app.brightness_wake() {
        r.dirty = true;
        1
    } else {
        0
    }
}

/// The UI's panel-brightness level, **0..=5** — 0 = backlight fully off, which is TRANSIENT (see
/// cinder_brightness_wake). Read after a CINDER_ACT_BRIGHTNESS_CHANGED action (and at boot) and map
/// it onto the backlight node. Defaults to 4 (the shell's ~70% day level) if the renderer isn't up.
///
/// Clamped to 1..=5 because the UI no longer offers a 0. It briefly did: the Settings row had a
/// BACKLIGHT OFF stop, and this getter's `.clamp(1, 5)` silently turned it into level 1 — reported
/// 2026-08-26 as "the backlight off setting does nothing different to backlight 1", which was
/// exactly right. Unclamping made it work, and working revealed that the feature was not what was
/// wanted: the intent was an unlit but still READABLE screen, and zeroing this panel's backlight
/// just blanks it. So the stop was removed and the feature parked (see `brightness` in nav.rs).
///
/// If it comes back, change this to `.clamp(0, 5)` — the rest of the path is still in place and
/// still correct: 0 is never persisted (`save_settings` writes `brightness_restore()`), and
/// `brightness_wake_on_input()` restores the level on the Hold switch or Power.
#[no_mangle]
pub extern "C" fn cinder_get_brightness() -> libc::c_int {
    cell()
        .lock()
        .unwrap()
        .as_ref()
        .map_or(4, |r| r.app.brightness() as libc::c_int)
        .clamp(1, 5)
}

/// The UI's idle screen-off timeout in SECONDS; 0 = disabled (the default). The shell owns the idle
/// countdown because only it sees every input event. Read after a CINDER_ACT_SCREEN_OFF_CHANGED
/// action and at boot.
#[no_mangle]
pub extern "C" fn cinder_get_screen_off_s() -> libc::c_int {
    read(|r| r.app.screen_off_s() as libc::c_int)
}

/// Auto power-off, in MINUTES (0 = off). The shell polls this from its 1 Hz housekeeping and owns
/// the idle timer; the UI only remembers the choice.
#[no_mangle]
pub extern "C" fn cinder_get_auto_off_min() -> libc::c_int {
    read(|r| r.app.auto_off_min() as libc::c_int)
}

/// L/R balance position, 0..=100 with 50 = centre. The shell turns it into the codec's two
/// attenuation controls; the UI only remembers the position.
/// MONO (accessibility) — 1 when left and right should be summed into both channels.
///
/// The shell applies it to the PCM it owns. See `analysis/RE_mono_audio.md` for why that is the
/// USB-DAC -> LDAC bridge and nothing else on this hardware.
#[no_mangle]
pub extern "C" fn cinder_get_mono() -> libc::c_int {
    cell()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|r| libc::c_int::from(r.app.mono())))
        .unwrap_or(0)
}

/// Tell the UI whether libcinder_mono.so is running inside Sony's SoundServiceFw (1/0), so the
/// Balance row can say mono reaches every output rather than only USB-DAC -> LDAC. Repaints only
/// when it changes.
#[no_mangle]
pub extern "C" fn cinder_set_mono_shim(on: libc::c_int) {
    if let Ok(mut g) = cell().lock() {
        if let Some(r) = g.as_mut() {
            if r.app.set_mono_shim(on != 0) {
                r.dirty = true;
            }
        }
    }
}

/// Menu ▸ Soundscapes, for the shell: returns the sound id (`soundscape.h`'s SS_*, 0 = off) and
/// writes both levels already through the level curve, as gains in thousandths. The shell picks one
/// of the two from the play state; the curve lives here so the UI and the shell cannot disagree.
#[no_mangle]
pub extern "C" fn cinder_get_ambient(
    milli_alone: *mut libc::c_int,
    milli_music: *mut libc::c_int,
) -> libc::c_int {
    let (sound, alone, music) = cell()
        .lock()
        .unwrap()
        .as_ref()
        .map_or((0, 0, 0), |r| r.app.ambient());
    // SAFETY: the shell passes pointers to two live ints, or null for one it does not want.
    unsafe {
        if !milli_alone.is_null() {
            *milli_alone = libc::c_int::from(cinder_ui::soundscape::gain_milli(alone));
        }
        if !milli_music.is_null() {
            *milli_music = libc::c_int::from(cinder_ui::soundscape::gain_milli(music));
        }
    }
    libc::c_int::from(sound)
}

/// Where the soundscape is going (`cinder_ui::soundscape::Route` codes), for the page's strip.
/// Repaints only when it changes what is on screen.
#[no_mangle]
pub extern "C" fn cinder_set_ambient_route(code: libc::c_int) {
    if let Ok(mut g) = cell().lock() {
        if let Some(r) = g.as_mut() {
            let route = cinder_ui::soundscape::Route::from_code(code.clamp(0, 255) as u8);
            if r.app.set_ambient_route(route) {
                r.dirty = true;
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn cinder_get_balance() -> libc::c_int {
    cell()
        .lock()
        .unwrap()
        .as_ref()
        .map_or(cinder_ui::sound::BALANCE_CENTRE as libc::c_int, |r| {
            r.app.balance() as libc::c_int
        })
}

/// Seed the UI volume from the device's REAL level (raw 0..120 steps — the stock scale, 1:1 with
/// ALSA 'master volume'), without popping the HUD. The shell calls this at boot after restoring
/// the saved level (or reading the mixer), so the first Vol± press nudges from the actual level.
#[no_mangle]
pub extern "C" fn cinder_set_volume(level: libc::c_int) {
    let level = level.clamp(0, cinder_ui::overlay::VOL_MAX as libc::c_int);
    write(|r| r.app.set_volume(level as u8));
}

/// Settings ▸ Power ▸ Alarm: minutes after midnight (local, the top bar's clock) when it is on,
/// -1 when off. Polled by the shell's 1 Hz tick, which arms the clock chip and plays at the time.
#[no_mangle]
pub extern "C" fn cinder_alarm_minutes() -> libc::c_int {
    read(|r| r.app.alarm().map_or(-1, |m| m as libc::c_int))
}

/// The alarm's time has come: with nothing heard, play the last song. Not over the Bluetooth
/// receiver, which has Sony's player let go. v0.5 has more to choose from.
#[no_mangle]
pub extern "C" fn cinder_alarm_fired(audible: libc::c_int) -> libc::c_int {
    if audible != 0 || read(|r| r.app.rx_on()) {
        return 0;
    }
    1 // CINDER_ACT_PLAYPAUSE
}

/// v0.4 has no alarm volume to put back.
#[no_mangle]
pub extern "C" fn cinder_alarm_watch(_audible: libc::c_int) -> libc::c_int {
    0
}

/// The headphone jack changed (the shell's 1 Hz watch saw an edge). Line out, when on, ends there;
/// 1 if that lowered the level, which the shell then writes to the codec (`apply_volume`).
#[no_mangle]
pub extern "C" fn cinder_line_out_jack_change() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let was_on = r.app.opt(Opt::LineOut);
    let lowered = r.app.line_out_jack_change();
    r.dirty |= was_on; // its row and the toast
    lowered as libc::c_int
}

/// Does a vertical drag that STARTED at `(x, y)` belong to the pull-down panel? Asked once per
/// contact, on the start point, before the list is given the drag. 0 unless the panel is switched
/// on in Settings and the drag began in the status bar — so with it off (the default) the contact
/// scrolls exactly as before.
#[no_mangle]
pub extern "C" fn cinder_quick_pull_begin(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    read(|r| r.app.quick_pull_begin(x, y) as libc::c_int)
}

/// The pull travelled far enough: open the panel. 1 if it opened.
#[no_mangle]
pub extern "C" fn cinder_quick_pull_open() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let opened = r.app.quick_pull_open();
    if opened {
        r.dirty = true;
    }
    opened as libc::c_int
}

/// A vertical drag ended `dy` px down (negative = up): on Now Playing, open what Settings ▸ Swipe
/// up / Swipe down picked. 1 if it took the gesture (no fling then), 0 otherwise.
#[no_mangle]
pub extern "C" fn cinder_np_swipe(dy: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let took = r.app.np_swipe(dy);
    if took {
        r.dirty = true;
    }
    took as libc::c_int
}

/// Bottom-edge swipe up: open the Shelf. Returns 1 if the UI took the gesture, 0 if it declined
/// (locked, onboarding, or the Shelf is already open) so the shell can let the contact scroll.
#[no_mangle]
pub extern "C" fn cinder_shelf_swipe() -> libc::c_int {
    cell()
        .lock()
        .unwrap()
        .as_mut()
        .map_or(0, |r| r.app.shelf_swipe_open() as libc::c_int)
}

/// Is the user's volume limit on? The shell clamps to Sony's AVLS threshold when it is.
///
/// The cap is NOT stored here. Sony's threshold is per output device (`adapt=1` on this unit), so
/// the shell reads it live from `cinder_volume_avls_threshold()`; caching it in the UI would hand
/// back a jack number while something else was plugged in.
#[no_mangle]
pub extern "C" fn cinder_get_volume_limit() -> libc::c_int {
    read(|r| r.app.volume_limit() as libc::c_int)
}

/// Read the current UI volume as the raw 0..120 step level. The shell writes it 1:1 to the device
/// mixer ('master volume', also 0..120) after a VOLUP/VOLDOWN action.
#[no_mangle]
pub extern "C" fn cinder_get_volume() -> libc::c_int {
    read(|r| r.app.volume_level() as libc::c_int)
}
