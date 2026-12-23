//! Wi-Fi ▸ Media servers: DLNA servers on the network, their folders, and a folder's songs played
//! one after the other. The network and the song list are `cinder_core::media`, v0.4's; the stream
//! is the shell's, as radio station -3, and it asks what to play once a second
//! ([`cinder_renderer_take`]). While a server's song is on the shell says "library" as the live
//! source, so the keys ([`carry`]) and Now Playing ([`view`]) are this file's.

use crate::radio::row;
use crate::ui;
use cinder_core::media::{self, Entry, Server};
use cinder_core::{art_load, cast};
use cinder_ui::art::Image;
use cinder_ui::i18n::text;
use cinder_ui::parts5::Chip;
use cinder_ui::set5::{Glyph, Kind, Row};
use std::ffi::c_char;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// How many entries of a folder are listed at once, with steps to the rest. Laying out a page
/// measures every row, each time it is drawn, and the one core is slow.
const SHOWN: usize = 200;

/// A folder, or a search's results, as one level of the page.
#[derive(Default)]
struct Level {
    title: String,
    entries: Vec<Entry>,
    /// The server has not answered yet.
    wait: bool,
    /// Why it has no entries.
    note: String,
    /// The first entry listed ([`SHOWN`] from here).
    from: usize,
}

#[derive(Default)]
struct Live {
    servers: Vec<Server>,
    looking: bool,
    /// Why the look failed.
    note: String,
    /// The server the levels are of.
    server: Option<Server>,
    /// `levels[d - 1]` is [`Page::Folder`]`(d)`.
    levels: Vec<Level>,
    /// Which look, and which folder, is the latest: an older one's answer is dropped.
    looked: u64,
    opened: u64,
    /// The cover of the song playing: its link, and the picture once it has come.
    cover: Option<(String, Option<Image>)>,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static REV: AtomicU64 = AtomicU64::new(0);

fn with<R>(f: impl FnOnce(&mut Live) -> R) -> R {
    f(LIVE.lock().unwrap().get_or_insert_with(Live::default))
}

fn change<R>(f: impl FnOnce(&mut Live) -> R) -> R {
    let r = with(f);
    touch();
    r
}

/// Something a page or Now Playing shows changed.
fn touch() {
    REV.fetch_add(1, Ordering::SeqCst);
}

/// The screen's change counter; with `now_playing` it also moves each second the song plays, and
/// stands still while it is paused or none is on.
pub fn rev(now_playing: bool) -> u64 {
    let secs = match media::position() {
        Some((ms, false)) if now_playing => ms as u64 / 1000,
        _ => 0,
    };
    (REV.load(Ordering::SeqCst) << 20) + secs
}

/// A server's song is on (or paused).
pub fn on() -> bool {
    media::active()
}

/// How many folders are open, the deepest being [`Page::Folder`] of this.
pub fn depth() -> usize {
    with(|s| s.levels.len())
}

/// A look or a folder is under way (the ring in the status bar).
pub fn busy() -> bool {
    with(|s| s.looking || s.levels.last().is_some_and(|l| l.wait))
}

/// The Wi-Fi page's tile.
pub fn tile_sub() -> String {
    with(|s| match (s.looking, s.servers.len()) {
        (true, _) => text("Looking\u{2026}").to_string(),
        (_, 0) => text("None found yet").to_string(),
        (_, n) => cinder_ui::ui_format!("{n} found", n = n),
    })
}

/// A folder page's title: the folder's name, or what was searched for.
pub fn title(depth: usize) -> String {
    with(|s| s.levels.get(depth.wrapping_sub(1)).map(|l| l.title.clone())).unwrap_or_default()
}

/// What a tap does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Look,
    /// Open the server at this place in the list.
    Server(usize),
    /// Open the folder, or play the song, at this place of the level (depth, index).
    Entry(usize, usize),
    /// Search the server.
    Search,
    /// List the level (its depth) from this entry on.
    From(usize, usize),
}

/// What the screen does about a tap.
#[derive(PartialEq, Eq, Debug)]
pub enum Then {
    /// Show this level of folders.
    Go(usize),
    /// A song starts: show Now Playing.
    Play,
    Act(i32),
    Type,
    /// The page's rows are others now: show them from the top.
    Top,
}

