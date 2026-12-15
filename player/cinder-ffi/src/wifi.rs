//! Wi-Fi, the remote, radio and renderer ticks, ListenBrainz, updates and the clock.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// Push the name of the connected Bluetooth device into the UI (NULL or "" = nothing connected).
/// The shell reads it from GetConnectInformation and calls this; the Bluetooth screen's CONNECTED
/// card shows it.
#[no_mangle]
pub extern "C" fn cinder_set_bt_connected(name: *const libc::c_char) {
    let owned: Option<String> = if name.is_null() {
        None
    } else {
        unsafe { std::ffi::CStr::from_ptr(name) }
            .to_str()
            .ok()
            .map(|s| s.to_string())
    };
    write(|r| {
        r.app.set_bt_connected(owned.as_deref());
    });
}

/// Push the wall clock into the UI (UTC epoch seconds). Call it from the ~1 Hz housekeeping — the
/// Settings ▸ Date & time row shows it, and the clock editor seeds from it. Ignored while the
/// editor is open so a per-second push cannot drag a field out from under the user's finger.
/// The Wi-Fi install option is on this player (`/system/vendor/cinder/wifi` and the `cinder-wifi`
/// helper). Without it the Settings ▸ Wi-Fi row is not shown.
#[no_mangle]
pub extern "C" fn cinder_set_wifi_installed(on: libc::c_int) {
    write(|r| r.app.set_wifi_installed(on != 0));
}

/// `cinder-wifi status` output (key=value lines), and the failing command's last line (or "").
///
/// # Safety
/// Both are NUL-terminated strings or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_wifi_status(text: *const c_char, note: *const c_char) {
    let (text, note) = (cstr(text), cstr(note));
    write(|r| r.app.set_wifi_status(&text, &note));
}

/// `cinder-wifi scan` output.
///
/// # Safety
/// `text` is a NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_wifi_scan(text: *const c_char) {
    let text = cstr(text);
    write(|r| r.app.set_wifi_scan(&text));
}

/// After CINDER_ACT_WIFI_JOIN: the bytes to write to `cinder-wifi join`'s stdin, NOT
/// NUL-terminated. Returns their length; 0 if there is no join waiting; -1 if the name cannot be
/// passed on (a line break in it) or the buffer is too small. Taken once: the password is dropped
/// from the navigator either way.
///
/// # Safety
/// `buf` must be valid for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cinder_take_wifi_join(buf: *mut u8, cap: libc::c_int) -> libc::c_int {
    let Some((ssid, pass)) = cell()
        .lock()
        .unwrap()
        .as_mut()
        .and_then(|r| r.app.take_wifi_join())
    else {
        return 0;
    };
    match cinder_ui::wifi::join_bytes(&ssid, &pass) {
        Some(b) if !buf.is_null() && cap > 0 && b.len() <= cap as usize => {
            std::ptr::copy_nonoverlapping(b.as_ptr(), buf, b.len());
            b.len() as libc::c_int
        }
        _ => -1,
    }
}

/// Phone remote, once a frame: start the server when the switch is on and Wi-Fi is connected,
/// stop it when the link or the switch went, and keep the player's count of paired phones current.
pub(crate) fn remote_tick(r: &mut Render) {
    use cinder_ui::opt::Opt;
    let want = r.app.opt(Opt::WifiRemote);
    if remote::running() && (r.app.take_remote_dropped() || !want) {
        remote::stop();
        r.app.set_remote(false, "", 0);
        r.dirty = true;
    }
    if want && !remote::running() && !remote::gave_up() && r.app.wifi_connected() {
        let Some(code) = remote::new_code() else {
            return;
        };
        match remote::start(&code) {
            Ok(port) => r.app.set_remote(true, &code, port),
            Err(_) => r
                .app
                .notify(cinder_ui::i18n::text("The phone remote could not start")),
        }
        r.dirty = true;
    }
    let n = remote::phone_count();
    if n != r.app.remote_phones() {
        r.app.set_remote_phones(n);
        r.dirty = true;
    }
}

