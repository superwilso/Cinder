//! What the album, artist and Song info pages hold (`cinder-ui/src/page5.rs` draws them), built
//! from a snapshot. Rebuilt only when something they show changed ([`Built::key`]).

use crate::backend::{Facts, Snapshot};
use cinder_ui::i18n::text;
use cinder_ui::model::{AlbumRow, SongRow};
use cinder_ui::page5::{Chip, Item, Spot};
use cinder_ui::set5::Glyph;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The album's id, or its name where the id is unknown (0).
    Album(i64, String),
    Artist(String),
    Info(i64),
    Playlist(i64),
    /// The numbers behind an album, artist or playlist page: what tapping its cover opens.
    AlbumInfo(i64, String),
    ArtistInfo(String),
    PlaylistInfo(i64),
    /// Book `i` of `Library::books`.
    Book(usize),
    /// Play for…: its choices and list live in the `Ui` (`ui/play_for_ui.rs`), so going to Song
    /// info and back shows the same list.
    PlayFor,
    /// Places ▸ Moods.
    Moods,
    Mix(crate::moods::Mix),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Play,
    /// A book's Play: from where the listener got to.
    Resume,
    /// A book's mark at the place the listener is.
    Mark,
    Shuffle,
    /// The page's songs go straight after the playing one.
    Next,
    /// They go to the end of Up Next.
    Later,
    Like,
    Album,
    Artist,
    /// Add the page's songs to a playlist.
    AddTo,
    Edit,
    SaveMix,
}

/// What a tap on a line of a book page does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Tap {
    #[default]
    Nothing,
    /// Play from the start of chapter `i`.
    Chapter(usize),
    /// An album page's CUE track `i`: its file, from the track's start.
    Cue(usize),
    /// Play from the mark; its × removes it.
    Mark(crate::books::Mark),
    /// Flip "Sleep at chapter end".
    Sleep,
}

/// What the files say that the library does not: an album's ReplayGain, a playlist's date.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extra {
    /// The album's gain in dB, when its files carry one.
    pub gain: Option<f32>,
    /// The playlist file's last change, unix seconds; 0 when there is none to read.
    pub updated: i64,
}

/// Read what `k`'s page needs from the files, on the backend thread.
pub fn extra(s: &Snapshot, store: &cinder_core::playlists::Store, k: &Kind) -> Extra {
    let mut e = Extra::default();
    match k {
        Kind::AlbumInfo(id, name) => {
            let first = find_album(s, *id, name).and_then(|a| a.track_list.first());
            let path = first.and_then(|t| s.files.path.get(&t.object_id));
            e.gain = path.and_then(|p| cinder_core::lyrics::replaygain(p).album_db);
        }
        Kind::Playlist(id) | Kind::PlaylistInfo(id) => {
            let when = store
                .get(*id)
                .and_then(|p| std::fs::metadata(&p.file).ok()?.modified().ok())
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok());
            e.updated = when.map_or(0, |d| d.as_secs() as i64);
        }
        _ => {}
    }
    e
}

/// The page's `Extra`, when the last one read was for it.
fn extra_of(s: &Snapshot, same: impl Fn(&Kind) -> bool) -> Option<&Extra> {
    s.extra.as_ref().filter(|e| same(&e.0)).map(|e| &e.1)
}

/// Does a page of this kind want [`Extra`] read when it opens?
pub fn wants_extra(k: &Kind) -> bool {
    matches!(
        k,
        Kind::AlbumInfo(..) | Kind::Playlist(_) | Kind::PlaylistInfo(_)
    )
}

#[derive(Default)]
pub struct Built {
    key: Option<(Kind, [usize; 7])>,
    pub head: String,
    pub title: String,
    pub sub: String,
    /// Mono data lines under `sub`, at most two.
    pub facts: Vec<String>,
    pub album: i64,
    pub art: String,
    pub stars: Option<u8>,
    pub chips: Vec<Chip>,
    pub acts: Vec<Do>,
    pub items: Vec<Item>,
    /// Play for…'s choices, which stand over its songs instead of a cover.
    pub above: Vec<cinder_ui::set5::Row>,
    /// A book page's taps, one per item.
    pub taps: Vec<Tap>,
    /// The page's songs, in play order.
    pub songs: Vec<i64>,
    /// The song whose picture stands for the page, where that is not the first one's.
    pub face: Option<i64>,
    /// A smart playlist's page: its cover is the smart tile.
    pub smart: bool,
}

pub fn find_album<'a>(s: &'a Snapshot, id: i64, name: &str) -> Option<&'a AlbumRow> {
    let all = s.library.albums_flat();
    let named = |a: &&AlbumRow| a.art == name || a.name == name;
    let mut by_id = all.iter().copied().filter(|a| id != 0 && a.album_id == id);
    let here = by_id.next();
    // A database rebuilt while Cinder is off gives the number to another album: the name says which.
    here.filter(named)
        .or_else(|| all.iter().copied().find(named))
        .or(here)
}

/// The page for `r`'s album.
pub fn album_of(r: &SongRow) -> Kind {
    Kind::Album(r.album_id, r.art.clone())
}

use cinder_ui::lib5::n_songs;
use cinder_ui::song_lists::{self, group_thousands};

