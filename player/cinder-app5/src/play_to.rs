//! Play to this player: a phone or PC controller (DLNA/UPnP) casts a link to the Walkman (the
//! renderer is `cinder_core::renderer`, shared with v0.4; the shell plays the link as station -2).
//!
//! Under Wi-Fi ▸ Options, off on a fresh install, with v0.4's key. It answers while the switch is
//! on and Wi-Fi is joined; [`sync`] brings the renderer in line after every change of either, and
//! the shell's once-a-second `cinder_renderer_take` calls it too, so a failed start is retried.
use crate::{settings, wifi};
use cinder_core::renderer;
use cinder_ui::{
    i18n::text,
    opt::Opt,
    set5::{Glyph, Kind, Row},
};
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const KEY: &str = Opt::WifiPlayTo.key();
/// What a controller lists the player as (v0.4's name, so a controller's saved choice carries over).
const NAME: &str = "Walkman (Cinder)";
/// The Wi-Fi chip's address: the id a controller knows the player by comes from it.
const MAC_FILE: &str = "/sys/class/net/wlan0/address";
/// How long to leave a failed start alone (a busy port is often free again soon).
const RETRY_AFTER: Duration = Duration::from_secs(30);

enum Phase {
    Idle,
    Up,
    /// Why it did not start, and when to try again.
    Failed(String, Instant),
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
/// One thread brings the renderer in line at a time.
static WORKING: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    settings::flag(KEY, false)
}

/// The address the renderer should be on now: ours while the switch is on and Wi-Fi is joined.
fn wanted() -> Option<Ipv4Addr> {
    wifi::phone_ip().filter(|_| enabled())
}

/// Nothing to do: it matches the wish, and no failed start is due another try.
fn settled(now: Instant) -> bool {
    let st = STATUS.lock().unwrap();
    st.ip == wanted() && !matches!(&st.phase, Phase::Failed(_, at) if now >= *at)
}

/// Start or stop the renderer to match the switch and Wi-Fi. Cheap when nothing changed; the
/// start (sockets, and a pause when restarting) runs off the caller's thread.
pub fn sync() {
    if settled(Instant::now()) || WORKING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        // Re-read the wish after each pass: the switch may have moved while it started.
        while !settled(Instant::now()) {
            apply(wanted());
        }
        WORKING.store(false, Ordering::SeqCst);
        // Between the last look and the flag going down another change could have arrived.
        if !settled(Instant::now()) {
            sync();
        }
    });
}

fn apply(ip: Option<Ipv4Addr>) {
    let phase = match ip {
        None => {
            renderer::stop();
            Phase::Idle
        }
        Some(ip) => {
            let mac = std::fs::read_to_string(MAC_FILE).unwrap_or_default();
            match renderer::start(ip, NAME, &renderer::uuid_from_mac(&mac)) {
                Ok(port) => {
                    eprintln!("cinder-app5: renderer: on, port {port}");
                    Phase::Up
                }
                Err(why) => {
                    eprintln!("cinder-app5: renderer: could not start: {why}");
                    Phase::Failed(why, Instant::now() + RETRY_AFTER)
                }
            }
        }
    };
    *STATUS.lock().unwrap() = Status { ip, phase };
    wifi::touch();
}

/// The switch and, while it is on, what the renderer is doing ("Shows up as …", "Playing …").
pub fn rows() -> Vec<(Row, wifi::Do)> {
    let row = |label: &str, sub: &str, kind| Row {
        label: label.into(),
        sub: sub.into(),
        kind,
    };
    let on = enabled();
    let mut out = vec![(
        row(
            text("Play to this player"),
            text("Phones and PCs send music here"),
            Kind::Toggle(on),
        ),
        wifi::Do::PlayTo,
    )];
    if !on {
        return out;
    }
    let status = STATUS.lock().unwrap();
    let shown = match (&status.phase, wifi::phone_ip()) {
        (_, None) => row(text("Join a Wi-Fi network first"), "", Kind::Note),
        (Phase::Failed(why, _), _) => row(why, "", Kind::Note),
        (Phase::Up, Some(ip)) if status.ip == Some(ip) => {
            row(&renderer::note(), "", Kind::Hero(Glyph::Wifi))
        }
        _ => row(text("Starting…"), "", Kind::Note),
    };
    out.push((shown, wifi::Do::Nothing));
    out
}