/// Phone remote: the next button the page pressed (a cinder_button_t), or 0 for none (the page
/// never sends UP, so 0 is free — and it is what a stub returns, so a stub can never invent a press).
/// Call every frame and feed each through cinder_input, as for a side key. Also starts and stops
/// the server (see `remote_tick`).
#[no_mangle]
pub extern "C" fn cinder_remote_take_button() -> libc::c_int {
    write(remote_tick);
    remote::take_button().unwrap_or(0)
}

/// Phone remote: carry out the next thing the page asked for (play, queue, jump, like, a playlist
/// or an artist) and return its action code for the shell, or 0 when nothing is waiting or it
/// needed nothing from the shell. Call every frame after the buttons.
#[no_mangle]
pub extern "C" fn cinder_remote_take_action() -> libc::c_int {
    use cinder_ui::nav::Action;
    use remote::Cmd;
    let Some(cmd) = remote::take_cmd() else {
        return 0;
    };
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let actions = match cmd {
        Cmd::Play(ids, at) => r.app.remote_play(ids, at),
        Cmd::Queue(ids, next) => r.app.remote_queue(&ids, next),
        Cmd::Jump(i) if i < r.app.context().len() => vec![Action::PlayContextAt(i)],
        Cmd::Jump(_) => vec![],
        Cmd::Playlist(id, false) => vec![Action::PlayPlaylist(id)],
        Cmd::Playlist(id, true) => vec![Action::ShufflePlaylist(id)],
        Cmd::ShuffleArtist(i) if i < r.app.library().artists.len() => {
            vec![Action::ShuffleArtist(i)]
        }
        Cmd::ShuffleArtist(_) => vec![],
        Cmd::Like => vec![Action::ToggleLiked],
        Cmd::SendPlays => {
            r.app.set_opt(cinder_ui::opt::Opt::WifiLb, true);
            save_settings(r);
            vec![]
        }
    };
    r.dirty = true;
    for a in &actions {
        if let Some(code) = carry_action(r, a) {
            return code;
        }
    }
    0
}

/// Phone remote: how many uploads finished since the last call. The shell rescans the library
/// once they stop arriving.
#[no_mangle]
pub extern "C" fn cinder_remote_take_uploaded() -> libc::c_int {
    remote::take_uploaded().min(i32::MAX as u32) as libc::c_int
}

/// Is the player serving the network: Share the drive, Play to this player or the phone remote?
/// While it is, the shell keeps the radio out of power save: asleep, a request to the player
/// waited 4-20 s or timed out (measured 11-05); awake it answered in 0.02-0.12 s.
#[no_mangle]
pub extern "C" fn cinder_wifi_serving() -> libc::c_int {
    (drive::running() || renderer::running() || remote::running() || cast::serving()) as libc::c_int
}

/// Seconds since a Wi-Fi server was last used; 0 while a connection is open or a speaker plays
/// from the player. A switched-on server keeps Wi-Fi awake with the screen dark only until this
/// passes the shell's limit, so an unused phone remote no longer keeps the player from sleeping.
#[no_mangle]
pub extern "C" fn cinder_wifi_quiet_s() -> libc::c_int {
    if drive::busy() || remote::busy() || cast::active() {
        return 0;
    }
    net::quiet_s()
}

/// Settings ▸ Wi-Fi ▸ AirPlay (1/0): the receiver runs while this is on and Wi-Fi is connected.
#[no_mangle]
pub extern "C" fn cinder_wifi_airplay() -> libc::c_int {
    read(|r| r.app.opt(Opt::WifiAirplay)) as libc::c_int
}

/// What the AirPlay receiver is doing, for the switch's second line ("" = the default text).
///
/// # Safety
/// `text` is a NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_airplay_note(text: *const c_char) {
    let text = cstr(text);
    write(|r| r.app.set_airplay_note(&text));
}

/// Internet radio: cinder_radio.txt's text, after CINDER_ACT_RADIO_OPEN (and once at start).
///
/// # Safety
/// `text` is a NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_radio_stations(text: *const c_char) {
    let text = cstr(text);
    write(|r| r.app.set_radio_stations(&text));
}

/// Internet radio: the player's status (`state=`, `station=`, `title=`, `note=` lines).
///
/// # Safety
/// `text` is a NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_radio_status(text: *const c_char) {
    let text = cstr(text);
    renderer::radio_status(&text);
    let failed = media::on_status(&text);
    write(|r| {
        r.app.set_radio_status(&text);
        if let Some(why) = failed {
            r.app.media_fail(&why);
        }
        media_show_now(r);
    });
}