/// The servers (depth 0) or a level's entries (depth 1 and on).
pub fn rows(depth: usize) -> Vec<(Row, Option<Do>)> {
    let on = media::now().map(|n| n.0.url);
    with(|s| match depth {
        0 => server_rows(s),
        d => folder_rows(s, d, on.as_deref()),
    })
}

fn server_rows(s: &Live) -> Vec<(Row, Option<Do>)> {
    if crate::wifi::offline() {
        return vec![(
            row(text("Join a Wi-Fi network first"), "", Kind::Note),
            None,
        )];
    }
    let mut out = Vec::new();
    for (i, sv) in s.servers.iter().enumerate() {
        let card = Kind::Card(Glyph::Server, text("Open").to_string(), false);
        out.push((row(&sv.name, "", card), Some(Do::Server(i))));
    }
    if s.looking {
        let words = text("Looking for media servers\u{2026}");
        out.push((row(words, "", Kind::Note), None));
        return out;
    }
    let again = if s.servers.is_empty() {
        let (head, sub) = match s.note.is_empty() {
            true => (
                text("No media servers found"),
                text("The player looks for DLNA servers on this Wi-Fi network"),
            ),
            false => (text("The search failed"), s.note.as_str()),
        };
        out.push((row(head, sub, Kind::Hero(Glyph::Server)), None));
        let check = text("Check the server is on, and on the same network as the player.");
        out.push((row(check, "", Kind::Note), None));
        Kind::Button(Chip::On)
    } else {
        Kind::Button(Chip::Off)
    };
    out.push((row(text("Look again"), "", again), Some(Do::Look)));
    out
}

fn folder_rows(s: &Live, depth: usize, on: Option<&str>) -> Vec<(Row, Option<Do>)> {
    let note = |w: &str| (row(w, "", Kind::Note), None);
    let Some(l) = s.levels.get(depth - 1) else {
        return vec![note(text("This folder holds no tracks."))];
    };
    if l.wait {
        return vec![note(text("Opening\u{2026}"))];
    }
    if !l.note.is_empty() {
        let head = (row(text("Could not open it"), "", Kind::Sec), None);
        return vec![head, note(&l.note)];
    }
    let mut out = Vec::new();
    if depth == 1 {
        let sub = text("By title, artist or album");
        let search = row(text("Search this server"), sub, Kind::Act(false));
        out.push((search, Some(Do::Search)));
    }
    let all = l.entries.len();
    let step = |word: &str, from: usize| {
        let to = (from + SHOWN).min(all);
        let sub = cinder_ui::ui_format!("{a} to {b} of {n}", a = from + 1, b = to, n = all);
        let r = row(text(word), &sub, Kind::Act(false));
        (r, Some(Do::From(depth, from)))
    };
    if l.from > 0 {
        out.push(step("Show the ones before", l.from - SHOWN));
    }
    for (i, e) in l.entries.iter().enumerate().skip(l.from).take(SHOWN) {
        let r = match e {
            // Says so, and does nothing: no button.
            Entry::Song(song) if song.url.is_empty() => {
                let sub = text("Not a format the player plays");
                let card = Kind::Card(Glyph::Note, String::new(), false);
                out.push((row(&song.title, sub, card), None));
                continue;
            }
            Entry::Folder { title, count, .. } => {
                let sub = count.map(|n| cinder_ui::ui_format!("{n} items", n = n));
                let card = Kind::Card(Glyph::Folder, text("Open").to_string(), false);
                row(title, &sub.unwrap_or_default(), card)
            }
            Entry::Song(song) => {
                let here = on.is_some_and(|u| u == song.url);
                let sub = match (song.artist.is_empty(), song.album.is_empty()) {
                    (true, _) => song.album.clone(),
                    (_, true) => song.artist.clone(),
                    _ => format!("{}, {}", song.artist, song.album),
                };
                let word = text(["Play", "Stop"][here as usize]).to_string();
                row(&song.title, &sub, Kind::Card(Glyph::Note, word, here))
            }
        };
        out.push((r, Some(Do::Entry(depth, i))));
    }
    if l.entries.is_empty() {
        out.push(note(text("This folder holds no tracks.")));
    } else {
        if l.from + SHOWN < all {
            out.push(step("Show more", l.from + SHOWN));
        }
        out.push(note(text(
            "Songs stream over Wi-Fi. Nothing is copied to the player.",
        )));
    }
    out
}

