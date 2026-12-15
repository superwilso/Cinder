//! Starting and following playback: play_index, live now-playing, pending plays, network ticks.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// Load the tape the playing folder's `cassette.txt` names, else the chosen one, unless it is the
/// one already loaded. ponytail: a tape and its reel are decoded again on every change of tape
/// (about a second for 57 JPEG frames); a cache of the last two if albums alternate.
pub(crate) fn tape_follow(r: &mut Render, audio_path: Option<&str>) {
    let (folder_tape, folder_reel) = audio_path
        .and_then(tape_load::folder_choice)
        .unwrap_or((None, None));
    let names = tape_load::names_in(&tape_load::ROOTS);
    let want = folder_tape
        .or_else(|| names.iter().find(|n| **n == r.tape_pref).cloned())
        .or_else(|| names.first().cloned());
    let Some(want) = want else {
        r.tape = None;
        r.app.set_tape_loaded(false);
        return;
    };
    let same_reel = |t: &cinder_ui::tape::Tape| {
        folder_reel.is_none() || t.config.reel == *folder_reel.as_ref().unwrap()
    };
    if r.tape
        .as_ref()
        .is_some_and(|t| t.name == want && same_reel(t))
    {
        return;
    }
    r.tape = tape_load::load(&tape_load::ROOTS, &want, folder_reel.as_deref());
    if let (Some(t), Some(reel)) = (r.tape.as_mut(), folder_reel) {
        t.config.reel = reel;
    }
    r.app.set_tape_loaded(r.tape.is_some());
    r.dirty = true;
}

/// Play a library track in its album context (URIs in play order + start index), so the shell can
/// hand PlayerService a real sequence. No DB / no match -> no action.
pub(crate) fn play_index(r: &mut Render, object_id: i64) -> Option<libc::c_int> {
    let ctx =
        r.db.as_ref()
            .and_then(|db| db.album_context(object_id).ok().flatten());
    match ctx {
        Some((tracks, idx)) if !tracks.is_empty() => {
            // Tapping a track plays its ALBUM, from that track, in album order.
            // See `play_in_order`.
            play_in_order(r);
            set_pending(r, tracks, idx);
            Some(8)
        }
        _ => {
            eprintln!("cinder-ffi: PlayIndex({object_id}): no DB context — ignored");
            None
        }
    }
}

/// Now Playing goes back to the library's song, paused, after something else had it.
pub(crate) fn show_library_np(r: &mut Render) {
    r.np.playing = false;
    if let Some(t) = r.last_track.clone() {
        apply_track(&mut r.np, &t);
        r.art_key = None;
        show_cover(r, t.object_id);
    }
    r.dirty = true;
}

/// Now Playing while a live source has the sound (internet radio, a DLNA controller's link,
/// AirPlay, FM, the Bluetooth receiver, the USB DAC): its two lines, a gradient cover and the time
/// since it started. `kind` 0 = the library again.
pub(crate) fn live_np(r: &mut Render, kind: u8, playing: bool) {
    if kind == 0 {
        if r.live.take().is_some() {
            show_library_np(r);
        }
        return;
    }
    if r.live.map(|l| l.0) != Some(kind) {
        r.live = Some((kind, std::time::Instant::now()));
        r.np.liked = false;
        r.np.codec.clear();
        r.np.badge.clear();
        r.art_full = None;
        r.art_thumb = None;
        bake_gradient_art(r);
        // Not a library song: no library cover may claim the slot.
        r.art_key = Some(-1);
    }
    // An AirPlay sender's cover, when it sends one (after the switch above, which clears the art).
    if kind == cinder_ui::live::AIRPLAY {
        match airplay::take_art() {
            Some(Some(img)) => {
                r.art_full = Some(img.scaled_to(480, 480));
                r.art_thumb = Some(img.scaled_to(92, 92));
            }
            Some(None) => {
                r.art_full = None;
                r.art_thumb = None;
                bake_gradient_art(r);
            }
            None => {}
        }
    }
    let (title, sub) = r.app.live_lines(kind, &renderer::title());
    r.np.title = title;
    r.np.artist = sub;
    r.np.playing = playing;
    // An AirPlay sender that says where its song is gets a real bar and countdown.
    if kind == cinder_ui::live::AIRPLAY {
        if let Some((pos, dur)) = airplay::progress(playing) {
            if dur > 0 {
                set_progress(&mut r.np, pos, dur);
            } else {
                r.np.elapsed = fmt_time(pos.max(0));
                r.np.remaining.clear();
                r.np.progress = 0.0;
            }
            r.dirty = true;
            return;
        }
    }
    // Time since it started; there is no end, so no bar and no countdown (set_progress would clamp
    // the time to a zero duration).
    let since = r
        .live
        .map(|l| l.1.elapsed().as_millis() as i64)
        .unwrap_or(0);
    r.np.elapsed = fmt_time(since);
    r.np.remaining.clear();
    r.np.progress = 0.0;
    r.dirty = true;
}