/// "N songs · M min" (no length for an empty list, or when a duration is unknown).
fn songs_min<'a>(count: usize, rows: impl IntoIterator<Item = &'a SongRow>) -> String {
    let n = n_songs(count);
    if count == 0 {
        return n;
    }
    match cinder_ui::song_lists::total_secs(rows.into_iter().map(|t| t.dur.as_str())) {
        Some(secs) => format!("{n} · {}", cinder_ui::song_lists::fmt_total(secs)),
        None => n,
    }
}

fn playlist(s: &Snapshot, id: i64) -> Built {
    let mut b = Built {
        head: text("Playlist").into(),
        ..Default::default()
    };
    let Some(p) = s.playlists.iter().find(|p| p.id == id) else {
        return b;
    };
    if p.smart {
        (b.head, b.sub, b.smart) = (text("Smart playlist").into(), p.rules.clone(), true);
    }
    b.title = p.name.clone();
    (b.album, b.art) = (p.cover_album_id, p.art.clone());
    b.songs = p.track_list.iter().map(|t| t.object_id).collect();
    b.facts = vec![songs_min(p.track_list.len(), &p.track_list)];
    // A file that is gone is said, not passed over.
    if (p.tracks as usize) > p.track_list.len() {
        b.facts[0] = cinder_ui::ui_format!(
            "{n} of {all} songs here",
            n = group_thousands(p.track_list.len()),
            all = group_thousands(p.tracks as usize)
        );
    }
    let updated = extra_of(
        s,
        |k| matches!(k, Kind::Playlist(i) | Kind::PlaylistInfo(i) if *i == id),
    )
    .map_or(0, |e| e.updated);
    if updated > 0 {
        let when = ago_long(updated);
        b.facts
            .push(cinder_ui::ui_format!("Updated {when}", when = when));
    }
    if !b.songs.is_empty() {
        b.queue_chips();
    }
    if p.user {
        b.side("Edit", Glyph::Edit, Do::Edit);
    } else if p.smart {
        b.side("Rules", Glyph::Rules, Do::Edit);
    }
    b.items = b.songs.iter().map(|id| Item::Song(*id, None)).collect();
    let plays = p.track_list.iter().map(|t| s.stat(t.object_id).plays).sum();
    let mut cells = stats(&p.track_list, plays);
    if updated > 0 {
        cells.push((ago(updated), "UPDATED".into()));
    } else {
        let artists: std::collections::HashSet<&str> =
            p.track_list.iter().map(|t| t.artist.as_str()).collect();
        cells.push((artists.len().to_string(), "ARTISTS".into()));
    }
    b.items.push(Item::Sec("STATS"));
    b.items.push(Item::Stats(cells));
    b
}

impl Built {
    pub fn kind(&self) -> Option<&Kind> {
        self.key.as_ref().map(|k| &k.0)
    }

    /// Built again at the next `update`, whatever the snapshot's addresses are then.
    pub fn outdate(&mut self) {
        self.key = None;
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
                s.extra
                    .as_ref()
                    .map_or(0, |e| std::sync::Arc::as_ptr(e) as *const u8 as usize),
                // A book's place and marks move without a new library; its setting is a rev too.
                (crate::books::rev()
                    + crate::settings::rev()
                    + crate::artist_photo::rev()
                    + crate::cue_tracks::rev()
                    + s.mood_rev) as usize,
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
            Kind::AlbumInfo(id, name) => album_info(s, *id, name),
            Kind::ArtistInfo(name) => artist_info(s, name),
            Kind::PlaylistInfo(id) => playlist_info(s, *id),
            Kind::Book(i) => book(s, *i),
            // The Ui builds it: `update_with`.
            Kind::PlayFor => Built::default(),
            Kind::Moods => moods_page(s),
            Kind::Mix(mix) => mix_page(s, *mix),
        };
        self.key = Some(key);
    }

    /// Play for…'s page: `above` stands over `songs`.
    pub fn over(head: &str, above: Vec<cinder_ui::set5::Row>, songs: Vec<i64>) -> Built {
        Built {
            head: head.into(),
            above,
            items: songs.iter().map(|id| Item::Song(*id, None)).collect(),
            songs,
            ..Default::default()
        }
    }

    /// Play for…'s page: `make` runs only when `rev` (its choices and mix), the library or a setting
    /// (the language) changed.
    pub fn update_with(&mut self, rev: u64, s: &Snapshot, make: impl FnOnce() -> Built) {
        let key = (
            Kind::PlayFor,
            [
                rev as usize,
                std::sync::Arc::as_ptr(&s.library) as usize,
                crate::settings::rev() as usize,
                0,
                0,
                0,
                0,
            ],
        );
        if self.key.as_ref() != Some(&key) {
            *self = make();
            self.key = Some(key);
        }
    }

    /// The page's Delete button, last: `words` set, or taken away when `None`. Not part of the
    /// key: the switch and the first tap change it between rebuilds.
    pub fn set_delete(&mut self, words: Option<String>) {
        if matches!(self.items.last(), Some(Item::Delete(_))) {
            self.items.pop();
        }
        self.items.extend(words.map(Item::Delete));
    }

    /// What the big header cover is made from: an artist's photo by its key, else the first song.
    pub fn cover_want(&self) -> Option<i64> {
        // Play for…'s choices stand where the cover would; a mood's page has none.
        if !self.above.is_empty() || matches!(self.kind(), Some(Kind::Mix(_))) {
            return None;
        }
        Some(self.album)
            .filter(|&k| k < 0)
            .or(self.face)
            .or(self.songs.first().copied())
    }

    fn chip(&mut self, word: &str, d: Do) {
        self.chips.push(Chip {
            word: text(word).to_string(),
            main: matches!(d, Do::Play | Do::Resume),
            icon: None,
            at: Spot::Row,
        });
        self.acts.push(d);
    }

    /// A list of songs' own buttons: what plays now, and under it what waits.
    fn queue_chips(&mut self) {
        for (word, icon, at, d) in [
            ("Play", Glyph::Playback, Spot::Row, Do::Play),
            ("Shuffle", Glyph::Shuffle, Spot::Row, Do::Shuffle),
            ("Play next", Glyph::Next, Spot::Low, Do::Next),
            ("Play later", Glyph::Later, Spot::Low, Do::Later),
        ] {
            self.placed(word, icon, at, d);
        }
    }

    /// The button for the list itself, up beside its cover.
    fn side(&mut self, word: &str, icon: Glyph, d: Do) {
        self.placed(word, icon, Spot::Side, d);
    }

    fn placed(&mut self, word: &str, icon: Glyph, at: Spot, d: Do) {
        self.chip(word, d);
        if let Some(c) = self.chips.last_mut() {
            (c.icon, c.at) = (Some(icon), at);
        }
    }

    /// An info page's buttons: the list's, in one row of words, without what waits.
    fn info_chips(&mut self) {
        self.acts.retain(|d| !matches!(d, Do::Next | Do::Later));
        self.chips.retain(|c| c.at != Spot::Low);
        for c in &mut self.chips {
            (c.icon, c.at) = (None, Spot::Row);
        }
    }
}