/// Opening the page: look for servers when there is no list yet.
pub fn opened() {
    if !crate::wifi::offline() && with(|s| s.servers.is_empty() && !s.looking) {
        look();
    }
}

/// Look for servers, on a thread of its own (the network takes seconds).
fn look() {
    let turn = change(|s| {
        s.looking = true;
        s.note.clear();
        s.looked += 1;
        s.looked
    });
    let spawned = std::thread::Builder::new()
        .name("cinder-servers".into())
        .stack_size(192 * 1024)
        .spawn(move || looked(turn, media::discover(Duration::from_millis(3000))));
    if spawned.is_err() {
        looked(turn, Err(text("Could not start the search").into()));
    }
}

fn looked(turn: u64, r: Result<Vec<Server>, String>) {
    change(|s| {
        if s.looked != turn {
            return;
        }
        s.looking = false;
        match r {
            Ok(v) => s.servers = v,
            Err(e) => s.note = e,
        }
    });
}

/// Make level `depth` the one waiting for an answer; the turn it is, and the server to ask.
fn begin(depth: usize, title: &str) -> Option<(Server, u64)> {
    change(|s| {
        s.opened += 1;
        s.levels.truncate(depth - 1);
        s.levels.push(Level {
            title: title.to_string(),
            wait: true,
            ..Default::default()
        });
        s.server.clone().map(|sv| (sv, s.opened))
    })
}

/// Browse folder `id` (or, with none, search for `title`) as level `depth`.
fn open(depth: usize, title: String, id: Option<String>) {
    let Some((sv, turn)) = begin(depth, &title) else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("cinder-servers".into())
        .stack_size(192 * 1024)
        .spawn(move || {
            let r = match &id {
                Some(id) => media::browse(&sv, id),
                None => media::search(&sv, &title),
            };
            opened_level(turn, depth, r);
        });
    if spawned.is_err() {
        opened_level(turn, depth, Err(text("Could not start the search").into()));
    }
}

fn opened_level(turn: u64, depth: usize, r: Result<Vec<Entry>, String>) {
    change(|s| {
        if s.opened != turn {
            return;
        }
        let Some(l) = s.levels.get_mut(depth - 1) else {
            return;
        };
        l.wait = false;
        match r {
            Ok(v) => l.entries = v,
            Err(e) => l.note = e,
        }
    });
}

/// Search the server for `query`, from level `from`: the results are the level after it.
pub fn search(from: usize, query: &str) {
    open(from + 1, query.trim().to_string(), None);
}

/// Carry a tap out.
pub fn choose(d: Do) -> Then {
    match d {
        Do::Look => {
            if !with(|s| s.looking) {
                look();
            }
            Then::Act(0)
        }
        Do::Search => Then::Type,
        Do::From(depth, from) => {
            change(|s| s.levels[depth - 1].from = from);
            Then::Top
        }
        Do::Server(i) => {
            let Some(sv) = with(|s| s.servers.get(i).cloned()) else {
                return Then::Act(0);
            };
            let name = sv.name.clone();
            change(|s| {
                s.server = Some(sv);
                s.levels.clear();
            });
            open(1, name, Some("0".into()));
            Then::Go(1)
        }
        Do::Entry(depth, i) => {
            let e = with(|s| {
                s.levels
                    .get(depth - 1)
                    .and_then(|l| l.entries.get(i).cloned())
            });
            match e {
                Some(Entry::Folder { id, title, .. }) => {
                    open(depth + 1, title, Some(id));
                    Then::Go(depth + 1)
                }
                Some(Entry::Song(song)) => {
                    // The song on stops it (the shell ends the stream on the stop).
                    if media::now().is_some_and(|n| n.0.url == song.url) {
                        return Then::Act(crate::radio::ACT_STOP);
                    }
                    // The player takes the music back from a speaker.
                    crate::speakers::let_go();
                    crate::receiver::end();
                    change(|s| media::play_from(&s.levels[depth - 1].entries, i));
                    Then::Play
                }
                None => Then::Act(0),
            }
        }
    }
}

