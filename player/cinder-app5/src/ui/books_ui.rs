//! The Audiobooks screen's taps, and a book page's.

use super::*;
use crate::books::{self, Do, Mark};
use crate::pages::Tap;
use crate::settings;
use crate::shelf::Place;
use cinder_ui::set5::{self, SetHit};

impl Ui {
    pub(super) fn open_books(&mut self) -> i32 {
        self.go(Screen::Books);
        ACT_NONE
    }

    pub(super) fn tap_books(&mut self, x: i32, y: i32) -> i32 {
        let (rows, acts) = books::rows(&self.snap.library);
        let l = self.set_laid(&rows, false);
        match set5::hit(self.size, &rows, &l, self.page_scroll, x, y) {
            Some(SetHit::Back) => self.back(),
            Some(SetHit::Return) => self.go(Screen::NowPlaying),
            Some(SetHit::PlayPause) => return self.play_pause(),
            Some(SetHit::Row(i)) => {
                if let Do::Book(b) = acts[i] {
                    self.go(Screen::Page(Kind::Book(b)));
                }
            }
            _ => {}
        }
        ACT_NONE
    }

    /// [`Queue::play_through`], and the two settings saved: before the book starts, so its
    /// chapters are never dealt.
    pub(super) fn play_through(&mut self) {
        let (shuffle, repeat) = {
            let mut q = self.q();
            q.play_through();
            (q.shuffle, q.repeat)
        };
        self.keep("shuffle", shuffle as u8);
        self.keep("repeat", repeat);
    }

    /// Play book `i` from its `chapter` (an index into the book's chapters) and `ms` into it.
    /// Chapters the library has no file for are left out, as the player cannot play them.
    pub(super) fn play_book(&mut self, i: usize, chapter: usize, ms: i64) -> i32 {
        let snap = self.snap.clone();
        let Some(b) = snap.library.books.get(i) else {
            return ACT_NONE;
        };
        let files = &snap.files;
        let ids: Vec<i64> = b
            .chapters
            .iter()
            .map(|c| c.object_id)
            .filter(|id| files.path.contains_key(id))
            .collect();
        // The chapter's place among the ones that play.
        let at = b.chapters[..chapter.min(b.chapters.len())]
            .iter()
            .filter(|c| files.path.contains_key(&c.object_id))
            .count();
        if ids.is_empty() {
            return ACT_NONE;
        }
        self.play_through();
        // Books shows it on top.
        let last = crate::settings::set(lib_page_ui::BOOK_LAST, &b.dir);
        self.cmds.extend(last.map(Cmd::Save));
        // Resume can also come from the Library, or a chapter from a nested folder.
        // Carry on needs the book's identity whichever screen started it.
        let act = self.play_at(Some(Place::Book(b.dir.clone())), &ids, at, &snap);
        // The seek lands once the list is playing: a started list (not a kept song) takes it.
        if act == ACT_PLAY_INDEX {
            self.q().start_at(ms as i32);
            if let Some(file) = b.paths.get(chapter) {
                books::begin(file, ms);
            }
        }
        act
    }

    /// The Resume button: from the saved chapter and ms, or the top of a book not started.
    pub(super) fn resume_book(&mut self, kind: &Kind) -> i32 {
        let Kind::Book(i) = kind else {
            return ACT_NONE;
        };
        let lib = self.snap.library.clone();
        let Some(b) = lib.books.get(*i) else {
            return ACT_NONE;
        };
        let files = self.snap.files.clone();
        let has = |p: &str| files.id.contains_key(p);
        let (at, ms) = books::start(b, has);
        // `start` counts among the chapters that have a file; the chapter wanted is that one.
        let mut have = b.paths.iter().enumerate().filter(|(_, p)| has(p));
        let chapter = have.nth(at).map_or(0, |(n, _)| n);
        self.play_book(*i, chapter, ms)
    }

