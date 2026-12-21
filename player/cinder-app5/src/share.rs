//! Share the drive: the player's storage as a WebDAV share a computer maps as a drive letter, or
//! Flint syncs to over Wi-Fi (the server is `cinder_core::drive`, shared with v0.4).
//!
//! Under Wi-Fi ▸ Options, off on a fresh install and kept across restarts like the phone remote.
//! It serves while the switch is on and Wi-Fi is joined; [`sync`] brings the server in line after
//! every change of either. The address carries a saved code (v0.4's `wifi_drive_code`, so a
//! computer's mapping survives a switch between the two apps).
//!
//! USB storage and uploads: the server obeys the flag `remote::usb_storage` sets (see
//! `usb::hold`), so it refuses requests, and cuts any upload still running, while a computer has
//! the drives. Finished writes feed `remote::note_uploaded`, the one rescan.
use crate::{settings, wifi};
use cinder_core::drive;
use cinder_ui::{
    i18n::text,
    opt::Opt,
    set5::{Glyph, Kind, Row},
};
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const KEY: &str = Opt::WifiDrive.key();
/// v0.4's key for the code in the address.
const CODE_KEY: &str = "wifi_drive_code";
/// The player's own drive, and the SD card shared beside it (refused while none is in).
const DRIVE: &str = "/contents";
const CARD: &str = "/contents_ext";

enum Phase {
    Idle,
    Up {
        port: u16,
        code: String,
    },
    /// Why it did not start. The switch must go off and on, or Wi-Fi be rejoined, to try again.
    Failed(String),
}

struct Status {
    /// The address this was last settled for: `None` = off or not joined.
    ip: Option<Ipv4Addr>,
    phase: Phase,
}

static STATUS: Mutex<Status> = Mutex::new(Status {
    ip: None,
    phase: Phase::Idle,
});
/// One thread brings the server in line at a time.
static WORKING: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    settings::flag(KEY, false)
}

/// The address the share should be on now: ours while the switch is on and Wi-Fi is joined.
fn wanted() -> Option<Ipv4Addr> {
    wifi::phone_ip().filter(|_| enabled())
}

/// Start or stop the share to match the switch and Wi-Fi. Cheap when nothing changed, so the
/// Wi-Fi status can call it every time it arrives; the work (a socket, the code's first write)
/// runs off the caller's thread.
pub fn sync() {
    if STATUS.lock().unwrap().ip == wanted() || WORKING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        // Re-read the wish after each pass: the switch may have moved while it started.
        loop {
            let ip = wanted();
            if STATUS.lock().unwrap().ip == ip {
                break;
            }
            apply(ip);
        }
        WORKING.store(false, Ordering::SeqCst);
        // Between the last look and the flag going down another change could have arrived.
        if STATUS.lock().unwrap().ip != wanted() {
            sync();
        }
    });
}

fn apply(ip: Option<Ipv4Addr>) {
    let phase = match ip {
        None => {
            drive::stop();
            Phase::Idle
        }
        Some(_) => start(),
    };
    *STATUS.lock().unwrap() = Status { ip, phase };
    wifi::touch();
}

fn start() -> Phase {
    let Some(code) = code() else {
        return Phase::Failed(text("Could not share").to_string());
    };
    match drive::start(Path::new(DRIVE), Some(Path::new(CARD)), &code, true) {
        Ok(port) => Phase::Up { port, code },
        Err(why) => {
            eprintln!("cinder-app5: drive: could not share: {why}");
            Phase::Failed(why)
        }
    }
}

/// The saved code, made and saved the first time.
fn code() -> Option<String> {
    if let Some(code) = settings::get(CODE_KEY).filter(|c| !c.is_empty()) {
        return Some(code);
    }
    let code = drive::new_code()?;
    if let Some(save) = settings::set(CODE_KEY, &code) {
        save.write();
    }
    Some(code)
}