/// Play to this player (the DLNA renderer), polled by the shell once a second: 1 = play the URL
/// now in `buf` (NUL-terminated) as radio station -2, 2 = stop it, 3 = pause it, 4 = go on from the
/// pause (or play the URL in `buf` from the start, when the stream died meanwhile), 0 = nothing.
/// 5 = play the URL in `buf` as station -3: the next song from a media server (`media.rs`); 6 =
/// pause station -3; 7 = go on with it (or play the URL in `buf` as -3, when it died meanwhile).
///
/// # Safety
/// `buf` must be valid for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cinder_renderer_take(buf: *mut c_char, cap: libc::c_int) -> libc::c_int {
    match renderer::take() {
        Some(renderer::Ask::Play(url)) if !buf.is_null() && cap > 0 && url.len() < cap as usize => {
            std::ptr::copy_nonoverlapping(url.as_ptr() as *const c_char, buf, url.len());
            *buf.add(url.len()) = 0;
            1
        }
        Some(renderer::Ask::Stop) => 2,
        Some(renderer::Ask::Pause) => 3,
        Some(renderer::Ask::Resume(url))
            if !buf.is_null() && cap > 0 && url.len() < cap as usize =>
        {
            std::ptr::copy_nonoverlapping(url.as_ptr() as *const c_char, buf, url.len());
            *buf.add(url.len()) = 0;
            4
        }
        Some(_) => 0,
        None => {
            let (code, url) = match media::take() {
                Some(media::Ask::Play(u)) => (5, u),
                Some(media::Ask::Pause) => (6, String::new()),
                Some(media::Ask::Resume(u)) => (7, u),
                None => return 0,
            };
            if buf.is_null() || cap <= 0 || url.len() >= cap as usize {
                return 0;
            }
            std::ptr::copy_nonoverlapping(url.as_ptr() as *const c_char, buf, url.len());
            *buf.add(url.len()) = 0;
            code
        }
    }
}

/// When the renderer may next try to start, after it could not.
pub(crate) static RENDER_RETRY: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// Start the renderer while its switch is on and Wi-Fi is connected; stop it otherwise.
pub(crate) fn renderer_tick(r: &mut Render) {
    let want = r.app.opt(Opt::WifiPlayTo) && r.app.wifi_connected();
    if want && !renderer::running() {
        let mut retry = RENDER_RETRY.lock().unwrap();
        if retry.is_some_and(|t| std::time::Instant::now() < t) {
            return;
        }
        let ip = match cast::own_ip_towards("http://239.255.255.250:1900") {
            Ok(std::net::IpAddr::V4(ip)) => Ok(ip),
            Ok(_) => Err("no IPv4 address".to_string()),
            Err(e) => Err(e),
        };
        let mac = std::fs::read_to_string("/sys/class/net/wlan0/address").unwrap_or_default();
        match ip
            .and_then(|ip| renderer::start(ip, "Walkman (Cinder)", &renderer::uuid_from_mac(&mac)))
        {
            Ok(port) => {
                *retry = None;
                eprintln!("cinder-ffi: renderer: on, port {port}");
            }
            Err(e) => {
                *retry = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
                eprintln!("cinder-ffi: renderer: could not start: {e}");
                r.app.set_play_to_note(&e);
                r.dirty = true;
                return;
            }
        }
    } else if !want && renderer::running() {
        renderer::stop();
        eprintln!("cinder-ffi: renderer: off");
    }
    let note = if renderer::running() {
        renderer::note()
    } else {
        String::new()
    };
    if r.app.opt(Opt::WifiPlayTo) && note != r.app.play_to_note() {
        r.app.set_play_to_note(&note);
        r.dirty = true;
    }
}

/// After CINDER_ACT_RADIO_PLAY: the station's URL into `buf` (NUL-terminated). Returns the
/// station's index, or -1 when there is none waiting or it does not fit.
///
/// # Safety
/// `buf` must be valid for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cinder_take_radio(buf: *mut c_char, cap: libc::c_int) -> libc::c_int {
    let Some((i, url)) = cell()
        .lock()
        .unwrap()
        .as_mut()
        .and_then(|r| r.app.take_radio())
    else {
        return -1;
    };
    if buf.is_null() || cap <= 0 || url.len() >= cap as usize {
        return -1;
    }
    std::ptr::copy_nonoverlapping(url.as_ptr() as *const c_char, buf, url.len());
    *buf.add(url.len()) = 0;
    i.min(i32::MAX as usize) as libc::c_int
}

