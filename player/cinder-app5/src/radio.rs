//! Internet radio (PlayIt's `netradio` and `radioFind`): the stations in `cinder_radio.txt`, a
//! search of radio-browser.info, and what the shell's player says. The stream is the shell's
//! (`radio_start` in `cinder-home/src/main.cpp`); this keeps the list, hands over the link once
//! (`cinder_take_radio`) and answers v0.4's calls and action codes unchanged. Two pages of Wi-Fi
//! (`wifi.rs`), so they need the Wi-Fi option and a network.

use cinder_core::net;
use cinder_ui::i18n::text;
use cinder_ui::netradio::{self, Found, State, Station, Status};
use cinder_ui::parts5::Chip;
use cinder_ui::set5::{Glyph, Kind, Row};
use std::ffi::c_char;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// v0.4's action codes (`cinder-ffi`): read the station file, play the pick, stop.
pub const ACT_OPEN: i32 = 70;
pub const ACT_PLAY: i32 = 71;
pub const ACT_STOP: i32 = 72;

/// The number a station gets that is played from the search and is not in the file: past every
/// index the file can have (200).
const UNSAVED: usize = 1000;

#[derive(Default)]
struct Live {
    stations: Vec<Station>,
    /// The station the shell was last given, and its number in what it says back.
    now: Option<(usize, Station)>,
    /// The link waiting for `cinder_take_radio`.
    pick: bool,
    status: Status,
    query: String,
    found: Vec<Found>,
    searching: bool,
    /// Why the search has no answer.
    note: String,
    /// Which search is the latest: an older one's answer is dropped.
    asked: u64,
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

fn change<R>(f: impl FnOnce(&mut Live) -> R) -> R {
    let r = with(f);
    REV.fetch_add(1, Ordering::SeqCst);
    r
}

/// A stream is being reached or a search runs (the ring in the status bar).
pub fn busy() -> bool {
    with(|s| s.searching || s.status.state == State::Connecting)
}

/// The station playing, and the stream's own title.
pub fn now() -> (Option<String>, String) {
    with(|s| {
        (
            s.now.as_ref().map(|n| n.1.name.clone()),
            s.status.title.clone(),
        )
    })
}

/// The Wi-Fi page's tile.
pub fn tile_sub() -> String {
    with(|s| match (s.status.state, &s.now) {
        (State::Playing, Some((_, st))) => st.name.clone(),
        _ if s.stations.is_empty() => text("No stations yet").to_string(),
        _ => cinder_ui::ui_format!("{n} saved", n = s.stations.len()),
    })
}

/// What a tap does. A card's button is the second thing it can do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    /// Play this station, or stop it.
    Station(usize),
    /// Play this search result without keeping it; its button keeps it.
    Found(usize),
    Find,
    AddAddress,
}

