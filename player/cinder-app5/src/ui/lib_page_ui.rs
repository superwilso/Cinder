//! The arranged Library (LIBRARY.md): what the page is told before it is drawn or tapped, and what
//! the parts it adds do.

use super::*;
use crate::prefs::{Group, What};
use cinder_ui::lib5::arrange::{Arrange, Choice};
use cinder_ui::set5::{self, SetHit};

/// Recently added covers on the front page.
const RECENT: usize = 3;
/// The setting that keeps the book last started here.
pub(super) const BOOK_LAST: &str = "v5_book_last";

/// The player's own two, `v5_lib_layout` and `v5_lib_lists`; a word that reads as none is no
/// choice.
pub(crate) fn choice() -> Choice {
    let mut c = Choice::default();
    for key in ["layout", "lists"] {
        if let Some(v) = crate::settings::get(&format!("v5_lib_{key}")) {
            let _ = c.set(key, v.trim());
        }
    }
    c
}

/// The layout in force opens on a front page.
pub(super) fn has_front() -> bool {
    choice().now().arrange() == Arrange::Front
}

/// A list held on the Lists page: where it was picked up, where it is now, and a row's height.
#[derive(Clone, Copy)]
pub(crate) struct ListDrag {
    from: usize,
    at: usize,
    h: i32,
}

/// What the page reads besides the library, kept until what it was built from changes.
#[derive(Default)]
pub(crate) struct PageData {
    /// The settings' revision the two below were read at, plus one (0: never).
    read: u64,
    choice: Choice,
    folders: bool,
    pub(super) books: lib5::Books,
    books_of: Option<(usize, u64, Option<i64>)>,
    pub(super) recent: Vec<usize>,
    recent_of: usize,
    /// The list the Music word goes back to.
    pub(super) music: View,
    /// Where the Genres list was when one was opened.
    genres_at: i32,
}

impl Ui {
    /// A finger down on the Lists page: on a shown list's grip, or held anywhere on its row, the
    /// list is picked up.
    pub(super) fn list_pick(&mut self, x: i32, y: i32, hold: bool) -> bool {
        if !(hold || set5::on_grip(x)) || self.sheet.is_some() || self.locked {
            return false;
        }
        let Some(SetHit::Row(i)) = self.set_hit(Group::LibLists, x, y) else {
            return false;
        };
        let (rows, acts) = self.set_rows(Group::LibLists);
        let What::LibList(v) = acts[i] else {
            return false;
        };
        let at = crate::lib_prefs::shown().iter().position(|w| w == v);
        let h = self.set_laid(&rows, true).row_y(i).map(|r| r.1);
        // ponytail: no edge scroll while a list is held; eight rows all but fit.
        self.list_drag = at.zip(h).map(|(at, h)| ListDrag { from: at, at, h });
        self.list_drag.is_some()
    }

    /// `dy`: the finger's whole travel since. The list trades places as it passes half a row.
    pub(super) fn list_track(&mut self, dy: i32) {
        let Some(d) = self.list_drag else {
            return;
        };
        let last = crate::lib_prefs::shown().iter().count() as i32 - 1;
        let to = (d.from as i32 + (dy + d.h / 2).div_euclid(d.h.max(1))).clamp(0, last) as usize;
        if to != d.at {
            let saves = crate::lib_prefs::move_list(d.at, to);
            self.cmds.extend(saves.into_iter().map(Cmd::Save));
            self.list_drag = Some(ListDrag { at: to, ..d });
            self.dirty = true;
        }
    }

    /// The Library's header icons stand where the clock would (Tabs below and Slim).
    pub(super) fn icons_there(&self) -> bool {
        self.screen == Screen::Library && !self.locked && !lib5::has_clock(&self.lib)
    }

    /// What the page needs to know, before it is drawn or a tap on it is read.
    pub(super) fn sync_lib(&mut self) {
        let rev = crate::settings::rev() + 1;
        let data = &mut self.lists.data;
        if data.read != rev {
            data.read = rev;
            data.choice = choice();
            data.folders = crate::settings::flag("v5_folders", true);
        }
        self.lib.search = self.search_on;
        self.lib.choice = data.choice;
        self.lib.folders_on = data.folders;
        self.lib.books_on = crate::books::on();
        self.lib.picking = !self.folder_sel.is_empty();
        if self.screen != Screen::Library {
            return;
        }
        // A list no longer shown (Folders turned off, another choice): the first one instead.
        let shown = lib5::lists(&self.lib);
        // `name` has Audiobooks as a page of its own, not a list here: with nothing else shown it is
        // on Songs all the same.
        let page = |v: View| v == View::Books && self.lib.choice.now().arrange() == Arrange::Name;
        if !shown.contains(&self.lib.view) || page(self.lib.view) {
            let to = shown.iter().find(|v| !page(*v)).unwrap_or(View::Songs);
            if to != self.lib.view {
                self.set_view(to);
                return;
            }
        }
        if self.lib.view == View::Books {
            self.books_now();
        }
        self.lib.book = self.lib.view == View::Books && self.lists.data.books.current.is_some();
        if lib5::front_page(&self.lib) {
            self.recent_now();
        }
    }

