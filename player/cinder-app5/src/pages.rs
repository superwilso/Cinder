//! What the album, artist and Song info pages hold (`cinder-ui/src/page5.rs` draws them), built
//! from a snapshot. Rebuilt only when something they show changed ([`Built::key`]).

use crate::backend::{Facts, Snapshot};
use cinder_ui::i18n::text;
use cinder_ui::model::{AlbumRow, SongRow};
use cinder_ui::page5::{Chip, Item};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The album's id, or its name where the id is unknown (0).
    Album(i64, String),
    Artist(String),
    Info(i64),
    Playlist(i64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Play,
    Shuffle,
    Like,
    Album,
    Artist,
    Edit,
}

#[derive(Default)]
pub struct Built {
    key: Option<(Kind, [usize; 5])>,
    pub head: String,
    pub title: String,
    pub sub: String,
    pub album: i64,
    pub art: String,
    pub stars: Option<u8>,
    pub chips: Vec<Chip>,
    pub acts: Vec<Do>,
    pub items: Vec<Item>,
    /// The page's songs, in play order.
    pub songs: Vec<i64>,
}

pub fn find_album<'a>(s: &'a Snapshot, id: i64, name: &str) -> Option<&'a AlbumRow> {
    let all = s.library.albums_flat();
    all.into_iter()
        .find(|a| (id != 0 && a.album_id == id) || (id == 0 && (a.art == name || a.name == name)))
}

/// The page for `r`'s album.
pub fn album_of(r: &SongRow) -> Kind {
    Kind::Album(r.album_id, r.art.clone())
}

use cinder_ui::lib5::n_songs;

fn playlist(s: &Snapshot, id: i64) -> Built {
    let mut b = Built {
        head: text("Playlist").into(),
        ..Default::default()
    };
    let Some(p) = s.playlists.iter().find(|p| p.id == id) else {
        return b;
    };
    b.title = p.name.clone();
    (b.album, b.art) = (p.cover_album_id, p.art.clone());
    b.songs = p.track_list.iter().map(|t| t.object_id).collect();
    b.sub = n_songs(p.track_list.len());
    let durs = p.track_list.iter().map(|t| t.dur.as_str());
    match cinder_ui::library::total_secs(durs) {
        // A file that is gone is said, not passed over.
        _ if (p.tracks as usize) > p.track_list.len() => {
            b.sub = cinder_ui::ui_format!(
                "{n} of {all} songs here",
                n = p.track_list.len(),
                all = p.tracks
            );
        }
        Some(secs) => {
            let time = cinder_core::library::fmt_time(secs as i64 * 1000);
            b.sub = format!("{}, {time}", b.sub);
        }
        None => {}
    }
    if !b.songs.is_empty() {
        b.chip("Play", Do::Play);
        b.chip("Shuffle", Do::Shuffle);
    }
    if p.user {
        b.chip("Edit", Do::Edit);
    }
    b.items = b.songs.iter().map(|id| Item::Song(*id, None)).collect();
    b
}

impl Built {
    pub fn kind(&self) -> Option<&Kind> {
        self.key.as_ref().map(|k| &k.0)
    }

    pub fn update(&mut self, kind: &Kind, s: &Snapshot) {
        let key = (
            kind.clone(),
            [
                std::sync::Arc::as_ptr(&s.library) as usize,
                std::sync::Arc::as_ptr(&s.liked) as usize,
                std::sync::Arc::as_ptr(&s.rated) as usize,
                std::sync::Arc::as_ptr(&s.playlists) as usize,
                s.info
                    .as_ref()
                    .map_or(0, |i| std::sync::Arc::as_ptr(i) as *const u8 as usize),
            ],
        );
        if self.key.as_ref() == Some(&key) {
            return;
        }
        *self = match kind {
            Kind::Album(id, name) => album(s, *id, name),
            Kind::Artist(name) => artist(s, name),
            Kind::Info(id) => info(s, *id),
            Kind::Playlist(id) => playlist(s, *id),
        };
        self.key = Some(key);
    }

    fn chip(&mut self, word: &str, d: Do) {
        self.chips.push(Chip {
            word: text(word).to_string(),
            main: d == Do::Play,
        });
        self.acts.push(d);
    }
}

