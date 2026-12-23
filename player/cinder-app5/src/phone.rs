//! Paired phone remote. The shell pumps keys even with the display asleep.
//! Socket work and phone storage stay on the backend. The renderer reads a short status.
use crate::{backend::Cmd, settings, wifi};
use cinder_core::remote;
mod library;
mod page;
use cinder_ui::{
    i18n::text,
    opt::Opt,
    set5::{Glyph, Kind, Row},
};
use page::page;
use std::sync::Mutex;

pub const KEY: &str = Opt::WifiRemote.key();

#[derive(Default, Clone)]
struct Status {
    address: Option<std::net::SocketAddrV4>,
    code: String,
    failed: bool,
}
static STATUS: Mutex<Option<Status>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Sync,
    Disconnect,
    NewCode,
    Forget,
}

pub fn enabled() -> bool {
    settings::flag(KEY, false)
}

pub fn run(action: Action) {
    if action == Action::Forget {
        remote::stop();
        remote::forget_phones();
    }
    let mut status = STATUS.lock().unwrap().clone().unwrap_or_default();
    let ip = wifi::phone_ip().filter(|_| enabled() && action != Action::Disconnect);
    if ip != status.address.map(|a| *a.ip()) || ip.is_none() {
        remote::stop();
        status = Status::default();
    }
    if let Some(ip) = ip {
        if !remote::running() {
            let started = remote::new_code().and_then(|code| {
                let port =
                    remote::start_with(&code, page, remote::Api::Library(ip, library::API)).ok()?;
                Some((code, port))
            });
            status.failed = started.is_none();
            if let Some((code, port)) = started {
                status.address = Some(std::net::SocketAddrV4::new(ip, port));
                status.code = code;
            }
        } else if matches!(action, Action::NewCode | Action::Forget) {
            if let Some(code) = remote::rotate_code() {
                status.code = code;
            }
        }
    }
    remote::phone_count();
    *STATUS.lock().unwrap() = Some(status);
    wifi::touch();
}

/// Poll the desired endpoint only on changes. A new pairing also needs a repaint.
/// Re-read the desired state on the worker in case the switch changed during a scan.
#[no_mangle]
pub extern "C" fn cinder_remote_take_button() -> libc::c_int {
    #[derive(Default)]
    struct Watch {
        revision: (u64, u64),
        address: Option<std::net::Ipv4Addr>,
        phones: usize,
    }
    static WATCH: Mutex<Option<Watch>> = Mutex::new(None);
    let mut guard = WATCH.lock().unwrap();
    let old = guard.get_or_insert_with(Watch::default);
    let revision = (wifi::rev(), settings::rev());
    if revision != old.revision {
        old.revision = revision;
        let address = wifi::phone_ip().filter(|_| enabled());
        if old.address != address {
            // Never release a pending key from the previous network while the
            // backend is still catching up with a rapid disconnect/rejoin.
            if old.address.is_some() && remote::running() {
                remote::stop();
            }
            old.address = address;
            let action = if address.is_some() {
                Action::Sync
            } else {
                Action::Disconnect
            };
            crate::backend().send(Cmd::Phone(action));
        }
    }
    if old.address.is_none() || !remote::running() {
        return 0;
    }
    let count = remote::phone_count();
    if count != old.phones {
        old.phones = count;
        wifi::touch();
    }
    remote::take_button().unwrap_or(0)
}

/// Called after the transport keys even while the panel is asleep.
#[no_mangle]
pub extern "C" fn cinder_remote_take_action() -> libc::c_int {
    // Ahead of the checks below: the account is linked, whatever the remote or the network has done
    // since. Linking is all that queues a command for this page.
    if remote::take_cmd() == Some(remote::Cmd::SendPlays) {
        let out = wifi::set_send_plays(true);
        if let Some(save) = out.save {
            crate::backend().send(Cmd::Save(save));
        }
        return out.act;
    }
    if !remote::running() {
        return 0;
    }
    let Some(action) = remote::take_library_action() else {
        return 0;
    };
    if !enabled() || wifi::phone_ip().is_none() {
        return 0;
    }
    crate::with_ui(|u| library::apply(u, &crate::backend().snapshot(), action))
}

