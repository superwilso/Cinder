//! Wi-Fi: what the shell's worker reports (`cinder-wifi status` and `scan`, read by
//! `cinder_ui::wifi`, v0.4's parsers), the rows its pages show, and what a tap asks the shell for.
//! The radio and the joins are the shell's; a join goes back as the name and password the shell
//! takes once (`cinder_take_wifi_join`, v0.4's format). Wi-Fi is an install option: while the
//! shell says it is not installed there is no Wi-Fi anywhere.
//!
//! The status is kept whole (`connected`, `status`), so the clock and the update check that come
//! later can read the link from here.

use crate::{settings, words};
use cinder_ui::i18n::{text, text_with_key};
use cinder_ui::parts5::Chip;
use cinder_ui::set5::{Glyph, Kind, Row};
use cinder_ui::wifi::{self as w, Network, Security, State, Status};
use std::ffi::c_char;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const ACT_ON: i32 = 62;
pub const ACT_OFF: i32 = 63;
pub const ACT_SCAN: i32 = 64;
pub const ACT_JOIN: i32 = 65;
pub const ACT_FORGET: i32 = 67;
const ACT_SEND_PLAYS: i32 = 68; // CINDER_ACT_WIFI_LISTENBRAINZ, covers both services
const SEND_PLAYS: &str = cinder_ui::opt::Opt::WifiLb.key();

/// v0.4's key: the switch on the Options page.
const AUTOSTART: &str = "wifi_autostart";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Main,
    Networks,
    Options,
    AirPlay,
    Phone,
    /// Internet radio, and what its search found (`radio.rs`).
    Radio,
    Stations,
    /// Speakers on the network (`speakers.rs`).
    Speakers,
    /// Media servers, and a folder of one at this depth (`servers.rs`).
    Servers,
    Folder(usize),
}

#[derive(Clone, Default)]
struct Live {
    status: Status,
    networks: Vec<Network>,
    scanning: bool,
    /// A join the shell has not taken yet.
    join: Option<(Vec<u8>, String)>,
    /// What the switch was turned to, until the shell's status says what the radio did.
    target: Option<bool>,
    /// The busy status is a join, not the radio coming up.
    joining: bool,
    plays_note: String,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static REV: AtomicU64 = AtomicU64::new(0);

/// Bumped when something a page shows changed.
pub fn rev() -> u64 {
    REV.load(Ordering::SeqCst)
}

fn with<R>(f: impl FnOnce(&mut Live) -> R) -> R {
    f(LIVE.lock().unwrap().get_or_insert_with(Live::default))
}

fn change(f: impl FnOnce(&mut Live)) {
    with(f);
    REV.fetch_add(1, Ordering::SeqCst);
}

/// Something a page shows changed (the update install's steps).
pub fn touch() {
    REV.fetch_add(1, Ordering::SeqCst);
}

pub fn installed() -> bool {
    w::installed()
}

/// The link is up (the last status said so).
pub fn connected() -> bool {
    with(|s| s.status.state == State::Connected)
}

/// Wi-Fi is installed but not joined: the network pages say so instead of searching.
pub fn offline() -> bool {
    installed() && !connected()
}

/// Something is under way: the radio, a join or a scan (the ring in the status bar).
pub fn busy() -> bool {
    with(|s| s.scanning || matches!(s.status.state, State::Busy | State::Connecting))
}

/// The switch as it reads: the radio is on, or about to be.
pub fn on() -> bool {
    with(|s| s.target.unwrap_or(s.status.state != State::Off))
}

pub fn phone_ip() -> Option<std::net::Ipv4Addr> {
    if !installed() {
        return None;
    }
    with(|s| {
        if s.status.state != State::Connected {
            return None;
        }
        s.status
            .ip
            .parse::<std::net::Ipv4Addr>()
            .ok()
            .filter(|ip| !ip.is_unspecified())
    })
}

fn name_of(ssid: &[u8]) -> String {
    String::from_utf8_lossy(ssid).into_owned()
}

fn strength(dbm: i32) -> &'static str {
    match w::strength(dbm) {
        "strong" => text("strong"),
        "good" => text("good"),
        "weak" => text("weak"),
        _ => text("very weak"),
    }
}