/// The switch and, while it is on, the addresses to type into the computer.
pub fn rows() -> Vec<(Row, wifi::Do)> {
    let row = |label: &str, sub: &str, kind| Row {
        label: label.into(),
        sub: sub.into(),
        kind,
    };
    let on = enabled();
    let mut out = vec![(
        row(
            text("Share the drive"),
            text("Map it on a computer, or sync with Flint"),
            Kind::Toggle(on),
        ),
        wifi::Do::Share,
    )];
    if !on {
        return out;
    }
    let status = STATUS.lock().unwrap();
    let ip = wifi::phone_ip();
    let shown = match (&status.phase, ip) {
        (Phase::Up { port, code }, Some(ip)) if status.ip == Some(ip) => {
            // The card's address is the drive's with "-sd": a second drive letter on the computer.
            let at = format!("http://{ip}:{port}/{code}");
            let card = cinder_ui::ui_format!("SD card: {}", format!("{at}-sd"));
            row(&at, &card, Kind::Hero(Glyph::Wifi))
        }
        (_, None) => row(text("Join a Wi-Fi network first"), "", Kind::Note),
        (Phase::Failed(why), _) => row(why, "", Kind::Note),
        _ => row(text("Starting…"), "", Kind::Note),
    };
    out.push((shown, wifi::Do::Nothing));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let from = Instant::now();
        while !done() {
            assert!(from.elapsed() < Duration::from_secs(5), "timed out: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn link(joined: bool) {
        let st = if joined {
            c"state=connected\nssid=6162\nip=127.0.0.1\n"
        } else {
            c"state=off\n"
        };
        unsafe { wifi::cinder_set_wifi_status(st.as_ptr(), c"".as_ptr()) }
    }

    /// Wi-Fi ▸ Options, which shows [`rows`]: it once locked the Wi-Fi state twice and hung (12-21).
    fn page() -> Vec<Row> {
        wifi::rows(wifi::Page::Options, None).0
    }

    fn serving() -> bool {
        crate::cinder_wifi_serving() == 1
    }

    #[test]
    fn the_switch_is_kept_across_restarts() {
        let _turn = settings::fresh();
        let dir = std::env::temp_dir().join(format!("cinder-app5-share-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings");
        let path = std::ffi::CString::new(file.to_str().unwrap()).unwrap();
        unsafe { settings::cinder_settings_load(path.as_ptr()) };
        assert!(!enabled(), "off on a fresh install");
        wifi::choose(wifi::Do::Share).save.unwrap().write();
        assert!(enabled());
        // A restart: what the player held is gone and the file is read again.
        settings::remember(KEY, "0");
        assert!(!enabled());
        unsafe { settings::cinder_settings_load(path.as_ptr()) };
        assert!(enabled(), "still on after a restart");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn serves_while_on_and_joined_and_stops_otherwise() {
        let _turn = settings::fresh();
        wifi::reset();
        wifi::cinder_set_wifi_installed(1);
        link(true);
        sync();
        assert!(!serving(), "off until the switch is on");

        wifi::choose(wifi::Do::Share);
        until("the share to start", drive::running);
        assert!(serving(), "counted as serving, so Wi-Fi stays awake");
        assert!(
            page()
                .iter()
                .any(|r| r.label.starts_with("http://127.0.0.1:")),
            "the address is shown"
        );
        let code = settings::get(CODE_KEY).unwrap();
        assert_eq!(code.len(), 8, "a code is made and saved");

        link(false);
        until("the share to stop", || !drive::running());
        assert!(page()
            .iter()
            .any(|r| r.label == "Join a Wi-Fi network first"));

        link(true);
        until("the share to return", drive::running);
        assert_eq!(
            settings::get(CODE_KEY).unwrap(),
            code,
            "the same address again"
        );

        wifi::choose(wifi::Do::Share);
        until("the switch to stop it", || !drive::running());
        assert!(!serving());
        wifi::reset();
    }
}
