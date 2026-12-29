//! Audiobooks (`docs/PLAN_v0.5.md` feature map: Audiobooks), from the PlayIt board's `books` page
//! and its book page. A book is a folder under `LEARNING`; its place is v0.4's `cinder_books.tsv`
//! (`cinder_core::books`), so v0.4 and v0.5 keep one place per book. Bookmarks are v0.5's own
//! file beside it.

use cinder_core::books::{self as core, Store};
use cinder_ui::audiobooks::n_chapters;
use cinder_ui::i18n::text;
use cinder_ui::model::{BookRow, Library};
use cinder_ui::set5::{Glyph, Kind, Row};
use cinder_ui::song_lists::{dur_secs, fmt_total};
use cinder_ui::ui_format;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// The installer put the component in (v0.4's flag file); off, `LEARNING` files are songs.
pub fn on() -> bool {
    #[cfg(test)]
    return ON.load(std::sync::atomic::Ordering::SeqCst);
    #[cfg(not(test))]
    cinder_core::books::enabled()
}

#[cfg(test)]
pub static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// The setting for the books' folders in Library ▸ Folders, and its choices.
pub const FOLDERS_KEY: &str = "v5_book_folders";
pub const FOLDERS: &[(&str, &str)] = &[
    ("off", "Off"),
    ("book", "Play as audiobooks"),
    ("music", "Play as music"),
];

/// Are the books in Folders (yes, until Off is picked), and does one play as music there: in the
/// order music is set to, with the folder's own list?
pub fn in_folders() -> (bool, bool) {
    let how = crate::settings::get(FOLDERS_KEY);
    let how = how.as_deref();
    (on() && how != Some("off"), on() && how == Some("music"))
}

pub fn title() -> &'static str {
    text("Audiobooks")
}

/// The volume the two files are on.
const DIR: &str = "/contents";
const MARKS: &str = "cinder_books_marks.tsv";
const MARKS_HEADER: &str = "#CINDER-BOOK-MARKS/1\n# folder\tchapter\tposition_ms\n";
/// The setting behind "Sleep at chapter end".
pub const SLEEP_KEY: &str = "v5_book_sleep";

/// A place the listener kept in a book.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub dir: String,
    /// The chapter's file path: object ids are re-issued by every rescan.
    pub file: String,
    pub pos_ms: i64,
}

/// The marks file's text; a line that does not read is skipped on its own.
pub fn parse_marks(body: &str) -> Vec<Mark> {
    let mut out = Vec::new();
    for line in body
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let mut f = line.trim_end_matches('\r').split('\t');
        if let (Some(dir), Some(file), Some(Ok(pos_ms))) = (
            f.next(),
            f.next(),
            f.next().map(|p| p.trim().parse::<i64>()),
        ) {
            let (dir, file) = (dir.to_string(), file.to_string());
            out.push(Mark {
                dir,
                file,
                pos_ms: pos_ms.max(0),
            });
        }
    }
    out
}

pub fn serialize_marks(marks: &[Mark]) -> String {
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], "");
    let mut s = String::from(MARKS_HEADER);
    for m in marks {
        s += &format!("{}\t{}\t{}\n", clean(&m.dir), clean(&m.file), m.pos_ms);
    }
    s
}

struct State {
    places: Store,
    marks: Vec<Mark>,
    marks_path: String,
    /// `marks` holds what the file does. Until it was read it may only look empty (the drive was
    /// at a computer), and a mark written then would be the only one left.
    marks_read: bool,
    /// The file and place a play began with, and when: see [`core::holds_back`].
    hold: Option<(String, i64, Instant)>,
    /// When the place was last recorded, and when it last changed.
    recorded: Option<Instant>,
    changed: Instant,
}