    /// The Bookmark button: the place playing now if it is this book, else the saved place.
    pub(super) fn mark_book(&mut self, kind: &Kind) {
        let Kind::Book(i) = kind else {
            return;
        };
        let lib = self.snap.library.clone();
        let Some(b) = lib.books.get(*i) else {
            return;
        };
        let playing = {
            let q = self.q();
            let file = q.now().and_then(|id| self.snap.files.path.get(&id));
            file.filter(|f| b.paths.contains(f))
                .map(|f| (f.clone(), q.position_ms() as i64))
        };
        let (file, pos_ms) = playing.unwrap_or_else(|| {
            let (ch, pos, _) = books::place(b);
            (b.paths.get(ch).cloned().unwrap_or_default(), pos)
        });
        if file.is_empty() {
            return;
        }
        let m = Mark {
            dir: b.dir.clone(),
            file,
            pos_ms: pos_ms / 1000 * 1000,
        };
        match books::add_mark(m) {
            // Said once it is written, by the backend; at once when it was there already.
            Ok(Some((p, body))) => {
                let words = cinder_ui::i18n::text("Bookmarked");
                self.cmds.push(Cmd::Write(p, body, Some(words)));
            }
            Ok(None) => self.say(cinder_ui::i18n::text("Bookmarked")),
            Err(e) => self.unsaved("bookmark", &e),
        }
    }

    fn unsaved(&mut self, what: &str, e: &std::io::Error) {
        eprintln!("cinder-app5: {what}: {e}");
        self.say(cinder_ui::i18n::text(
            "Not saved: the storage is busy or full",
        ));
    }