fn album(s: &Snapshot, id: i64, name: &str) -> Built {
    let mut b = Built {
        head: text("Album").into(),
        ..Default::default()
    };
    let Some(a) = find_album(s, id, name) else {
        return b;
    };
    b.title = a.name.clone();
    b.songs = a.track_list.iter().map(|t| t.object_id).collect();
    let total = cinder_ui::library::total_secs(a.track_list.iter().map(|t| t.dur.as_str()));
    b.sub = a.artist.clone();
    (b.album, b.art) = (a.album_id, a.art.clone());
    b.chip("Play", Do::Play);
    b.chip("Shuffle", Do::Shuffle);
    let discs = a.track_list.iter().any(|t| t.disc > 1);
    let mut disc = 0;
    for (i, t) in a.track_list.iter().enumerate() {
        if discs && t.disc != disc {
            disc = t.disc;
            b.items.push(Item::Sec(DISCS[disc.clamp(0, 9) as usize]));
        }
        let n = if t.track > 0 {
            t.track as u32
        } else {
            i as u32 + 1
        };
        b.items.push(Item::Song(t.object_id, Some(n)));
    }
    more(s, a, &mut b.items);
    // The page says its year and length at the top, not under the last song.
    b.head = n_songs(a.track_list.len());
    if !matches!(a.year.trim(), "" | "0") {
        b.head = format!("{}, {}", a.year.trim(), b.head);
    }
    if let Some(secs) = total {
        let time = cinder_core::library::fmt_time(secs as i64 * 1000);
        b.head = format!("{}, {time}", b.head);
    }
    b
}

/// Most albums listed under each "More" heading.
const MORE_MAX: usize = 6;

/// "More by this artist" (year under each) and "More <genre>" (the artist under each), after the
/// songs; a section with no albums is left out.
fn more(s: &Snapshot, a: &AlbumRow, items: &mut Vec<Item>) {
    let same = |o: &AlbumRow| o.album_id == a.album_id && o.name == a.name;
    let all = s.library.albums_flat();
    let by: Vec<&AlbumRow> = all
        .iter()
        .copied()
        .filter(|o| o.artist == a.artist && !same(o))
        .take(MORE_MAX)
        .collect();
    if !by.is_empty() {
        let head = cinder_ui::ui_format!("MORE BY {artist}", artist = a.artist.to_uppercase());
        items.push(Item::Head(head));
        for o in by {
            let year = match o.year.trim() {
                "" | "0" => n_songs(o.track_list.len()),
                y => y.to_string(),
            };
            items.push(Item::Album(o.album_id, o.name.clone(), year));
        }
    }
    let genre = a.track_list.first().map_or(0, |t| t.genre_id);
    let Some(g) = s
        .library
        .genres
        .iter()
        .find(|g| g.id == genre && genre != 0)
    else {
        return;
    };
    let like: Vec<&AlbumRow> = all
        .iter()
        .copied()
        .filter(|o| {
            o.artist != a.artist && o.track_list.first().is_some_and(|t| t.genre_id == genre)
        })
        .take(MORE_MAX)
        .collect();
    if !like.is_empty() {
        let head = cinder_ui::ui_format!("MORE {genre}", genre = g.name.to_uppercase());
        items.push(Item::Head(head));
        for o in like {
            items.push(Item::Album(o.album_id, o.name.clone(), o.artist.clone()));
        }
    }
}

const DISCS: [&str; 10] = [
    "DISC", "DISC 1", "DISC 2", "DISC 3", "DISC 4", "DISC 5", "DISC 6", "DISC 7", "DISC 8",
    "DISC 9",
];