/// The Places tile's line: the network it is on, or Off.
pub fn tile_sub() -> String {
    with(|s| match s.status.state {
        _ if !s.target.unwrap_or(s.status.state != State::Off) => text("Off").to_string(),
        State::Connected | State::Connecting => name_of(&s.status.ssid),
        _ => text("Not joined").to_string(),
    })
}

pub fn title(p: Page) -> std::borrow::Cow<'static, str> {
    if let Page::Folder(d) = p {
        return crate::servers::title(d).into();
    }
    text(match p {
        Page::Main => "Wi-Fi",
        Page::AirPlay => "AirPlay",
        Page::Phone => "Phone remote",
        Page::Networks => "Networks",
        Page::Options => "Wi-Fi options",
        Page::Radio => "Internet radio",
        Page::Stations => "Stations",
        Page::Speakers => "Speakers",
        Page::Servers => "Media servers",
        Page::Folder(_) => "",
    })
    .into()
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Do {
    Nothing,
    Open(Page),
    /// One of [`TILES`].
    Tile,
    Switch,
    Scan,
    Join(usize),
    Forget(usize),
    AddByName,
    Autostart,
    SendPlays,
    /// Fetch missing lyrics / album art (`fetch.rs`).
    FetchLyrics,
    FetchArt,
    AirPlay,
    /// Share the drive (`share.rs`).
    Share,
    /// Play to this player (`play_to.rs`).
    PlayTo,
    Phone,
    PhoneCode,
    ForgetPhones,
    Radio(crate::radio::Do),
    Speaker(crate::speakers::Do),
    Server(crate::servers::Do),
}

/// The main page's tiles, in order.
pub const TILES: [Page; 6] = [
    Page::AirPlay,
    Page::Radio,
    Page::Servers,
    Page::Speakers,
    Page::Phone,
    Page::Options,
];

/// The network it is on, by name (a name two access points share is one network).
fn joined(s: &Live, n: &Network) -> bool {
    matches!(s.status.state, State::Connected | State::Connecting) && n.ssid == s.status.ssid
}