pub fn rows(asking: bool) -> (Vec<Row>, Vec<wifi::Do>) {
    use wifi::Do;
    let mut out = Vec::new();
    let mut put = |label: &str, sub: &str, kind, action| {
        out.push((
            Row {
                label: label.into(),
                sub: sub.into(),
                kind,
            },
            action,
        ))
    };
    let on = enabled();
    put(
        text("Phone remote"),
        text("Control playback from a phone"),
        Kind::Toggle(on),
        Do::Phone,
    );
    let joined = wifi::phone_ip().is_some();
    let status = STATUS.lock().unwrap();
    if on {
        match status.as_ref() {
            Some(s) if joined && remote::running() && s.address.is_some() => {
                put(
                    &s.address.unwrap().to_string(),
                    text("Open on this Wi-Fi"),
                    Kind::Hero(Glyph::Phone),
                    Do::Nothing,
                );
                put(
                    &s.code,
                    text("Pairing code"),
                    Kind::Card(Glyph::Lock, text("New code").into(), false),
                    Do::PhoneCode,
                );
            }
            s => {
                let note = if !joined {
                    text("Join a Wi-Fi network first")
                } else if s.is_some_and(|s| s.failed) {
                    text("Turn the remote off and on to retry")
                } else {
                    text("Starting…")
                };
                put(note, "", Kind::Note, Do::Nothing);
            }
        }
    }
    if status.is_some() && remote::phone_count() > 0 {
        let sub = cinder_ui::ui_format!("Paired phones: {}", remote::phone_count());
        put(
            if asking {
                text("Tap again to forget phones")
            } else {
                text("Forget phones")
            },
            &sub,
            Kind::Act(asking),
            Do::ForgetPhones,
        );
    }
    if on {
        put(
            text("Use only on a trusted Wi-Fi network."),
            "",
            Kind::Note,
            Do::Nothing,
        );
    }
    out.into_iter().unzip()
}

#[cfg(test)]
mod tests {
    mod accounts;
    use super::*;
    use std::{
        io::{Read, Write},
        net::{SocketAddrV4, TcpStream},
        time::{Duration, Instant},
    };