/// A book's page: the book's own buttons, then its marks, chapters and the listening option.
fn book(s: &Snapshot, i: usize) -> Built {
    use crate::books;
    let mut b = Built {
        head: text("Audiobook").into(),
        ..Default::default()
    };
    let Some(k) = s.library.books.get(i) else {
        return b;
    };
    b.title = k.title.clone();
    b.sub = k.author.clone();
    b.facts = books::facts(k);
    b.songs = k.chapters.iter().map(|c| c.object_id).collect();
    if let Some(c) = k.chapters.first() {
        (b.album, b.art) = (c.album_id, c.art.clone());
    }
    let (ch, _, done) = books::place(k);
    b.chip(
        match (books::started(k), done) {
            (_, true) => "Again",
            (true, _) => "Resume",
            _ => "Start",
        },
        Do::Resume,
    );
    b.chip("Bookmark", Do::Mark);
    let at = |b: &mut Built, it: Item, t: Tap| {
        b.items.push(it);
        b.taps.push(t);
    };
    let marks = books::marks_of(k);
    if !marks.is_empty() {
        at(&mut b, Item::Sec("BOOKMARKS"), Tap::Nothing);
    }
    for m in marks {
        let n = k.paths.iter().position(|p| *p == m.file).unwrap_or(0);
        let title = k.chapters.get(n).map_or("", |c| c.title.as_str());
        let row = Item::Row {
            num: n as u32 + 1,
            title: format!("{title} \u{b7} {}", books::clock(m.pos_ms)),
            end: String::new(),
            on: false,
            del: true,
        };
        at(&mut b, row, Tap::Mark(m));
    }
    at(&mut b, Item::Sec("CHAPTERS"), Tap::Nothing);
    for (n, c) in k.chapters.iter().enumerate() {
        let row = Item::Row {
            num: n as u32 + 1,
            title: c.title.clone(),
            end: books::chapter_end(k, n),
            on: books::started(k) && n == ch,
            del: false,
        };
        at(&mut b, row, Tap::Chapter(n));
    }
    at(&mut b, Item::Sec("LISTENING"), Tap::Nothing);
    let item = Item::Toggle("Sleep at chapter end", books::sleep_on());
    at(&mut b, item, Tap::Sleep);
    b
}