pub fn rows(p: Page, asking: Option<usize>) -> (Vec<Row>, Vec<Do>) {
    fn carried<T>(rows: Vec<(Row, Option<T>)>, d: fn(T) -> Do) -> (Vec<Row>, Vec<Do>) {
        let rows = rows.into_iter();
        rows.map(|(r, t)| (r, t.map_or(Do::Nothing, d))).unzip()
    }
    match p {
        Page::Phone => return crate::phone::rows(asking == Some(usize::MAX)),
        Page::Radio => return carried(crate::radio::rows(), Do::Radio),
        Page::Stations => return carried(crate::radio::found_rows(), Do::Radio),
        Page::Speakers => return carried(crate::speakers::rows(), Do::Speaker),
        Page::Servers => return carried(crate::servers::rows(0), Do::Server),
        Page::Folder(d) => return carried(crate::servers::rows(d), Do::Server),
        _ => {}
    }
    let mut out: Vec<(Row, Do)> = Vec::new();
    let mut put = |label: &str, sub: &str, kind: Kind, d: Do| {
        let row = Row {
            label: label.to_string(),
            sub: sub.to_string(),
            kind,
        };
        out.push((row, d));
    };
    // A copy, not the lock: rows from other files (play_to, share) read the Wi-Fi state themselves.
    let s = &with(|s| s.clone());
    match p {
        Page::Main => {
            let on = s.target.unwrap_or(s.status.state != State::Off);
            put(text("Wi-Fi"), "", Kind::Toggle(on), Do::Switch);
            if on {
                let up = matches!(s.status.state, State::Connected | State::Connecting);
                let name = if up {
                    name_of(&s.status.ssid)
                } else {
                    text("No network").to_string()
                };
                let sub = match s.status.state {
                    State::Connected => match s.status.signal {
                        Some(dbm) => cinder_ui::ui_format!("Joined, {s}", s = strength(dbm)),
                        None => text("Joined").to_string(),
                    },
                    State::Connecting => text("Joining…").to_string(),
                    State::Busy if s.joining => text("Joining…").to_string(),
                    State::Busy => text("Working…").to_string(),
                    _ if !s.status.note.is_empty() => s.status.note.clone(),
                    _ => text("Not joined").to_string(),
                };
                let here = s.status.state == State::Connected;
                let kind = Kind::Card(Glyph::Wifi, text("Networks").to_string(), here);
                put(&name, &sub, kind, Do::Open(Page::Networks));
                let tiles = TILES.map(|t| match t {
                    Page::Phone => (
                        Some(Glyph::Phone),
                        text("Phone").to_string(),
                        text(if crate::phone::enabled() { "On" } else { "Off" }).to_string(),
                    ),
                    Page::AirPlay => (
                        Some(Glyph::Note),
                        title(t).to_string(),
                        text(if crate::airplay::cinder_wifi_airplay() != 0 {
                            "On"
                        } else {
                            "Off"
                        })
                        .to_string(),
                    ),
                    // Its full name does not fit a tile at Huge; under Wi-Fi it is clear.
                    Page::Radio => (
                        Some(Glyph::Radio),
                        text("Radio").to_string(),
                        crate::radio::tile_sub(),
                    ),
                    Page::Speakers => (
                        Some(Glyph::Speaker),
                        title(t).to_string(),
                        crate::speakers::tile_sub(),
                    ),
                    // "Media servers" is cut off at Huge in a tile; the page's title has room.
                    Page::Servers => (
                        Some(Glyph::Server),
                        text("Servers").to_string(),
                        crate::servers::tile_sub(),
                    ),
                    _ => (
                        Some(Glyph::Gear),
                        text("Options").to_string(),
                        text("Art, lyrics, plays").to_string(),
                    ),
                });
                put("", "", Kind::Tiles(tiles.into(), None), Do::Tile);
            } else {
                // Let the listener opt out before a saved network connects and sends plays.
                put(
                    text("Options"),
                    text("Send plays"),
                    Kind::Nav(String::new()),
                    Do::Open(Page::Options),
                );
                let note = text("Wi-Fi is off. It uses battery only while it is on.");
                put(note, "", Kind::Note, Do::Nothing);
            }
        }
        Page::Networks => {
            for (i, n) in s.networks.iter().enumerate() {
                let up = joined(s, n);
                let locked = n.security.needs_password() && !up;
                let (sub, action) = match (up, n.security) {
                    (true, _) if s.status.state == State::Connecting => {
                        (text("Joining…").to_string(), text("Forget"))
                    }
                    (true, _) if asking == Some(i) => (
                        cinder_ui::ui_format!("Tap again to forget {name}", name = n.name()),
                        text("Forget"),
                    ),
                    (true, _) => (text("Joined").to_string(), text("Forget")),
                    (false, Security::Open) => (
                        text_with_key("Open", "Open, of a network").to_string(),
                        text("Join"),
                    ),
                    _ => (text("Locked").to_string(), text("Join")),
                };
                let g = if locked { Glyph::Lock } else { Glyph::Wifi };
                let d = if up { Do::Forget(i) } else { Do::Join(i) };
                put(&n.name(), &sub, Kind::Card(g, action.to_string(), up), d);
            }
            if s.networks.is_empty() {
                let note = if s.scanning {
                    text("Looking for networks…")
                } else {
                    text("No networks found.")
                };
                put(note, "", Kind::Note, Do::Nothing);
            }
            let word = text(["Look again", "Looking…"][s.scanning as usize]);
            put(word, "", Kind::Button(Chip::Off), Do::Scan);
            let word = text("Add by name");
            put(word, "", Kind::Button(Chip::Off), Do::AddByName);
        }
        Page::AirPlay => {
            let on = crate::airplay::cinder_wifi_airplay() != 0;
            put(
                text("AirPlay"),
                text("Phones and computers can send music here"),
                Kind::Toggle(on),
                Do::AirPlay,
            );
            if on {
                let note = crate::airplay::status(s.status.state == State::Connected);
                put(
                    "Walkman (Cinder)",
                    note,
                    Kind::Hero(Glyph::Phone),
                    Do::Nothing,
                );
                put(
                    text("Wi-Fi stays on while AirPlay is enabled."),
                    "",
                    Kind::Note,
                    Do::Nothing,
                );
            }
        }
        Page::Options => {
            let sub = text("Turns Wi-Fi on and joins when the player starts");
            let kind = Kind::Toggle(settings::flag(AUTOSTART, false));
            put(text("Join at start"), sub, kind, Do::Autostart);
            let enabled = cinder_wifi_lb() != 0;
            put(
                text("Send plays"),
                if enabled && !s.plays_note.is_empty() {
                    &s.plays_note
                } else {
                    text("ListenBrainz or Last.fm")
                },
                Kind::Toggle(enabled),
                Do::SendPlays,
            );
            let sub = text("From LRCLIB, saved beside the song");
            let kind = Kind::Toggle(settings::flag(crate::fetch::LYRICS_KEY, false));
            put(text("Fetch missing lyrics"), sub, kind, Do::FetchLyrics);
            let sub = text("From MusicBrainz, saved as cover.jpg");
            let kind = Kind::Toggle(settings::flag(crate::fetch::ART_KEY, false));
            put(text("Fetch missing album art"), sub, kind, Do::FetchArt);
            for (row, action) in crate::play_to::rows()
                .into_iter()
                .chain(crate::share::rows())
            {
                put(&row.label, &row.sub, row.kind, action);
            }
        }
        Page::Phone
        | Page::Radio
        | Page::Stations
        | Page::Speakers
        | Page::Servers
        | Page::Folder(_) => {}
    }
    out.into_iter().unzip()
}