    /// The Books list's lines, and which book is on top: the one playing, else the one last
    /// started here, else the first that is part heard.
    fn books_now(&mut self) {
        let lib = self.snap.library.clone();
        let key = (
            Arc::as_ptr(&lib) as usize,
            crate::books::rev(),
            self.snap.now_id,
        );
        if self.lists.data.books_of == Some(key) {
            return;
        }
        self.lists.data.books_of = Some(key);
        let playing = self.snap.now_id.and_then(|id| {
            let has = |b: &cinder_ui::model::BookRow| b.chapters.iter().any(|c| c.object_id == id);
            lib.books.iter().position(has)
        });
        let last = crate::settings::get(BOOK_LAST);
        let current = playing
            .or_else(|| {
                lib.books
                    .iter()
                    .position(|b| Some(&b.dir) == last.as_ref() && crate::books::started(b))
            })
            .or_else(|| lib.books.iter().position(crate::books::started));
        let mut subs: Vec<String> = lib.books.iter().map(crate::books::sub).collect();
        let mut heard = 0;
        if let Some((i, b)) = current.map(|i| (i, &lib.books[i])) {
            let (chapter, ms, _) = crate::books::place(b);
            subs[i] = cinder_ui::ui_format!(
                "Chapter {at} of {all}, {clock} in",
                at = chapter + 1,
                all = b.chapters.len(),
                clock = crate::books::clock(ms)
            );
            heard = crate::books::heard(b);
        }
        self.lists.data.books = lib5::Books {
            current,
            heard,
            subs,
        };
    }

    fn recent_now(&mut self) {
        let lib = self.snap.library.clone();
        let key = Arc::as_ptr(&lib) as usize;
        if self.lists.data.recent_of != key {
            self.lists.data.recent_of = key;
            let mut order = cinder_ui::song_lists::album_display_order(&lib, 2);
            order.truncate(RECENT);
            self.lists.data.recent = order;
        }
    }

    /// Back inside the Library: up a folder, out of a genre, or back to the front page. False when
    /// there is nowhere to go.
    pub(super) fn lib_back(&mut self) -> bool {
        if self.folder_up() {
            return true;
        }
        if !lib5::has_back(&self.lib) {
            return false;
        }
        if self.lib.view == View::Genres && self.lib.genre.is_some() {
            self.lib.close_genre();
            self.lib.scroll_px = self.lists.data.genres_at;
        } else {
            (self.lib.opened, self.lib.scroll_px) = (false, 0);
        }
        (self.hide, self.motion.fling_v, self.dirty) = (Default::default(), 0.0, true);
        true
    }

    /// The lists the header's name offers. `name` left alone keeps its own order, Audiobooks
    /// last (#76).
    pub(super) fn picker(st: &lib5::State) -> Vec<View> {
        let mut l: Vec<View> = lib5::lists(st).iter().collect();
        let c = st.choice.now();
        if c.lists.is_none() && c.arrange() == Arrange::Name {
            l.sort_by_key(|v| *v == View::Books);
        }
        l
    }

    /// Music, Books or Folders.
    fn tap_word(&mut self, group: u8) {
        let shown = lib5::lists(&self.lib);
        let to = match group {
            1 => View::Books,
            2 => View::Folders,
            _ => {
                let music = |v: &View| !matches!(v, View::Books | View::Folders);
                let last = self.lists.data.music;
                if shown.contains(&last) {
                    last
                } else {
                    shown.iter().find(music).unwrap_or(View::Songs)
                }
            }
        };
        self.set_view(to);
    }

