//! The Shelf's data: what a pin opens (and what list is playing), the pins, and the Up Nexts set
//! aside. Pins live in `cinder_v5.conf`; the set-aside lists in `shelf5.conf`, beside v0.4's
//! `queue.conf` and in its format.

use crate::backend::{Files, Snapshot};
use crate::moods::Mix;
use crate::pages::find_album;
use crate::prefs::Group;
use crate::queue::{renumber::Moves, Queue};
use crate::resume::{self, paths::Keys, Saved};
use crate::{settings, sound, wifi};
use cinder_core::art_cache::key_of;
use cinder_ui::i18n::text;
use cinder_ui::icons;
use cinder_ui::lib5::View;
use cinder_ui::model::SongRow;
use cinder_ui::sheet5::Icon;
use cinder_ui::shelf5::PINS;
use cinder_ui::song_lists::{album_shown, artist_shown};

pub use cinder_ui::shelf5::CARRY;

/// A page of its own, with nothing to look up before it opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Moods,
    /// Play for…'s choices. A list it made is [`Place::PlayFor`].
    PlayFor,
    Fm,
    UsbDac,
    Books,
    Receiver,
}

/// Somewhere to come back to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A mood's songs, or the songs like one.
    Mix(crate::moods::Mix),
    Spot(Spot),
    Wifi(wifi::Page),
    /// A folder of the Library's Folders, by its path.
    Folder(String),
    /// An audiobook, by its folder.
    Book(String),
    /// The album's id, and its name where the id is unknown (0).
    Album(i64, String),
    Artist(String),
    Playlist(i64, String),
    View(View),
    Search,
    /// A song, and the ms in it.
    Moment(i64, i32),
    UpNext,
    /// The liked songs: Library's songs with the Liked filter on.
    Liked,
    Lyrics,
    Bt,
    Settings(Group),
    Sound(sound::Page),
    /// A Play for… list: made at this unix ms, for this many minutes. Each is its own place, so a
    /// second one is set aside beside the first; it opens nothing. The page it is made on is pinned as
    /// [`Spot::PlayFor`].
    PlayFor {
        made: i64,
        mins: u32,
    },
}

const VIEWS: [(&str, View); 5] = [
    ("songs", View::Songs),
    ("albums", View::Albums),
    ("artists", View::Artists),
    ("playlists", View::Playlists),
    ("folders", View::Folders),
];
/// Every page of Settings but the first start's.
const GROUPS: [(&str, Group); 27] = [
    ("all", Group::All),
    ("look", Group::Look),
    ("playback", Group::Playback),
    ("library", Group::Library),
    ("moods", Group::Moods),
    ("gestures", Group::Controls),
    ("power", Group::Power),
    ("clock", Group::Clock),
    ("system", Group::System),
    ("about", Group::About),
    ("licences", Group::Licences),
    ("device", Group::Device),
    ("storage", Group::Storage),
    ("language", Group::Language),
    ("panel", Group::Quick),
    ("power_menu", Group::Power2),
    ("themes", Group::Themes),
    ("themes_night", Group::ThemesNight),
    ("colours", Group::Colours),
    ("accent", Group::Accent),
    ("adjust", Group::Adjust),
    ("adjust_night", Group::AdjustNight),
    ("database", Group::Database),
    ("visualiser", Group::Viz),
    ("updates", Group::Updates),
    // Its own page until 12-22; a pin kept from then opens the page it moved to.
    ("zone", Group::Clock),
    ("help", Group::Help),
];
const SPOTS: [(&str, Spot); 6] = [
    ("moods", Spot::Moods),
    ("play_for", Spot::PlayFor),
    ("fm", Spot::Fm),
    ("usbdac", Spot::UsbDac),
    ("books", Spot::Books),
    ("receiver", Spot::Receiver),
];
/// Not a search's stations or a server's folder: both are gone by the next start.
const WIFI: [(&str, wifi::Page); 8] = [
    ("main", wifi::Page::Main),
    ("networks", wifi::Page::Networks),
    ("options", wifi::Page::Options),
    ("airplay", wifi::Page::AirPlay),
    ("phone", wifi::Page::Phone),
    ("radio", wifi::Page::Radio),
    ("speakers", wifi::Page::Speakers),
    ("servers", wifi::Page::Servers),
];
const SOUNDS: [(&str, sound::Page); 10] = [
    ("main", sound::Page::Main),
    ("eqs", sound::Page::Eqs),
    ("eq", sound::Page::Eq),
    ("tone", sound::Page::Tone),
    ("more", sound::Page::More),
    ("dac", sound::Page::Dac),
    ("curve", sound::Page::Curve),
    ("nc", sound::Page::Nc),
    ("scapes", sound::Page::Scapes),
    ("presets", sound::Page::Presets),
];