    fn until(condition: impl Fn() -> bool) {
        let start = Instant::now();
        while !condition() {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "timed out waiting for the backend"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn delete_free_take() -> i32 {
        crate::delete::cinder_remote_take_uploaded()
    }
    fn address() -> SocketAddrV4 {
        STATUS.lock().unwrap().as_ref().unwrap().address.unwrap()
    }
    fn code() -> String {
        STATUS
            .lock()
            .unwrap()
            .as_ref()
            .map_or_else(String::new, |s| s.code.clone())
    }
    fn ask(request: &str) -> String {
        let mut stream = TcpStream::connect(address()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    #[test]
    fn offline_pair_controls_reconnect_and_forget() {
        let _turn = settings::fresh();
        crate::usb::hold(false); // another test may have left the storage screen up
        let dir = std::env::temp_dir().join(format!("cinder-app5-phone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("CINDER_REMOTE_PHONES", dir.join("phones"));
        wifi::reset();
        wifi::cinder_set_wifi_installed(1);
        let link = |joined: bool| {
            let st = if joined {
                c"state=connected\nssid=6162\nip=127.0.0.1\n"
            } else {
                c"state=off\n"
            };
            unsafe { wifi::cinder_set_wifi_status(st.as_ptr(), c"".as_ptr()) }
            assert_eq!(cinder_remote_take_button(), 0);
        };
        link(true);
        assert!(!enabled() && !remote::running());
        link(false);
        wifi::choose(wifi::Do::Phone);
        assert!(enabled());
        unsafe {
            wifi::cinder_set_wifi_status(c"state=connected\nip=0.0.0.0\n".as_ptr(), c"".as_ptr())
        }
        assert_eq!(wifi::phone_ip(), None);
        assert!(rows(false)
            .0
            .iter()
            .any(|r| r.label == "Join a Wi-Fi network first"));
        link(true);
        until(|| code().len() == 6);
        assert_eq!(crate::cinder_wifi_serving(), 1);
        let first = code();
        assert!(rows(false).0.iter().any(|r| r.label == first));
        assert!(ask("GET / HTTP/1.1\r\n\r\n").contains("Enter the code"));
        let login = ask(&format!(
            "POST /login HTTP/1.1\r\nContent-Length: 11\r\n\r\ncode={first}"
        ));
        let cookie = login
            .lines()
            .find_map(|s| s.strip_prefix("Set-Cookie: "))
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        let request = |method: &str, path: &str| {
            ask(&format!(
                "{method} {path} HTTP/1.1\r\nCookie: {cookie}\r\nX-Cinder: 1\r\n\r\n"
            ))
        };
        assert!(ask("GET /api/songs HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 403"));
        assert!(ask(&format!(
            "POST /api/play?id=1 HTTP/1.1\r\nCookie: {cookie}\r\n\r\n"
        ))
        .starts_with("HTTP/1.1 403"));
        let html = request("GET", "/");
        assert!(html.contains("id=\"play\"") && !html.contains("{{"));
        assert!(request("GET", "/api/now").contains("\"playing\":"));
        assert!(request("GET", "/api/albums").starts_with("HTTP/1.1 200"));
        assert!(request("GET", "/api/accounts").starts_with("HTTP/1.1 200"));
        assert!(request("POST", "/api/lastfm/start").starts_with("HTTP/1.1 400"));
        assert!(request("POST", "/api/like").starts_with("HTTP/1.1 409"));
        // Uploads: whole, broken off, refused, and stopped by USB storage.
        let up = dir.join("Uploads");
        std::env::set_var("CINDER_UPLOAD_DIR", &up);
        let put = |name: &str, claim: usize, body: &[u8], cookie: &str| {
            let mut stream = TcpStream::connect(address()).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let head = format!(
                "PUT /api/upload/{name} HTTP/1.1\r\nCookie: {cookie}\r\nX-Cinder: 1\r\nContent-Length: {claim}\r\n\r\n"
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
            stream.shutdown(std::net::Shutdown::Write).unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).unwrap();
            answer
        };
        let listed = || {
            std::fs::read_dir(&up)
                .map(|d| d.flatten().count())
                .unwrap_or(0)
        };
        assert!(put("a.flac", 4, b"fLaC", "cinder=0").starts_with("HTTP/1.1 403"));
        assert!(put("a.sh", 4, b"fLaC", cookie).starts_with("HTTP/1.1 400"));
        assert!(put("..%2Fa.flac", 4, b"fLaC", cookie).starts_with("HTTP/1.1 400"));
        assert!(
            put("a.flac", 10, b"fLaC", cookie).starts_with("HTTP/1.1 400"),
            "cut short"
        );
        assert_eq!(
            listed(),
            0,
            "a broken upload leaves nothing, not even a part file"
        );
        assert_eq!(delete_free_take(), 0);
        assert!(put("a.flac", 4, b"fLaC", cookie).starts_with("HTTP/1.1 201"));
        assert!(put("b.flac", 4, b"fLaC", cookie).starts_with("HTTP/1.1 201"));
        assert_eq!(std::fs::read(up.join("a.flac")).unwrap(), b"fLaC");
        // Two uploads and a delete reach the shell as one count, so it rescans once.
        crate::delete::note(1);
        assert_eq!(delete_free_take(), 3);
        assert_eq!(delete_free_take(), 0);
        // A computer takes the drive in the middle of an upload.
        let mut slow = TcpStream::connect(address()).unwrap();
        slow.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        slow.write_all(
            format!("PUT /api/upload/c.flac HTTP/1.1\r\nCookie: {cookie}\r\nX-Cinder: 1\r\nContent-Length: 100\r\n\r\nfLaC").as_bytes(),
        )
        .unwrap();
        until(|| up.join(".upload.part").exists());
        crate::usb::hold(true);
        let mut answer = String::new();
        slow.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 423"), "{answer}");
        assert!(!up.join(".upload.part").exists() && !up.join("c.flac").exists());
        // And while it holds the drive a new upload is refused outright.
        assert!(put("d.flac", 4, b"fLaC", cookie).starts_with("HTTP/1.1 423"));
        assert!(
            request("GET", "/api/now").starts_with("HTTP/1.1 200"),
            "playback page works"
        );
        crate::usb::hold(false);
        assert!(put("d.flac", 4, b"fLaC", cookie).starts_with("HTTP/1.1 201"));
        assert_eq!((delete_free_take(), listed()), (1, 3));
        std::env::remove_var("CINDER_UPLOAD_DIR");
        assert_eq!(remote::phone_count(), 1);
        wifi::choose(wifi::Do::PhoneCode);
        until(|| code().len() == 6 && code() != first);
        for (name, key) in [
            ("play", 7),
            ("prev", 14),
            ("next", 13),
            ("volup", 9),
            ("voldown", 10),
        ] {
            assert!(request("POST", &format!("/api/button/{name}")).starts_with("HTTP/1.1 204"));
            assert_eq!(cinder_remote_take_button(), key);
            assert_eq!(cinder_remote_take_button(), 0);
        }
        assert!(request("POST", "/api/button/next").starts_with("HTTP/1.1 204"));
        link(false);
        until(|| !remote::running() && code().is_empty());
        assert_eq!(crate::cinder_wifi_serving(), 0);
        link(true);
        until(|| code().len() == 6);
        assert_eq!(cinder_remote_take_button(), 0, "no stale skip");
        assert!(request("GET", "/api/now").starts_with("HTTP/1.1 200"));
        wifi::choose(wifi::Do::ForgetPhones);
        until(|| remote::phone_count() == 0);
        assert!(request("GET", "/api/now").starts_with("HTTP/1.1 403"));
        wifi::choose(wifi::Do::Phone);
        assert_eq!(cinder_remote_take_button(), 0);
        until(|| !remote::running() && code().is_empty());
        assert!(!enabled());
        wifi::reset();
        std::env::remove_var("CINDER_REMOTE_PHONES");
        let _ = std::fs::remove_dir_all(dir);
    }
}