/// How long the song on Now Playing is, for a drag on its bar: the speaker's during a cast.
pub(crate) fn seek_length(r: &Render) -> i64 {
    // A live source (radio, AirPlay, FM, …) cannot be moved from here: its bar shows the time
    // only. Without this a drag seeked the paused library song underneath (11-23, AirPlay).
    if r.live.is_some() {
        0
    } else if casting(r) {
        cast::status().dur_ms
    } else {
        r.cur_duration_ms
    }
}

/// Share the drive while its switch is on and Wi-Fi is connected; stop it otherwise.
pub(crate) fn drive_tick(r: &mut Render) {
    let want = r.app.wifi_drive() && r.app.wifi_connected();
    if want && !drive::running() {
        if r.app.drive_code().is_empty() {
            // None: the next frame asks again.
            let Some(code) = drive::new_code() else {
                return;
            };
            r.app.set_drive_code(&code);
            save_settings(r);
        }
        let ip = cast::own_ip_towards("http://239.255.255.250:1900");
        let code = r.app.drive_code().to_string();
        let note = match ip.and_then(|ip| {
            // The card is offered whenever the share runs; while none is in, its address is
            // refused (not mounted), exactly as the drive is during USB storage mode.
            let sd = std::path::Path::new("/contents_ext");
            drive::start(std::path::Path::new("/contents"), Some(sd), &code, true).map(|p| (ip, p))
        }) {
            Ok((ip, port)) => {
                eprintln!("cinder-ffi: drive: shared on port {port} (SD card at /{code}-sd)");
                format!("http://{ip}:{port}/{code}(-sd)")
            }
            Err(e) => {
                eprintln!("cinder-ffi: drive: could not share: {e}");
                e
            }
        };
        r.app.set_drive_note(&note);
        r.dirty = true;
    } else if !want && drive::running() {
        drive::stop();
        eprintln!("cinder-ffi: drive: stopped");
        r.app.set_drive_note("");
        r.dirty = true;
    }
}

/// Play the headphone EQ profile `stem` ("" = none) and show its name on the Advanced row.
pub(crate) fn hpeq_play(r: &mut Render, stem: &str) -> Result<(), String> {
    let res = mono_flags::hpeq_play(r.hpeq_dir.as_deref(), stem);
    let label = res.as_ref().map_or("", |_| cinder_ui::hp_eq::label(stem));
    r.app.set_hp_eq(label);
    r.dirty = true;
    res
}