fn album(s: &Snapshot, id: i64, name: &str) -> Built {
    let mut b = Built {
        head: text("Album").into(),
        ..Default::default()
    };
    let Some(a) = find_album(s, id, name) else {
        return b;
    };
    b.title = song_lists::album_shown(&a.name).to_string();
    b.songs = a.track_list.iter().map(|t| t.object_id).collect();
    b.sub = a.artist.clone();
    (b.album, b.art) = (a.album_id, a.art.clone());
    b.queue_chips();
    // A CUE album lists its sheet's tracks (a tap on one: `Tap::Cue`), not its file.
    let cue = !a.cue.is_empty();
    if cue {
        b.items = crate::cue_tracks::rows(s, a);
        b.taps = (0..b.items.len()).map(Tap::Cue).collect();
    }
    let discs = a.track_list.iter().any(|t| t.disc > 1);
    let mut disc = 0;
    for (i, t) in a.track_list.iter().enumerate().filter(|_| !cue) {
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
    let mut first = a.year.trim().to_string();
    if matches!(first.as_str(), "" | "0") {
        first.clear();
    }
    let counts = if cue {
        crate::cue_tracks::counts(a)
    } else {
        songs_min(a.track_list.len(), &a.track_list)
    };
    b.facts = vec![if first.is_empty() {
        counts
    } else {
        format!("{first} · {counts}")
    }];
    let line2 = [format_of(s, &a.track_list), genre_of(s, &a.track_list)];
    let line2: Vec<&str> = line2
        .iter()
        .map(String::as_str)
        .filter(|x| !x.is_empty())
        .collect();
    if !line2.is_empty() {
        b.facts.push(line2.join(" · "));
    }
    // The numbers at the foot; the details are on Album info.
    b.items.push(Item::Sec("STATS"));
    let plays: u32 = a.track_list.iter().map(|t| s.stat(t.object_id).plays).sum();
    let last = a
        .track_list
        .iter()
        .map(|t| s.stat(t.object_id).last_played)
        .max()
        .unwrap_or(0);
    let mut cells = stats(&a.track_list, plays);
    if cue {
        cells[0].0 = a.cue.len().to_string();
    }
    cells.push((ago(last), "PLAYED".into()));
    cells.push((ago(a.added), "ADDED".into()));
    b.items.push(Item::Stats(cells));
    b
}

/// SONGS, LENGTH and PLAYS cells.
fn stats(l: &[SongRow], plays: u32) -> Vec<(String, String)> {
    let secs = cinder_ui::song_lists::total_secs(l.iter().map(|t| t.dur.as_str())).unwrap_or(0);
    let time = cinder_core::library::fmt_time(secs as i64 * 1000);
    vec![
        (l.len().to_string(), "SONGS".into()),
        (time, "LENGTH".into()),
        (plays.to_string(), "PLAYS".into()),
    ]
}

/// "FLAC 16/44": the file's kind from its extension, then bit depth and sample rate in kHz when
/// the scanner recorded them. Empty when the path has no extension.
fn kind_of(path: &str, ff: Option<&cinder_db::FileFacts>) -> String {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_uppercase();
    match ff {
        _ if ext.is_empty() || ext.len() > 4 => String::new(),
        Some(f) if f.bits > 0 && f.sample_rate > 0 => {
            format!("{ext} {}/{}", f.bits, f.sample_rate / 1000)
        }
        _ => ext,
    }
}

/// The first file's kind.
fn format_of(s: &Snapshot, l: &[SongRow]) -> String {
    let id = l.first().map_or(0, |t| t.object_id);
    let path = s.files.path.get(&id).map_or("", String::as_str);
    kind_of(path, s.files.file.get(&id))
}

/// The files' size in MB; empty when the scanner recorded none.
fn size_of<'a>(s: &Snapshot, l: impl IntoIterator<Item = &'a SongRow>) -> String {
    let bytes: u64 = l
        .into_iter()
        .filter_map(|t| s.files.file.get(&t.object_id))
        .map(|f| f.bytes)
        .sum();
    match bytes {
        0 => String::new(),
        n => format!("{} MB", ((n as f64 / 1_048_576.0).round() as u64).max(1)),
    }
}

fn genre_of(s: &Snapshot, l: &[SongRow]) -> String {
    let id = l.first().map_or(0, |t| t.genre_id);
    s.library
        .genres
        .iter()
        .find(|g| g.id == id && id != 0)
        .map_or_else(String::new, |g| g.name.clone())
}

/// "2011–2015", or the one year; empty when no album has a year.
fn years_of(albums: &[&AlbumRow]) -> String {
    let ys: Vec<i32> = albums
        .iter()
        .filter_map(|a| a.year.trim().parse().ok())
        .filter(|&y| y > 0)
        .collect();
    match (ys.iter().min(), ys.iter().max()) {
        (Some(a), Some(b)) if a != b => format!("{a}–{b}"),
        (Some(a), _) => a.to_string(),
        _ => String::new(),
    }
}

/// The genres of these albums (each by its first song), each once, in order.
fn genres_of(s: &Snapshot, albums: &[&AlbumRow]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in albums {
        let g = genre_of(s, &a.track_list);
        if !g.is_empty() && !out.contains(&g) {
            out.push(g);
        }
    }
    out
}

/// The folder of the first file.
fn location(s: &Snapshot, l: &[SongRow]) -> String {
    let path = l.first().and_then(|t| s.files.path.get(&t.object_id));
    path.and_then(|p| p.rsplit_once('/'))
        .map_or_else(String::new, |p| p.0.to_string())
}

fn days_since(t: i64) -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(t, |d| d.as_secs() as i64);
    ((now - t) / 86_400).max(0)
}

/// "Today", "12 d", "3 mo", "2 yr" since unix `t`; a dash for 0.
fn ago(t: i64) -> String {
    if t <= 0 {
        return "–".into();
    }
    match days_since(t) {
        0 => text("Today").into(),
        d @ 1..=59 => cinder_ui::ui_format!("{d} d", d = d),
        d @ 60..=364 => cinder_ui::ui_format!("{n} mo", n = (d + 15) / 30),
        d => cinder_ui::ui_format!("{n} yr", n = (d + 182) / 365),
    }
}

/// "today", "yesterday", "12 days ago", "3 months ago", "1 year ago", "2 years ago": the same
/// moment as [`ago`], in words, for a page's lines and an info screen's facts.
fn long_days(d: i64) -> String {
    match d {
        0 => text("today").into(),
        1 => text("yesterday").into(),
        2..=59 => cinder_ui::ui_format!("{n} days ago", n = d),
        60..=364 => cinder_ui::ui_format!("{n} months ago", n = (d + 15) / 30),
        _ if (d + 182) / 365 == 1 => text("1 year ago").into(),
        _ => cinder_ui::ui_format!("{n} years ago", n = (d + 182) / 365),
    }
}