/// What the screen does about a tap.
#[derive(PartialEq, Eq, Debug)]
pub enum Then {
    /// Tell the shell, and show Now Playing.
    Play(i32),
    Act(i32),
    Say(&'static str),
    TypeQuery,
    TypeAddress,
}

fn host(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split('/').next().unwrap_or(rest).to_string()
}

/// What the player says about the station under a card, or `or`.
fn line(s: &Live, url: &str, or: &str) -> String {
    let here = s.now.as_ref().is_some_and(|n| n.1.url == url);
    match s.status.state {
        State::Playing if here && !s.status.title.is_empty() => s.status.title.clone(),
        State::Playing if here => text("Playing").to_string(),
        State::Connecting if here => text("Connecting\u{2026}").to_string(),
        State::Off if here && !s.status.note.is_empty() => s.status.note.clone(),
        _ => or.to_string(),
    }
}

fn on_air(s: &Live, url: &str) -> bool {
    s.status.state != State::Off && s.now.as_ref().is_some_and(|n| n.1.url == url)
}

pub(crate) fn row(label: &str, sub: &str, kind: Kind) -> Row {
    Row {
        label: label.to_string(),
        sub: sub.to_string(),
        kind,
    }
}

/// The saved stations.
pub fn rows() -> Vec<(Row, Option<Do>)> {
    if crate::wifi::offline() {
        let note = row(text("Join a Wi-Fi network first"), "", Kind::Note);
        return vec![(note, None)];
    }
    let mut out = vec![
        (
            row(text("Find a station"), "", Kind::Button(Chip::On)),
            Some(Do::Find),
        ),
        (
            row(text("Add an address"), "", Kind::Button(Chip::Off)),
            Some(Do::AddAddress),
        ),
    ];
    with(|s| {
        for (i, st) in s.stations.iter().enumerate() {
            let on = on_air(s, &st.url);
            let word = text(["Play", "Stop"][on as usize]);
            let card = Kind::Card(Glyph::Radio, word.to_string(), on);
            let sub = line(s, &st.url, &host(&st.url));
            out.push((row(&st.name, &sub, card), Some(Do::Station(i))));
        }
        if s.stations.is_empty() {
            let note = text("No stations yet. Find one, or type its address.");
            out.push((row(note, "", Kind::Note), None));
        }
    });
    let note =
        text("The list is cinder_radio.txt on the player's drive. Edit or remove stations there.");
    out.push((row(note, "", Kind::Note), None));
    out
}

/// What the search found.
pub fn found_rows() -> Vec<(Row, Option<Do>)> {
    let mut out = Vec::new();
    with(|s| {
        let head = match (s.searching, s.found.is_empty()) {
            (true, _) => cinder_ui::ui_format!("Looking for {q}\u{2026}", q = s.query),
            (_, true) if !s.note.is_empty() => text("The search failed").to_string(),
            (_, true) => cinder_ui::ui_format!("Nothing found for {q}", q = s.query),
            _ => cinder_ui::ui_format!("Stations for {q}", q = s.query),
        };
        out.push((row(&head, "", Kind::Sec), None));
        for (i, f) in s.found.iter().enumerate() {
            let kept = s.stations.iter().any(|st| st.url == f.url);
            let word = text(["Save", "Saved"][kept as usize]);
            let card = Kind::Card(Glyph::Radio, word.to_string(), on_air(s, &f.url));
            out.push((
                row(&f.name, &line(s, &f.url, &f.sub), card),
                Some(Do::Found(i)),
            ));
        }
        let note = match (s.searching, s.found.is_empty(), s.note.is_empty()) {
            (true, ..) => return,
            (_, true, false) => s.note.clone(),
            (_, true, _) => text("Try another name, or a genre").to_string(),
            _ => text("Tap a station to play it. Save keeps it in Internet radio.").to_string(),
        };
        out.push((row(&note, "", Kind::Note), None));
    });
    out.push((
        row(text("Search again"), "", Kind::Button(Chip::Off)),
        Some(Do::Find),
    ));
    out
}

fn play(s: &mut Live, i: usize, st: Station) -> Then {
    s.status = Status {
        state: State::Connecting,
        station: Some(i),
        ..Status::default()
    };
    s.now = Some((i, st));
    s.pick = true;
    Then::Play(ACT_PLAY)
}

/// Carry a tap out; `button`: it was on the card's button.
pub fn choose(d: Do, button: bool) -> Then {
    match d {
        Do::Find => Then::TypeQuery,
        Do::AddAddress => Then::TypeAddress,
        Do::Station(i) => change(|s| {
            let Some(st) = s.stations.get(i).cloned() else {
                return Then::Act(0);
            };
            if on_air(s, &st.url) {
                return Then::Act(ACT_STOP);
            }
            play(s, i, st)
        }),
        Do::Found(i) => {
            let Some(st) = with(|s| s.found.get(i).cloned()) else {
                return Then::Act(0);
            };
            let st = Station {
                name: st.name,
                url: st.url,
            };
            if button {
                return Then::Say(save(&st));
            }
            change(|s| play(s, UNSAVED + i, st))
        }
    }
}

/// Next and back on Now Playing: the saved station after (or before) the one playing, round the
/// ends. None with nowhere to go.
pub fn step(dir: i32) -> Option<i32> {
    change(|s| {
        let n = s.stations.len() as i32;
        let url = s.now.as_ref()?.1.url.clone();
        let at = s.stations.iter().position(|st| st.url == url);
        // From a station that is not saved, next is the first one and back the last.
        let from = at.map_or(if dir > 0 { -1 } else { n }, |i| i as i32);
        let to = (from + dir).checked_rem_euclid(n)? as usize;
        if at == Some(to) {
            return None;
        }
        let st = s.stations[to].clone();
        play(s, to, st);
        Some(ACT_PLAY)
    })
}

/// Keep `st` at the end of the list, and say what happened.
fn save(st: &Station) -> &'static str {
    if with(|s| s.stations.iter().any(|have| have.url == st.url)) {
        return text("It is in Internet radio already");
    }
    match net::keep_station(&file(), &st.name, &st.url) {
        Ok(body) => change(|s| s.stations = netradio::parse_stations(&body)),
        Err(e) => {
            eprintln!("cinder-app5: radio: cannot keep a station: {e}");
            return text("Could not save the station");
        }
    }
    text("Saved to Internet radio")
}