    /// The Shuffle of the page on show does what its button says, in every layout: whole albums,
    /// an artist at a time, one playlist, or songs.
    pub(super) fn shuffle_page(&mut self) -> i32 {
        use cinder_ui::shuffle::ShuffleBy;
        if self.in_audiobooks() {
            self.say(cinder_ui::i18n::text("An audiobook plays in order"));
            return ACT_NONE;
        }
        let lib = self.snap.library.clone();
        let front = lib5::front_page(&self.lib);
        let mut ids: Vec<i64> = if front {
            lib.songs.iter().map(|s| s.object_id).collect()
        } else {
            self.selection()
        };
        // Spread is a deal of songs too, so a page of songs keeps it.
        let songs = match self.q().by {
            ShuffleBy::Spread => ShuffleBy::Spread,
            _ => ShuffleBy::Songs,
        };
        // Folders and the genre list follow "Shuffle by".
        let by = match self.lib.view {
            _ if front || self.lib.song_rows() => Some(songs),
            View::Albums => Some(ShuffleBy::Albums),
            View::Artists => Some(ShuffleBy::Artists),
            View::Playlists => {
                // One of them: the first of the rows, dealt.
                let mut rows: Vec<i64> = self.lists.order.rows.iter().map(|&i| i as i64).collect();
                self.q().deal_ids(&mut rows, None);
                let one = rows.iter().find_map(|&i| {
                    let p = self.snap.playlists.get(i as usize)?;
                    (!p.track_list.is_empty()).then_some(p)
                });
                ids = one.map_or_else(Vec::new, |p| {
                    p.track_list.iter().map(|t| t.object_id).collect()
                });
                None
            }
            _ => None,
        };
        // The listener's own "Shuffle by" stands for everything after.
        let was = self.q().by;
        if let Some(by) = by {
            self.q().by = by;
            self.q().sync_keys(&lib.songs);
        }
        let source = self.source();
        self.q().deal_ids(&mut ids, source.as_ref());
        let act = self.play(&ids, 0);
        let mut q = self.q();
        q.by = was;
        q.sync_keys(&lib.songs);
        drop(q);
        act
    }

    /// A tap on one of the arranged page's own parts; `None` for the ones `name` has too.
    pub(super) fn tap_arranged(&mut self, hit: LibHit) -> Option<i32> {
        match hit {
            LibHit::Word(g) => self.tap_word(g),
            LibHit::Tab(v) => self.set_view(v),
            LibHit::Card(v) => {
                self.set_view(v);
                self.lib.opened = true;
            }
            LibHit::Recent(k) => {
                let lib = self.snap.library.clone();
                let i = *self.lists.data.recent.get(k as usize)?;
                let a = *lib.albums_flat().get(i)?;
                self.go(Screen::Page(Kind::Album(a.album_id, a.art.clone())));
            }
            LibHit::Rules => {
                self.open_rules(None);
            }
            LibHit::Resume => {
                let i = self.lists.data.books.current?;
                return Some(self.resume_book(&Kind::Book(i)));
            }
            LibHit::Chapters => {
                let i = self.lists.data.books.current?;
                self.go(Screen::Page(Kind::Book(i)));
            }
            LibHit::Artist(k) => {
                let lib = self.snap.library.clone();
                let a = lib.artists.get(*self.lists.order.rows.get(k)?)?;
                let mut ids = self.artist_songs(&a.name);
                self.q().deal_ids(&mut ids, self.source().as_ref());
                return Some(self.play(&ids, 0));
            }
            LibHit::Menu => self.sheet = Some(Sheet::Menu),
            _ => return None,
        }
        Some(ACT_NONE)
    }