/// Settings ▸ Wi-Fi ▸ Send plays to ListenBrainz (1/0) and Check for updates (1/0).
#[no_mangle]
pub extern "C" fn cinder_wifi_lb() -> libc::c_int {
    read(|r| r.app.opt(Opt::WifiLb)) as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_wifi_updates() -> libc::c_int {
    read(|r| r.app.opt(Opt::WifiUpdates)) as libc::c_int
}

/// What the last ListenBrainz send and update check said, for their rows. Null leaves one as is.
///
/// # Safety
/// Both are NUL-terminated strings or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_wifi_notes(lb: *const c_char, update: *const c_char) {
    let (lbs, ups) = (
        (!lb.is_null()).then(|| cstr(lb)),
        (!update.is_null()).then(|| cstr(update)),
    );
    if let Some(r) = cell().lock().unwrap().as_mut() {
        if let Some(t) = lbs {
            r.app.set_wifi_lb_note(&t);
        }
        if let Some(t) = ups {
            r.app.set_wifi_update_note(&t);
        }
    }
}

/// Copy `text` into `out` (cap bytes, NUL-terminated, cut on a char boundary).
pub(crate) unsafe fn put_note(text: &str, out: *mut c_char, cap: libc::c_int) {
    if out.is_null() || cap <= 0 {
        return;
    }
    let mut n = text.len().min(cap as usize - 1);
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    std::ptr::copy_nonoverlapping(text.as_ptr() as *const c_char, out, n);
    *out.add(n) = 0;
}

/// Send the `.scrobbler.log`'s new listens to ListenBrainz and/or Last.fm, whichever has its file
/// on the drive (net.rs). BLOCKING (the network): call
/// from the Wi-Fi worker, never the render thread; it takes no lock. `offset_s` is the clock minus
/// UTC (`utc_offset=` from `cinder-wifi status`, 0 if never synced). Returns how many were sent, or
/// -1 with the reason in `note`.
///
/// # Safety
/// `log` is a NUL-terminated path; `note` is valid for `cap` bytes or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_lb_submit(
    log: *const c_char,
    offset_s: i64,
    note: *mut c_char,
    cap: libc::c_int,
) -> libc::c_int {
    let log = cstr(log);
    let have = |p: &str| std::path::Path::new(p).exists();
    // Each service whose file is on the drive; the first error is the one the row shows.
    let mut runs = Vec::new();
    if have(net::LB_TOKEN) {
        runs.push(net::lb_submit(&log, offset_s, cinder_ui::cinder_version!()));
    }
    if have(net::LF_CREDS) {
        runs.push(net::lf_submit(&log, offset_s));
    }
    let result = if runs.is_empty() {
        Err(cinder_ui::i18n::text("No ListenBrainz token or Last.fm session").to_string())
    } else {
        runs.into_iter()
            .try_fold(0, |most, r| r.map(|n| most.max(n)))
    };
    match result {
        Ok(0) => {
            put_note("", note, cap);
            0
        }
        Ok(n) => {
            let t = if n == 1 {
                cinder_ui::i18n::text("Sent 1 song").to_string()
            } else {
                cinder_ui::ui_format!("Sent {} songs", n)
            };
            put_note(&t, note, cap);
            n.min(i32::MAX as usize) as libc::c_int
        }
        Err(e) => {
            put_note(&e, note, cap);
            -1
        }
    }
}