/// What a tap needs the screen to do besides tell the shell.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Ask {
    Nothing,
    /// Type the password for this network.
    Password(Vec<u8>),
    /// Type a network's name, then its password.
    Name,
    Say(&'static str),
}

pub struct Out {
    pub save: Option<settings::Save>,
    pub act: i32,
    pub ask: Ask,
}

fn out(act: i32) -> Out {
    Out {
        save: None,
        act,
        ask: Ask::Nothing,
    }
}

/// The switch, as a tap on it: busy until the shell's status says what happened.
fn switch() -> i32 {
    with(|s| {
        if s.status.state == State::Busy {
            return 0;
        }
        let on = s.status.state != State::Off;
        s.status.state = State::Busy;
        s.status.note.clear();
        s.target = Some(!on);
        s.joining = false;
        w::note_state(State::Busy);
        if on {
            s.networks.clear();
        }
        REV.fetch_add(1, Ordering::SeqCst);
        if on {
            ACT_OFF
        } else {
            ACT_ON
        }
    })
}

/// Join `ssid` with `pass` (empty for an open network): the shell takes the pair once.
pub fn join(ssid: Vec<u8>, pass: String) -> i32 {
    change(|s| {
        s.join = Some((ssid, pass));
        s.status.state = State::Busy;
        s.status.note.clear();
        s.joining = true;
        w::note_state(State::Busy);
    });
    ACT_JOIN
}

