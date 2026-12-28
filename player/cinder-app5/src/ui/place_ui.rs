//! The Library's sort (`v5_sort`) and place (`v5_place`) over a restart. Filters and search words
//! are not kept, so no song ever seems to be missing after a start.

use super::*;
use crate::settings;
use cinder_ui::folders5;

/// The list left, and its first row on screen: by name, as a pixel offset and an id are both wrong
/// after the library is rebuilt.
pub(super) struct Place {
    view: View,
    row: usize,
    name: String,
    folder: String,
}

/// The views as the settings file names them (`View::ALL`'s order).
const VIEWS: [&str; 8] = [
    "songs",
    "albums",
    "artists",
    "playlists",
    "folders",
    "audiobooks",
    "genres",
    "recent",
];

/// A name on one line, with no tab to split it.
fn flat(s: &str) -> String {
    s.replace(char::is_control, " ").trim().to_string()
}

/// `view <tab> row <tab> name <tab> folder`; the reader trims, so the last ones may be missing.
fn parse(v: &str) -> Option<Place> {
    let mut w = v.split('\t');
    let view = w.next()?;
    Some(Place {
        view: View::ALL[VIEWS.iter().position(|n| *n == view)?],
        row: w.next()?.parse().ok()?,
        name: w.next().unwrap_or("").to_string(),
        folder: w.next().unwrap_or("").to_string(),
    })
}

impl Ui {
    fn keep_if_new(&mut self, key: &str, value: String) {
        if settings::get(key).as_deref() != Some(&value) {
            self.cmds.extend(settings::set(key, &value).map(Cmd::Save));
        }
    }

    /// Every view's sort, in `View::ALL` order.
    pub(super) fn save_sorts(&mut self) {
        self.file_view();
        let words: Vec<String> = self.lists.views.iter().map(|s| s.sort_token()).collect();
        self.keep_if_new("v5_sort", words.join(","));
    }

    pub(super) fn load_sorts(&mut self) {
        let Some(words) = settings::get("v5_sort") else {
            return;
        };
        for (st, w) in self.lists.views.iter_mut().zip(words.split(',')) {
            st.set_sort_token(w);
        }
        let kept = &self.lists.views[library_ui::at(self.lib.view)];
        (self.lib.sort, self.lib.desc) = (kept.sort, kept.desc);
    }

    /// At the start: show the saved view. Its scroll waits for the library ([`Ui::restore_place`]).
    pub(super) fn read_place(&mut self) {
        if self.lists.place_read {
            return;
        }
        let saved = settings::get("v5_place");
        // No line yet and no file read: not the start's settings.
        self.lists.place_read = saved.is_some() || settings::loaded();
        let Some(p) = saved.as_deref().and_then(parse) else {
            return;
        };
        self.set_view(p.view);
        self.lists.place = Some(p);
    }

    /// The name of row `rows[k]`: what [`Place`] finds it by. The albums are listed once for all.
    fn row_names<'a>(&'a self, rows: &'a [usize]) -> impl Fn(usize) -> String + 'a {
        let flat = match self.lib.view {
            View::Albums => self.snap.library.albums_flat(),
            _ => Vec::new(),
        };
        move |k| self.row_name(&flat, rows[k])
    }

    fn row_name(&self, albums: &[&cinder_ui::model::AlbumRow], i: usize) -> String {
        let (s, lib) = (&self.snap, &self.snap.library);
        flat(match self.lib.view {
            View::Genres if !self.lib.song_rows() => &lib.genres[i].name,
            View::Books => &lib.books[i].title,
            View::Songs | View::Recent | View::Genres => &lib.songs[i].title,
            View::Albums => &albums[i].name,
            View::Artists => &lib.artists[i].name,
            View::Playlists => &s.playlists[i].name,
            View::Folders => match folders5::row(i) {
                folders5::Row::Dir(d) => &lib.folders[d].name,
                folders5::Row::Track(_) => {
                    folders5::song(lib, &self.lib, i).map_or("", |r| &r.title)
                }
            },
        })
    }

    /// The rows of the view on show, as the next frame will list them.
    fn place_rows(&mut self) -> Vec<usize> {
        let s = self.snap.clone();
        let src = library_ui::src(&s, &self.lists.data);
        self.lists.order.update(&src, &self.lib).to_vec()
    }