/// A typed address: the words for a toast.
pub fn add_address(typed: &str) -> &'static str {
    let typed = typed.trim();
    let url = match typed.contains("://") {
        true => typed.to_string(),
        false => format!("http://{typed}"),
    };
    match netradio::parse_stations(&url).pop() {
        Some(st) if typed.contains('.') => save(&st),
        _ => text("That is not a link to a station"),
    }
}

#[cfg(not(test))]
fn file() -> std::path::PathBuf {
    netradio::FILE.into()
}

#[cfg(test)]
fn file() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("cinder5-radio-{}.txt", std::process::id()))
}

/// Search for `query`, on a thread of its own (the network takes seconds).
pub fn find(query: &str) {
    let query = query.trim().to_string();
    let turn = change(|s| {
        s.query = query.clone();
        s.found.clear();
        s.note.clear();
        s.searching = true;
        s.asked += 1;
        s.asked
    });
    let spawned = std::thread::Builder::new()
        .name("cinder-radio-find".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let r = net::radio_search(&query, cinder_ui::cinder_version!());
            match &r {
                Ok(v) => eprintln!("cinder-app5: radio: {query:?} -> {} stations", v.len()),
                Err(e) => eprintln!("cinder-app5: radio: {query:?} -> {e}"),
            }
            answered(turn, r);
        });
    if spawned.is_err() {
        answered(turn, Err(text("Could not start the search").into()));
    }
}

fn answered(turn: u64, r: Result<Vec<Found>, String>) {
    change(|s| {
        if s.asked != turn {
            return;
        }
        s.searching = false;
        match r {
            Ok(v) => s.found = v,
            Err(e) => s.note = e,
        }
    });
}

// The shell's calls (v0.4's, same meaning).

/// `cinder_radio.txt`'s text, after [`ACT_OPEN`].
///
/// # Safety
/// `text` is a NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_radio_stations(text: *const c_char) {
    let list = netradio::parse_stations(&crate::words(text));
    change(|s| s.stations = list);
}

/// The player's status (`state=`, `station=`, `title=`, `note=` lines).
///
/// # Safety
/// `text` is a NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_radio_status(text: *const c_char) {
    let text = crate::words(text);
    let st = netradio::parse_status(&text);
    // A song from a media server (-3) or a DLNA controller (-2) is not one of the stations.
    let mine = !text.lines().any(|l| l.trim().starts_with("station=-"));
    crate::servers::status(&text);
    // The controller's view of its song: without it a Pause is taken for a Stop (12-21).
    cinder_core::renderer::radio_status(&text);
    // It stopped by itself: say why wherever the user is. The page's card says it too.
    let why = (st.state == State::Off && !st.note.is_empty()).then(|| st.note.clone());
    change(|s| s.status = if mine { st } else { Status::default() });
    if let Some(why) = why {
        crate::with_ui(|u| {
            u.say(&why);
            0
        });
    }
}

/// After [`ACT_PLAY`]: the station's link into `buf` (NUL-terminated), once. Returns its number, or
/// -1 when none waits or it does not fit.
///
/// # Safety
/// `buf` must be valid for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cinder_take_radio(buf: *mut c_char, cap: libc::c_int) -> libc::c_int {
    let picked = with(|s| {
        let n = s.now.clone().filter(|_| s.pick);
        s.pick = false;
        n
    });
    match picked {
        Some((i, st)) if (st.url.len() as libc::c_int) < cap => {
            crate::put(&st.url, buf, cap);
            i as libc::c_int
        }
        _ => -1,
    }
}