/// Carry a tap out.
pub fn choose(d: Do) -> Out {
    match d {
        // The screen carries these out itself.
        Do::Nothing | Do::Open(_) | Do::Tile | Do::Radio(_) | Do::Speaker(_) | Do::Server(_) => {
            out(0)
        }
        Do::Switch => out(switch()),
        Do::Scan => out(with(|s| {
            if s.scanning || matches!(s.status.state, State::Off | State::Busy) {
                return 0;
            }
            s.scanning = true;
            REV.fetch_add(1, Ordering::SeqCst);
            ACT_SCAN
        })),
        Do::Join(i) => {
            let Some(n) = with(|s| s.networks.get(i).cloned()) else {
                return out(0);
            };
            match n.security {
                Security::Wep => Out {
                    ask: Ask::Say("WEP networks are not supported"),
                    ..out(0)
                },
                sec if sec.needs_password() => Out {
                    ask: Ask::Password(n.ssid),
                    ..out(0)
                },
                _ => out(join(n.ssid, String::new())),
            }
        }
        Do::Forget(_) => {
            change(|s| {
                s.status.state = State::Busy;
                s.status.note.clear();
                s.networks.clear();
                s.joining = false;
                w::note_state(State::Busy);
            });
            out(ACT_FORGET)
        }
        Do::AddByName => Out {
            ask: Ask::Name,
            ..out(0)
        },
        Do::Phone => {
            let save = settings::set(
                crate::phone::KEY,
                if crate::phone::enabled() { "0" } else { "1" },
            );
            Out { save, ..out(0) }
        }
        Do::PhoneCode | Do::ForgetPhones => {
            let a = if d == Do::PhoneCode {
                crate::phone::Action::NewCode
            } else {
                crate::phone::Action::Forget
            };
            crate::backend().send(crate::backend::Cmd::Phone(a));
            out(0)
        }
        Do::AirPlay => {
            let on = crate::airplay::cinder_wifi_airplay() == 0;
            Out {
                save: settings::set(crate::airplay::KEY, if on { "1" } else { "0" }),
                ..out(crate::airplay::SWITCH)
            }
        }
        Do::Share => {
            let save = settings::set(
                crate::share::KEY,
                if crate::share::enabled() { "0" } else { "1" },
            );
            crate::share::sync();
            Out { save, ..out(0) }
        }
        Do::PlayTo => {
            let save = settings::set(
                crate::play_to::KEY,
                if crate::play_to::enabled() { "0" } else { "1" },
            );
            crate::play_to::sync();
            Out { save, ..out(0) }
        }
        Do::SendPlays => set_send_plays(cinder_wifi_lb() == 0),
        Do::FetchLyrics | Do::FetchArt => {
            let key = if d == Do::FetchLyrics {
                crate::fetch::LYRICS_KEY
            } else {
                crate::fetch::ART_KEY
            };
            let now = !settings::flag(key, false);
            Out {
                save: settings::set(key, if now { "1" } else { "0" }),
                ..out(0)
            }
        }
        Do::Autostart => {
            let now = !settings::flag(AUTOSTART, false);
            Out {
                save: settings::set(AUTOSTART, if now { "1" } else { "0" }),
                ..out(0)
            }
        }
    }
}

/// Send plays on or off: the switch on Options, and on when a phone links an account.
pub fn set_send_plays(enable: bool) -> Out {
    let save = settings::set(SEND_PLAYS, if enable { "1" } else { "0" });
    change(|s| s.plays_note.clear());
    Out {
        save,
        ..out(if enable && connected() {
            ACT_SEND_PLAYS
        } else {
            0
        })
    }
}

/// What opening a page asks the shell for: the Networks page with nothing on it is a request to
/// look, and the main page counts the radio stations, so their file is read.
pub fn opened(p: Page) -> i32 {
    match p {
        Page::Networks => {}
        Page::Phone => {
            crate::backend().send(crate::backend::Cmd::Phone(crate::phone::Action::Sync));
            return 0;
        }
        Page::Main if installed() => return crate::radio::ACT_OPEN,
        Page::Speakers => {
            crate::speakers::opened();
            return 0;
        }
        Page::Servers => {
            crate::servers::opened();
            return 0;
        }
        _ => return 0,
    }
    with(|s| {
        let idle = !matches!(s.status.state, State::Off | State::Busy);
        if idle && s.networks.is_empty() && !s.scanning {
            s.scanning = true;
            REV.fetch_add(1, Ordering::SeqCst);
            ACT_SCAN
        } else {
            0
        }
    })
}

/// The Wi-Fi install option is on this player; without it there is no Wi-Fi anywhere.
#[no_mangle]
pub extern "C" fn cinder_set_wifi_installed(on: libc::c_int) {
    w::set_installed(on != 0);
    REV.fetch_add(1, Ordering::SeqCst);
}

/// `cinder-wifi status` output, and the failing command's last line (or "").
///
/// # Safety
/// Both are NUL-terminated strings or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_wifi_status(text: *const c_char, note: *const c_char) {
    crate::clock::net_done(&words(note));
    if let Some(save) = crate::zone::status_seen(&words(text)) {
        save.write();
    }
    let st = w::status_with_note(&words(text), &words(note));
    w::note_state(st.state);
    change(|s| {
        if st.state == State::Off {
            s.networks.clear();
            s.scanning = false;
        }
        s.status = st;
        s.target = None;
        s.joining = false;
    });
    crate::share::sync();
    crate::play_to::sync();
}