impl State {
    fn open(dir: &str) -> State {
        let marks_path = format!("{dir}/{MARKS}");
        let mut s = State {
            places: Store::open(format!("{dir}/cinder_books.tsv")),
            marks: Vec::new(),
            marks_path,
            marks_read: false,
            hold: None,
            recorded: None,
            changed: Instant::now(),
        };
        let _ = s.read_marks();
        s
    }

    /// Read the marks if they were not yet. No file is no marks, and is looked for again.
    fn read_marks(&mut self) -> std::io::Result<()> {
        if self.marks_read {
            return Ok(());
        }
        match std::fs::read_to_string(&self.marks_path) {
            Ok(body) => (self.marks, self.marks_read) = (parse_marks(&body), true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        Ok(())
    }

    /// The marks file's new text, for the backend to write.
    fn marks_file(&mut self) -> (String, String) {
        self.marks_read = true;
        REV.fetch_add(1, Ordering::SeqCst);
        (self.marks_path.clone(), serialize_marks(&self.marks))
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// Bumped when a place or a mark moved, so the book page is rebuilt.
static REV: AtomicU64 = AtomicU64::new(0);

pub fn rev() -> u64 {
    REV.load(Ordering::SeqCst)
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(STATE
        .lock()
        .unwrap()
        .get_or_insert_with(|| State::open(DIR)))
}

/// Start over from the files in `dir` (a test's own folder).
#[cfg(test)]
pub fn reset(dir: &str) {
    *STATE.lock().unwrap() = Some(State::open(dir));
}

/// A computer had the drive: its files are the newest, but for what is still to be written here.
pub fn reread() {
    if let Some(s) = STATE.lock().unwrap().as_mut() {
        s.places.reread();
        if !crate::unsaved::waiting(&s.marks_path) {
            s.marks_read = false;
            let _ = s.read_marks();
        }
        REV.fetch_add(1, Ordering::SeqCst);
    }
}

/// Where the listener is in `b`: its chapter, the ms in it, and whether the book is finished.
/// The store is live; the row's own place (read when the library was built) stands where the store
/// has none.
pub fn place(b: &BookRow) -> (usize, i64, bool) {
    with(|s| match s.places.get(&b.dir) {
        Some(_) => s.places.place(&b.dir, &b.paths),
        None => (b.chapter, b.pos_ms, b.finished),
    })
}

fn secs_of(b: &BookRow, i: usize) -> Option<u32> {
    b.chapters.get(i).and_then(|c| dur_secs(&c.dur))
}

/// The time left in the book from `pos_ms` into chapter `at`; `None` when a length is unknown.
pub fn left_secs(b: &BookRow, at: usize, pos_ms: i64) -> Option<u32> {
    let all = (at..b.chapters.len()).try_fold(0u32, |a, i| Some(a + secs_of(b, i)?))?;
    Some(all.saturating_sub((pos_ms.max(0) / 1000) as u32))
}

/// Has the listener started the book and not finished it?
pub fn started(b: &BookRow) -> bool {
    let (ch, pos, done) = place(b);
    !done && (ch > 0 || pos > 0)
}

/// The list row's second line.
pub fn sub(b: &BookRow) -> String {
    let (ch, pos, done) = place(b);
    let n = n_chapters(b.chapters.len());
    if done {
        return ui_format!("Finished, {n}", n = n);
    }
    if !started(b) {
        return ui_format!("Not started, {n}", n = n);
    }
    let (at, all) = (ch + 1, b.chapters.len());
    match left_secs(b, ch, pos) {
        Some(s) => ui_format!(
            "Chapter {at} of {all}, {left} left",
            at = at,
            all = all,
            left = fmt_total(s)
        ),
        None => ui_format!("Chapter {at} of {all}", at = at, all = all),
    }
}

/// The page's line under the author: how many chapters, and how much is left.
pub fn facts(b: &BookRow) -> Vec<String> {
    let (ch, pos, done) = place(b);
    let mut out = vec![n_chapters(b.chapters.len())];
    match left_secs(b, ch, pos).filter(|_| !done) {
        Some(s) => out.push(ui_format!("{left} left", left = fmt_total(s))),
        None if done => out.push(text("Finished").to_string()),
        None => {}
    }
    out
}

/// How much of the book is heard, 0 to 100: by time, or by chapter when a length is not known.
pub(crate) fn heard(b: &BookRow) -> u8 {
    let (ch, pos, done) = place(b);
    if done || !started(b) {
        return if done { 100 } else { 0 };
    }
    let (left, all) = match (left_secs(b, ch, pos), left_secs(b, 0, 0)) {
        (Some(left), Some(all)) if all > 0 => (left as u64, all as u64),
        _ => ((b.chapters.len() - ch) as u64, b.chapters.len() as u64),
    };
    (100 - (left * 100 / all).min(100)) as u8
}

/// The word a chapter's row ends with: heard, how far in, or how long.
pub fn chapter_end(b: &BookRow, i: usize) -> String {
    let (ch, pos, done) = place(b);
    let secs = secs_of(b, i);
    if done || (started(b) && i < ch) {
        return text("Heard").to_string();
    }
    match (started(b) && i == ch, secs) {
        (true, Some(s)) if s > 0 => ui_format!("{p} %", p = (pos / 10 / s as i64).clamp(0, 100)),
        (true, _) => "0 %".into(),
        (false, Some(s)) => fmt_total(s),
        (false, None) => String::new(),
    }
}

/// "12:40", or "1:02:09".
pub fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    match s {
        3600.. => format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60),
        _ => format!("{}:{:02}", s / 60, s % 60),
    }
}

/// `b`'s marks, in book order.
pub fn marks_of(b: &BookRow) -> Vec<Mark> {
    let mut v: Vec<Mark> = with(|s| {
        let _ = s.read_marks();
        s.marks.iter().filter(|m| m.dir == b.dir).cloned().collect()
    });
    v.retain(|m| b.paths.contains(&m.file));
    v.sort_by_key(|m| (b.paths.iter().position(|p| *p == m.file), m.pos_ms));
    v
}

/// Keep a mark, and the marks file's new text for the backend to write; `None` when it is there.
/// An error: the file cannot be read, so nothing may be written over it.
pub fn add_mark(m: Mark) -> std::io::Result<Option<(String, String)>> {
    with(|s| {
        s.read_marks()?;
        if s.marks.contains(&m) {
            return Ok(None);
        }
        s.marks.push(m);
        Ok(Some(s.marks_file()))
    })
}

pub fn remove_mark(m: &Mark) -> std::io::Result<(String, String)> {
    with(|s| {
        s.read_marks()?;
        s.marks.retain(|x| x != m);
        Ok(s.marks_file())
    })
}

/// Which of the book's files (those `has` finds) to start at and how far in: its saved place, or
/// the top for a book not started or finished.
pub fn start(b: &BookRow, has: impl Fn(&str) -> bool) -> (usize, i64) {
    let resolved: Vec<String> = b.paths.iter().filter(|p| has(p)).cloned().collect();
    let (chapter, pos_ms, finished) = place(b);
    // `start_point` reads the store itself; a row's own place stands in until there is one.
    with(|s| match s.places.get(&b.dir) {
        Some(_) => core::start_point(&s.places, b, &resolved),
        None => match b.paths.get(chapter).filter(|_| !finished) {
            Some(want) => resolved
                .iter()
                .position(|f| f == want)
                .map_or((0, 0), |i| (i, pos_ms)),
            None => (0, 0),
        },
    })
}

/// A play of the book began at `file`, `ms` in: the first reports must not replace that place.
pub fn begin(file: &str, ms: i64) {
    with(|s| s.hold = (ms > 0).then(|| (file.to_string(), ms, Instant::now())));
}

/// The playing file is `file`, `cur_ms` into it of `total_ms`: the place it is kept as. Called with
/// the shell's once-a-second position report; recorded every five seconds and at once on a pause,
/// written when it has settled for three (v0.4's rhythm).
pub fn position(lib: &Library, file: &str, cur_ms: i64, total_ms: i64, playing: bool) {
    let Some(dir) = core::book_dir(file).filter(|_| !lib.books.is_empty()) else {
        return;
    };
    let Some(b) = lib.books.iter().find(|b| b.dir == dir) else {
        return;
    };
    with(|s| {
        if playing && s.recorded.is_some_and(|r| r.elapsed().as_secs() < 5) {
            return flush(s);
        }
        s.recorded = Some(Instant::now());
        let pos = cur_ms.max(0) / 1000 * 1000;
        if let Some((held, want, at)) = &s.hold {
            if core::holds_back(held, *want, at.elapsed().as_secs(), file, pos) {
                return;
            }
            s.hold = None;
        }
        let idx = b.paths.iter().position(|p| p == file).unwrap_or(0);
        if core::is_finished(idx, b.paths.len(), cur_ms, total_ms) {
            s.places.finish(dir, file);
        } else {
            s.places.record(dir, file, pos);
        }
        if s.places.is_dirty() {
            s.changed = Instant::now();
            REV.fetch_add(1, Ordering::SeqCst);
        }
        flush(s);
    });
}

/// Write the places once they have settled for three seconds; a pause writes at once.
fn flush(s: &mut State) {
    if s.places.is_dirty() && s.changed.elapsed().as_secs() >= 3 {
        if let Err(e) = s.places.flush() {
            s.changed = Instant::now();
            eprintln!("cinder-app5: audiobook places not written ({e}) — will retry");
        }
    }
}

/// Write the places now (a pause; the volume is going to a PC).
pub fn flush_now() {
    with(|s| {
        if let Err(e) = s.places.flush() {
            eprintln!("cinder-app5: audiobook places not written ({e})");
        }
    });
}

/// Sleep at chapter end is on.
pub fn sleep_on() -> bool {
    crate::settings::flag(SLEEP_KEY, false)
}

/// Should playback stop when `file` ends? The shell asks `cinder_get_stop_after` and pauses just
/// before a track's end, so a chapter is a track: no new hook in the player is needed. The option
/// is for books only; a song does not trip it.
pub fn stops_after(lib: &Library, file: &str) -> bool {
    sleep_on() && !lib.books.is_empty() && core::book_dir(file).is_some()
}

/// What a tap on a row of the books list does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Nothing,
    /// Book `i` of the library: its page.
    Book(usize),
}

/// The books list's rows, and what a tap on each does.
pub fn rows(lib: &Library) -> (Vec<Row>, Vec<Do>) {
    let row = |label: &str, sub: &str, kind| Row {
        label: label.into(),
        sub: sub.into(),
        kind,
    };
    let mut out = Vec::new();
    if lib.books.is_empty() {
        out.push((
            row(
                text("No audiobooks yet"),
                text("Put books in the LEARNING folder over USB"),
                Kind::Hero(Glyph::Book),
            ),
            Do::Nothing,
        ));
        let note = text("One folder per book. The player keeps your place in each one.");
        out.push((row(note, "", Kind::Note), Do::Nothing));
        let path = text("LEARNING / Book name / 01.mp3");
        out.push((row(path, "", Kind::Note), Do::Nothing));
        return out.into_iter().unzip();
    }
    let mut head = String::new();
    for (i, b) in lib.books.iter().enumerate() {
        let now: Vec<&str> = [&b.author, &b.series]
            .iter()
            .map(|s| s.as_str())
            .filter(|s| !s.is_empty())
            .collect();
        let now = now.join(" \u{00b7} ").to_uppercase();
        if now != head {
            head = now;
            if !head.is_empty() {
                out.push((row(&head, "", Kind::Sec), Do::Nothing));
            }
        }
        out.push((
            row(&b.list_title(), &sub(b), Kind::Heard(heard(b))),
            Do::Book(i),
        ));
    }
    out.push((
        row(text("Each book keeps its place."), "", Kind::Note),
        Do::Nothing,
    ));
    out.into_iter().unzip()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cinder_ui::model::SongRow;

    /// A fresh store in a folder of its own.
    fn fresh(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("app5-books-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.to_string_lossy().to_string();
        reset(&dir);
        dir
    }

    fn book() -> BookRow {
        let dir = "/contents/LEARNING/Le Guin/Earthsea";
        let chapters = (1..=4)
            .map(|i| SongRow {
                title: format!("Chapter {i}"),
                dur: "10:00".into(),
                ..Default::default()
            })
            .collect();
        BookRow {
            title: "Earthsea".into(),
            author: "Le Guin".into(),
            dir: dir.into(),
            chapters,
            paths: (1..=4).map(|i| format!("{dir}/{i:02}.mp3")).collect(),
            ..Default::default()
        }
    }

    fn lib(b: BookRow) -> Library {
        Library {
            books: vec![b],
            ..Default::default()
        }
    }

    /// A marks file that could not be read is not an empty one: the next mark must not replace it.
    #[test]
    fn a_mark_made_after_a_failed_read_keeps_the_ones_on_the_drive() {
        let _turn = crate::settings::fresh();
        let dir = fresh("unread");
        let b = book();
        let at = |i: usize| Mark {
            dir: b.dir.clone(),
            file: b.paths[i].clone(),
            pos_ms: 1000,
        };
        // The drive is away as the state opens: the read fails, though not with "no such file".
        let file = format!("{dir}/{MARKS}");
        std::fs::create_dir(&file).unwrap();
        reset(&dir);
        assert!(
            add_mark(at(0)).is_err(),
            "nothing is written over what cannot be read"
        );
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, serialize_marks(&[at(1)])).unwrap();
        let (_, body) = add_mark(at(2)).unwrap().unwrap();
        assert_eq!(parse_marks(&body), [at(1), at(2)]);
        let (_, body) = remove_mark(&at(1)).unwrap();
        assert_eq!(parse_marks(&body), [at(2)]);
    }

    #[test]
    fn the_sub_line_says_where_the_listener_is() {
        let _t = crate::settings::fresh();
        fresh("sub");
        let mut b = book();
        assert_eq!(sub(&b), "Not started, 4 chapters");
        (b.chapter, b.pos_ms) = (1, 300_000);
        assert_eq!(sub(&b), "Chapter 2 of 4, 25 min left");
        assert_eq!(chapter_end(&b, 0), "Heard");
        assert_eq!(chapter_end(&b, 1), "50 %");
        assert_eq!(chapter_end(&b, 2), "10 min");
        b.finished = true;
        assert_eq!(sub(&b), "Finished, 4 chapters");
        assert_eq!(chapter_end(&b, 3), "Heard");
    }

    #[test]
    fn resume_starts_at_the_saved_chapter_and_ms_and_the_place_round_trips() {
        let _t = crate::settings::fresh();
        let dir = fresh("place");
        let b = book();
        let all = |_: &str| true;
        assert_eq!(start(&b, all), (0, 0), "never started");
        let l = lib(b.clone());
        let file = &b.paths[2];
        // The first report after a play is held back until the seek lands.
        begin(file, 125_000);
        position(&l, file, 2_000, 600_000, true);
        assert_eq!(
            start(&b, all),
            (0, 0),
            "the top of the chapter is not the place"
        );
        position(&l, file, 126_000, 600_000, false);
        assert_eq!(start(&b, all), (2, 126_000));
        flush_now();
        // v0.4's file, in v0.4's format: its own reader finds the place.
        let body = std::fs::read_to_string(format!("{dir}/cinder_books.tsv")).unwrap();
        let got = &core::parse(&body)[&b.dir];
        assert_eq!(
            (got.chapter.as_str(), got.pos_ms, got.finished),
            (file.as_str(), 126_000, false)
        );
        reset(&dir);
        assert_eq!(start(&b, all), (2, 126_000));
        // A chapter gone from the card: the start moves to what is left.
        assert_eq!(start(&b, |p| p != b.paths[0]).0, 1);
        // The last chapter's end finishes the book; it plays again from the top.
        position(&l, &b.paths[3], 599_000, 600_000, false);
        assert_eq!(place(&b), (3, 0, true));
        assert_eq!(start(&b, all), (0, 0));
    }

    #[test]
    fn a_backup_put_back_over_usb_stays_back() {
        let _turn = crate::settings::fresh();
        let dir = fresh("usb");
        let b = book();
        let at = |i: usize| Mark {
            dir: b.dir.clone(),
            file: b.paths[i].clone(),
            pos_ms: 1000,
        };
        let (file, body) = add_mark(at(0)).unwrap().unwrap();
        std::fs::write(&file, body).unwrap();
        position(&lib(b.clone()), &b.paths[0], 9_000, 600_000, false);
        flush_now();
        // The computer puts back an older bookmark and an older place.
        std::fs::write(&file, serialize_marks(&[at(2)])).unwrap();
        let mut old = Store::open(format!("{dir}/cinder_books.tsv"));
        old.record(&b.dir, &b.paths[3], 5_000);
        old.flush().unwrap();
        reread();
        assert_eq!(marks_of(&b), [at(2)]);
        assert_eq!(place(&b), (3, 5_000, false));
        let (_, body) = add_mark(at(1)).unwrap().unwrap();
        assert_eq!(parse_marks(&body), [at(2), at(1)]);
        // One still to be written here is newer than the file.
        std::fs::create_dir(format!("{file}.tmp")).unwrap();
        assert!(crate::unsaved::write(file, body).is_err());
        reread();
        assert_eq!(marks_of(&b), [at(1), at(2)]);
    }

    #[test]
    fn a_bookmark_round_trips_through_its_file() {
        let _t = crate::settings::fresh();
        let dir = fresh("marks");
        let b = book();
        let m = Mark {
            dir: b.dir.clone(),
            file: b.paths[1].clone(),
            pos_ms: 760_000,
        };
        let (path, body) = add_mark(m.clone()).unwrap().unwrap();
        assert!(add_mark(m.clone()).unwrap().is_none(), "once");
        std::fs::write(&path, body).unwrap();
        assert_eq!(
            parse_marks(&std::fs::read_to_string(&path).unwrap()),
            std::slice::from_ref(&m)
        );
        reset(&dir);
        assert_eq!(marks_of(&b), std::slice::from_ref(&m));
        let (_, body) = remove_mark(&m).unwrap();
        assert!(parse_marks(&body).is_empty());
        assert_eq!(clock(760_000), "12:40");
    }

    #[test]
    fn sleep_at_chapter_end_stops_a_chapter_and_not_a_song() {
        let _t = crate::settings::fresh();
        let b = book();
        let l = lib(b.clone());
        assert!(!stops_after(
            &l,
            "/contents/LEARNING/Le Guin/Earthsea/01.mp3"
        ));
        let _ = crate::settings::set(SLEEP_KEY, "1");
        assert!(stops_after(&l, &b.paths[0]));
        assert!(!stops_after(&l, "/contents/MUSIC/a.mp3"));
        assert!(!stops_after(&Library::default(), &b.paths[0]));
    }

    #[test]
    fn the_list_has_sections_and_an_empty_state() {
        let _t = crate::settings::fresh();
        fresh("rows");
        let (rows, acts) = rows(&lib(book()));
        assert_eq!(rows[0].label, "LE GUIN");
        assert_eq!(acts[1], Do::Book(0));
        let (rows, _) = rows_of_empty();
        assert_eq!(rows[0].label, "No audiobooks yet");
    }

    fn rows_of_empty() -> (Vec<Row>, Vec<Do>) {
        rows(&Library::default())
    }
}