/// Dev channel: pick saved station `idx` (`cinder_take_radio` then plays it). 1 = done.
#[no_mangle]
pub extern "C" fn cinder_dev_radio(idx: libc::c_int) -> libc::c_int {
    let then = choose(Do::Station(idx.max(0) as usize), false);
    matches!(then, Then::Play(_)) as libc::c_int
}

#[cfg(test)]
pub fn reset() {
    *LIVE.lock().unwrap() = None;
    let _ = std::fs::remove_file(file());
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &std::ffi::CStr = c"# mine\nA | http://a.com/1\nB | http://b.com/2\n";

    fn take() -> (i32, String) {
        let mut b = [0 as c_char; 600];
        let i = unsafe { cinder_take_radio(b.as_mut_ptr(), 600) };
        let s = unsafe { std::ffi::CStr::from_ptr(b.as_ptr()) };
        (i, s.to_string_lossy().into_owned())
    }

    #[test]
    fn a_station_plays_says_what_is_on_and_stops() {
        let _turn = crate::settings::fresh();
        reset();
        unsafe { cinder_set_radio_stations(LIST.as_ptr()) };
        assert_eq!(tile_sub(), "2 saved");
        assert_eq!(take().0, -1, "nothing picked");
        assert_eq!(choose(Do::Station(1), false), Then::Play(ACT_PLAY));
        assert!(busy());
        assert_eq!(take(), (1, "http://b.com/2".into()));
        assert_eq!(take().0, -1, "once");
        unsafe { cinder_set_radio_status(c"state=playing\nstation=1\ntitle=X - Y\n".as_ptr()) };
        assert_eq!(now(), (Some("B".into()), "X - Y".into()));
        let r = rows();
        assert_eq!(
            (r[2].0.sub.as_str(), r[3].0.sub.as_str()),
            ("a.com", "X - Y")
        );
        assert_eq!(r[3].0.kind, Kind::Card(Glyph::Radio, "Stop".into(), true));
        // Next and back go round the saved ones.
        assert_eq!(step(1), Some(ACT_PLAY));
        assert_eq!(take().0, 0);
        assert_eq!(step(-1), Some(ACT_PLAY));
        assert_eq!(take().0, 1);
        assert_eq!(choose(Do::Station(1), true), Then::Act(ACT_STOP));
        // It failed: the card says why.
        unsafe { cinder_set_radio_status(c"state=off\nnote=No answer\n".as_ptr()) };
        assert_eq!(rows()[3].0.sub, "No answer");
        reset();
        assert_eq!(step(1), None, "nothing plays");
    }

    #[test]
    fn a_found_station_plays_unsaved_and_save_keeps_it() {
        let _turn = crate::settings::fresh();
        reset();
        std::fs::write(file(), LIST.to_bytes()).unwrap();
        unsafe { cinder_set_radio_stations(LIST.as_ptr()) };
        with(|s| (s.asked, s.searching, s.query) = (2, true, "jazz".into()));
        let one = Found {
            name: "Jazz".into(),
            url: "http://j.com/3".into(),
            sub: "MP3 128".into(),
        };
        answered(1, Ok(vec![]));
        assert!(busy(), "an older search's answer is dropped");
        answered(2, Ok(vec![one]));
        assert_eq!(found_rows()[0].0.label, "Stations for jazz");
        assert_eq!(choose(Do::Found(0), false), Then::Play(ACT_PLAY));
        assert_eq!(take(), (UNSAVED as i32, "http://j.com/3".into()));
        assert_eq!(with(|s| s.stations.len()), 2, "played, not kept");
        assert_eq!(
            choose(Do::Found(0), true),
            Then::Say("Saved to Internet radio")
        );
        assert_eq!(
            found_rows()[1].0.kind,
            Kind::Card(Glyph::Radio, "Saved".into(), true)
        );
        let body = std::fs::read_to_string(file()).unwrap();
        assert!(body.starts_with("# mine\n") && body.ends_with("Jazz | http://j.com/3\n"));
        assert_eq!(
            choose(Do::Found(0), true),
            Then::Say("It is in Internet radio already")
        );
        assert_eq!(add_address("not a link"), "That is not a link to a station");
        assert_eq!(add_address("k.org/live.mp3"), "Saved to Internet radio");
        assert_eq!(with(|s| s.stations[3].name.clone()), "k.org");
        reset();
    }
}