/// Same opt-in switch as v0.4. Logging locally is independent of sending.
#[no_mangle]
pub extern "C" fn cinder_wifi_lb() -> libc::c_int {
    (settings::get(SEND_PLAYS).as_deref() == Some("1")) as _
}

/// The Updates page already receives its result directly in updates.rs. Never let
/// a late notification put an old account error back on a disabled switch.
///
/// # Safety
/// Both arguments are null or NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_wifi_notes(lb: *const c_char, _update: *const c_char) {
    if !lb.is_null() && cinder_wifi_lb() != 0 {
        change(|s| s.plays_note = words(lb));
    }
}

/// Blocking. Only called from the Wi-Fi worker. Recheck the switch in case the
/// listener turned it off while the worker was joining the network.
///
/// # Safety
/// The log path is a NUL-terminated string. The output is null or valid for cap bytes.
#[no_mangle]
pub unsafe extern "C" fn cinder_lb_submit(
    log: *const c_char,
    offset_s: i64,
    note: *mut c_char,
    cap: libc::c_int,
) -> libc::c_int {
    let (sent, message) = if cinder_wifi_lb() != 0 && !log.is_null() {
        cinder_core::listen_sync::submit(&words(log), offset_s)
    } else {
        (0, String::new())
    };
    crate::updates::put_note(&message, note, cap);
    sent
}

/// Settings ▸ Clock and alarm ▸ Set from the internet (1/0): run `cinder-wifi timesync` after a join.
#[no_mangle]
pub extern "C" fn cinder_wifi_clock() -> libc::c_int {
    settings::flag(crate::clock::NET_KEY, false) as libc::c_int
}

/// `cinder-wifi scan` output.
///
/// # Safety
/// `text` is a NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_wifi_scan(text: *const c_char) {
    let found = w::parse_scan(&words(text));
    change(|s| {
        s.networks = found;
        s.scanning = false;
    });
}

/// After ACT_WIFI_JOIN: the bytes for `cinder-wifi join`'s stdin, NOT NUL-terminated. Returns their
/// length; 0 if there is no join waiting; -1 if the name cannot be passed on or the buffer is too
/// small. Taken once: the password is dropped either way.
///
/// # Safety
/// `buf` must be valid for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cinder_take_wifi_join(buf: *mut u8, cap: libc::c_int) -> libc::c_int {
    let Some((ssid, pass)) = with(|s| s.join.take()) else {
        return 0;
    };
    match w::join_bytes(&ssid, &pass) {
        Some(b) if !buf.is_null() && cap > 0 && b.len() <= cap as usize => {
            std::ptr::copy_nonoverlapping(b.as_ptr(), buf, b.len());
            b.len() as libc::c_int
        }
        _ => -1,
    }
}