fn artist(s: &Snapshot, name: &str) -> Built {
    let lib = &s.library;
    let mut b = Built {
        head: text("Artist").into(),
        title: name.to_string(),
        ..Default::default()
    };
    if let Some(a) = lib.artists.iter().find(|a| a.name == name) {
        b.album = a.album_ids.first().copied().unwrap_or(0);
        b.art = a.arts.first().cloned().unwrap_or_default();
    }
    let albums: Vec<&AlbumRow> = lib
        .albums_flat()
        .into_iter()
        .filter(|a| a.artist == name)
        .collect();
    b.songs = cinder_ui::library::song_order(lib, 5)
        .into_iter()
        .filter(|&i| lib.songs[i].group_artist() == name)
        .map(|i| lib.songs[i].object_id)
        .collect();
    b.head = format!(
        "{}, {}",
        cinder_ui::library::n_albums(albums.len() as u32),
        n_songs(b.songs.len())
    );
    b.chip("Play", Do::Play);
    b.chip("Shuffle", Do::Shuffle);
    if !albums.is_empty() {
        b.items.push(Item::Sec("ALBUMS"));
    }
    for a in &albums {
        let year = match a.year.trim() {
            "" | "0" => n_songs(a.track_list.len()),
            y => format!("{y}, {}", n_songs(a.track_list.len())),
        };
        b.items.push(Item::Album(a.album_id, a.name.clone(), year));
    }
    b.items.push(Item::Sec("EVERY SONG"));
    b.items
        .extend(b.songs.iter().map(|id| Item::Song(*id, None)));
    b
}

fn info(s: &Snapshot, id: i64) -> Built {
    let mut b = Built {
        head: text("Song info").into(),
        ..Default::default()
    };
    let Some(r) = s.song(id) else {
        return b;
    };
    b.title = r.title.clone();
    b.sub = r.artist.clone();
    (b.album, b.art) = (r.album_id, r.art.clone());
    b.stars = Some(s.rating(id));
    b.songs = vec![id];
    b.chip("Play", Do::Play);
    let liked = s.liked.contains(&id);
    b.chip(if liked { "Liked" } else { "Like" }, Do::Like);
    b.chip("Album", Do::Album);
    b.chip("Artist", Do::Artist);
    if let Some(i) = s.info.as_ref().filter(|i| i.0 == id) {
        b.items = i.1.iter().map(|(k, v)| Item::Field(k, v.clone())).collect();
    }
    b
}

/// The facts of a song, on the backend thread: the file's size is a `stat`, which can wait.
pub fn facts(s: &Snapshot, id: i64) -> Facts {
    let Some(r) = s.song(id) else {
        return Vec::new();
    };
    let mut out: Facts = Vec::new();
    let mut put = |k, v: String| {
        if !v.trim().is_empty() {
            out.push((k, v));
        }
    };
    put("Title", r.title.clone());
    put("Artist", r.artist.clone());
    put("Album artist", r.album_artist.clone());
    put(
        "Album",
        find_album(s, r.album_id, &r.art).map_or(String::new(), |a| a.name.clone()),
    );
    if r.track > 0 {
        put(
            "Track",
            if r.disc > 1 {
                cinder_ui::ui_format!("{n} on disc {d}", n = r.track, d = r.disc)
            } else {
                r.track.to_string()
            },
        );
    }
    if r.year > 0 {
        put("Year", r.year.to_string());
    }
    if let Some(g) = s.library.genres.iter().find(|g| g.id == r.genre_id) {
        put("Genre", g.name.clone());
    }
    put("Length", r.dur.clone());
    let path = s.files.path.get(&id).cloned().unwrap_or_default();
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_uppercase();
    if !ext.is_empty() && ext.len() <= 4 {
        put(
            "Format",
            if r.is_hires {
                format!("{ext}, Hi-Res")
            } else {
                ext
            },
        );
    }
    if let Ok(md) = std::fs::metadata(&path) {
        let n = md.len();
        put(
            "Size",
            if n >= 1 << 20 {
                format!("{:.1} MB", n as f64 / (1u64 << 20) as f64)
            } else {
                format!("{} KB", n.div_ceil(1024))
            },
        );
    }
    let st = s.stat(id);
    put("Plays", st.plays.to_string());
    put("Last played", date(st.last_played));
    put("Added", date(r.added));
    put("File", path);
    out
}