    /// A tap on line `i` of a book page; `del` is on a bookmark's ×.
    pub(super) fn tap_book_line(&mut self, kind: &Kind, i: usize, del: bool) -> i32 {
        if let Tap::Cue(n) = self.page.taps.get(i).cloned().unwrap_or_default() {
            return self.play_cue(n);
        }
        let (Kind::Book(b), Some(tap)) = (kind, self.page.taps.get(i).cloned()) else {
            return ACT_NONE;
        };
        let book = self.snap.library.books.get(*b);
        match tap {
            Tap::Chapter(n) => return self.play_book(*b, n, 0),
            Tap::Mark(m) if del => match books::remove_mark(&m) {
                Ok((p, body)) => self.cmds.push(Cmd::Write(p, body, None)),
                Err(e) => self.unsaved("bookmark", &e),
            },
            Tap::Mark(m) => {
                let n = book.and_then(|k| k.paths.iter().position(|p| *p == m.file));
                return n.map_or(ACT_NONE, |n| self.play_book(*b, n, m.pos_ms));
            }
            Tap::Sleep => {
                let on = if books::sleep_on() { "0" } else { "1" };
                self.cmds
                    .extend(settings::set(books::SLEEP_KEY, on).map(Cmd::Save));
            }
            Tap::Nothing | Tap::Cue(_) => {}
        }
        ACT_NONE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cinder_ui::set5::Kind as RowKind;
    use cinder_ui::shelf5::ShelfHit;

    /// The sample library with its second book's files known to the player.
    fn snap() -> Arc<Snapshot> {
        let lib = cinder_ui::Library::sample();
        let mut files = crate::backend::Files::default();
        for (c, p) in lib.books[1].chapters.iter().zip(&lib.books[1].paths) {
            files.path.insert(c.object_id, p.clone());
            files.id.insert(p.clone(), c.object_id);
        }
        Arc::new(Snapshot {
            library: Arc::new(lib),
            files: Arc::new(files),
            ..Snapshot::default()
        })
    }

    fn open() -> (Ui, Arc<Snapshot>) {
        let dir = std::env::temp_dir().join(format!("app5-books-ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        books::reset(&dir.to_string_lossy());
        let mut u = Ui::new(None, Default::default());
        u.size = cinder_ui::np5::Size::Big;
        u.prefs_rev = None;
        (u, snap())
    }

    fn tap_card(u: &mut Ui, want: ShelfHit) -> i32 {
        let (x, y) = (0..800)
            .step_by(8)
            .flat_map(|y| [(70, y), (240, y), (400, y)])
            .find(|&(x, y)| u.shelf_hit(x, y) == want)
            .expect("card on the Shelf");
        u.tap(x, y)
    }

    #[test]
    fn an_old_chapter_pin_keeps_the_books_latest_place() {
        let _turn = settings::fresh();
        let (mut u, s) = open();
        let b = &s.library.books[1];
        // Older builds saved a moment in chapter two. The listener has since reached chapter four.
        let old = format!("moment|{}|5000", b.chapters[1].object_id);
        let _ = settings::set("v5_pin0", &old);
        books::position(&s.library, &b.paths[3], 91_000, 600_000, false);
        u.go(Screen::NowPlaying);
        u.draw(&s);
        assert!(u.open_shelf());
        assert_eq!(tap_card(&mut u, ShelfHit::Pin(0)), ACT_NONE);
        assert_eq!(u.screen, Screen::Page(Kind::Book(1)));
        assert!(u.q().pending.is_empty());
        u.draw(&s);
        assert_eq!(u.resume_book(&Kind::Book(1)), ACT_PLAY_INDEX);
        let mut q = u.q();
        assert_eq!(q.pending[q.start..], b.paths[3..]);
        assert_eq!(q.take_seek(), 91_000);
        drop(q);
        // The service reports zero before its seek lands.
        books::position(&s.library, &b.paths[3], 0, 600_000, false);
        assert_eq!(books::place(b), (3, 91_000, false));
    }

    #[test]
    fn a_book_resumed_from_the_library_pins_the_whole_book() {
        let _turn = settings::fresh();
        let _ = settings::set("v5_lib_layout", "tabs");
        let (mut u, mut s) = open();
        u.open_list(View::Books);
        u.draw(&s);
        assert_eq!(u.tap_arranged(LibHit::Resume), Some(ACT_PLAY_INDEX));
        Arc::make_mut(&mut s).now_id = u.q().now();
        u.go(Screen::NowPlaying);
        u.draw(&s);
        assert!(u.open_shelf());
        assert_eq!(tap_card(&mut u, ShelfHit::New), ACT_NONE);
        let book = Place::Book(s.library.books[1].dir.clone());
        assert_eq!(crate::shelf::pins(), std::slice::from_ref(&book));
        assert_eq!(u.q().src.as_ref(), Some(&book));
    }

    #[test]
    fn pins_follow_the_playing_file_in_a_mixed_queue() {
        let _turn = settings::fresh();
        let (mut u, mut s) = open();
        let snap = Arc::make_mut(&mut s);
        let b = &snap.library.books[1];
        let book = Place::Book(b.dir.clone());
        let song = snap.library.songs.last().unwrap().object_id;
        let files = Arc::get_mut(&mut snap.files).unwrap();
        files.path.insert(song, "/contents/MUSIC/song.mp3".into());
        files.song.insert(song, snap.library.songs.len() - 1);
        snap.now_id = Some(b.chapters[1].object_id);
        snap.pos_ms = 42_000;
        u.go(Screen::NowPlaying);
        u.q().src = Some(Place::Playlist(7, "Mixed".into()));
        u.draw(&s);
        assert_eq!(u.here(), Some(book.clone()));

        // A song queued after a book still has a fixed pin, even with the book as source.
        Arc::make_mut(&mut s).now_id = Some(song);
        u.q().src = Some(book);
        u.draw(&s);
        assert_eq!(u.here(), Some(Place::Moment(song, 42_000)));
        assert!(u.open_shelf());
        assert_eq!(tap_card(&mut u, ShelfHit::New), ACT_NONE);
        assert_eq!(tap_card(&mut u, ShelfHit::Pin(0)), ACT_PLAY_INDEX);
        assert_eq!(u.q().now(), Some(song));
        assert_eq!(u.q().take_seek(), 42_000);
    }

    #[test]
    fn a_tap_on_a_book_opens_its_page_and_resume_and_chapters_start_where_they_say() {
        let _turn = settings::fresh();
        let (mut u, s) = open();
        u.open_books();
        u.draw(&s);
        let (rows, acts) = books::rows(&s.library);
        let l = set5::lay(&u.fonts, &u.theme, u.size, &rows);
        let i = acts.iter().position(|a| *a == Do::Book(1)).unwrap();
        assert!(matches!(rows[i].kind, RowKind::Heard(_)));
        u.page_scroll = l.row_y(i).unwrap().0.min(l.max_scroll(u.size));
        let (size, at) = (u.size, u.page_scroll);
        let (x, y) = (0..480)
            .step_by(4)
            .flat_map(|x| (0..800).step_by(4).map(move |y| (x, y)))
            .find(|&(x, y)| set5::hit(size, &rows, &l, at, x, y) == Some(SetHit::Row(i)))
            .unwrap();
        u.tap(x, y);
        assert_eq!(u.screen, Screen::Page(Kind::Book(1)));
        u.draw(&s);
        let b = &s.library.books[1];
        // Resume: the saved chapter, and the ms to seek to once it plays.
        assert_eq!(u.resume_book(&Kind::Book(1)), ACT_PLAY_INDEX);
        assert_eq!(u.q().take_seek(), 754_000);
        let (pending, start) = {
            let q = u.q();
            (q.pending.clone(), q.start)
        };
        assert_eq!(pending[start], b.paths[2]);
        // A chapter's row starts that chapter at its top.
        let n = u
            .page
            .taps
            .iter()
            .position(|t| *t == Tap::Chapter(4))
            .unwrap();
        u.q().cancel_resume();
        assert_eq!(u.tap_book_line(&Kind::Book(1), n, false), ACT_PLAY_INDEX);
        assert_eq!(u.q().take_seek(), 0);
        let (pending, start) = {
            let q = u.q();
            (q.pending.clone(), q.start)
        };
        assert_eq!(pending[start], b.paths[4]);
        // Bookmark: this book is playing, so the mark is at the playing chapter's place; it is
        // listed and its × removes it.
        u.mark_book(&Kind::Book(1));
        u.draw(&s);
        let n = u
            .page
            .taps
            .iter()
            .position(|t| matches!(t, Tap::Mark(_)))
            .unwrap();
        let Tap::Mark(m) = u.page.taps[n].clone() else {
            unreachable!()
        };
        assert_eq!((m.file.as_str(), m.pos_ms), (b.paths[4].as_str(), 0));
        u.tap_book_line(&Kind::Book(1), n, true);
        u.draw(&s);
        assert!(!u.page.taps.iter().any(|t| matches!(t, Tap::Mark(_))));
    }

    /// Chapters in order, once, whatever the music was set to, from Resume and from the Shelf.
    #[test]
    fn a_book_never_shuffles_or_loops() {
        use crate::queue::{REPEAT_ALBUM, REPEAT_ALL, REPEAT_ONE};
        let _turn = settings::fresh();
        let modes = [
            (REPEAT_ALL, 0),
            (REPEAT_ALBUM, 0),
            (REPEAT_ONE, REPEAT_ONE),
            (0, 0),
        ];
        for (set, left) in modes {
            let (mut u, s) = open();
            u.go(Screen::Page(Kind::Book(1)));
            u.draw(&s);
            let music = |u: &Ui| {
                let mut q = u.q();
                (q.shuffle, q.repeat) = (true, set);
            };
            music(&u);
            assert_eq!(u.resume_book(&Kind::Book(1)), ACT_PLAY_INDEX);
            let paths = &s.library.books[1].paths;
            let check = |u: &Ui| {
                let q = u.q();
                assert_eq!(q.pending[q.start..], paths[2..], "from the saved chapter");
                assert_eq!((q.shuffle, q.repeat), (false, left));
            };
            check(&u);
            assert_eq!(settings::get("shuffle").as_deref(), Some("0"));
            // Set aside for one song, then taken up again from the Shelf.
            let song = s.library.songs[0].object_id;
            u.q().play_from(None, &[song], 0, &s.files);
            music(&u);
            u.go(Screen::NowPlaying);
            assert!(u.open_shelf());
            assert_eq!(tap_card(&mut u, ShelfHit::Carry(0)), ACT_PLAY_INDEX);
            check(&u);
        }
    }
}