#[cfg(test)]
pub fn reset() {
    *LIVE.lock().unwrap() = None;
    w::set_installed(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe fn status(t: &std::ffi::CStr) {
        cinder_set_wifi_status(t.as_ptr(), c"".as_ptr());
    }

    #[test]
    fn send_plays_is_opt_in_even_for_a_worker_already_queued() {
        let _turn = settings::fresh();
        assert_eq!(cinder_wifi_lb(), 0);
        let _ = settings::set("wifi_lb", "2");
        assert_eq!(cinder_wifi_lb(), 0, "invalid preferences cannot opt in");
        let _ = settings::set("wifi_lb", "1");
        assert_eq!(cinder_wifi_lb(), 1, "respect an existing v0.4 preference");
        let _ = settings::set("wifi_lb", "0");
        let mut note = [1; 4];
        unsafe {
            assert_eq!(
                cinder_lb_submit(c"unused".as_ptr(), 3600, note.as_mut_ptr(), 4),
                0
            );
            assert_eq!(note, [0, 1, 1, 1]);
        }
    }

    /// Text copied from v0.4's tests (`cinder-ui/src/nav/r4_tests.rs`): the helper's own formats.
    #[test]
    fn the_switch_the_card_and_the_join_follow_the_shell() {
        let _turn = settings::fresh();
        reset();
        cinder_set_wifi_installed(1);
        unsafe { status(c"state=off\n") };
        assert!(rows(Page::Main, None).1.contains(&Do::Open(Page::Options)));
        assert_eq!(opened(Page::Options), 0);
        assert!(!on(), "opening options must leave the radio off");
        assert_eq!(choose(Do::Switch).act, ACT_ON);
        assert_eq!(choose(Do::Switch).act, 0, "busy until the shell answers");
        assert!(on());
        unsafe { status(c"state=connected\nssid=6162\nsignal=-50\n") };
        let (r, acts) = rows(Page::Main, None);
        assert_eq!(
            (r[1].label.as_str(), r[1].sub.as_str()),
            ("ab", "Joined, strong")
        );
        assert_eq!(acts[1], Do::Open(Page::Networks));
        assert_eq!(tile_sub(), "ab");
        // Networks: a locked one, an open one and a WEP one; the open one joins at once.
        assert_eq!(opened(Page::Networks), ACT_SCAN);
        unsafe {
            cinder_set_wifi_scan(c"-50\twpa2\t6162\n-60\topen\t6364\n-70\twep\t6566\n".as_ptr())
        };
        let (r, acts) = rows(Page::Networks, None);
        assert_eq!(r[0].sub, "Joined");
        assert_eq!(acts[..3], [Do::Forget(0), Do::Join(1), Do::Join(2)]);
        assert_eq!(r[1].sub, "Open");
        assert_eq!(
            choose(Do::Join(2)).ask,
            Ask::Say("WEP networks are not supported")
        );
        assert_eq!(choose(Do::Join(1)).act, ACT_JOIN);
        let mut buf = [0u8; 128];
        let n = unsafe { cinder_take_wifi_join(buf.as_mut_ptr(), 128) };
        assert_eq!(&buf[..n as usize], b"cd\n\n");
        assert_eq!(
            unsafe { cinder_take_wifi_join(buf.as_mut_ptr(), 128) },
            0,
            "once"
        );
        // Locked and not the joined one: the password is typed, then it goes in v0.4's format.
        unsafe { status(c"state=on\n") };
        unsafe { cinder_set_wifi_scan(c"-50\twpa2\t6162\n".as_ptr()) };
        let r = choose(Do::Join(0));
        assert_eq!((r.act, r.ask), (0, Ask::Password(b"ab".to_vec())));
        assert_eq!(
            rows(Page::Networks, None).0[0].kind,
            Kind::Card(Glyph::Lock, "Join".into(), false)
        );
        assert_eq!(join(b"ab".to_vec(), "secret".into()), ACT_JOIN);
        let n = unsafe { cinder_take_wifi_join(buf.as_mut_ptr(), 128) };
        assert_eq!(&buf[..n as usize], b"ab\nsecret\n");
        // A name with a line break cannot be passed on.
        join(b"a\nb".to_vec(), String::new());
        assert_eq!(unsafe { cinder_take_wifi_join(buf.as_mut_ptr(), 128) }, -1);
        // Off forgets the list; the switch sends the radio off.
        unsafe { status(c"state=connected\nssid=6162\n") };
        assert_eq!(choose(Do::Switch).act, ACT_OFF);
        unsafe { status(c"state=off\n") };
        assert!(rows(Page::Networks, None)
            .0
            .iter()
            .all(|r| r.kind != Kind::Card(Glyph::Wifi, "Join".into(), false)));
        assert_eq!(tile_sub(), "Off");
        reset();
    }

    #[test]
    fn autostart_is_v04s_key() {
        let _turn = settings::fresh();
        reset();
        assert_eq!(settings::cinder_wifi_autostart(), 0);
        let o = choose(Do::Autostart);
        assert!(o.save.is_none(), "no file named in the test");
        assert_eq!(settings::cinder_wifi_autostart(), 1);
        assert_eq!(rows(Page::Options, None).0[0].kind, Kind::Toggle(true));
    }
}