/// [`long_days`] since unix `t`; empty for 0 (never).
fn ago_long(t: i64) -> String {
    match t {
        t if t <= 0 => String::new(),
        t => long_days(days_since(t)),
    }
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
        .filter(|o| o.artist == a.artist && !same(o) && !a.artist.trim().is_empty())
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
            let who = song_lists::artist_shown(&o.artist).to_string();
            items.push(Item::Album(o.album_id, o.name.clone(), who));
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
        title: song_lists::artist_shown(name).to_string(),
        ..Default::default()
    };
    if let Some(a) = lib.artists.iter().find(|a| a.name == name) {
        b.album = a.album_ids.first().copied().unwrap_or(0);
        b.art = a.arts.first().cloned().unwrap_or_default();
        // The listener's own photo (not hidden) is the header's cover: its key is no album's.
        if crate::artist_photo::shown(name).is_some() {
            b.album = cinder_ui::lib5::artist_photo_key(name);
        }
    }
    let mut albums: Vec<&AlbumRow> = lib
        .albums_flat()
        .into_iter()
        .filter(|a| a.artist == name)
        .collect();
    // A to Z, or by year while the Library's Albums are (#61).
    let year = |a: &AlbumRow| a.year.trim().parse::<i32>().unwrap_or(0);
    let sorts = crate::settings::get("v5_sort").unwrap_or_default();
    match sorts.split(',').nth(1) {
        Some("Release date") => albums.sort_by_key(|a| std::cmp::Reverse(year(a))),
        Some("-Release date") => albums.sort_by_key(|a| year(a)),
        _ => {}
    }
    let mut songs: Vec<(i64, i64)> = cinder_ui::song_lists::song_order(lib, 5)
        .into_iter()
        .filter(|&i| lib.songs[i].group_artist() == name)
        .map(|i| (lib.songs[i].album_id, lib.songs[i].object_id))
        .collect();
    // Played as the albums are listed; a song on nobody's album comes last.
    let at: HashMap<i64, usize> = (albums.iter().enumerate())
        .map(|(i, a)| (a.album_id, i))
        .collect();
    // The picture stays the one the Artists list shows, whatever the order.
    b.face = songs.iter().find(|s| s.0 == b.album).map(|s| s.1);
    songs.sort_by_key(|(album, _)| at.get(album).copied().unwrap_or(usize::MAX));
    b.songs = songs.into_iter().map(|(_, id)| id).collect();
    // "Folk · 2011–2015", then "2 albums · 14 songs", as the live player's header.
    let years = years_of(&albums);
    let genres = genres_of(s, &albums);
    let line1 = [genres.join(" · "), years.clone()];
    let line1: Vec<&str> = line1
        .iter()
        .map(String::as_str)
        .filter(|x| !x.is_empty())
        .collect();
    if !line1.is_empty() {
        b.facts.push(line1.join(" · "));
    }
    b.facts.push(format!(
        "{} · {}",
        cinder_ui::song_lists::n_albums(albums.len() as u32),
        n_songs(b.songs.len())
    ));
    b.queue_chips();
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
    let rows: Vec<SongRow> = b
        .songs
        .iter()
        .filter_map(|id| s.song(*id).cloned())
        .collect();
    let plays = rows.iter().map(|r| s.stat(r.object_id).plays).sum();
    let mut cells = stats(&rows, plays);
    cells.push((albums.len().to_string(), "ALBUMS".into()));
    b.items.push(Item::Sec("STATS"));
    b.items.push(Item::Stats(cells));
    b
}