fn word<T: PartialEq>(all: &[(&'static str, T)], v: &T) -> &'static str {
    all.iter().find(|o| o.1 == *v).map_or("", |o| o.0)
}

fn of<T: Copy>(all: &[(&str, T)], w: &str) -> Option<T> {
    all.iter().find(|o| o.0 == w).map(|o| o.1)
}

/// A name or path as a line of the file holds it.
fn clean(s: &str) -> String {
    s.replace(['|', '\n', '\r'], " ")
}

/// Where the library has this folder.
pub fn folder_at(s: &Snapshot, path: &str) -> Option<usize> {
    (s.library.folders.iter()).position(|f| clean(&f.path) == clean(path))
}

/// Which book of `Library::books` it is.
pub fn book_at(s: &Snapshot, dir: &str) -> Option<usize> {
    (s.library.books.iter()).position(|b| clean(&b.dir) == clean(dir))
}

/// How a pin looks.
pub enum Face {
    /// The album's id, its gradient's name, and the song its cover is read from.
    Cover(i64, String, Option<i64>),
    Icon(Icon),
}

impl Place {
    /// A chapter pin opens its book. Seeking to an old moment would replace the book's
    /// current place on the next position report (#94). Use the indexed file even when
    /// the chapter came from a playlist or the queue was edited.
    pub fn pin_target(self, s: &Snapshot) -> Place {
        let Place::Moment(id, _) = self else {
            return self;
        };
        // Match Snapshot::row: a music row takes precedence over a chapter.
        if s.song(id).is_some() {
            return self;
        }
        let file = s.files.path.get(&id);
        match file.and_then(|p| cinder_core::books::book_dir(p)) {
            Some(dir) if s.library.books.iter().any(|b| b.dir == dir) => Place::Book(dir.into()),
            _ => self,
        }
    }

    /// One line of a file. The words in it lose what would break the line.
    pub fn line(&self) -> String {
        match self {
            Place::Album(id, name) => format!("album|{id}|{}", clean(name)),
            Place::Artist(name) => format!("artist|{}", clean(name)),
            Place::Playlist(id, name) => format!("playlist|{id}|{}", clean(name)),
            Place::View(v) => format!("view|{}", word(&VIEWS, v)),
            Place::Search => "search".into(),
            Place::Moment(id, ms) => format!("moment|{id}|{ms}"),
            Place::UpNext => "upnext".into(),
            Place::Liked => "liked".into(),
            Place::Lyrics => "lyrics".into(),
            Place::Bt => "bt".into(),
            Place::Settings(g) => format!("settings|{}", word(&GROUPS, g)),
            Place::Sound(p) => format!("sound|{}", word(&SOUNDS, p)),
            Place::Mix(m) => m.encode(),
            Place::Spot(p) => format!("page|{}", word(&SPOTS, p)),
            Place::Wifi(p) => format!("wifi|{}", word(&WIFI, p)),
            Place::Folder(path) => format!("folder|{}", clean(path)),
            Place::Book(dir) => format!("book|{}", clean(dir)),
            Place::PlayFor { made, mins } => format!("playfor|{made}|{mins}"),
        }
    }

    /// None: not one this build knows (a newer one's, or junk).
    pub fn parse(line: &str) -> Option<Place> {
        let f: Vec<&str> = line.trim().split('|').collect();
        let at = |i: usize| f.get(i).copied().unwrap_or("");
        let id = || at(1).parse::<i64>().ok();
        Some(match f[0] {
            "album" => Place::Album(id()?, at(2).into()),
            "artist" if !at(1).is_empty() => Place::Artist(at(1).into()),
            "playlist" => Place::Playlist(id()?, at(2).into()),
            "view" => Place::View(of(&VIEWS, at(1))?),
            "search" => Place::Search,
            "moment" => Place::Moment(id()?, at(2).parse().ok().filter(|ms| *ms >= 0)?),
            "upnext" => Place::UpNext,
            "liked" => Place::Liked,
            "lyrics" => Place::Lyrics,
            "bt" => Place::Bt,
            "settings" => Place::Settings(of(&GROUPS, at(1))?),
            "sound" => Place::Sound(of(&SOUNDS, at(1))?),
            "page" => Place::Spot(of(&SPOTS, at(1))?),
            "wifi" => Place::Wifi(of(&WIFI, at(1))?),
            "folder" if !at(1).is_empty() => Place::Folder(at(1).into()),
            "book" if !at(1).is_empty() => Place::Book(at(1).into()),
            "similar" => Place::Mix(crate::moods::Mix::Similar(id()?)),
            "mood" => Place::Mix(crate::moods::Mix::Ranked(
                *cinder_core::moods::Mood::ALL.get(at(1).parse::<usize>().ok()?)?,
            )),
            "playfor" => Place::PlayFor {
                made: id()?,
                mins: at(2).parse().ok().filter(|m| *m > 0)?,
            },
            _ => return None,
        })
    }

    /// v0.4's pin (`nav.rs`, `encode_pin`). Its other screens are not v0.5's yet.
    pub fn from_v4(line: &str) -> Option<Place> {
        let f: Vec<&str> = line.split('|').collect();
        let at = |i: usize| f.get(i).copied().unwrap_or("");
        let id = |i: usize| at(i).parse::<i64>().unwrap_or(-1);
        if f.len() < 12 {
            return None;
        }
        Some(match f[0] {
            "album" => Place::Album(id(12).max(0), at(10).into()),
            // A pin of the Albums tab with an album open names that album.
            "lib" if at(1) == "albums" && id(13) > 0 => Place::Album(id(13), at(10).into()),
            "artist" => {
                let name = Some(at(14)).filter(|n| !n.is_empty()).unwrap_or(at(10));
                Place::Artist(name.into())
            }
            "playlist" => Place::Playlist(id(15), at(10).into()),
            "lib" => Place::View(of(&VIEWS, at(1))?),
            "queue" => Place::UpNext,
            "eq" => Place::Sound(sound::Page::Eq),
            "sound" => Place::Sound(sound::Page::Main),
            "soundscape" => Place::Sound(sound::Page::Scapes),
            "bt" => Place::Bt,
            "books" => Place::Spot(Spot::Books),
            "radio" => Place::Wifi(wifi::Page::Radio),
            "fm" => Place::Spot(Spot::Fm),
            "usbdac" => Place::Spot(Spot::UsbDac),
            "rx" => Place::Spot(Spot::Receiver),
            "tone" => Place::Sound(sound::Page::Tone),
            "daceq" => Place::Sound(sound::Page::Dac),
            "volcurve" => Place::Sound(sound::Page::Curve),
            "settings" => Place::Settings(Group::All),
            _ => return None,
        })
    }

    /// The same place: a moment is its song's, wherever in it.
    pub fn same(&self, o: &Place) -> bool {
        match (self, o) {
            (Place::Album(a, n), Place::Album(b, m)) => a == b && (*a != 0 || n == m),
            (Place::Playlist(a, _), Place::Playlist(b, _))
            | (Place::Moment(a, _), Place::Moment(b, _)) => a == b,
            (Place::Folder(a), Place::Folder(b)) | (Place::Book(a), Place::Book(b)) => {
                clean(a) == clean(b)
            }
            _ => self == o,
        }
    }

    /// Its name, what it is, and how it looks. A place that is gone keeps the name it had.
    pub fn shown(&self, s: &Snapshot) -> (String, String, Face) {
        let place = |name: &str, icon: Icon| {
            let what = text("Place").to_string();
            (name.to_string(), what, Face::Icon(icon))
        };
        match self {
            Place::Album(id, name) => match find_album(s, *id, name) {
                Some(a) => {
                    let song = a.track_list.first().map(|t| t.object_id);
                    let face = Face::Cover(a.album_id, a.art.clone(), song);
                    (album_shown(&a.name).to_string(), a.artist.clone(), face)
                }
                None => (name.clone(), gone(), Face::Cover(0, name.clone(), None)),
            },
            Place::Artist(name) => {
                let r = s.library.artists.iter().find(|a| a.name == *name);
                let album = r.and_then(|a| a.album_ids.first().copied()).unwrap_or(0);
                let art = r.and_then(|a| a.arts.first().cloned()).unwrap_or_default();
                let song = find_album(s, album, &art).and_then(|a| a.track_list.first());
                let what = match r {
                    Some(_) => text("Artist").to_string(),
                    None => gone(),
                };
                let face = Face::Cover(album, art, song.map(|t| t.object_id));
                (artist_shown(name).to_string(), what, face)
            }
            Place::Playlist(id, name) => match s.playlists.iter().find(|p| p.id == *id) {
                Some(p) => {
                    let first = p.track_list.first();
                    let face = match first {
                        Some(t) => Face::Cover(t.album_id, p.art.clone(), Some(t.object_id)),
                        None => Face::Icon(icons::list_view),
                    };
                    (p.name.clone(), text("Playlist").to_string(), face)
                }
                None => (name.clone(), gone(), Face::Icon(icons::list_view)),
            },
            Place::Moment(id, ms) => match s.row(*id) {
                Some(r) => {
                    let time = cinder_core::library::fmt_time(*ms as i64);
                    let face = Face::Cover(r.album_id, r.art.clone(), Some(*id));
                    (
                        r.title.clone(),
                        cinder_ui::ui_format!("From {time}", time = time),
                        face,
                    )
                }
                None => {
                    let what = cinder_ui::i18n::text_with_key("Song", "A song, by itself");
                    (what.into(), gone(), Face::Icon(icons::note))
                }
            },
            Place::View(v) => place(&all_of(*v), icons::books),
            Place::Search => place(text("Search"), icons::search),
            Place::UpNext => place(text("Up Next"), icons::queue),
            Place::Liked => place(text("Liked"), icons::heart),
            Place::Lyrics => place(text("Lyrics"), icons::lyrics),
            Place::Bt => place(text("Bluetooth"), icons::bt),
            Place::Settings(g) => place(crate::prefs::title(*g), icons::settings),
            Place::Sound(sound::Page::Scapes) => place(text("Soundscapes"), icons::waves),
            Place::Sound(p) => place(sound::title(*p), icons::eq),
            Place::Mix(m @ Mix::Ranked(mood)) => {
                let icon = cinder_ui::set5::icon_of(crate::pages::MOOD_ICONS[*mood as usize]);
                (m.title().into(), text("Mood").into(), Face::Icon(icon))
            }
            Place::Mix(m @ Mix::Similar(id)) => {
                let song = s.song(*id).map_or_else(gone, |r| r.title.clone());
                (m.title().into(), song, Face::Icon(icons::similar))
            }
            Place::Spot(p) => {
                let (name, icon): (_, Icon) = match p {
                    Spot::Moods => ("Moods", icons::noise),
                    Spot::PlayFor => ("Play for…", icons::clock),
                    Spot::Fm => ("FM radio", icons::radio),
                    Spot::UsbDac => ("USB-DAC", icons::usb),
                    Spot::Books => ("Audiobooks", icons::book),
                    Spot::Receiver => ("Receiver", icons::headphones),
                };
                place(text(name), icon)
            }
            Place::Wifi(p) => {
                let icon: Icon = match p {
                    wifi::Page::AirPlay => icons::note,
                    wifi::Page::Phone => icons::phone,
                    wifi::Page::Radio => icons::radio,
                    wifi::Page::Speakers => icons::speaker,
                    wifi::Page::Servers => icons::server,
                    _ => icons::wifi,
                };
                place(&wifi::title(*p), icon)
            }
            Place::Folder(path) => {
                let last = || path.rsplit('/').next().unwrap_or_default().to_string();
                let (name, what) = match folder_at(s, path) {
                    Some(i) => (s.library.folders[i].name.clone(), text("Folders").into()),
                    None => (last(), gone()),
                };
                (name, what, Face::Icon(icons::folder))
            }
            Place::Book(dir) => match book_at(s, dir).map(|i| &s.library.books[i]) {
                Some(b) => {
                    let face = match b.chapters.first() {
                        Some(c) => Face::Cover(c.album_id, c.art.clone(), Some(c.object_id)),
                        None => Face::Icon(icons::book),
                    };
                    (b.title.clone(), text("Audiobook").into(), face)
                }
                None => {
                    let last = dir.rsplit('/').next().unwrap_or_default().to_string();
                    (last, gone(), Face::Icon(icons::book))
                }
            },
            Place::PlayFor { mins, .. } => {
                let time = crate::play_for::words(*mins);
                place(
                    &cinder_ui::ui_format!("Play for {time}", time = time),
                    icons::clock,
                )
            }
        }
    }

    pub fn name(&self, s: &Snapshot) -> String {
        self.shown(s).0
    }
}

fn gone() -> String {
    text("Not in the library").to_string()
}

fn all_of(v: View) -> String {
    text(match v {
        View::Songs => "All songs",
        View::Albums => "All albums",
        View::Artists => "All artists",
        View::Playlists => "All playlists",
        View::Folders => "Folders",
        View::Books => "Audiobooks",
        View::Genres => "Genres",
        View::Recent => "Recently added",
    })
    .to_string()
}

// ---- Pins ----

const KEYS: [&str; PINS] = [
    "v5_pin0", "v5_pin1", "v5_pin2", "v5_pin3", "v5_pin4", "v5_pin5",
];
/// Every slot v0.4 has.
const V4: [&str; cinder_ui::shelf::SLOTS] = ["pin0", "pin1", "pin2", "pin3", "pin4", "pin5"];

/// The pins as kept, ones this build cannot show among them. Until one is changed here, v0.4's.
fn kept() -> Vec<String> {
    let own: Vec<String> = KEYS.iter().filter_map(|k| settings::get(k)).collect();
    if !own.is_empty() {
        return own.into_iter().filter(|l| !l.is_empty()).collect();
    }
    V4.iter()
        .filter_map(|k| settings::get(k))
        .filter_map(|l| Place::from_v4(&l))
        .map(|p| p.line())
        .collect()
}

/// The pins shown, and which of the kept ones each is.
fn listed() -> Vec<(usize, Place)> {
    let parsed = kept().into_iter().enumerate();
    parsed
        .filter_map(|(i, l)| Some((i, Place::parse(&l)?)))
        .collect()
}

pub fn pins() -> Vec<Place> {
    listed().into_iter().map(|p| p.1).collect()
}

/// Resolve older chapter pins for display and taps without rewriting the saved slots.
pub fn pins_for(s: &Snapshot) -> Vec<Place> {
    pins().into_iter().map(|p| p.pin_target(s)).collect()
}

/// All six lines in one write, so an interruption leaves the old pins or the new, never some of each.
fn save(all: &[String]) -> Vec<settings::Save> {
    let line = |(i, k): (usize, &&str)| (k.to_string(), all.get(i).cloned().unwrap_or_default());
    let lines = KEYS.iter().enumerate().map(line).collect();
    settings::put(lines, vec![]).into_iter().collect()
}

/// None: all six are taken.
pub fn pin(p: &Place, s: &Snapshot) -> Option<Vec<settings::Save>> {
    let mut all = kept();
    if all.len() >= PINS {
        return None;
    }
    all.push(keyed(p, file_key(p, &s.files, &s.library.songs)));
    Some(save(&all))
}

/// Take pin `i` of the ones shown off.
pub fn unpin(i: usize) -> Vec<settings::Save> {
    let mut all = kept();
    match listed().get(i) {
        Some((k, _)) => {
            all.remove(*k);
            save(&all)
        }
        None => Vec::new(),
    }
}

/// A pin's last field: the path key (`resume/paths.rs`) of the song it names, or of one of its
/// album's. A database rebuilt while Cinder is off gives the numbers to other songs; the file stays.
const KEY: &str = "|#";

fn keyed(p: &Place, key: Option<u64>) -> String {
    key.map_or(p.line(), |k| format!("{}{KEY}{k:016x}", p.line()))
}

fn file_key(p: &Place, files: &Files, songs: &[SongRow]) -> Option<u64> {
    let song = match p {
        Place::Moment(id, _) | Place::Mix(Mix::Similar(id)) => *id,
        Place::Album(id, _) if *id != 0 => songs.iter().find(|r| r.album_id == *id)?.object_id,
        _ => return None,
    };
    files.path.get(&song).map(|p| key_of(p))
}

/// A library was read: each pin's numbers are made those its file has now, 0 (gone) while it is not
/// here. One from before pins kept a key gets its own. The answer is what to write.
pub fn follow(
    keys: &Keys,
    files: &Files,
    songs: &[SongRow],
    moves: Option<&Moves>,
) -> Vec<settings::Save> {
    let was = kept();
    let now = |l: &String| {
        let mut p = Place::parse(l)?;
        let key = l.rsplit_once(KEY);
        let Some(key) = key.and_then(|k| u64::from_str_radix(k.1, 16).ok()) else {
            if let Some(m) = moves {
                m.place(&mut p);
            }
            return Some(keyed(&p, file_key(&p, files, songs)));
        };
        let song = keys.song(key).unwrap_or(0);
        match &mut p {
            Place::Moment(id, _) | Place::Mix(Mix::Similar(id)) => *id = song,
            Place::Album(id, _) => {
                let row = files.song.get(&song).and_then(|r| songs.get(*r));
                *id = row.map_or(0, |r| r.album_id);
            }
            _ => {}
        }
        Some(keyed(&p, Some(key)))
    };
    let new: Vec<String> = (was.iter())
        .map(|l| now(l).unwrap_or_else(|| l.clone()))
        .collect();
    if new == was {
        return Vec::new();
    }
    save(&new)
}

// ---- Up Nexts set aside ----

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parked {
    pub place: Place,
    pub saved: Saved,
    /// Never pushed out by newer lists.
    pub keep: bool,
    /// Only when files are missing. Editing a different list while the card is
    /// out must not replace these songs' original numbers or path keys with zeros.
    pub original: Option<std::sync::Arc<str>>,
}

/// A kept list's line, in its block or, for the playing list, in the first. The resume reader
/// passes over it.
const KEPT: &str = "kept=1";

/// The playing list is a kept one.
pub fn keeps(body: &str) -> bool {
    let first = body.split("\n\n").next();
    first.is_some_and(|b| b.lines().any(|l| l == KEPT))
}

/// The file: what list is playing, then the lists set aside, newest first.
// ponytail: after a rollback to v0.4 and back, the list playing may be v0.4's under our name for
// it, until something else is played.
pub fn encode(q: &Queue) -> String {
    let mut out = match &q.src {
        Some(p) => format!("now={}\n", p.line()),
        None => "now=\n".to_string(),
    };
    let kept = |keep: bool| {
        if keep {
            format!("{KEPT}\n")
        } else {
            String::new()
        }
    };
    out += &kept(q.keep);
    for p in &q.parked {
        if let Some(block) = &p.original {
            out.push('\n');
            out.push_str(block.trim_end_matches('\n'));
            out.push('\n');
            out += &kept(p.keep);
            continue;
        }
        let (place, keep) = (p.place.line(), kept(p.keep));
        out += &format!("\nplace={place}\n{keep}{}", p.saved.encode());
        q.file_keys.append(&mut out, &p.saved.list, &[]);
    }
    out
}

pub fn decode(body: &str, paths: &resume::paths::Reader<'_>) -> (Option<Place>, Vec<Parked>) {
    let value = |block: &str, key: &str| {
        let line = block.lines().find_map(|l| l.strip_prefix(key));
        line.and_then(Place::parse)
    };
    let mut blocks = body.split("\n\n");
    let now = blocks.next().and_then(|b| value(b, "now="));
    let parked = blocks.filter_map(|b| {
        let place = value(b, "place=")?;
        let saved = paths.read(b, "");
        let keep = b.lines().any(|l| l == KEPT);
        // Held without the line: `encode` writes it, once, as the card is now.
        let original = (!paths.complete(&saved.list)).then(|| {
            let lines = b.lines().filter(|l| *l != KEPT);
            lines.collect::<Vec<_>>().join("\n").into()
        });
        (!saved.list.is_empty()).then_some(Parked {
            place,
            saved,
            keep,
            original,
        })
    });
    (now, parked.take(CARRY).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Files;

    #[test]
    fn every_place_comes_back_as_it_went() {
        let all = [
            Place::Album(25, "Just Coolin'".into()),
            Place::Artist("Buddy Rich".into()),
            Place::Playlist(-8039065387612828078, "Late".into()),
            Place::View(View::Artists),
            Place::Search,
            Place::Moment(7, 95_000),
            Place::UpNext,
            Place::Lyrics,
            Place::Bt,
            Place::Settings(Group::Controls),
            Place::Sound(sound::Page::Tone),
            Place::Mix(Mix::Ranked(cinder_core::moods::Mood::Calm)),
            Place::Mix(Mix::Similar(7)),
            Place::Spot(Spot::Moods),
            Place::Wifi(wifi::Page::Radio),
            Place::Folder("/contents/MUSIC/A".into()),
            Place::Book("/contents/Books/B".into()),
            Place::PlayFor {
                made: 1_766_000_000_000,
                mins: 45,
            },
        ];
        for p in all {
            assert_eq!(Place::parse(&p.line()), Some(p));
        }
        for junk in [
            "",
            "album",
            "album|x|y",
            "moment|3|-1",
            "artist|",
            "fm|97.3",
            "page|",
            "wifi|stations",
            "folder|",
            "settings|",
            "playfor|5|0",
            "playfor|x|30",
        ] {
            assert_eq!(Place::parse(junk), None, "{junk}");
        }
        assert_eq!(Place::Artist("a|b\nc".into()).line(), "artist|a b c");
    }

    /// Every screen v0.4 could pin that v0.5 has.
    #[test]
    fn v04s_pinned_screens_carry_over() {
        for (token, place) in [
            ("books", Place::Spot(Spot::Books)),
            ("radio", Place::Wifi(wifi::Page::Radio)),
            ("fm", Place::Spot(Spot::Fm)),
            ("usbdac", Place::Spot(Spot::UsbDac)),
            ("rx", Place::Spot(Spot::Receiver)),
            ("tone", Place::Sound(sound::Page::Tone)),
            ("daceq", Place::Sound(sound::Page::Dac)),
            ("volcurve", Place::Sound(sound::Page::Curve)),
            ("queue", Place::UpNext),
        ] {
            let line = format!("{token}|albums|0|0|-1|0|0|0|0|0|Name||-1|-1||-1");
            assert_eq!(Place::from_v4(&line), Some(place), "{token}");
        }
    }

    /// Lines in v0.4's own form, as its settings file holds them.
    #[test]
    fn v04s_pins_carry_over_until_one_is_changed() {
        let none = Snapshot::default();
        let _one = settings::fresh();
        let body = "pin0=album|albums|1|4|-1|1829|31|0|12|1|Just Coolin'|Art Blakey & The Jazz \
                    Messengers|25|-1|Amy Winehouse|-8039065387612828078";
        let line = body.strip_prefix("pin0=").unwrap();
        let _ = settings::set("pin0", line);
        let _ = settings::set("pin1", "zappin|albums|0|0|-1|0|0|0|0|0|Zappin||-1|-1||-1");
        let album = Place::Album(25, "Just Coolin'".into());
        assert_eq!(pins(), std::slice::from_ref(&album));
        assert!(pin(&Place::UpNext, &none).is_some());
        assert_eq!(pins(), [album.clone(), Place::UpNext]);
        assert_eq!(settings::get("pin0").as_deref(), Some(line), "v0.4's stays");
        // One a newer build wrote is kept, not shown, and counts.
        let _ = settings::set("v5_pin2", "fm|97.3");
        for ms in 0..3 {
            assert!(pin(&Place::Moment(1, ms), &none).is_some());
        }
        assert!(pin(&Place::Bt, &none).is_none(), "six");
        unpin(0);
        assert_eq!(pins()[0], Place::UpNext);
        assert_eq!(settings::get("v5_pin1").as_deref(), Some("fm|97.3"));
        for _ in 0..4 {
            unpin(0);
        }
        assert!(pins().is_empty(), "and v0.4's do not come back");
        unpin(9);
    }

    /// The library's database was rebuilt while Cinder was off: the numbers belong to other songs.
    /// Each pin follows its file, waits while the file is not here, and comes back with it.
    #[test]
    fn pins_follow_their_files_through_a_rebuild() {
        let _one = settings::fresh();
        // (song, album, file) of each row, in the library's order.
        let lib = |rows: &[(i64, i64, &str)]| {
            let files = Files {
                path: rows.iter().map(|r| (r.0, r.2.to_string())).collect(),
                song: rows.iter().enumerate().map(|(k, r)| (r.0, k)).collect(),
                ..Default::default()
            };
            let song = |r: &(i64, i64, &str)| SongRow {
                object_id: r.0,
                album_id: r.1,
                ..Default::default()
            };
            let songs: Vec<SongRow> = rows.iter().map(song).collect();
            (files, songs)
        };
        let read = |(f, songs): &(Files, Vec<SongRow>)| follow(&Keys::new(f), f, songs, None);
        let of = |song, album| {
            [
                Place::Moment(song, 61_000),
                Place::Mix(Mix::Similar(song)),
                Place::Album(album, "A".into()),
                Place::UpNext,
            ]
        };
        let before = lib(&[(1, 10, "/a"), (2, 20, "/b")]);
        // Pins as rc1 wrote them, with no key: they get one, once.
        let lines: Vec<String> = of(2, 20).iter().map(Place::line).collect();
        save(&lines);
        read(&before);
        assert_eq!(kept().iter().filter(|l| l.contains(KEY)).count(), 3);
        assert_eq!(pins(), of(2, 20));
        let after = lib(&[(1, 20, "/b"), (2, 10, "/a")]);
        read(&after);
        assert_eq!(pins(), of(1, 20));
        // The card is out: gone, not another song. Then in again, under new numbers.
        read(&lib(&[(1, 10, "/c")]));
        assert_eq!(pins(), of(0, 0));
        read(&lib(&[(7, 70, "/b"), (1, 10, "/c")]));
        assert_eq!(pins(), of(7, 70));
        // Pinned here, it has its key from the start.
        for _ in 0..4 {
            unpin(0);
        }
        let (files, songs) = before;
        let s = Snapshot {
            library: std::sync::Arc::new(cinder_ui::Library {
                songs,
                ..Default::default()
            }),
            files: std::sync::Arc::new(files),
            ..Default::default()
        };
        assert!(pin(&Place::Moment(2, 5), &s).is_some());
        read(&after);
        assert_eq!(pins(), [Place::Moment(1, 5)]);
    }

    /// One write for all six lines: six of them, stopped half way, left some old pins and some new.
    #[test]
    fn a_change_of_pins_is_one_write() {
        let _one = settings::fresh();
        let dir = std::env::temp_dir().join(format!("app5-pins-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("cinder_settings.conf");
        std::fs::write(&conf, "").unwrap();
        let c = std::ffi::CString::new(conf.to_str().unwrap()).unwrap();
        unsafe { settings::cinder_settings_load(c.as_ptr()) };
        for ms in 0..PINS as i32 {
            let saves = pin(&Place::Moment(1, ms), &Snapshot::default()).unwrap();
            assert_eq!(saves.len(), 1);
            saves[0].write();
        }
        let saves = unpin(0);
        assert_eq!(saves.len(), 1);
        saves[0].write();
        let left = pins();
        unsafe { settings::cinder_settings_load(c.as_ptr()) };
        assert_eq!(pins(), left, "the file holds all of them");
        assert_eq!(left.len(), PINS - 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_file_keeps_what_was_set_aside() {
        let f = Files {
            path: (1..=5).map(|i| (i, format!("/m/{i}"))).collect(),
            ..Default::default()
        };
        let mut q = Queue::default();
        q.play_from(Some(Place::Album(3, "A".into())), &[1, 2, 3], 1, &f);
        q.moved_to(95_000);
        q.play_from(Some(Place::Artist("B".into())), &[4, 5], 0, &f);
        let body = encode(&q);
        assert_eq!(
            body,
            "now=artist|B\n\nplace=album|3|A\nctx=1,2,3\nidx=1\ntrack=2\npos=95000\n"
        );
        let paths = resume::paths::Reader::new(&f);
        let (now, parked) = decode(&body, &paths);
        assert_eq!((now, parked), (q.src.clone(), q.parked));
        assert_eq!(decode("junk", &paths), (None, vec![]));
    }

    /// `kept=1` in a list's block and in the first for the playing one, once, with and without
    /// missing files.
    #[test]
    fn the_file_keeps_what_is_kept() {
        let files = |ids: &[i64]| Files {
            path: ids.iter().map(|i| (*i, format!("/m/{i}"))).collect(),
            ..Default::default()
        };
        let all = files(&[1, 2, 3, 4, 5]);
        let mut q = Queue::default();
        q.play_from(Some(Place::Album(3, "A".into())), &[1, 2, 3], 1, &all);
        q.play_from(Some(Place::Artist("B".into())), &[4, 5], 0, &all);
        let plain = encode(&q);
        assert!(!plain.contains("kept") && !keeps(&plain), "as before");
        assert!(q.set_keep(0, true));
        q.keep = true;
        let body = encode(&q);
        assert_eq!(
            body,
            "now=artist|B\nkept=1\n\nplace=album|3|A\nkept=1\nctx=1,2,3\nidx=1\ntrack=2\npos=0\n"
        );
        assert!(keeps(&body));
        let reader = resume::paths::Reader::new(&all);
        let (now, parked) = decode(&body, &reader);
        assert_eq!((now, &parked), (q.src.clone(), &q.parked));
        // The reading code of the build before this: the place's line, then resume's reader.
        let block = body.split("\n\n").nth(1).unwrap();
        let line = block.lines().find_map(|l| l.strip_prefix("place="));
        assert_eq!(line.and_then(Place::parse), Some(q.parked[0].place.clone()));
        assert_eq!(reader.read(block, ""), q.parked[0].saved);
        let first = body.split("\n\n").next().unwrap();
        let line = first.lines().find_map(|l| l.strip_prefix("now="));
        assert_eq!(line.and_then(Place::parse), q.src.clone());
        // Files missing: the block is written back as it was read, with the line once.
        let few = files(&[1]);
        let reader = resume::paths::Reader::new(&few);
        let mut away = Queue::default();
        (away.src, away.parked) = decode(&body, &reader);
        away.keep = keeps(&body);
        assert!(away.parked[0].original.is_some() && away.parked[0].keep);
        assert_eq!(encode(&away).matches(KEPT).count(), 2);
        let (_, again) = decode(&encode(&away), &reader);
        assert_eq!(again, away.parked);
        assert!(away.set_keep(0, false));
        let off = encode(&away);
        assert_eq!(off.matches(KEPT).count(), 1, "the playing list's alone");
        assert!(off.contains("ctx=1,2,3\nidx=1\ntrack=2\npos=0\n"));
    }
}
