//! The Folders view of the Library: the drive as it is, a folder at a time.

use super::*;
use cinder_ui::folders5::{self, Row};
use std::sync::Arc;

impl Ui {
    /// A new library numbers its folders and books afresh: the open folder, and every book page
    /// here or behind, follow theirs. A folder that is gone gives way to the nearest one above it.
    pub(super) fn follow_library(&mut self, new: &Snapshot) {
        let old = self.snap.library.clone();
        if Arc::ptr_eq(&old, &new.library) {
            return;
        }
        let mut was = self.lib.folder.and_then(|f| old.folders.get(f));
        let mut now = None;
        while let Some(row) = was {
            now = crate::shelf::folder_at(new, &row.path);
            if now.is_some() {
                break;
            }
            self.lib.scroll_px = 0;
            was = row.parent.and_then(|p| old.folders.get(p));
        }
        self.lib.folder = now;
        // What is picked is held by number: a rescan that changed the folders ends it.
        let shape = |f: &cinder_ui::model::FolderRow| (f.path.clone(), f.total);
        let changed = !old
            .folders
            .iter()
            .map(shape)
            .eq(new.library.folders.iter().map(shape));
        if changed {
            self.end_picking();
        }
        let behind = self.trail.iter_mut().map(|t| &mut t.0);
        for screen in behind.chain([&mut self.screen]) {
            if let Screen::Page(Kind::Book(i)) = screen {
                if let Some(b) = old.books.get(*i) {
                    *i = crate::shelf::book_at(new, &b.dir).unwrap_or(usize::MAX);
                }
            }
        }
    }

    /// Places ▸ Folders: the Library on its Folders view, at the top.
    pub(super) fn open_folders(&mut self) -> i32 {
        self.open_list(View::Folders);
        self.set_view(View::Folders); // at the top, also when it was there
        ACT_NONE
    }

    /// The folder being shown, for Folders only.
    fn folder_here(&self) -> Option<usize> {
        folders5::here(&self.snap.library, self.lib.folder)
    }

    /// The song row `k` stands for, when it is a song (Songs, or a track in a folder).
    pub(super) fn lib_song(&self, k: usize) -> Option<i64> {
        let (lib, i) = (&self.snap.library, self.lists.order.rows[k]);
        match self.lib.view {
            _ if self.lib.song_rows() => Some(lib.songs[i].object_id),
            View::Folders => folders5::song(lib, &self.lib, i).map(|s| s.object_id),
            _ => None,
        }
    }

    /// The open folder's tracks and the one row `k` is; none for a subfolder.
    pub(super) fn folder_songs(&self, k: usize) -> (Vec<i64>, usize) {
        let lib = &self.snap.library;
        match (self.folder_here(), folders5::row(self.lists.order.rows[k])) {
            (Some(f), Row::Track(j)) => (
                lib.folders[f].tracks.iter().map(|t| t.object_id).collect(),
                j,
            ),
            _ => (Vec::new(), 0),
        }
    }

    /// Shuffle: everything from the open folder down (or from every volume at the top).
    pub(super) fn folder_all(&self) -> Vec<i64> {
        let lib = &self.snap.library;
        let mut ids = Vec::new();
        let tops = self
            .folder_here()
            .map_or(lib.folder_roots.clone(), |f| vec![f]);
        for d in tops {
            folders5::all_tracks(lib, d, &mut ids);
        }
        ids
    }

    /// Is folder `f` the audiobooks', and do they play as audiobooks there?
    fn as_books(&self, f: usize) -> bool {
        self.snap.library.is_book_folder(f) && !crate::books::in_folders().1
    }

    /// Folders is open among audiobooks that play as such: nothing there is shuffled.
    pub(super) fn in_audiobooks(&self) -> bool {
        self.lib.view == View::Folders && self.folder_here().is_some_and(|f| self.as_books(f))
    }

    /// The audiobook in folder `f`, when a book there plays as one.
    fn book_in(&self, f: usize) -> Option<usize> {
        let path = &self.snap.library.folders[f].path;
        crate::shelf::book_at(&self.snap, path).filter(|_| self.as_books(f))
    }

    /// A tap on row `k`: a subfolder opens, a track plays its folder from there. An audiobook's
    /// folder is its page; one with more books below opens, and its chapters play as the book.
    pub(super) fn tap_folder_row(&mut self, k: usize) -> i32 {
        match folders5::row(self.lists.order.rows[k]) {
            Row::Dir(d) => {
                let leaf = self.snap.library.folders[d].subdirs.is_empty();
                if let Some(b) = self.book_in(d).filter(|_| leaf) {
                    self.go(Screen::Page(Kind::Book(b)));
                    return ACT_NONE;
                }
                self.lib.folder = Some(d);
                self.lib.scroll_px = 0;
                self.motion.fling_v = 0.0;
                self.dirty = true;
                ACT_NONE
            }
            Row::Track(j) => {
                if let Some(b) = self.folder_here().and_then(|f| self.book_in(f)) {
                    return self.play_book(b, j, 0);
                }
                let (ids, start) = self.folder_songs(k);
                self.play_row(&ids, start)
            }
        }
    }