/// What a key or a tap asks for, while a server's song is on: the transport is the server's, and
/// whatever else takes the sound ends the list first (its "off" would start the next song).
pub fn carry(act: i32) -> i32 {
    if !media::active() {
        return act;
    }
    match act {
        ui::ACT_PLAYPAUSE => media::toggle(),
        ui::ACT_NEXT => _ = media::skip(1),
        ui::ACT_PREV => _ = media::skip(-1),
        ui::ACT_PLAY_INDEX | crate::radio::ACT_PLAY | crate::radio::ACT_STOP => return stop(act),
        crate::usbdac::ACT_TOGGLE => return stop(act),
        crate::fm::ACT_POWER if crate::fm::on() => return stop(act),
        _ => return act,
    }
    touch();
    ui::ACT_NONE
}

/// Forget the list, and hand `act` on.
fn stop(act: i32) -> i32 {
    media::stop();
    touch();
    act
}

/// A speaker takes the sound: the list goes. Was it on? (Then the stream is to be stopped.)
pub fn end() -> bool {
    let was = media::active();
    if was {
        stop(0);
    }
    was
}

/// The shell's radio status: a song's end starts the next one. A failure's words are the radio's
/// to say (`radio.rs`), so the reason is not used here.
pub fn status(text: &str) {
    media::on_status(text);
    touch();
}

/// What the shell fetches once a second: a controller's ask (`play_to::take`, codes 1–4), else
/// [`media::take`]: 5 = play the URL in `buf` as station
/// -3, 6 = pause it, 7 = go on (the URL is for when the stream ended meanwhile), 0 = nothing.
///
/// # Safety
/// `buf` must be valid for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cinder_renderer_take(buf: *mut c_char, cap: libc::c_int) -> libc::c_int {
    // A controller's ask comes before a media server's, as v0.4.
    let (code, url) = match crate::play_to::take() {
        Some(ask) => ask,
        None => match media::take() {
            Some(media::Ask::Play(u)) => (5, u),
            Some(media::Ask::Pause) => (6, String::new()),
            Some(media::Ask::Resume(u)) => (7, u),
            None => return 0,
        },
    };
    // A link that does not fit is not played, as v0.4.
    if buf.is_null() || cap <= 0 || url.len() >= cap as usize {
        return 0;
    }
    crate::put(&url, buf, cap);
    code
}

/// Once a second: fetch the cover of the song playing, when it is not the one held.
pub fn tick() {
    if !media::active() {
        return;
    }
    let Some((song, ..)) = media::now() else {
        return;
    };
    let url = song.art;
    if url.is_empty() || with(|s| s.cover.as_ref().is_some_and(|c| c.0 == url)) {
        return;
    }
    with(|s| s.cover = Some((url.clone(), None)));
    // The picture is fetched and scaled off the screen's thread.
    let _ = std::thread::Builder::new()
        .name("cinder-servers-art".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let got = cast::http_bytes("GET", &url, &[], "").ok();
            let img = got
                .filter(|g| g.0 == 200)
                .and_then(|g| art_load::decode(&g.1));
            if let Some(img) = img {
                let img = img.center_square().scaled_to(480, 480);
                change(|s| match s.cover.as_mut() {
                    Some(c) if c.0 == url => c.1 = Some(img),
                    _ => {}
                });
            }
        });
}

/// The marker on a song's art key once its own cover has come.
const COVER: &str = " cover";

/// This art key of [`view`]'s names a cover the server sent.
pub fn has_cover(art: &str) -> bool {
    on() && art.starts_with("srv ") && art.ends_with(COVER)
}

/// An id under zero for that cover, for the caches that keep one scaled.
pub fn cover_id(art: &str) -> i64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    art.hash(&mut h);
    h.finish() as i64 | i64::MIN
}

/// The album of the song playing.
pub fn album() -> String {
    media::now().map(|n| n.0.album).unwrap_or_default()
}

/// The server's cover for the art key [`view`] gave, at `edge`; None draws the generated one.
pub fn cover(art: &str, edge: i32) -> Option<Image> {
    has_cover(art).then_some(())?;
    let img = with(|s| s.cover.as_ref().and_then(|c| c.1.clone()))?;
    Some(img.scaled_to(edge as usize, edge as usize))
}