/// Sound ▸ Advanced ▸ ReplayGain: gains as Q24 multipliers in two files libcinder_mono.so and the
/// shell share. `/tmp/cinder_rg` is the song playing, which the library applies on the jack and on
/// Bluetooth; `/tmp/cinder_rg_next` is the song after it, which the shell renames over the first
/// the moment Sony's player moves on (`on_sequence` in main.cpp). That signal comes about a second
/// before the song is reported here, as its first samples pass the library; waiting for the report
/// played the start of every song at the last one's level (measured 0.85 s, 2026-11-14).
///
/// No file = unchanged (off, or no song). Called on every track change, when the shell starts a
/// song, and once a second; the tags are read only when a song or the mode changed.
pub(crate) fn replaygain_flag(r: &mut Render) {
    const FILES: [&str; 2] = ["/tmp/cinder_rg", "/tmp/cinder_rg_next"];
    static LAST: Mutex<[Option<(String, usize)>; 2]> = Mutex::new([None, None]);
    let mode = r.app.replaygain_mode();
    let reported = r.last_track.as_ref().map_or("", |t| t.filename.as_str());
    // The started song stands in only until Sony reports it (or 3 s, if it never does).
    if r.rg_started
        .as_ref()
        .is_some_and(|(p, at)| p == reported || at.elapsed().as_secs() >= 3)
    {
        r.rg_started = None;
    }
    let started = r.rg_started.as_ref().map(|(p, _)| p.as_str());
    let (cur, next) = rg_songs(reported, started, &r.pending_play);
    let mut last = LAST.lock().unwrap();
    for (slot, path) in [cur, next].into_iter().enumerate() {
        if last[slot]
            .as_ref()
            .is_some_and(|(p, m)| p == path && *m == mode)
        {
            continue;
        }
        last[slot] = Some((path.to_string(), mode));
        // An untagged song is written as unity, so the rename still replaces the last song's gain.
        let q = (mode != 0 && !path.is_empty())
            .then(|| lyrics::replaygain(path).q24(mode == 2).unwrap_or(1 << 24));
        match mono_flags::tmp_flag(
            FILES[slot],
            q.map(|q| format!("{q}\n")).as_deref().map(str::as_bytes),
        ) {
            Ok(()) => eprintln!(
                "cinder-ffi: replaygain {} {}",
                ["now", "next"][slot],
                q.map_or("off".into(), |q| format!(
                    "{:.2} dB",
                    20.0 * (q as f32 / 16_777_216.0).log10()
                ))
            ),
            Err(e) => eprintln!("cinder-ffi: replaygain flag: {e}"),
        }
    }
}

/// The songs ReplayGain's two files are for: the one playing, and the one after it in the
/// sequence Sony's player holds. `started`: a song the shell has just started, which counts as
/// playing until Sony reports it.
/// ponytail: the first copy of a song that is in the list twice; the report corrects it.
pub(crate) fn rg_songs<'a>(
    reported: &'a str,
    started: Option<&'a str>,
    seq: &'a [String],
) -> (&'a str, &'a str) {
    let cur = started.unwrap_or(reported);
    let next = seq
        .iter()
        .position(|u| u == cur)
        .and_then(|i| seq.get(i + 1))
        .map_or("", String::as_str);
    (cur, next)
}

/// The shell has just handed Sony's player a sequence starting at `uri`: its gain goes in now,
/// ahead of its first samples, not a second later when the song is reported.
#[no_mangle]
pub extern "C" fn cinder_replaygain_started(uri: *const c_char) {
    if uri.is_null() {
        return;
    }
    // SAFETY: the shell passes a NUL-terminated string it owns for the call.
    let uri = unsafe { CStr::from_ptr(uri) }
        .to_string_lossy()
        .into_owned();
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.rg_started = Some((uri, std::time::Instant::now()));
        replaygain_flag(r);
    }
}