/// What the shell fetches once a second, in v0.4's codes: 1 = play the URL in `buf` as station -2,
/// 2 = stop it, 3 = pause it, 4 = go on (the URL is for when it ended meanwhile). `None` = no ask,
/// or a link that does not fit `cap`, which is dropped as v0.4 drops it.
pub fn take() -> Option<(libc::c_int, String)> {
    sync();
    let (code, url) = match renderer::take()? {
        renderer::Ask::Play(u) => (1, u),
        renderer::Ask::Stop => (2, String::new()),
        renderer::Ask::Pause => (3, String::new()),
        renderer::Ask::Resume(u) => (4, u),
    };
    Some((code, url))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let from = Instant::now();
        while !done() {
            assert!(from.elapsed() < Duration::from_secs(5), "timed out: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The discovery port (UDP 1900) is one for the whole computer, and may be taken for a moment. The
    /// player tries again after [`RETRY_AFTER`]; a test does not wait that long.
    fn try_again_now() {
        if let Phase::Failed(_, at) = &mut STATUS.lock().unwrap().phase {
            *at = Instant::now();
        }
        sync();
    }

    fn link(joined: bool) {
        let st = if joined {
            c"state=connected\nssid=6162\nip=127.0.0.1\n"
        } else {
            c"state=off\n"
        };
        unsafe { wifi::cinder_set_wifi_status(st.as_ptr(), c"".as_ptr()) }
    }

    /// The status row, read through the page that shows it: with the switch on the page once locked
    /// the Wi-Fi state twice on one thread and hung the player (12-21).
    fn label() -> Option<String> {
        let (page, acts) = wifi::rows(wifi::Page::Options, None);
        assert!(page.len() == acts.len() && acts.contains(&wifi::Do::PlayTo));
        rows().get(1).map(|(r, _)| r.label.clone())
    }

    /// A controller's SOAP call to the renderer on `port`.
    fn soap(port: u16, action: &str, args: &str) {
        let body = format!(
            "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\">\
             <s:Body><u:{action} xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\">\
             <InstanceID>0</InstanceID>{args}</u:{action}></s:Body></s:Envelope>"
        );
        let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let req = format!(
            "POST /ctl/avt HTTP/1.1\r\nHost: x\r\nContent-Type: text/xml\r\n\
             SOAPACTION: \"urn:schemas-upnp-org:service:AVTransport:1#{action}\"\r\n\
             Content-Length: {}\r\n\r\n{body}",
            body.len()
        );
        c.write_all(req.as_bytes()).unwrap();
        c.read_to_string(&mut String::new()).unwrap();
    }

    fn port() -> u16 {
        // The renderer binds the first free port from 49494.
        (49494..49504)
            .find(|p| std::net::TcpStream::connect(("127.0.0.1", *p)).is_ok())
            .expect("the renderer listens")
    }

    #[test]
    fn the_switch_is_kept_across_restarts() {
        let _turn = settings::fresh();
        wifi::reset(); // not joined, so the switch starts nothing here
        let dir = std::env::temp_dir().join(format!("cinder-app5-playto-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = std::ffi::CString::new(dir.join("settings").to_str().unwrap()).unwrap();
        unsafe { settings::cinder_settings_load(path.as_ptr()) };
        assert!(!enabled(), "off on a fresh install");
        wifi::choose(wifi::Do::PlayTo).save.unwrap().write();
        assert!(enabled());
        // A restart: what the player held is gone and the file is read again.
        settings::remember(KEY, "0");
        assert!(!enabled());
        unsafe { settings::cinder_settings_load(path.as_ptr()) };
        assert!(enabled(), "still on after a restart");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn answers_while_on_and_joined_and_maps_the_asks() {
        let _turn = settings::fresh();
        let _net = cinder_core::cast::test_support::E2E
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        wifi::reset();
        wifi::cinder_set_wifi_installed(1);
        link(true);
        sync();
        assert!(!renderer::running(), "off until the switch is on");
        assert_eq!(rows().len(), 1, "no status row while off");

        wifi::choose(wifi::Do::PlayTo);
        until("the renderer to start", || {
            try_again_now();
            renderer::running()
        });
        until("the row to say it is up", || {
            label().is_some_and(|l| l.starts_with("Shows up as"))
        });
        assert_eq!(
            crate::cinder_wifi_serving(),
            1,
            "counted, so Wi-Fi stays awake"
        );

        let port = port();
        soap(
            port,
            "SetAVTransportURI",
            "<CurrentURI>http://10.0.0.9/a.mp3</CurrentURI><CurrentURIMetaData></CurrentURIMetaData>",
        );
        soap(port, "Play", "<Speed>1</Speed>");
        // The link, then a stop, a pause and a resume, each as the shell's code.
        assert_eq!(take(), Some((1, "http://10.0.0.9/a.mp3".into())));
        // As the shell reports it.
        let playing = c"state=playing\nstation=-2\ntitle=\nnote=\n";
        unsafe { crate::radio::cinder_set_radio_status(playing.as_ptr()) };
        assert!(label().unwrap().starts_with("Playing"), "{:?}", label());
        soap(port, "Pause", "");
        assert_eq!(take(), Some((3, String::new())));
        soap(port, "Play", "<Speed>1</Speed>");
        assert_eq!(take(), Some((4, "http://10.0.0.9/a.mp3".into())));
        soap(port, "Stop", "");
        assert_eq!(take(), Some((2, String::new())));
        assert_eq!(take(), None);
        shell_codes(port);

        link(false);
        until("the renderer to stop", || !renderer::running());
        assert_eq!(label().as_deref(), Some("Join a Wi-Fi network first"));
        assert_eq!(crate::cinder_wifi_serving(), 0);

        // Not restarted here: the old SSDP socket lets go of its port a moment after a stop,
        // and a start that finds it taken is retried (`RETRY_AFTER`).
        wifi::reset();
    }

    /// What the shell's `cinder_renderer_take` returns: the renderer's code and link, and 0 (the ask
    /// spent) for a link that does not fit the buffer.
    fn shell_codes(port: u16) {
        let url = "http://10.0.0.9/a.mp3";
        let set =
            format!("<CurrentURI>{url}</CurrentURI><CurrentURIMetaData></CurrentURIMetaData>");
        let mut buf = [0 as std::ffi::c_char; 64];
        let take = |buf: &mut [std::ffi::c_char]| unsafe {
            crate::servers::cinder_renderer_take(buf.as_mut_ptr(), buf.len() as _)
        };

        soap(port, "SetAVTransportURI", &set);
        soap(port, "Play", "<Speed>1</Speed>");
        assert_eq!(take(&mut buf), 1);
        let got = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) };
        assert_eq!(got.to_str().unwrap(), url);

        soap(port, "Stop", "");
        assert_eq!(take(&mut buf), 2);
        soap(port, "SetAVTransportURI", &set);
        soap(port, "Play", "<Speed>1</Speed>");
        let mut small = [0 as std::ffi::c_char; 8];
        assert_eq!(take(&mut small), 0, "too small: dropped");
        assert_eq!(take(&mut buf), 0, "and not asked again");
        soap(port, "Stop", "");
        assert_eq!(take(&mut buf), 2);
    }
}