    fn at_now(&self) -> (View, i32, Option<usize>) {
        (self.lib.view, self.lib.scroll_px, self.lib.folder)
    }

    /// Scroll the saved row back to the top, once there is a library to find it in. A listener
    /// who has moved meanwhile has already dropped it.
    pub(super) fn restore_place(&mut self) {
        // The front page has no place: it waits for the list.
        let elsewhere = self.screen != Screen::Library || lib5::front_page(&self.lib);
        if elsewhere || self.snap.lib != LoadState::Ready {
            return;
        }
        let Some(p) = self.lists.place.take() else {
            return;
        };
        if self.lib.view != p.view || self.lib.scroll_px != 0 {
            return;
        }
        // A folder that is gone gives way to the nearest one above it, at its top.
        let mut path = p.folder.as_str();
        while !path.is_empty() && crate::shelf::folder_at(&self.snap, path).is_none() {
            path = path.rsplit_once('/').map_or("", |(up, _)| up);
        }
        self.lib.folder = crate::shelf::folder_at(&self.snap, path);
        let rows = self.place_rows();
        // The nearest row of that name (songs share titles); else the same number down.
        let k = if path != p.folder {
            0
        } else {
            let name = self.row_names(&rows);
            (0..rows.len())
                .filter(|&k| name(k) == p.name)
                .min_by_key(|&k| k.abs_diff(p.row))
                .unwrap_or(p.row)
                .min(rows.len().saturating_sub(1))
        };
        let order = &self.lists.order;
        let max = lib5::max_scroll(self.size, &self.lib, order);
        self.lib.scroll_px = order.top_of(self.size, &self.lib, k).min(max);
        self.lists.left = Some(self.at_now());
    }

    /// Note where the Library is, for the next start. Only the file write is the backend's.
    fn save_place(&mut self) {
        // Not over a place still to be put back, nor from a library that is not read or is empty.
        let unread = matches!(self.snap.lib, LoadState::Loading | LoadState::Failed(_));
        let kept = self.lists.place.is_some() || lib5::front_page(&self.lib);
        let lib = &self.snap.library;
        // A drive of books alone has a place among them.
        let empty = match self.lib.view {
            View::Books => lib.books.is_empty(),
            _ => lib.songs.is_empty(),
        };
        if kept || unread || empty {
            return;
        }
        // Unmoved: a fallback row (card out) does not replace the saved one.
        if self.lists.left == Some(self.at_now()) {
            return;
        }
        self.lists.left = Some(self.at_now());
        let rows = self.place_rows();
        let line = lib5::line(self.size, &self.lib);
        // The line nearest the top.
        let y = self.lib.scroll_px + line.h / 2;
        let top = self.lists.order.row_at(self.size, &self.lib, y);
        let k = top.min(rows.len().saturating_sub(1));
        let name = match rows.is_empty() {
            true => String::new(),
            false => self.row_names(&rows)(k),
        };
        let folder = (self.lib.folder.filter(|_| self.lib.view == View::Folders))
            .and_then(|f| self.snap.library.folders.get(f))
            .map_or(String::new(), |f| flat(&f.path));
        let view = VIEWS[library_ui::at(self.lib.view)];
        self.keep_if_new("v5_place", format!("{view}\t{k}\t{name}\t{folder}"));
    }

    /// The screen may not be seen again (Power, a restart): note where the Library is if it is up,
    /// and which screen that was, for Start on ▸ Last screen. A page opened from the Library
    /// counts as the Library.
    pub(crate) fn keep_place(&mut self) {
        if settings::get("home_screen").as_deref() == Some("last") {
            let page = matches!(self.screen, Screen::Page(_));
            let under = page && self.trail.iter().any(|t| t.0 == Screen::Library);
            let library = self.screen == Screen::Library || under;
            let last = if library { "library" } else { "now_playing" };
            self.keep_if_new("v5_last", last.into());
        }
        if self.screen == Screen::Library {
            self.save_place();
        }
    }

    /// Once a frame: the Library was left for another page.
    pub(super) fn place_when_left(&mut self) {
        if self.screen == Screen::Library {
            self.lists.shown = true;
        } else if std::mem::take(&mut self.lists.shown) {
            self.save_place();
        }
    }