/// The facts grid under an info page's buttons; short ones share a line.
fn fields(b: &mut Built, rows: Vec<(&'static str, String)>) {
    for (k, v) in rows {
        if !v.trim().is_empty() {
            b.items.push(Item::Field(k, v));
        }
    }
}

/// Facts that each take a line of their own (a date, a path); none without a value.
fn lines(b: &mut Built, rows: Vec<(&'static str, String)>) {
    for (k, v) in rows {
        if !v.trim().is_empty() {
            b.items.push(Item::Line(k, v));
        }
    }
}

fn album_info(s: &Snapshot, id: i64, name: &str) -> Built {
    let mut b = album(s, id, name);
    let Some(a) = find_album(s, id, name) else {
        return b;
    };
    b.head = text("Album info").into();
    b.items.clear();
    b.info_chips();
    b.chip("Artist", Do::Artist);
    let l = &a.track_list;
    let plays: u32 = l.iter().map(|t| s.stat(t.object_id).plays).sum();
    let last = l
        .iter()
        .map(|t| s.stat(t.object_id).last_played)
        .max()
        .unwrap_or(0);
    let secs = cinder_ui::song_lists::total_secs(l.iter().map(|t| t.dur.as_str())).unwrap_or(0);
    let year = a.year.trim();
    let year = if year == "0" { "" } else { year };
    let hires = text(if l.iter().any(|t| t.is_hires) {
        "Yes"
    } else {
        "No"
    });
    let gain = extra_of(
        s,
        |k| matches!(k, Kind::AlbumInfo(i, n) if *i == id && n == name),
    )
    .and_then(|e| e.gain)
    .map(album_db);
    fields(
        &mut b,
        vec![
            ("Year", year.to_string()),
            ("Songs", group_thousands(l.len())),
            ("Length", cinder_core::library::fmt_time(secs as i64 * 1000)),
            ("Plays", group_thousands(plays as usize)),
            ("Format", format_of(s, l)),
            ("Genre", genre_of(s, l)),
            ("Size", size_of(s, l)),
            (
                "Added",
                if a.added > 0 {
                    ago(a.added)
                } else {
                    String::new()
                },
            ),
        ],
    );
    lines(
        &mut b,
        vec![
            ("Hi-Res", hires.to_string()),
            ("Last played", ago_long(last)),
            ("ReplayGain", gain.unwrap_or_default()),
            ("Location", location(s, l)),
        ],
    );
    b
}

fn signed(g: f32) -> String {
    format!("{}{:.1}", if g < 0.0 { '−' } else { '+' }, g.abs())
}

fn album_db(g: f32) -> String {
    cinder_ui::ui_format!("{db} dB album", db = signed(g))
}

fn artist_info(s: &Snapshot, name: &str) -> Built {
    let mut b = artist(s, name);
    b.head = text("Artist info").into();
    b.items.clear();
    b.info_chips();
    let rows: Vec<SongRow> = b
        .songs
        .iter()
        .filter_map(|id| s.song(*id).cloned())
        .collect();
    let plays: u32 = rows.iter().map(|r| s.stat(r.object_id).plays).sum();
    let last = rows
        .iter()
        .map(|r| s.stat(r.object_id).last_played)
        .max()
        .unwrap_or(0);
    let secs = cinder_ui::song_lists::total_secs(rows.iter().map(|t| t.dur.as_str())).unwrap_or(0);
    let albums = s
        .library
        .albums_flat()
        .iter()
        .filter(|a| a.artist == name)
        .count();
    let mine: Vec<&AlbumRow> = s
        .library
        .albums_flat()
        .into_iter()
        .filter(|a| a.artist == name)
        .collect();
    let first = rows
        .iter()
        .map(|r| r.added)
        .filter(|&t| t > 0)
        .min()
        .unwrap_or(0);
    fields(
        &mut b,
        vec![
            ("Albums", group_thousands(albums)),
            ("Songs", group_thousands(rows.len())),
            ("Length", cinder_core::library::fmt_time(secs as i64 * 1000)),
            ("Plays", group_thousands(plays as usize)),
            ("Years", years_of(&mine)),
            ("Size", size_of(s, &rows)),
        ],
    );
    lines(
        &mut b,
        vec![
            ("Genres", genres_of(s, &mine).join(", ")),
            ("Last played", ago_long(last)),
            ("First added", ago_long(first)),
            ("Location", location(s, &rows)),
        ],
    );
    b
}

fn playlist_info(s: &Snapshot, id: i64) -> Built {
    let mut b = playlist(s, id);
    let Some(p) = s.playlists.iter().find(|p| p.id == id) else {
        return b;
    };
    b.head = text("Playlist info").into();
    b.items.clear();
    b.info_chips();
    let updated = extra_of(
        s,
        |k| matches!(k, Kind::Playlist(i) | Kind::PlaylistInfo(i) if *i == id),
    )
    .map_or(0, |e| e.updated);
    let l = &p.track_list;
    let plays: u32 = l.iter().map(|t| s.stat(t.object_id).plays).sum();
    let secs = cinder_ui::song_lists::total_secs(l.iter().map(|t| t.dur.as_str())).unwrap_or(0);
    let artists: std::collections::HashSet<&str> = l.iter().map(|t| t.artist.as_str()).collect();
    let albums: std::collections::HashSet<i64> = l.iter().map(|t| t.album_id).collect();
    fields(
        &mut b,
        vec![
            ("Songs", group_thousands(l.len())),
            ("Length", cinder_core::library::fmt_time(secs as i64 * 1000)),
            ("Plays", group_thousands(plays as usize)),
            ("Artists", group_thousands(artists.len())),
            ("Albums", group_thousands(albums.len())),
            ("Size", size_of(s, l)),
            (
                "Type",
                text(match (p.smart, p.user) {
                    (true, _) => "Smart",
                    (_, true) => "Yours",
                    _ => "Sony's",
                })
                .into(),
            ),
            (
                "Updated",
                if updated > 0 {
                    ago(updated)
                } else {
                    String::new()
                },
            ),
        ],
    );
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
    // The artist's page is a tap on the name.
    b.chip("Playlist", Do::AddTo);
    b.chip("Album", Do::Album);
    if let Some(i) = s.info.as_ref().filter(|i| i.0 == id) {
        let item = |(k, v): &(&'static str, String)| match *k {
            "Album" | "Last played" | "ReplayGain" | "File" => Item::Line(k, v.clone()),
            _ => Item::Field(k, v.clone()),
        };
        b.items = i.1.iter().map(item).collect();
    }
    if crate::moods::enabled() && s.moods.contains(id) && s.moods.len() > 1 {
        b.items
            .insert(0, Item::Link(Glyph::Similar, "Similar songs"));
    }
    b
}

/// In the order of `moods::NAMES`.
pub const MOOD_ICONS: [Glyph; 6] = [
    Glyph::Calm,
    Glyph::Focus,
    Glyph::Sun,
    Glyph::Fire,
    Glyph::Rain,
    Glyph::Noise,
];

/// The six moods, and the way to their settings.
fn moods_page(s: &Snapshot) -> Built {
    let mut b = Built {
        head: text("Moods").into(),
        ..Default::default()
    };
    // Switched off, or the analysis went away, while the page was open.
    if crate::moods::enabled() && !s.moods.is_empty() {
        let moods = cinder_core::moods::Mood::ALL;
        b.items = (crate::moods::NAMES.iter().zip(MOOD_ICONS).zip(moods))
            .map(|((name, icon), m)| Item::Tile(icon, name, n_songs(s.moods.songs(m).len())))
            .collect();
    }
    b.items.push(Item::Link(Glyph::Gear, "Mood settings"));
    b
}

fn mix_page(s: &Snapshot, mix: crate::moods::Mix) -> Built {
    let mut b = Built {
        head: mix.title().into(),
        title: mix.title().into(),
        songs: mix.ids(s),
        ..Default::default()
    };
    if let crate::moods::Mix::Similar(id) = mix {
        if let Some(seed) = s.song(id) {
            b.sub = cinder_ui::ui_format!("Like {name}", name = seed.title);
            // What Save offers and Up Next says.
            b.title = b.sub.clone();
        }
    } else {
        let durs = b.songs.iter().filter_map(|id| s.song(*id));
        b.sub = songs_min(b.songs.len(), durs);
    }
    if !b.songs.is_empty() {
        b.queue_chips();
        b.side("Save", Glyph::Plus, Do::SaveMix);
    }
    b.items = b.songs.iter().map(|&id| Item::Song(id, None)).collect();
    b
}

/// Is `s` too long for the lines Song info's header has for it? A wide (CJK) letter counts twice.
fn cut(s: &str, room: usize) -> bool {
    s.chars()
        .map(|c| 1 + (c >= '\u{2e80}') as usize)
        .sum::<usize>()
        > room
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
    let album = find_album(s, r.album_id, &r.art);
    if r.track > 0 {
        put(
            "Track",
            match album.map(|a| a.track_list.iter().filter(|t| t.disc <= 1).count()) {
                _ if r.disc > 1 => {
                    cinder_ui::ui_format!("{n} on disc {d}", n = r.track, d = r.disc)
                }
                // A list shorter than the number has songs missing: no "12 of 3".
                Some(all) if all >= r.track as usize => {
                    cinder_ui::ui_format!("{n} of {all}", n = r.track, all = all)
                }
                _ => r.track.to_string(),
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
    put("Format", kind_of(&path, s.files.file.get(&id)));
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
    put("Plays", group_thousands(st.plays as usize));
    if r.added > 0 {
        put("Added", ago(r.added));
    }
    put("Album", album.map_or(String::new(), |a| a.name.clone()));
    // Only what the header could not show in full, or does not say.
    if cut(&r.title, 28) {
        put("Title", r.title.clone());
    }
    if cut(&r.artist, 18) {
        put("Artist", r.artist.clone());
    }
    if r.album_artist != r.artist {
        put("Album artist", r.album_artist.clone());
    }
    put("Last played", ago_long(st.last_played));
    let gain = cinder_core::lyrics::replaygain(&path);
    let song = gain
        .track_db
        .map(|g| cinder_ui::ui_format!("{db} dB song", db = signed(g)));
    let both: Vec<_> = song
        .into_iter()
        .chain(gain.album_db.map(album_db))
        .collect();
    put("ReplayGain", both.join(", "));
    put("File", path);
    out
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

    /// Files without tags are one album and one artist with no name: seen on the player as blank
    /// rows, a blank page title and a blank Shelf card (12-25).
    #[test]
    fn an_album_and_an_artist_without_a_name_are_called_unknown() {
        let mut s = snap();
        let mut lib = (*s.library).clone();
        let a = &mut lib.album_groups[0].albums[0];
        (a.name, a.artist, a.album_id) = (String::new(), String::new(), 305);
        lib.artists[0].name.clear();
        s.library = Arc::new(lib);
        let mut b = Built::default();
        b.update(&Kind::Album(305, String::new()), &s);
        assert_eq!(b.title, "Unknown album");
        b.update(&Kind::Artist(String::new()), &s);
        assert_eq!(b.title, "Unknown artist");
        // Two albums that both lack an artist are not by the same one.
        let mut lib = (*s.library).clone();
        for a in lib.album_groups.iter_mut().flat_map(|g| &mut g.albums) {
            a.artist.clear();
        }
        s.library = Arc::new(lib);
        b.update(&Kind::Album(305, String::new()), &s);
        let more_by = |i: &Item| matches!(i, Item::Head(h) if h.starts_with("MORE BY"));
        assert!(!b.items.iter().any(more_by));
        use crate::shelf::Place;
        assert_eq!(Place::Album(305, String::new()).name(&s), "Unknown album");
        assert_eq!(Place::Artist(String::new()).name(&s), "Unknown artist");
    }

    /// Dates read as the live player's: words for a page, a short form for the stats.
    #[test]
    fn dates_are_relative() {
        let long = [0, 1, 2, 59, 60, 364, 365, 547, 548, 1100].map(long_days);
        let want = [
            "today",
            "yesterday",
            "2 days ago",
            "59 days ago",
            "2 months ago",
            "12 months ago",
            "1 year ago",
            "1 year ago",
            "2 years ago",
            "3 years ago",
        ];
        assert_eq!(long, want);
        assert_eq!(ago_long(0), "");
        assert_eq!(ago(0), "–");
        let day = 86_400;
        let t = |d: i64| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64
                - d * day
                - 60
        };
        assert_eq!(
            [ago(t(0)), ago(t(5)), ago(t(100)), ago(t(800))],
            ["Today", "5 d", "3 mo", "2 yr"]
        );
        assert_eq!(ago_long(t(3)), "3 days ago");
    }

    /// An empty playlist has a count and no length, and asks for no cover.
    #[test]
    fn an_empty_playlist_has_no_length_or_cover() {
        let mut s = snap();
        Arc::make_mut(&mut s.playlists).push(cinder_ui::model::PlaylistRow {
            id: -77,
            name: "New".into(),
            user: true,
            ..Default::default()
        });
        let mut b = Built::default();
        b.update(&Kind::Playlist(-77), &s);
        assert_eq!(b.facts[0], n_songs(0));
        assert_eq!(b.cover_want(), None);
    }

    /// #61: an artist's albums are A to Z, or by year while the Library's Albums are, and playing
    /// the artist follows the list.
    #[test]
    fn an_artists_albums_follow_the_librarys_order() {
        let _turn = crate::settings::fresh();
        let mut s = snap();
        let mut lib = (*s.library).clone();
        let base = lib.album_groups[0].albums[0].clone();
        let name = base.artist.clone();
        // The ids run against both orders, as a rebuilt library's do.
        let made = [
            ("Ants", "1999", 30),
            ("Bees", "2010", 20),
            ("Cats", "1980", 10),
        ];
        lib.album_groups.truncate(1);
        lib.album_groups[0].albums = (made.iter())
            .map(|&(n, y, id)| AlbumRow {
                name: n.into(),
                year: y.into(),
                album_id: id,
                ..base.clone()
            })
            .collect();
        lib.songs = (made.iter())
            .map(|&(n, _, id)| SongRow {
                title: n.into(),
                artist: name.clone(),
                album_id: id,
                object_id: id + 1,
                ..Default::default()
            })
            .collect();
        lib.artists.truncate(1);
        (lib.artists[0].name, lib.artists[0].album_ids) = (name.clone(), vec![10, 20]);
        lib.prepare_order();
        s.library = Arc::new(lib);
        for (sort, want) in [
            ("Title,Artist", [31, 21, 11]),
            ("Title,Release date", [21, 31, 11]),
            ("Title,-Release date", [11, 31, 21]),
        ] {
            let _ = crate::settings::set("v5_sort", sort);
            let b = artist(&s, &name);
            let shown: Vec<i64> = (b.items.iter())
                .filter_map(|i| match i {
                    Item::Album(id, ..) => Some(id + 1),
                    _ => None,
                })
                .collect();
            assert_eq!((&shown[..], &b.songs[..]), (&want[..], &want[..]), "{sort}");
            assert_eq!(b.cover_want(), Some(11), "the picture stays: {sort}");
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
                .any(|i| matches!(i, Item::Field(n, _) | Item::Line(n, _) if *n == k))
        };
        assert!(has(&b, "Track") && has(&b, "File") && has(&b, "Format"));
        assert!(!has(&b, "Last played"), "never played: no date");
        b.update(&Kind::Artist(r.group_artist().into()), &s);
        assert!(b.songs.contains(&id) && b.title == r.group_artist());
        let a = s.library.albums_flat()[0].clone();
        b.update(&Kind::Album(a.album_id, a.art.clone()), &s);
        assert_eq!(b.songs.len(), a.track_list.len());
    }

    /// "1 of 9" counts the song's own disc, not every disc of its album.
    #[test]
    fn a_track_is_counted_on_its_own_disc() {
        let mut s = snap();
        let mut lib = (*s.library).clone();
        let a = lib
            .album_groups
            .iter_mut()
            .flat_map(|g| &mut g.albums)
            .find(|a| a.track_list.len() > 2)
            .expect("the sample has an album of three");
        for (i, t) in a.track_list.iter_mut().enumerate() {
            (t.disc, t.track) = (1, i as i32 + 1);
        }
        let last = a.track_list.last_mut().unwrap();
        (last.disc, last.track) = (2, 1);
        let (one, two) = (
            a.track_list[0].clone(),
            a.track_list.last().unwrap().clone(),
        );
        let first_disc = a.track_list.len() - 1;
        for r in [&one, &two] {
            *lib.songs
                .iter_mut()
                .find(|x| x.object_id == r.object_id)
                .unwrap() = r.clone();
        }
        s.library = Arc::new(lib);
        let track = |id| {
            facts(&s, id)
                .into_iter()
                .find(|f| f.0 == "Track")
                .unwrap()
                .1
        };
        assert_eq!(track(one.object_id), format!("1 of {first_disc}"));
        assert_eq!(track(two.object_id), "1 on disc 2");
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
        let Some(Item::Album(_, _, who)) =
            b.items.iter().rev().find(|i| matches!(i, Item::Album(..)))
        else {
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