    /// A genre's row: its songs, with the way back.
    pub(super) fn open_genre(&mut self, k: usize) {
        let lib = &self.snap.library;
        let Some(g) = self
            .lists
            .order
            .rows
            .get(k)
            .and_then(|&i| lib.genres.get(i))
        else {
            return;
        };
        self.lists.data.genres_at = self.lib.scroll_px;
        (self.lib.genre, self.lib.scroll_px) = (Some(g.id), 0);
        (self.hide, self.motion.fling_v) = (Default::default(), 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{draw, test_ui};
    use cinder_ui::shuffle::ShuffleBy;

    /// The arranged page as `layout` has it, open on the Library.
    fn arranged(layout: &str) -> (Ui, Arc<Snapshot>) {
        on(layout, Arc::new(crate::ui::scene_tests::snapshot()))
    }

    fn on(layout: &str, s: Arc<Snapshot>) -> (Ui, Arc<Snapshot>) {
        let _ = crate::settings::set("v5_lib_layout", layout);
        let mut u = test_ui();
        draw(&mut u, &s);
        u.go(Screen::Library);
        draw(&mut u, &s);
        (u, s)
    }

    /// Tap the part of the Library that is `want`.
    fn tap_on(u: &mut Ui, s: &Arc<Snapshot>, want: LibHit) {
        let at = |x, y| {
            let n = lib5::Count::from(&u.lists.order);
            lib5::hit(&u.fonts, &u.theme, u.size, &u.lib, n, x, y)
        };
        let (x, y) = (0..800)
            .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
            .find(|&(x, y)| at(x, y) == Some(want))
            .unwrap_or_else(|| panic!("{want:?} is nowhere"));
        u.tap(x, y);
        draw(u, s);
    }

    /// A card opens its list with a way back to the front page, which has no place of its own.
    #[test]
    fn a_front_page_card_opens_its_list_and_back_returns() {
        let _turn = crate::settings::fresh();
        let (mut u, s) = arranged("front");
        assert!(lib5::front_page(&u.lib));
        tap_on(&mut u, &s, LibHit::Card(View::Albums));
        assert_eq!((u.lib.view, u.lib.opened), (View::Albums, true));
        assert!(lib5::has_back(&u.lib));
        u.input(crate::ui::BTN_BACK);
        draw(&mut u, &s);
        assert_eq!(u.screen, Screen::Library);
        assert!(lib5::front_page(&u.lib));
    }

    /// A genre's songs, and Back to the genres where they were.
    #[test]
    fn a_genre_opens_its_songs_and_back_returns() {
        let _turn = crate::settings::fresh();
        let _ = crate::settings::set("v5_lib_lists", "songs,genres");
        let (mut u, s) = arranged("tabs");
        tap_on(&mut u, &s, LibHit::Tab(View::Genres));
        tap_on(&mut u, &s, LibHit::Row(1));
        assert_eq!((u.lib.view, u.lib.genre.is_some()), (View::Genres, true));
        assert_eq!(u.lib.filters(), 0, "the genre is the page, not a filter");
        // A filter set inside is not left on the genres, which have none.
        u.lib.liked = true;
        u.input(crate::ui::BTN_BACK);
        assert_eq!((u.screen, u.lib.genre), (Screen::Library, None));
        assert_eq!(u.lib.filters(), 0);
    }

    /// Tabs below and Slim put their icons where the clock is: no status is drawn there, and a tap
    /// there does not leave for Now Playing.
    #[test]
    fn header_icons_take_the_clocks_corner() {
        let _turn = crate::settings::fresh();
        let (u, _) = arranged("tabs-below");
        assert!(u.icons_there());
        let (u, _) = arranged("tabs");
        assert!(!u.icons_there());
    }

    /// Under a theme's artist headings the A-Z rail still lands on the letter's heading.
    #[test]
    fn the_rail_lands_on_a_heading() {
        let _turn = crate::settings::fresh();
        let body = "name = H\nformat = 2\nlibrary.headings = on\n";
        let (look, _) = cinder_ui::look::DataLook::parse_lenient("h", body);
        cinder_ui::look::set_active(look);
        let mut s = crate::ui::scene_tests::snapshot();
        let lib = Arc::make_mut(&mut s.library);
        let more = lib.album_groups.clone();
        (0..5).for_each(|_| lib.album_groups.extend(more.clone()));
        lib.prepare_order();
        let s = Arc::new(s);
        let mut u = test_ui();
        draw(&mut u, &s);
        u.go(Screen::Library);
        u.lib.set_view(View::Albums);
        let by = View::Albums.sorts().iter().position(|s| s.0 == "Artist");
        u.lib.set_sort(by.unwrap());
        draw(&mut u, &s);
        let (_, y, _, h) = cinder_ui::rail5::area(u.size, &u.lib);
        u.rail_to(None, y + h / 2, false);
        assert!(u.lib.scroll_px > 0);
        // The heading is what stands at the list's top, and it is nothing's to tap.
        let n = lib5::Count::from(&u.lists.order);
        let at = |y| lib5::hit(&u.fonts, &u.theme, u.size, &u.lib, n, 150, y);
        assert_eq!(at(y + 6), None, "{}", u.lib.scroll_px);
    }

    /// The Shuffle bar on Albums plays whole albums, whatever "Shuffle by" says, and leaves it.
    #[test]
    fn shuffle_on_albums_plays_whole_albums() {
        let _turn = crate::settings::fresh();
        let (mut u, s) = arranged("tabs");
        tap_on(&mut u, &s, LibHit::Tab(View::Albums));
        u.q().by = cinder_ui::shuffle::ShuffleBy::Songs;
        tap_on(&mut u, &s, LibHit::Shuffle);
        let q = u.q();
        assert_eq!(q.by, cinder_ui::shuffle::ShuffleBy::Songs);
        // As the shuffle tells them apart: a song with no album (id 0) stands alone.
        let album = |id: &i64| {
            let a = s.row(*id).map_or(0, |r| r.album_id);
            cinder_ui::shuffle::album_key(a, *id)
        };
        let mut albums: Vec<_> = q.next().iter().map(album).collect();
        assert!(albums.len() > 3);
        let n = albums
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        albums.dedup();
        assert_eq!(albums.len(), n, "an album's songs stand together");
    }

    /// 200 albums of three songs, by two artists, each album's songs far apart in title order.
    fn albums_of_three() -> Arc<Snapshot> {
        use cinder_ui::model::{AlbumRow, ArtistGroup, SongRow};
        let by = |album: i64| if album % 2 == 0 { "A" } else { "B" };
        let song = |id: i64| SongRow {
            object_id: id,
            title: format!("{id:04}"),
            artist: by((id - 1) % 200 + 1).into(),
            album_id: (id - 1) % 200 + 1,
            disc: 1,
            track: ((id - 1) / 200) as i32 + 1,
            ..Default::default()
        };
        let album = |a: i64| AlbumRow {
            name: format!("{a:04}"),
            artist: by(a).into(),
            album_id: a,
            tracks: 3,
            track_list: [a, a + 200, a + 400].map(song).into(),
            year: String::new(),
            art: String::new(),
            added: 0,
            cue: Vec::new(),
        };
        let mut lib = cinder_ui::Library::sample();
        lib.songs = (1..=600).map(song).collect();
        lib.album_groups = ["A", "B"]
            .map(|name| ArtistGroup {
                artist: name.into(),
                albums: (1..=200).filter(|&a| by(a) == name).map(album).collect(),
            })
            .into();
        lib.prepare_order();
        let path = (1..=600).map(|id| (id, format!("/music/{id}"))).collect();
        Arc::new(Snapshot {
            library: Arc::new(lib),
            files: Arc::new(crate::backend::Files {
                path,
                ..Default::default()
            }),
            ..Default::default()
        })
    }

    /// Tap Shuffle on `view` of `layout` with "Shuffle by" on `by`: the list it started. The
    /// setting is left as it was.
    fn shuffled_by_button(layout: &str, view: View, by: ShuffleBy) -> Vec<i64> {
        let (mut u, s) = on(layout, albums_of_three());
        if !lib5::front_page(&u.lib) {
            u.set_view(view);
            draw(&mut u, &s);
        }
        u.q().by = by;
        tap_on(&mut u, &s, LibHit::Shuffle);
        let q = u.q();
        assert_eq!(q.by, by, "{layout} {view:?}");
        assert_eq!(q.list.len(), 600, "{layout} {view:?}");
        q.list.clone()
    }

    /// Each album's three songs together and in order.
    fn whole_albums(ids: &[i64]) -> bool {
        let next = |w: &[i64; 3]| w[1] == w[0] + 200 && w[2] == w[1] + 200;
        ids.as_chunks::<3>().0.iter().all(next)
    }

    /// The Library left alone deals what its button says, not what "Shuffle by" says.
    #[test]
    fn name_shuffles_what_its_page_says() {
        let _turn = crate::settings::fresh();
        let ids = shuffled_by_button("name", View::Albums, ShuffleBy::Songs);
        assert!(whole_albums(&ids));
        for layout in ["name", "front"] {
            let ids = shuffled_by_button(layout, View::Songs, ShuffleBy::Albums);
            assert!(!whole_albums(&ids), "{layout}");
        }
        // Spread is a deal of songs: never three by one artist running.
        let ids = shuffled_by_button("name", View::Songs, ShuffleBy::Spread);
        let odd = |id: &i64| (id - 1) % 2;
        let run = ids
            .windows(3)
            .find(|w| odd(&w[0]) == odd(&w[1]) && odd(&w[1]) == odd(&w[2]));
        assert_eq!(run, None);
    }

    /// On the Lists page a grip takes the list with it, and the rest of the row does not.
    #[test]
    fn a_drag_on_the_grip_moves_a_list() {
        let _turn = crate::settings::fresh();
        let s = Arc::new(Snapshot::default());
        let mut u = test_ui();
        u.go(Screen::Settings(Group::LibLists));
        draw(&mut u, &s);
        let (x, y) = (0..800)
            .map(|y| (440, y))
            .find(|&(x, y)| u.set_hit(Group::LibLists, x, y) == Some(SetHit::Row(1)))
            .unwrap();
        assert!(!u.reorder_begin(240, y, false));
        assert!(u.reorder_begin(x, y + 4, false));
        let h = u.list_drag.unwrap().h;
        u.reorder_track(h);
        u.reorder_release();
        assert_eq!(
            crate::lib_prefs::shown().word(),
            "albums,songs,artists,playlists,audiobooks,folders"
        );
        assert!(u.list_drag.is_none());
    }

    /// A shortcut to a list opens the list, not the front page before it; Back is the front page.
    #[test]
    fn a_shortcut_to_a_list_goes_past_the_front_page() {
        use crate::shelf::Place;
        let _turn = crate::settings::fresh();
        let (mut u, s) = arranged("front");
        type Open = fn(&mut Ui) -> i32;
        let ways: [(View, Open); 4] = [
            (View::Folders, |u| u.open_folders()),
            (View::Albums, |u| u.open_place(Place::View(View::Albums))),
            (View::Songs, |u| u.open_place(Place::View(View::Songs))),
            (View::Songs, |u| u.open_place(Place::Liked)),
        ];
        for (view, open) in ways {
            u.go(Screen::NowPlaying);
            open(&mut u);
            draw(&mut u, &s);
            assert_eq!((u.screen.clone(), u.lib.view), (Screen::Library, view));
            assert!(!lib5::front_page(&u.lib), "{view:?}");
            // By the arrow drawn in its header.
            u.tap(32, lib5::page_top(u.size) - 8);
            assert!(u.sheet.is_none() && lib5::front_page(&u.lib), "{view:?}");
        }
    }

    /// With Audiobooks the one list shown, a layout with lists shows it; Name has no such list.
    #[test]
    fn audiobooks_alone_are_shown() {
        let _turn = crate::settings::fresh();
        let _ = crate::settings::set("v5_lib_lists", "audiobooks");
        let _ = crate::settings::set("v5_folders", "0");
        for (layout, view) in [
            ("tabs", View::Books),
            ("tabs-below", View::Books),
            ("slim", View::Books),
            ("name", View::Songs),
        ] {
            let (u, _) = arranged(layout);
            assert_eq!(lib5::lists(&u.lib).word(), "audiobooks");
            assert_eq!(u.lib.view, view, "{layout}");
        }
    }

    /// Coming to the Library anew is its front page; Back from Now Playing is the genre left.
    #[test]
    fn a_genre_left_is_backs_and_not_the_next_visits() {
        let _turn = crate::settings::fresh();
        let _ = crate::settings::set("v5_lib_lists", "songs,genres");
        let (mut u, s) = arranged("front");
        for again in [false, true] {
            tap_on(&mut u, &s, LibHit::Card(View::Genres));
            tap_on(&mut u, &s, LibHit::Row(1));
            assert!(u.lib.genre.is_some());
            u.go(Screen::NowPlaying);
            match again {
                false => u.back(),
                true => u.go(Screen::Library),
            }
            draw(&mut u, &s);
            assert_eq!(lib5::front_page(&u.lib), again);
            assert_eq!(u.lib.genre.is_none(), again);
            while u.lib_back() {}
        }
    }

    /// The row under the finger is the one drawn there, with a book on top of the list and the side
    /// bar in sight.
    #[test]
    fn a_book_tapped_after_a_scroll_is_that_book() {
        let _turn = crate::settings::fresh();
        let (mut u, s) = arranged("tabs");
        let mut s = (*s).clone();
        let lib = Arc::make_mut(&mut s.library);
        s.now_id = Some(lib.books[0].chapters[0].object_id);
        let more = lib.books.clone();
        (0..6).for_each(|_| lib.books.extend(more.clone()));
        let s = Arc::new(s);
        u.set_view(View::Books);
        draw(&mut u, &s);
        u.drag(100);
        draw(&mut u, &s);
        assert!(u.hide.rail() && u.lists.data.books.current == Some(0));
        assert_eq!(
            u.lists.order.rows[0], 1,
            "the current one is on top, not a row"
        );
        tap_on(&mut u, &s, LibHit::Row(0));
        assert_eq!(u.screen, Screen::Page(Kind::Book(1)));
    }
}