    /// Once a second: the idle timer darkens the screen without telling, but frames stop.
    pub(crate) fn dark_check(&mut self) {
        if !std::mem::take(&mut self.lit) {
            self.keep_place();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{draw, test_ui};
    use cinder_ui::model::{AlbumRow, ArtistRow, FolderRow, PlaylistRow, SongRow};
    use std::sync::Arc;

    /// A settings file, and starts of the player that read it.
    struct Disk {
        file: std::path::PathBuf,
        _turn: std::sync::MutexGuard<'static, ()>,
    }

    impl Disk {
        fn new(name: &str, lines: &str) -> Disk {
            let _turn = settings::fresh();
            let dir =
                std::env::temp_dir().join(format!("app5-place-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let file = dir.join("cinder_settings.conf");
            std::fs::write(&file, format!("v5_intro=1\n{lines}")).unwrap();
            Disk { file, _turn }
        }

        /// The player as it starts, before its first frame.
        fn start(&self) -> Ui {
            let path = std::ffi::CString::new(self.file.to_str().unwrap()).unwrap();
            unsafe { settings::cinder_settings_load(path.as_ptr()) };
            let mut u = test_ui();
            u.prefs_rev = Some(0);
            u
        }

        /// What the player wrote of its own.
        fn own(&self) -> String {
            std::fs::read_to_string(self.file.with_file_name("cinder_v5.conf")).unwrap_or_default()
        }
    }

    /// The backend's part: the writes asked for. How many there were.
    fn write(u: &mut Ui) -> usize {
        let saves = u.cmds.drain(..).filter_map(|c| match c {
            Cmd::Save(w) => Some(w),
            _ => None,
        });
        saves.map(|w| w.write()).count()
    }

    fn song(i: usize) -> SongRow {
        SongRow {
            title: format!("Song {i:03}"),
            artist: format!("Artist {i:03}"),
            object_id: 1000 + i as i64,
            ..SongRow::default()
        }
    }

    /// Sixty of everything, and a folder of sixty inside the player's.
    fn snap(songs: &[usize]) -> Arc<Snapshot> {
        let mut lib = cinder_ui::Library::sample();
        lib.songs = songs.iter().map(|&i| song(i)).collect();
        let album = lib.album_groups[0].albums[0].clone();
        lib.album_groups.truncate(1);
        lib.album_groups[0].albums = (songs.iter())
            .map(|&i| AlbumRow {
                name: format!("Album {i:03}"),
                artist: format!("Artist {i:03}"),
                album_id: i as i64,
                track_list: vec![song(i)],
                ..album.clone()
            })
            .collect();
        lib.artists = (songs.iter())
            .map(|&i| ArtistRow {
                name: format!("Artist {i:03}"),
                ..lib.artists[0].clone()
            })
            .collect();
        let folder = |path: &str, parent, subdirs, tracks| FolderRow {
            path: path.into(),
            name: path.rsplit('/').next().unwrap().into(),
            parent,
            subdirs,
            tracks,
            total: 0,
        };
        let tracks = songs.iter().map(|&i| song(i)).collect();
        lib.folders = vec![
            folder("/contents", None, vec![1], vec![]),
            folder("/contents/Music", Some(0), vec![], tracks),
        ];
        lib.folder_roots = vec![0];
        lib.prepare_order();
        let playlists = (songs.iter())
            .map(|&i| PlaylistRow {
                id: -(i as i64) - 1,
                name: format!("List {i:03}"),
                user: true,
                ..Default::default()
            })
            .collect();
        Arc::new(Snapshot {
            library: Arc::new(lib),
            playlists: Arc::new(playlists),
            lib: LoadState::Ready,
            ..Snapshot::default()
        })
    }

    fn all() -> Vec<usize> {
        (0..60).collect()
    }

    /// Open the Library, on the view showing.
    fn open(u: &mut Ui, s: &Arc<Snapshot>) {
        u.screen = Screen::Library;
        draw(u, s);
    }

    fn leave(u: &mut Ui, s: &Arc<Snapshot>) {
        u.go(Screen::NowPlaying);
        draw(u, s);
    }

    /// Start on ▸ Last screen, and nothing written for anyone who has not picked it.
    #[test]
    fn last_screen_opens_the_library_only_where_it_was_left() {
        let s = snap(&all());
        for (pick, page, want) in [
            ("last", Some(Screen::Library), Screen::Library),
            (
                "last",
                Some(Screen::Page(Kind::Artist("Artist 001".into()))),
                Screen::Library,
            ),
            ("last", None, Screen::NowPlaying),
            ("now_playing", Some(Screen::Library), Screen::NowPlaying),
        ] {
            let disk = Disk::new("last", &format!("home_screen={pick}\n"));
            let mut u = disk.start();
            draw(&mut u, &s);
            if let Some(to) = page.clone() {
                u.go(Screen::Library);
                u.go(to);
            }
            u.keep_place();
            write(&mut u);
            assert_eq!(disk.own().contains("v5_last"), pick == "last");
            let mut u = disk.start();
            draw(&mut u, &s);
            assert_eq!(u.screen, want, "{pick} {page:?}");
        }
    }

    /// The name of the line nearest the top of the Library on show.
    fn top(u: &mut Ui) -> String {
        let rows = u.place_rows();
        let line = lib5::line(u.size, &u.lib);
        let k = ((u.lib.scroll_px + line.h / 2) / line.h) as usize * line.per;
        if k < rows.len() {
            u.row_names(&rows)(k)
        } else {
            String::new()
        }
    }

    fn scroll_lines(u: &mut Ui, n: i32) {
        u.drag(n * lib5::line(u.size, &u.lib).h);
    }

    #[test]
    fn every_views_sort_is_there_after_a_restart() {
        let disk = Disk::new("sorts", "");
        let s = snap(&all());
        let mut u = disk.start();
        open(&mut u, &s);
        let mut want = Vec::new();
        // The five `name` lists by itself.
        for (n, v) in View::ALL.into_iter().take(5).enumerate() {
            u.set_view(v);
            // As the Sort sheet does it: the choice, then the way round.
            let sort = v.sorts().len() - 1;
            u.lib.set_sort(sort);
            u.lib.desc = n % 2 == 0;
            u.save_sorts();
            want.push((v, sort, n % 2 == 0));
        }
        write(&mut u);
        let mut u = disk.start();
        open(&mut u, &s);
        for (v, sort, desc) in want {
            u.set_view(v);
            assert_eq!((u.lib.sort, u.lib.desc), (sort, desc), "{v:?}");
        }
    }

    /// Through the sheet itself: a tap saves.
    #[test]
    fn a_tap_on_the_sort_sheet_is_saved() {
        let disk = Disk::new("sheet", "");
        let s = snap(&all());
        let mut u = disk.start();
        open(&mut u, &s);
        write(&mut u);
        u.sheet = Some(Sheet::Sort);
        let n = View::Songs.sorts_for(&s.library).len();
        // The second choice, wherever the sheet draws it.
        let (x, y) = (0..cinder_ui::canvas::H as i32)
            .step_by(8)
            .flat_map(|y| [(100, y), (360, y)])
            .find(|&(x, y)| sheet5::sort_hit(u.size, n, true, x, y) == SheetHit::Item(1))
            .unwrap();
        u.tap(x, y);
        assert_eq!(write(&mut u), 1);
        assert!(disk.own().contains("v5_sort=Artist,"), "{}", disk.own());
    }

    #[test]
    fn filters_and_search_are_not_kept_so_no_song_seems_missing() {
        let disk = Disk::new("filters", "");
        let s = snap(&all());
        let mut u = disk.start();
        open(&mut u, &s);
        (u.lib.liked, u.lib.hires, u.lib.genre) = (true, true, Some(1));
        u.typing.typed.text = "song 05".into();
        u.save_sorts();
        leave(&mut u, &s);
        write(&mut u);
        let mut u = disk.start();
        open(&mut u, &s);
        assert_eq!(u.lib.filters(), 0);
        assert_eq!(u.typing.typed.text, "");
        assert_eq!(u.lists.order.rows.len(), 60);
    }

    #[test]
    fn each_view_opens_where_it_was_left() {
        for v in View::ALL.into_iter().take(5) {
            let disk = Disk::new("place", "");
            let s = snap(&all());
            let mut u = disk.start();
            u.screen = Screen::Library;
            u.set_view(v);
            draw(&mut u, &s);
            if v == View::Folders {
                u.lib.folder = Some(1);
                draw(&mut u, &s);
            }
            scroll_lines(&mut u, 7);
            draw(&mut u, &s);
            let (at, name) = (u.lib.scroll_px, top(&mut u));
            assert!(at > 0 && !name.is_empty(), "{v:?}");
            leave(&mut u, &s);
            write(&mut u);
            let mut u = disk.start();
            open(&mut u, &s);
            assert_eq!(u.lib.view, v);
            assert_eq!((u.lib.scroll_px, top(&mut u)), (at, name), "{v:?}");
        }
    }

    /// Flash wear: scrolling writes nothing, and nothing new is not written again.
    #[test]
    fn the_place_is_written_on_leaving_and_only_when_it_moved() {
        let disk = Disk::new("writes", "");
        let s = snap(&all());
        let mut u = disk.start();
        open(&mut u, &s);
        write(&mut u);
        for _ in 0..10 {
            scroll_lines(&mut u, 1);
            draw(&mut u, &s);
        }
        assert_eq!(write(&mut u), 0, "written while scrolling");
        leave(&mut u, &s);
        assert_eq!(write(&mut u), 1);
        open(&mut u, &s);
        leave(&mut u, &s);
        assert_eq!(write(&mut u), 0, "written again unmoved");
    }

    #[test]
    fn the_screen_going_off_saves_the_place() {
        let disk = Disk::new("dark", "");
        let s = snap(&all());
        let mut u = disk.start();
        open(&mut u, &s);
        write(&mut u);
        scroll_lines(&mut u, 3);
        // Lit: a frame was asked for since the last second.
        u.lit = true;
        u.dark_check();
        assert_eq!(write(&mut u), 0);
        u.dark_check();
        assert_eq!(write(&mut u), 1, "the idle timer");
        assert!(disk.own().contains("v5_place=songs\t3\tSong 003"));
        scroll_lines(&mut u, 2);
        assert_eq!(u.input(BTN_POWER), ACT_SLEEP);
        assert_eq!(write(&mut u), 1, "Power");
        assert!(disk.own().contains("v5_place=songs\t5\tSong 005"));
    }

    /// Fewer songs, the row itself gone, nothing at all: no panic, and a sensible place.
    #[test]
    fn a_changed_library_falls_back() {
        let disk = Disk::new("changed", "");
        let s = snap(&all());
        let mut u = disk.start();
        open(&mut u, &s);
        scroll_lines(&mut u, 30);
        leave(&mut u, &s);
        write(&mut u);
        // Ten songs gone above it: still the same song at the top.
        let fewer = snap(&(10..60).collect::<Vec<_>>());
        let mut u = disk.start();
        open(&mut u, &fewer);
        assert_eq!(top(&mut u), "Song 030");
        // It is gone itself: the same number of rows down.
        let without = snap(&(0..60).filter(|&i| i != 30).collect::<Vec<_>>());
        let mut u = disk.start();
        open(&mut u, &without);
        assert_eq!(top(&mut u), "Song 031");
        // The card is out and the list is short: its end. Leaving, unmoved, keeps the card's place.
        let short = snap(&(0..12).collect::<Vec<_>>());
        let mut u = disk.start();
        open(&mut u, &short);
        let max = lib5::max_scroll(u.size, &u.lib, 12);
        assert_eq!(u.lib.scroll_px, max);
        leave(&mut u, &short);
        assert_eq!(write(&mut u), 0);
        assert!(disk.own().contains("Song 030"));
        // Nothing to list at all.
        for v in View::ALL {
            let none = snap(&[]);
            let mut u = disk.start();
            u.screen = Screen::Library;
            u.set_view(v);
            draw(&mut u, &none);
            leave(&mut u, &none);
            assert_eq!(write(&mut u), 0, "{v:?}: an empty library over the place");
        }
        let mut u = disk.start();
        open(&mut u, &snap(&[]));
        assert_eq!(u.lib.scroll_px, 0);
    }

    #[test]
    fn a_folder_that_is_gone_gives_way_to_the_one_above() {
        let disk = Disk::new(
            "folder",
            "v5_place=folders\t4\tSong 004\t/contents/Music/Gone\n",
        );
        let mut u = disk.start();
        open(&mut u, &snap(&all()));
        assert_eq!((u.lib.view, u.lib.folder), (View::Folders, Some(1)));
        assert_eq!(u.lib.scroll_px, 0, "its row was the gone folder's");
    }

    /// The saved place waits for the library, and gives way to a listener who got in first.
    #[test]
    fn the_place_waits_for_the_library_and_leaves_a_busy_listener_alone() {
        let line = "v5_place=songs\t20\tSong 020\n";
        let disk = Disk::new("wait", line);
        let loading = Arc::new(Snapshot {
            lib: LoadState::Loading,
            ..Snapshot::default()
        });
        let s = snap(&all());
        let mut u = disk.start();
        open(&mut u, &loading);
        // Left, and the screen off, while still loading: the saved place stands.
        u.input(BTN_POWER);
        leave(&mut u, &loading);
        write(&mut u);
        assert!(!disk.own().contains("v5_place"), "{}", disk.own());
        assert_eq!(
            settings::get("v5_place").as_deref(),
            Some("songs\t20\tSong 020")
        );
        open(&mut u, &loading);
        open(&mut u, &s);
        assert_eq!(top(&mut u), "Song 020");

        // Opened and put to sleep before its first frame: the saved place stands too.
        let mut u = disk.start();
        draw(&mut u, &s);
        write(&mut u);
        u.go(Screen::Library);
        u.input(BTN_POWER);
        assert_eq!(write(&mut u), 0, "written over the place still to come");

        let mut u = disk.start();
        open(&mut u, &loading);
        u.drag(5);
        open(&mut u, &s);
        assert_eq!(u.lib.scroll_px, 0, "dragged");

        let mut u = disk.start();
        open(&mut u, &loading);
        u.set_view(View::Albums);
        open(&mut u, &s);
        assert_eq!(
            (u.lib.view, u.lib.scroll_px),
            (View::Albums, 0),
            "changed view"
        );

        let mut u = disk.start();
        open(&mut u, &loading);
        // The header: a tap in the Library, here the view's name.
        u.tap(100, lib5::max_scroll(u.size, &u.lib, 0) + 30);
        u.sheet = None;
        open(&mut u, &s);
        assert_eq!(u.lib.scroll_px, 0, "tapped");
    }

    #[test]
    fn damaged_lines_and_an_old_file_behave_as_before() {
        for (n, lines) in [
            "",
            "v5_place=\nv5_sort=\n",
            "v5_place=songs\n",
            "v5_place=attic\t3\tx\n",
            "v5_place=songs\tmany\tx\n",
            "v5_place=songs\t99999999999999999999\t\n",
            "v5_sort=Loudest,,-,???,Name,extra,extra\n",
        ]
        .into_iter()
        .enumerate()
        {
            let disk = Disk::new(&format!("damaged{n}"), lines);
            let mut u = disk.start();
            open(&mut u, &snap(&all()));
            let st = (u.lib.view, u.lib.sort, u.lib.desc, u.lib.scroll_px);
            assert_eq!(st, (View::Songs, 0, false, 0), "{lines:?}");
        }
        // A number past the end is the end.
        let disk = Disk::new("far", "v5_place=songs\t4000000000\tx\n");
        let mut u = disk.start();
        open(&mut u, &snap(&all()));
        assert_eq!(u.lib.scroll_px, lib5::max_scroll(u.size, &u.lib, 60));
    }

    /// A drive of books alone has no songs, and its Audiobooks list still has a place.
    #[test]
    fn books_without_music_keep_their_place() {
        let disk = Disk::new("books-alone", "v5_lib_layout=tabs\n");
        let s = snap(&[]);
        assert!(!s.library.books.is_empty());
        let mut u = disk.start();
        open(&mut u, &s);
        u.set_view(View::Books);
        draw(&mut u, &s);
        u.keep_place();
        write(&mut u);
        assert!(
            disk.own().contains("v5_place=audiobooks"),
            "{:?}",
            disk.own()
        );
        // Songs, on that drive, is a card that is out: what was saved stays.
        u.set_view(View::Songs);
        draw(&mut u, &s);
        u.keep_place();
        write(&mut u);
        assert!(
            disk.own().contains("v5_place=audiobooks"),
            "{:?}",
            disk.own()
        );
    }
}