/// "3 Nov 2026", or nothing for 0.
fn date(unix: i64) -> String {
    if unix <= 0 {
        return String::new();
    }
    const M: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (y, m, d) = cinder_ui::clockset::civil_from_days(unix.div_euclid(86_400));
    format!("{d} {} {y}", M[(m - 1).clamp(0, 11) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn snap() -> Snapshot {
        let mut lib = cinder_ui::Library::sample();
        lib.prepare_order();
        let files = crate::backend::Files {
            song: crate::backend::rows_of(&lib),
            path: lib
                .songs
                .iter()
                .map(|r| (r.object_id, format!("/m/{}.flac", r.object_id)))
                .collect(),
            ..Default::default()
        };
        Snapshot {
            library: Arc::new(lib),
            files: Arc::new(files),
            ..Default::default()
        }
    }

    /// A song's page names it and has its facts; its album and artist pages hold it.
    #[test]
    fn a_song_leads_to_its_album_and_artist() {
        let mut s = snap();
        let r = s.library.songs[0].clone();
        let id = r.object_id;
        s.info = Some(Arc::new((id, facts(&s, id))));
        s.liked = Arc::new([id].into());
        let mut b = Built::default();
        b.update(&Kind::Info(id), &s);
        assert_eq!(
            (b.title.as_str(), b.stars.is_some()),
            (r.title.as_str(), true)
        );
        assert!(b.chips.iter().any(|c| c.word == "Liked"));
        let has = |b: &Built, k| {
            b.items
                .iter()
                .any(|i| matches!(i, Item::Field(n, _) if *n == k))
        };
        assert!(has(&b, "Artist") && has(&b, "File") && has(&b, "Format"));
        assert!(!has(&b, "Last played"), "never played: no date");
        b.update(&Kind::Artist(r.group_artist().into()), &s);
        assert!(b.songs.contains(&id) && b.title == r.group_artist());
        let a = s.library.albums_flat()[0].clone();
        b.update(&Kind::Album(a.album_id, a.art.clone()), &s);
        assert_eq!(b.songs.len(), a.track_list.len());
        assert_eq!(date(1_793_000_000), "26 Oct 2026");
    }

    /// An album page ends with the artist's other albums, then others of its genre; a section
    /// with nothing in it is left out.
    #[test]
    fn an_album_page_ends_with_more() {
        let mut s = snap();
        let heads = |b: &Built| -> Vec<String> {
            b.items
                .iter()
                .filter_map(|i| match i {
                    Item::Head(h) => Some(h.clone()),
                    _ => None,
                })
                .collect()
        };
        let mut lib = (*s.library).clone();
        for g in &mut lib.album_groups {
            for a in &mut g.albums {
                for t in &mut a.track_list {
                    t.genre_id = 0;
                }
            }
        }
        s.library = Arc::new(lib);
        let all = s.library.albums_flat();
        let by = all
            .iter()
            .find(|a| all.iter().filter(|o| o.artist == a.artist).count() > 1)
            .map(|a| (*a).clone());
        let a = by.expect("the sample has an artist with two albums");
        let mut b = Built::default();
        b.update(&Kind::Album(a.album_id, a.name.clone()), &s);
        let want = format!("MORE BY {}", a.artist.to_uppercase());
        assert_eq!(heads(&b), [want]);
        let others = b
            .items
            .iter()
            .filter(|i| matches!(i, Item::Album(..)))
            .count();
        let n = s
            .library
            .albums_flat()
            .iter()
            .filter(|o| o.artist == a.artist)
            .count();
        assert_eq!(others, (n - 1).min(MORE_MAX));
        // One album of its genre by another artist adds a second section naming that artist.
        let mut lib = (*s.library).clone();
        lib.genres = vec![cinder_ui::model::GenreRow {
            id: 7,
            name: "Jazz".into(),
            tracks: 2,
        }];
        let mut tagged = 0;
        for g in &mut lib.album_groups {
            for o in &mut g.albums {
                if (o.artist == a.artist && o.name == a.name)
                    || (o.artist != a.artist && tagged == 0)
                {
                    tagged += (o.artist != a.artist) as i32;
                    for t in &mut o.track_list {
                        t.genre_id = 7;
                    }
                }
            }
        }
        s.library = Arc::new(lib);
        b.update(&Kind::Album(a.album_id, a.name.clone()), &s);
        assert_eq!(heads(&b)[1], "MORE JAZZ");
        let Some(Item::Album(_, _, who)) = b.items.last() else {
            panic!("an album row last");
        };
        assert_ne!(*who, a.artist);
        // A lone album with no genre has neither section.
        let mut lib = (*s.library).clone();
        lib.album_groups
            .retain(|g| g.albums.iter().any(|o| o.name == a.name));
        for g in &mut lib.album_groups {
            g.albums.retain(|o| o.name == a.name);
        }
        s.library = Arc::new(lib);
        b.update(&Kind::Album(a.album_id, a.name.clone()), &s);
        assert!(heads(&b).is_empty());
    }
}