/// Now Playing's words while a server's song is on: the shell says "library", and the library's
/// own song is not what is heard. None when none is on.
pub fn view(s: &crate::backend::Snapshot) -> Option<crate::backend::Snapshot> {
    use cinder_core::library::fmt_time;
    let (song, ..) = media::now()?;
    let (pos, paused) = media::position()?;
    let known = song.dur_ms > 0;
    let own = with(|s| {
        s.cover
            .as_ref()
            .is_some_and(|c| c.0 == song.art && c.1.is_some())
    });
    Some(crate::backend::Snapshot {
        title: song.title,
        artist: song.artist,
        // The codec's place: the stream's own is not known.
        badge: "NET".into(),
        art: format!("srv {}{}", song.url, if own { COVER } else { "" }),
        uri: String::new(),
        now_id: None,
        playing: !paused,
        // A song of no known length has no bar to claim and no time left.
        progress: if known {
            (pos as f32 / song.dur_ms as f32).clamp(0.0, 1.0)
        } else {
            0.0
        },
        elapsed: fmt_time(pos),
        remaining: if known {
            format!("-{}", fmt_time((song.dur_ms - pos).max(0)))
        } else {
            String::new()
        },
        // Nothing to seek in: the stream is the server's.
        total_ms: 0,
        pos_ms: 0,
        pos_at: None,
        lyrics: None,
        ..s.clone()
    })
}

#[cfg(test)]
pub fn reset() {
    *LIVE.lock().unwrap() = None;
    media::stop();
}

/// `n` folders open, for a test of where Now Playing's title leads.
#[cfg(test)]
pub fn fake_levels(n: usize) {
    with(|s| s.levels = (0..n).map(|_| Level::default()).collect());
}