/// Ask GitHub whether a newer Cinder is out (net.rs). BLOCKING, like cinder_lb_submit. 1 = newer
/// (`note` says which), 0 = this is the newest, -1 = could not tell (`note` says why).
///
/// # Safety
/// `note` is valid for `cap` bytes or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_update_check(note: *mut c_char, cap: libc::c_int) -> libc::c_int {
    // /contents/cinder_update_reinstall: offer the newest release even when this is it (a repair,
    // or a test of the install itself).
    let version = if std::path::Path::new("/contents/cinder_update_reinstall").exists() {
        "0.0.0"
    } else {
        cinder_ui::cinder_version!()
    };
    match net::update_check(version) {
        Ok(Some(tag)) => {
            put_note(
                &cinder_ui::ui_format!("Cinder {} is out: install it from the Wi-Fi page", tag),
                note,
                cap,
            );
            write(|r| r.app.set_update_offer(&tag));
            1
        }
        Ok(None) => {
            put_note(
                cinder_ui::i18n::text("This is the newest Cinder"),
                note,
                cap,
            );
            0
        }
        Err(e) => {
            put_note(&e, note, cap);
            -1
        }
    }
}

/// Settings ▸ Wi-Fi ▸ Install Cinder v…: download the release the last check found and put its
/// files on the drive (net.rs `update_stage`). BLOCKING for minutes: the Wi-Fi worker only. 0 =
/// staged, so set Sony's update flag and restart (`cinder-power update`); -1 = stopped, `note` and
/// the strip say why. Progress goes straight to the strip.
///
/// # Safety
/// `note` is valid for `cap` bytes or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_update_stage(note: *mut c_char, cap: libc::c_int) -> libc::c_int {
    let say = |text: &str, stopped: bool| {
        repaint(|r| r.app.set_update_install_note(text, stopped));
    };
    let (tag, battery) = cell()
        .lock()
        .unwrap()
        .as_ref()
        .map(|r| (r.app.update_offer().to_string(), r.np.battery))
        .unwrap_or_default();
    // Sony's updater runs with no Cinder to watch the battery; a cell that dies under it is the
    // one way this can leave the player without a working system.
    let cable = ["usb", "dc", "ac"].iter().any(|n| {
        std::fs::read_to_string(format!("/sys/class/power_supply/{n}/online"))
            .is_ok_and(|s| s.trim() == "1")
    });
    let done = if tag.is_empty() {
        Err(cinder_ui::i18n::text("No update to install").to_string())
    } else if battery < 30 && !cable {
        Err(cinder_ui::i18n::text("Charge to 30% or plug in first").to_string())
    } else {
        net::update_stage(&tag, is_walkman_one(std::path::Path::new("/")), &mut |t| {
            say(t, false)
        })
    };
    match done {
        Ok(()) => {
            let t = cinder_ui::i18n::text("Restarting to update…");
            say(t, false);
            put_note(t, note, cap);
            0
        }
        Err(e) => {
            say(&e, true);
            put_note(&e, note, cap);
            -1
        }
    }
}

/// The staged update could not be started (`cinder-power update` came back): the install strip says
/// why and can be tapped again.
///
/// # Safety
/// `note` is a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_update_failed(note: *const c_char) {
    let t = cstr(note);
    repaint(|r| r.app.set_update_install_note(&t, true));
}

/// Settings ▸ Wi-Fi ▸ Turn on at start (1/0). Read once, after the settings are loaded.
#[no_mangle]
pub extern "C" fn cinder_wifi_autostart() -> libc::c_int {
    read(|r| r.app.opt(Opt::WifiAutostart)) as libc::c_int
}

/// Settings ▸ Wi-Fi ▸ Set the clock (1/0): run `cinder-wifi timesync` after a successful `on`.
#[no_mangle]
pub extern "C" fn cinder_wifi_clock() -> libc::c_int {
    read(|r| r.app.opt(Opt::WifiClock)) as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_set_clock_epoch(epoch: i64) {
    write(|r| r.app.set_clock_epoch(epoch));
}

/// The UTC epoch the clock editor wants written. Read after a CINDER_ACT_CLOCK_SET action and pass
/// it to the setuid `cinder-clock` helper, which sets BOTH the system clock and the RTC.
///
/// Always inside the range the helper accepts (2001-01-01 .. 2038-01-01) — the editor clamps to the
/// same bound the helper enforces, so the two cannot disagree. The upper bound is NOT arbitrary:
/// `time_t` is 32-bit here and the signed wrap at 2038-01-19 turns a future date into 1901.
#[no_mangle]
pub extern "C" fn cinder_get_clock_epoch() -> i64 {
    read(|r| r.app.clock_epoch_pending())
}