/// `cinder.local` answers while the phone remote or the drive share is serving.
pub(crate) fn mdns_tick(r: &mut Render) {
    let want = (remote::running() || drive::running()) && r.app.wifi_connected();
    if want && !mdns::running() && !MDNS_GAVE_UP.load(std::sync::atomic::Ordering::Relaxed) {
        let ip = match cast::own_ip_towards("http://239.255.255.250:1900") {
            Ok(std::net::IpAddr::V4(ip)) => ip,
            _ => return,
        };
        match mdns::start(ip) {
            Ok(()) => eprintln!("cinder-ffi: mdns: {} -> {ip}", mdns::NAME),
            Err(e) => {
                // Once a boot: a port nobody shares stays unshared.
                eprintln!("cinder-ffi: mdns: could not answer for {}: {e}", mdns::NAME);
                MDNS_GAVE_UP.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
    } else if !want && mdns::running() {
        mdns::stop();
    }
}

pub(crate) static MDNS_GAVE_UP: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// What Wi-Fi's features bring, once a tick.
pub(crate) fn net_tick(r: &mut Render) {
    renderer_tick(r);
    drive_tick(r);
    mdns_tick(r);
    if let Some(found) = RADIO_FOUND.lock().unwrap().take() {
        match found {
            Ok(v) => r.app.set_radio_found(v, String::new()),
            Err(e) => r.app.set_radio_found(Vec::new(), e),
        }
        r.dirty = true;
    }
    media_tick(r);
    speakers_tick(r);
}

// Internet radio ▸ FIND: radio-browser.info, searched off the render thread; a result tapped is
// added to the end of cinder_radio.txt (unless its stream is there already) and played.
pub(crate) static RADIO_FOUND: Mutex<Option<Result<Vec<cinder_ui::netradio::Found>, String>>> =
    Mutex::new(None);

pub(crate) fn radio_find(query: String) {
    let spawned = std::thread::Builder::new()
        .name("cinder-radio-find".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let r = net::radio_search(&query, cinder_ui::cinder_version!());
            match &r {
                Ok(v) => eprintln!("cinder-ffi: radio find: {query:?} -> {} stations", v.len()),
                Err(e) => eprintln!("cinder-ffi: radio find: {query:?} -> {e}"),
            }
            *RADIO_FOUND.lock().unwrap() = Some(r);
        });
    if spawned.is_err() {
        *RADIO_FOUND.lock().unwrap() = Some(Err("could not start the search".into()));
    }
}

/// Add search result `i` to the station file and play it (the shell's RadioPlay takes it).
pub(crate) fn radio_add(r: &mut Render, i: usize) -> Option<libc::c_int> {
    let found = r.app.radio_found(i)?.clone();
    let file = cinder_ui::netradio::FILE;
    let text = match net::keep_station(std::path::Path::new(file), &found.name, &found.url) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("cinder-ffi: radio find: cannot keep it in {file}: {e}");
            r.app
                .notify(cinder_ui::i18n::text("Could not save the station"));
            return None;
        }
    };
    r.app.set_radio_stations(&text);
    let idx = cinder_ui::netradio::parse_stations(&text)
        .iter()
        .position(|s| s.url == found.url)?;
    r.app.play_radio_station(idx);
    r.dirty = true;
    Some(71) // CINDER_ACT_RADIO_PLAY, as `Action::RadioPlay` carries it
}

/// Copy pending-play URI `i` (0-based) into `buf` (NUL-terminated). Returns the FULL byte length
/// of the URI — snprintf semantics — so a return >= `cap` means the value was TRUNCATED and the
/// caller must not use it. Returns -1 for a bad index/args.
///
/// The full length matters: a truncated path still looks like a perfectly good path, and handing
/// one to PlayerService queues a file that doesn't exist. Silently playing the wrong thing is worse
/// than skipping the track.
#[no_mangle]
pub extern "C" fn cinder_pending_play_uri(
    i: libc::c_int,
    buf: *mut c_char,
    cap: libc::c_int,
) -> libc::c_int {
    if buf.is_null() || cap <= 0 {
        return -1;
    }
    let guard = cell().lock().unwrap();
    let Some(r) = guard.as_ref() else { return -1 };
    let Some(uri) = r.pending_play.get(i as usize) else {
        return -1;
    };
    unsafe { copy_str_into(uri, buf, cap) }
}

/// Copy `s` into a C buffer, NUL-terminated, and return `s`'s FULL length (snprintf semantics):
/// a result >= `cap` means the value was truncated. Split out from the FFI wrapper so the length
/// contract — the part that had the bug — is unit-testable without a live renderer.
///
/// # Safety
/// `buf` must be valid for `cap` bytes and `cap` must be > 0.
pub(crate) unsafe fn copy_str_into(s: &str, buf: *mut c_char, cap: libc::c_int) -> libc::c_int {
    let n = s.len().min(cap as usize - 1);
    std::ptr::copy_nonoverlapping(s.as_ptr(), buf.cast(), n);
    *buf.add(n) = 0;
    s.len() as libc::c_int
}

/// 1 if PlayerService cannot decode this URI and it must be left out of the sequence, else 0.
/// Today that means a FLAC wider than 24 bits (see `Db::undecodable_paths`). A null or non-UTF-8
/// URI answers 0: this only ever holds a track back, it never invents a reason to.
#[no_mangle]
pub extern "C" fn cinder_uri_undecodable(uri: *const c_char) -> libc::c_int {
    if uri.is_null() {
        return 0;
    }
    let Ok(u) = unsafe { std::ffi::CStr::from_ptr(uri) }.to_str() else {
        return 0;
    };
    read(|r| r.undecodable.contains(u) as libc::c_int)
}

/// The start index within the pending-play list (the track the user actually tapped).
#[no_mangle]
pub extern "C" fn cinder_pending_play_start() -> libc::c_int {
    read(|r| r.pending_play_start as libc::c_int)
}