    /// Back inside a folder: one level up. False at the top, where Back is the Library's.
    pub(super) fn folder_up(&mut self) -> bool {
        let up = match (self.lib.view, self.lib.folder) {
            (View::Folders, Some(f)) => folders5::up(&self.snap.library, f),
            _ => return false,
        };
        (self.lib.folder, self.lib.scroll_px, self.motion.fling_v) = (up, 0, 0.0);
        self.dirty = true;
        true
    }

    /// The header's back arrow (its left end) goes up.
    pub(super) fn folder_up_at(&mut self, x: i32) -> bool {
        x < lib5::BACK_W && self.folder_up()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn snap(two_roots: bool) -> Arc<Snapshot> {
        let mut lib = cinder_ui::Library::sample();
        if two_roots {
            // A second volume: the top level is then a real choice.
            lib.folders.push(cinder_ui::model::FolderRow {
                path: "/sd".into(),
                name: "/sd".into(),
                ..Default::default()
            });
            lib.folder_roots.push(lib.folders.len() - 1);
        }
        lib.prepare_order();
        let files = crate::backend::Files {
            path: lib
                .songs
                .iter()
                .map(|r| (r.object_id, format!("/m/{}", r.object_id)))
                .collect(),
            song: crate::backend::rows_of(&lib),
            ..Default::default()
        };
        Arc::new(Snapshot {
            library: Arc::new(lib),
            files: Arc::new(files),
            ..Snapshot::default()
        })
    }

    pub(in crate::ui) fn open(s: &Arc<Snapshot>) -> Ui {
        let mut u = Ui::new(None, Default::default());
        u.size = Size::Big;
        u.prefs_rev = None;
        u.open_folders();
        u.draw(s);
        u
    }

    /// The tap point of row `k`.
    pub(in crate::ui) fn row_y(u: &Ui, k: usize) -> i32 {
        (0..800)
            .find(|&y| {
                lib5::hit(
                    &u.fonts,
                    &u.theme,
                    u.size,
                    &u.lib,
                    u.lists.order.rows.len(),
                    100,
                    y,
                ) == Some(LibHit::Row(k))
            })
            .unwrap()
    }

    #[test]
    fn one_volume_skips_its_root_and_a_folder_opens_and_goes_back() {
        let _turn = crate::settings::fresh();
        let s = snap(false);
        let mut u = open(&s);
        assert_eq!(
            (u.screen.clone(), u.lib.view),
            (Screen::Library, View::Folders)
        );
        assert_eq!(u.lib.folder, None, "the top level");
        assert_eq!(u.lists.order.rows.len(), 2, "the root's two folders");
        let y = row_y(&u, 0);
        u.tap(100, y);
        u.draw(&s);
        assert_eq!(u.lib.folder, Some(1));
        assert_eq!(u.lists.order.rows.len(), s.library.folders[1].tracks.len());
        assert_eq!(u.input(BTN_BACK), ACT_NONE);
        assert_eq!((u.lib.folder, u.screen.clone()), (None, Screen::Library));
        assert_eq!(u.input(BTN_BACK), ACT_NONE);
        assert_eq!(u.screen, Screen::NowPlaying, "at the top Back leaves");
    }

    #[test]
    fn two_volumes_list_the_roots() {
        let _turn = crate::settings::fresh();
        let s = snap(true);
        let u = open(&s);
        assert_eq!(u.lists.order.rows, s.library.folder_roots);
    }

    #[test]
    fn a_track_tap_plays_that_folders_tracks_from_it() {
        let _turn = crate::settings::fresh();
        let s = snap(false);
        let mut u = open(&s);
        let y = row_y(&u, 0);
        u.tap(100, y);
        u.draw(&s);
        let y = row_y(&u, 2);
        assert_eq!(u.tap(100, y), ACT_PLAY_INDEX);
        let want: Vec<String> = s.library.folders[1]
            .tracks
            .iter()
            .map(|t| format!("/m/{}", t.object_id))
            .collect();
        let q = u.q();
        assert_eq!((q.pending.clone(), q.start), (want, 2));
    }

    #[test]
    fn the_picker_hides_folders_when_the_setting_is_off() {
        let _turn = crate::settings::fresh();
        let mut u = open(&snap(false));
        let listed = |u: &mut Ui| {
            u.sync_lib();
            lib5::lists(&u.lib).contains(&View::Folders)
        };
        assert!(listed(&mut u));
        let _ = crate::settings::set("v5_folders", "0");
        assert!(!listed(&mut u));
    }

    /// Found on the player 12-09: Folders off, and the Library still opened inside a folder.
    #[test]
    fn the_library_leaves_folders_once_the_setting_is_off() {
        let _turn = crate::settings::fresh();
        let s = snap(false);
        let mut u = open(&s);
        u.go(Screen::NowPlaying);
        let _ = crate::settings::set("v5_folders", "0");
        u.go(Screen::Library);
        assert_eq!(u.lib.view, View::Songs);
    }

    /// Another volume and another book come first in the new library: the page stays on its own.
    #[test]
    fn an_open_folder_or_book_stays_itself_when_the_library_is_read_again() {
        let _turn = crate::settings::fresh();
        let folder = |path: &str, parent| cinder_ui::model::FolderRow {
            path: path.into(),
            parent,
            ..Default::default()
        };
        let book = |dir: &str| cinder_ui::model::BookRow {
            dir: dir.into(),
            ..Default::default()
        };
        let with = |folders, books| {
            Arc::new(Snapshot {
                library: Arc::new(cinder_ui::Library {
                    folders,
                    books,
                    ..Default::default()
                }),
                ..Default::default()
            })
        };
        let mut u = crate::ui::tests::test_ui();
        let old = with(
            vec![folder("/a", None), folder("/a/x", Some(0))],
            vec![book("/b1")],
        );
        u.draw(&old);
        u.lib.folder = Some(1);
        u.go(Screen::Page(Kind::Book(0)));
        u.go(Screen::UpNext);
        let new = with(
            vec![
                folder("/0", None),
                folder("/a", None),
                folder("/a/x", Some(1)),
            ],
            vec![book("/b0"), book("/b1")],
        );
        u.draw(&new);
        assert_eq!(u.lib.folder, Some(2));
        u.back();
        assert_eq!(u.screen, Screen::Page(Kind::Book(1)));
        // Its files deleted: the folder above, and a book that is not another one.
        u.draw(&with(vec![folder("/a", None)], vec![book("/b0")]));
        assert_eq!(u.lib.folder, Some(0));
        assert_eq!(u.screen, Screen::Page(Kind::Book(usize::MAX)));
    }

    /// The sample's three books (one by nobody, two by one author), shown in Folders.
    fn with_books(how: &str) -> (Arc<Snapshot>, Ui) {
        crate::books::reset(&std::env::temp_dir().join("app5-no-books").to_string_lossy());
        let _ = crate::settings::set(crate::books::FOLDERS_KEY, how);
        let mut lib = cinder_ui::Library::sample();
        // The sample's chapters are its songs; on a player each file has an id of its own.
        for (b, book) in lib.books.iter_mut().enumerate() {
            for (n, c) in book.chapters.iter_mut().enumerate() {
                c.object_id = (9_000 + b * 100 + n) as i64;
            }
        }
        lib.show_book_folders(true);
        lib.prepare_order();
        let mut files = crate::backend::Files {
            song: crate::backend::rows_of(&lib),
            ..Default::default()
        };
        for b in &lib.books {
            for (c, p) in b.chapters.iter().zip(&b.paths) {
                files.path.insert(c.object_id, p.clone());
                files.id.insert(p.clone(), c.object_id);
            }
        }
        let s = Arc::new(Snapshot {
            library: Arc::new(lib),
            files: Arc::new(files),
            ..Snapshot::default()
        });
        let u = open(&s);
        (s, u)
    }

    /// Open the folder called `name` from the list shown.
    fn enter(u: &mut Ui, s: &Arc<Snapshot>, name: &str) {
        let dir = |i: &usize| matches!(folders5::row(*i), Row::Dir(d) if s.library.folders[d].name == name);
        let k = u.lists.order.rows.iter().position(dir).expect(name);
        u.tap_folder_row(k);
        u.draw(s);
    }

    #[test]
    fn a_book_in_folders_is_its_page_or_plays_as_music_as_chosen() {
        let _turn = crate::settings::fresh();
        for how in ["book", "music"] {
            let (s, mut u) = with_books(how);
            let paths = &s.library.books[0].paths;
            for name in ["/contents", "LEARNING"] {
                enter(&mut u, &s, name);
            }
            // Shuffle there: a book is not shuffled, music is.
            u.q().shuffle = true;
            u.q().repeat = crate::queue::REPEAT_ALL;
            enter(&mut u, &s, "Pronunciation Drills");
            if how == "book" {
                assert_eq!(u.screen, Screen::Page(Kind::Book(0)));
                assert_eq!(u.resume_book(&Kind::Book(0)), ACT_PLAY_INDEX);
                assert_eq!(u.q().pending, *paths);
                assert!(!u.q().shuffle, "a book's own order");
                u.back();
                u.draw(&s);
                assert_eq!(u.shuffle_page(), ACT_NONE);
                continue;
            }
            assert_eq!(u.screen, Screen::Library);
            assert_eq!(u.lists.order.rows.len(), paths.len());
            u.q().shuffle = false;
            assert_eq!(u.tap_folder_row(1), ACT_PLAY_INDEX);
            assert_eq!(u.q().pending, *paths);
            assert_eq!(u.q().start, 1);
            assert_eq!(u.q().repeat, crate::queue::REPEAT_ALL, "as music is set");
            // Its "•••" and a swipe name the chapter like any song.
            assert_eq!(
                u.lib_song(0),
                Some(s.library.books[0].chapters[0].object_id)
            );
            u.open_actions(s.library.books[0].chapters[0].object_id);
            u.draw(&s);
            u.sheet = None;
            u.shuffle_page();
            assert_eq!(u.q().pending.len(), paths.len());
        }
    }

    /// The library can load before the settings are read, with the books in it: Off takes them out.
    #[test]
    fn the_books_are_in_folders_until_off_is_picked() {
        let _turn = crate::settings::fresh();
        assert_eq!(crate::books::in_folders(), (true, false));
        for (how, asked) in [("book", None), ("music", None), ("off", Some(false))] {
            let _ = crate::settings::set(crate::books::FOLDERS_KEY, how);
            assert_eq!(crate::books::in_folders(), (how != "off", how == "music"));
            let mut u = Ui::new(None, Default::default());
            u.apply_prefs();
            let sent = u.cmds.iter().find_map(|c| match c {
                Cmd::BookFolders(on) => Some(*on),
                _ => None,
            });
            assert_eq!(sent, asked, "{how}");
        }
        crate::books::ON.store(false, std::sync::atomic::Ordering::SeqCst);
        let _ = crate::settings::set(crate::books::FOLDERS_KEY, "music");
        assert_eq!(crate::books::in_folders(), (false, false), "not installed");
    }

    /// A book with another one inside its folder: both can be reached.
    #[test]
    fn a_book_that_holds_another_opens_and_its_chapters_play_as_the_book() {
        let _turn = crate::settings::fresh();
        let (s, _) = with_books("book");
        let mut lib = (*s.library).clone();
        lib.show_book_folders(false);
        lib.books[1].dir = format!("{}/More", lib.books[0].dir);
        lib.show_book_folders(true);
        let s = Arc::new(Snapshot {
            library: Arc::new(lib),
            files: s.files.clone(),
            ..Snapshot::default()
        });
        let mut u = open(&s);
        for name in ["/contents", "LEARNING", "Pronunciation Drills"] {
            enter(&mut u, &s, name);
        }
        assert_eq!(u.screen, Screen::Library);
        u.q().shuffle = true;
        assert_eq!(
            u.tap_folder_row(2),
            ACT_PLAY_INDEX,
            "after More: the second chapter"
        );
        assert_eq!(u.q().start, 1);
        assert!(!u.q().shuffle);
        enter(&mut u, &s, "More");
        assert_eq!(u.screen, Screen::Page(Kind::Book(1)));
    }

    /// Off, on and off again: the music's folders are the same, and music's Shuffle has no chapter.
    #[test]
    fn the_books_come_and_go_without_touching_the_music() {
        let shape = |l: &cinder_ui::Library| {
            let f = |f: &cinder_ui::model::FolderRow| (f.path.clone(), f.subdirs.clone(), f.total);
            (
                l.folder_roots.clone(),
                l.folders.iter().map(f).collect::<Vec<_>>(),
            )
        };
        let mut lib = cinder_ui::Library::sample();
        // Music and books on one volume, as on a player.
        lib.folders[0].path = "/contents".into();
        let was = shape(&lib);
        lib.show_book_folders(true);
        assert_eq!(lib.folder_roots, vec![0]);
        assert_eq!(lib.folders[0].total, was.1[0].2);
        let learning = lib.folders.iter().find(|f| f.name == "LEARNING").unwrap();
        let chapters: usize = lib.books.iter().map(|b| b.chapters.len()).sum();
        assert_eq!(learning.total as usize, chapters);
        let mut ids = Vec::new();
        folders5::all_tracks(&lib, 0, &mut ids);
        assert_eq!(ids.len(), lib.songs.len(), "no chapter among them");
        lib.show_book_folders(false);
        assert_eq!(shape(&lib), was);
    }
}