/// One open folder of `n` songs, for the pictures and the memory counts (`ui/scene_tests.rs`).
#[cfg(test)]
pub fn fake_folder(n: usize) {
    let entry = |i| {
        Entry::Song(cinder_core::media::Song {
            title: format!("Track {i}"),
            artist: "Artist".into(),
            album: "Album".into(),
            url: format!("http://nas/{i}"),
            dur_ms: 200_000,
            ..Default::default()
        })
    };
    with(|s| {
        s.server = Some(Server {
            name: "NAS".into(),
            cd: "http://nas/cd".into(),
        });
        s.levels = vec![Level {
            title: "NAS".into(),
            entries: (1..=n).map(entry).collect(),
            ..Default::default()
        }];
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use cinder_core::media::Song;

    fn song(n: u32, url: &str) -> Entry {
        Entry::Song(Song {
            title: format!("T{n}"),
            artist: "A".into(),
            album: "B".into(),
            url: url.into(),
            dur_ms: 200_000,
            ..Default::default()
        })
    }

    /// Three songs (the second cannot be played) as the first level, and the first one started.
    fn playing() {
        reset();
        let v = vec![song(1, "http://s/1"), song(2, ""), song(3, "http://s/3")];
        with(|s| {
            s.server = Some(Server {
                name: "NAS".into(),
                cd: "http://s/cd".into(),
            });
            s.levels = vec![Level {
                title: "NAS".into(),
                entries: v,
                ..Default::default()
            }];
        });
        assert_eq!(choose(Do::Entry(1, 0)), Then::Play);
        unsafe { cinder_set_radio_status(c"state=playing\nstation=-3\n".as_ptr()) };
    }

    fn take() -> (i32, String) {
        let mut b = [0 as c_char; 600];
        let code = unsafe { cinder_renderer_take(b.as_mut_ptr(), 600) };
        let s = unsafe { std::ffi::CStr::from_ptr(b.as_ptr()) };
        (code, s.to_string_lossy().into_owned())
    }

    use crate::radio::cinder_set_radio_status;

    #[test]
    fn the_network_pages_ask_for_wifi_first_and_do_not_search() {
        let _turn = crate::settings::fresh();
        crate::wifi::cinder_set_wifi_installed(1);
        let first = || {
            [
                crate::radio::rows()[0].0.label.clone(),
                rows(0)[0].0.label.clone(),
                crate::speakers::rows()[0].0.label.clone(),
            ]
        };
        assert_eq!(first(), ["Join a Wi-Fi network first"; 3].map(String::from));
        opened();
        assert!(!with(|s| s.looking), "no search while offline");
        let up = c"state=connected\nssid=6162\nip=127.0.0.1\n";
        unsafe { crate::wifi::cinder_set_wifi_status(up.as_ptr(), c"".as_ptr()) };
        assert!(first().iter().all(|l| l != "Join a Wi-Fi network first"));
    }

    #[test]
    fn the_pages_say_what_is_going_on() {
        let _turn = crate::settings::fresh();
        reset();
        let first = |d| rows(d).into_iter().map(|r| r.0.label).collect::<Vec<_>>();
        looked(0, Ok(vec![]));
        assert_eq!(
            first(0),
            [
                "No media servers found",
                "Check the server is on, and on the same network as the player.",
                "Look again"
            ]
        );
        with(|s| s.looking = true);
        assert_eq!(first(0), ["Looking for media servers\u{2026}"]);
        assert!(busy());
        looked(0, Err("no route".into()));
        assert_eq!(
            (first(0)[0].as_str(), rows(0)[0].0.sub.as_str()),
            ("The search failed", "no route")
        );
        let sv = Server {
            name: "NAS".into(),
            cd: "http://s/cd".into(),
        };
        looked(0, Ok(vec![sv]));
        assert_eq!(rows(0)[0].1, Some(Do::Server(0)));
        assert_eq!(tile_sub(), "1 found");
        // A folder: waiting, then its songs (one the player cannot play), then the notes.
        with(|s| s.server = s.servers.first().cloned());
        begin(1, "NAS");
        assert_eq!(first(1), ["Opening\u{2026}"]);
        assert!(busy());
        let folder = Entry::Folder {
            id: "1".into(),
            title: "Albums".into(),
            count: Some(12),
        };
        opened_level(1, 1, Ok(vec![folder, song(1, "http://s/1"), song(2, "")]));
        let r = rows(1);
        assert_eq!(r[0].0.label, "Search this server");
        assert_eq!(r[1].0.sub, "12 items");
        assert_eq!(r[2].0.sub, "A, B");
        assert_eq!(r[3].0.sub, "Not a format the player plays");
        assert_eq!(
            r[4].0.label,
            "Songs stream over Wi-Fi. Nothing is copied to the player."
        );
        assert_eq!(r[3].1, None);
        // A long folder comes in steps, and every entry is in one of them.
        let many = (0..SHOWN + 5)
            .map(|n| song(n as u32, "http://s/x"))
            .collect();
        opened_level(1, 1, Ok(many));
        let r = rows(1);
        assert_eq!(r.len(), 1 + SHOWN + 2);
        let more = &r[SHOWN + 1];
        assert_eq!(more.0.sub, "201 to 205 of 205");
        assert_eq!(choose(more.1.unwrap()), Then::Top);
        let r = rows(1);
        assert_eq!(r[1].0.sub, "1 to 200 of 205");
        assert_eq!(r[2].1, Some(Do::Entry(1, SHOWN)));
        assert_eq!(r.len(), 1 + 1 + 5 + 1);
        reset();
    }

    #[test]
    fn a_late_answer_is_dropped() {
        let _turn = crate::settings::fresh();
        reset();
        with(|s| {
            s.server = Some(Server {
                name: "NAS".into(),
                cd: String::new(),
            })
        });
        begin(1, "NAS");
        begin(2, "Albums");
        opened_level(1, 1, Ok(vec![song(1, "http://s/1")]));
        assert!(with(|s| s.levels[1].wait && s.levels[0].entries.is_empty()));
        opened_level(2, 2, Ok(vec![song(2, "http://s/2")]));
        assert!(with(|s| !s.levels[1].wait && s.levels[1].entries.len() == 1));
        with(|s| s.looking = true);
        looked(5, Ok(vec![]));
        assert!(busy(), "an older look's answer is dropped");
        reset();
    }

    #[test]
    fn a_songs_end_starts_the_next_and_pause_goes_on() {
        let _turn = crate::settings::fresh();
        playing();
        assert_eq!(take(), (5, "http://s/1".into()));
        assert_eq!(take().0, 0, "once");
        // The one the player cannot play is skipped.
        unsafe { cinder_set_radio_status(c"state=off\nstation=-3\n".as_ptr()) };
        assert_eq!(take(), (5, "http://s/3".into()));
        assert_eq!(
            rows(1)[3].0.kind,
            Kind::Card(Glyph::Note, "Stop".into(), true)
        );
        // The pause key holds the stream; the next press goes on, with the link for a dead one.
        assert_eq!(carry(ui::ACT_PLAYPAUSE), 0);
        assert_eq!(take().0, 6);
        assert_eq!(carry(ui::ACT_PLAYPAUSE), 0);
        assert_eq!(take(), (7, "http://s/3".into()));
        let mut small = [0 as c_char; 4];
        carry(ui::ACT_PLAYPAUSE);
        assert_eq!(unsafe { cinder_renderer_take(small.as_mut_ptr(), 4) }, 6);
        carry(ui::ACT_PLAYPAUSE);
        assert_eq!(
            unsafe { cinder_renderer_take(small.as_mut_ptr(), 4) },
            0,
            "no room"
        );
        reset();
    }

    #[test]
    fn the_keys_go_to_the_server_and_what_takes_the_sound_ends_the_list() {
        let _turn = crate::settings::fresh();
        playing();
        take();
        assert_eq!(carry(ui::ACT_NEXT), 0);
        assert_eq!(take(), (5, "http://s/3".into()));
        assert_eq!(carry(ui::ACT_PREV), 0);
        assert_eq!(take(), (5, "http://s/1".into()));
        assert_eq!(carry(ui::ACT_VOLUP), ui::ACT_VOLUP, "not the transport");
        for act in [
            ui::ACT_PLAY_INDEX,
            crate::radio::ACT_PLAY,
            crate::radio::ACT_STOP,
        ] {
            playing();
            assert_eq!(carry(act), act);
            assert!(!on(), "{act} ends the list");
        }
        assert_eq!(carry(ui::ACT_NEXT), ui::ACT_NEXT, "the library's again");
        reset();
    }

    #[test]
    fn the_radio_does_not_claim_a_servers_song() {
        let _turn = crate::settings::fresh();
        crate::radio::reset();
        unsafe { crate::radio::cinder_set_radio_stations(c"A | http://a.com/1\n".as_ptr()) };
        assert_eq!(
            crate::radio::choose(crate::radio::Do::Station(0), false),
            crate::radio::Then::Play(71)
        );
        unsafe { cinder_set_radio_status(c"state=playing\nstation=0\n".as_ptr()) };
        assert_eq!(crate::radio::tile_sub(), "A");
        unsafe { cinder_set_radio_status(c"state=connecting\nstation=-3\n".as_ptr()) };
        assert_eq!(crate::radio::tile_sub(), "1 saved");
        assert!(!crate::radio::busy());
        crate::radio::reset();
    }

    #[test]
    fn now_playing_is_the_songs_and_the_paused_screen_asks_for_nothing() {
        let _turn = crate::settings::fresh();
        let blank = crate::backend::Snapshot::default();
        reset();
        assert!(view(&blank).is_none());
        playing();
        let v = view(&blank).unwrap();
        assert_eq!(
            (v.title.as_str(), v.artist.as_str(), v.badge.as_str()),
            ("T1", "A", "NET")
        );
        assert_eq!((v.total_ms, v.now_id, v.uri.as_str()), (0, None, ""));
        assert!(v.remaining.starts_with('-') && v.playing);
        // No length: no time left and no bar.
        reset();
        let unknown = Entry::Song(Song {
            url: "http://s/u".into(),
            ..Default::default()
        });
        assert!(media::play_from(&[unknown], 0));
        unsafe { cinder_set_radio_status(c"state=playing\nstation=-3\n".as_ptr()) };
        let v = view(&blank).unwrap();
        assert_eq!((v.remaining.as_str(), v.progress), ("", 0.0));
        // Playing it redraws each second; paused, or with nothing on, it does not.
        let a = rev(true);
        std::thread::sleep(Duration::from_millis(1100));
        assert_ne!(a, rev(true));
        assert_eq!(rev(false), rev(false));
        carry(ui::ACT_PLAYPAUSE);
        let b = rev(true);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(b, rev(true));
        reset();
        let c = rev(true);
        assert_eq!(c, rev(true));
    }
}
