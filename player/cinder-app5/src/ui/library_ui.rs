//! The Library: its views' lists, drawn, tapped, swiped and scrolled, with the A–Z rail an album
//! page shares.

use super::*;
use crate::backend::LoadState;

/// What a view with no rows says: whether there is no music, or none has been read.
fn empty_words(state: LoadState) -> &'static str {
    match state {
        // Not asked for yet: the player draws before it opens the library.
        LoadState::None | LoadState::Loading => "Loading…",
        LoadState::Failed(_) => "The library did not load",
        LoadState::Ready => "No music yet",
    }
}

/// Where a view's state is kept in `LibraryUi::views`.
pub(super) fn at(v: View) -> usize {
    View::ALL.iter().position(|w| *w == v).unwrap_or(0)
}

/// What the Library keeps beside the view on show (`Ui::lib`).
pub(crate) struct LibraryUi {
    /// Each view's own sort and filter, kept while another view shows (`View::ALL`'s order).
    pub(super) views: [lib5::State; 8],
    pub(super) order: lib5::Order,
    /// What the arranged page reads besides (`lib_page_ui`).
    pub(super) data: lib_page_ui::PageData,
    /// How far the genre picker is scrolled, px.
    pub(super) genre_scroll: i32,
    /// Where a drag on the A–Z rail or scroll bar began (y), while it lasts.
    pub(super) sbar: Option<i32>,
    /// The letter the A–Z rail last showed in the toast, so a drag says each letter once.
    rail_letter: Option<u8>,
    /// The saved place, not yet put back (`place_ui`).
    pub(super) place: Option<place_ui::Place>,
    /// The saved place was looked for: once a start.
    pub(super) place_read: bool,
    /// The Library was the page last drawn: leaving it saves the place.
    pub(super) shown: bool,
    /// The view, scroll and folder as last saved or put back: the same again is not saved.
    pub(super) left: Option<(View, i32, Option<usize>)>,
}

impl Default for LibraryUi {
    fn default() -> Self {
        LibraryUi {
            views: View::ALL.map(|view| {
                let mut st = lib5::State::default();
                st.set_view(view);
                st
            }),
            order: lib5::Order::default(),
            data: Default::default(),
            genre_scroll: 0,
            sbar: None,
            rail_letter: None,
            place: None,
            place_read: false,
            shown: false,
            left: None,
        }
    }
}

/// What the Library's rows are read from, for the frame, a finger and the saved place alike: a row
/// is then the same one to all three.
pub(super) fn src<'a>(s: &'a Snapshot, data: &'a lib_page_ui::PageData) -> lib5::Src<'a> {
    lib5::Src {
        lib: &s.library,
        thumbs: &s.thumbs,
        liked: &s.liked,
        playlists: &s.playlists,
        grid: &s.grid,
        joined: &[],
        picked: &[],
        heads: &[],
        books: &data.books,
        recent: &data.recent,
    }
}

/// The view on show: its rows brought up to date, the scroll kept inside them, then drawn.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_library(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    s: &Snapshot,
    size: Size,
    lib: &mut lib5::State,
    order: &mut lib5::Order,
    hide: &mut cinder_ui::hide5::Hide,
    joins: &glue_ui::Joins,
    cmds: &mut Vec<Cmd>,
    data: &lib_page_ui::PageData,
    now: &lib5::Playing,
    picked: &[usize],
) {
    lib.empty = empty_words(s.lib);
    let mut src = lib5::Src {
        picked,
        ..src(s, data)
    };
    order.update(&src, lib);
    let (rows, order) = (&order.rows, &*order);
    src.heads = &order.heads;
    let joined = match lib.view {
        _ if lib.song_rows() => joins.songs(rows.iter().map(|&i| s.library.songs[i].object_id)),
        _ => Vec::new(),
    };
    src.joined = &joined;
    let max = lib5::max_scroll(size, lib, order);
    lib.scroll_px = lib.scroll_px.clamp(0, max);
    hide.slide = Some(lib5::slide_h(size, lib));
    hide.fit(lib.scroll_px, max, size);
    (lib.up, lib.rail) = (hide.chips(), hide.shade());
    // The buttons that end picking do not scroll away.
    if !picked.is_empty() {
        lib.up = 0;
    }
    if let Some((albums, edge)) = lib5::grid_wants(&src, rows, lib, size) {
        cmds.push(Cmd::GridWant(albums, edge));
    }
    lib5::render(c, t, f, &src, rows, lib, size, now);
}

impl Ui {
    /// A tap on the Library.
    pub(super) fn tap_library(&mut self, x: i32, y: i32) -> i32 {
        // Touched before the saved place came back: they are left where they are.
        self.lists.place = None;
        self.sync_lib();
        if self.hide.rail() && self.rail_to(Some(x), y, true) {
            return ACT_NONE;
        }
        if !self.folder_sel.is_empty() {
            return self.tap_picking(x, y);
        }
        let n = lib5::Count::from(&self.lists.order);
        let hit = lib5::hit(&self.fonts, &self.theme, self.size, &self.lib, n, x, y);
        if let Some(act) = hit.and_then(|h| self.tap_arranged(h)) {
            return act;
        }
        match hit {
            Some(LibHit::View) if self.lib.view == View::Folders && self.folder_up_at(x) => {
                ACT_NONE
            }
            // A list opened from the front page or a genre: the arrow goes back. (An open folder's
            // went up, above.)
            Some(LibHit::View) if lib5::has_back(&self.lib) && self.lib.folder.is_none() => {
                if x < 2 * lib5::BACK_W {
                    self.lib_back();
                }
                ACT_NONE
            }
            Some(LibHit::View) => {
                self.sheet = Some(Sheet::Views);
                ACT_NONE
            }
            Some(LibHit::Sort) => {
                self.sheet = Some(Sheet::Sort);
                ACT_NONE
            }
            Some(LibHit::Filter) => {
                self.sheet = Some(Sheet::Filter);
                ACT_NONE
            }
            Some(LibHit::Return) => {
                self.go(Screen::NowPlaying);
                ACT_NONE
            }
            Some(LibHit::PlayPause) => self.play_pause(),
            Some(LibHit::Row(k)) => match self.lib.view {
                View::Genres if !self.lib.song_rows() => {
                    self.open_genre(k);
                    ACT_NONE
                }
                View::Songs | View::Recent | View::Genres => {
                    let (ids, start) = self.row_songs(k);
                    self.play_row(&ids, start)
                }
                View::Albums => {
                    let a = self.snap.library.albums_flat()[self.lists.order.rows[k]];
                    self.go(Screen::Page(Kind::Album(a.album_id, a.art.clone())));
                    ACT_NONE
                }
                View::Artists => {
                    let name = self.snap.library.artists[self.lists.order.rows[k]]
                        .name
                        .clone();
                    self.go(Screen::Page(Kind::Artist(name)));
                    ACT_NONE
                }
                View::Playlists => {
                    let id = self.snap.playlists[self.lists.order.rows[k]].id;
                    match id {
                        cinder_ui::lib5::NEW_LIST => self.open_rules(None),
                        _ => self.go(Screen::Page(Kind::Playlist(id))),
                    }
                    ACT_NONE
                }
                View::Folders => self.tap_folder_row(k),
                View::Books => {
                    let i = self.lists.order.rows[k];
                    self.go(Screen::Page(Kind::Book(i)));
                    ACT_NONE
                }
            },
            Some(LibHit::More(k)) if self.lib.view == View::Folders => {
                // A subfolder has no •••: its row opens it.
                match self.lib_song(k) {
                    Some(id) => self.open_actions(id),
                    None => return self.tap_folder_row(k),
                }
                ACT_NONE
            }
            Some(LibHit::More(k)) => {
                let id = self.snap.library.songs[self.lists.order.rows[k]].object_id;
                self.open_actions(id);
                ACT_NONE
            }
            Some(LibHit::Shuffle) => self.shuffle_page(),
            Some(LibHit::New) => {
                self.name(Naming::New(Vec::new()), "");
                ACT_NONE
            }
            Some(LibHit::Layout) => {
                self.sheet = Some(Sheet::Layout);
                ACT_NONE
            }
            Some(LibHit::Search) if self.search_on => {
                self.open_search();
                ACT_NONE
            }
            _ => ACT_NONE,
        }
    }

    /// The list follows the finger.
    pub(super) fn drag_library(&mut self, dy: i32) {
        self.lists.place = None;
        let max = lib5::max_scroll(self.size, &self.lib, &self.lists.order);
        self.lib.scroll_px = (self.lib.scroll_px + dy).clamp(0, max);
        self.dirty = true;
    }

    /// A row swiped sideways: its songs go to Up Next.
    pub(super) fn swipe_library(
        &mut self,
        swipe: Option<cinder_ui::swipe5::Kind>,
        dir: i32,
        x: i32,
        y: i32,
    ) {
        let Some(kind) = swipe else { return };
        let n = lib5::Count::from(&self.lists.order);
        let hit = lib5::hit(&self.fonts, &self.theme, self.size, &self.lib, n, x, y);
        if let Some(LibHit::Row(k) | LibHit::More(k) | LibHit::Artist(k)) = hit {
            // A subfolder row does not swipe: it has no songs.
            let ids = self.lib_swipe_ids(k);
            self.queued(&ids, kind.plays_next(dir > 0), None);
        }
    }

    /// The Library's or album's A–Z rail or scroll bar: scroll to where `y` points on it. Whether (x, y) is
    /// on it decides only when `x` is given. A `tap` is the letters' alone: the thin bar leaves the
    /// rows' "•••" in sight, so a tap there is theirs.
    pub(super) fn rail_to(&mut self, x: Option<i32>, y: i32, tap: bool) -> bool {
        if matches!(self.screen, Screen::Page(Kind::Album(..))) {
            use cinder_ui::rail5;
            let rail = rail5::for_page(self.size, self.page_max());
            let bounds = rail5::page_area(self.size);
            if tap || x.is_some_and(|x| !rail5::in_rail(&rail, x, y, bounds)) {
                return false;
            }
            let Some(px) = rail5::hit(&rail, bounds, 0, y) else {
                return false;
            };
            (self.page_scroll, self.motion.fling_v, self.dirty) = (px as i32, 0.0, true);
            self.hide.rail_used();
            return true;
        }
        let s = self.snap.clone();
        self.sync_lib();
        let src = src(&s, &self.lists.data);
        self.lists.order.update(&src, &self.lib);
        let (order, rows) = (&self.lists.order, &self.lists.order.rows[..]);
        let rail = cinder_ui::rail5::for_list(&src, rows, &self.lib, self.size);
        if x.is_some_and(|x| {
            let area = cinder_ui::rail5::area(self.size, &self.lib);
            !cinder_ui::rail5::in_rail(&rail, x, y, area)
        }) {
            return false;
        }
        if tap && matches!(rail, cinder_ui::rail5::Rail::Bar { .. }) {
            return false;
        }
        let letter = cinder_ui::rail5::letter_at(&rail, self.size, &self.lib, y);
        let to = cinder_ui::rail5::scroll_for(&rail, &self.lib, order, self.size, y);
        // A new touch on the rail says its letter even if it is the last one said.
        if x.is_some() {
            self.lists.rail_letter = None;
        }
        if let Some(l) = letter.filter(|&l| to.is_some() && Some(l) != self.lists.rail_letter) {
            self.lists.rail_letter = Some(l);
            self.say(&(l as char).to_string());
        }
        if let Some(px) = to {
            (self.lib.scroll_px, self.motion.fling_v, self.dirty) = (px, 0.0, true);
            self.hide.rail_used();
        }
        to.is_some()
    }

    /// A vertical drag that starts on the rail, shown or not: it owns the contact (the shell's
    /// scrollbar gesture) and brings the rail in. A tap on a hidden rail stays the row's.
    pub fn sbar_begin(&mut self, x: i32, y: i32) -> bool {
        let here = matches!(self.screen, Screen::Library | Screen::Page(Kind::Album(..)))
            && self.sheet.is_none()
            && !self.locked;
        let on = here && self.rail_to(Some(x), y, false);
        self.lists.sbar = on.then_some(y);
        on
    }

    pub fn sbar_track(&mut self, dy: i32) {
        if let Some(y) = self.lists.sbar {
            self.rail_to(None, y + dy, false);
        }
    }

    pub fn sbar_release(&mut self) {
        self.lists.sbar = None;
    }

    /// The Library on list `v`, past the front page where the layout has one: a shortcut to a list
    /// opens the list, as its card does.
    pub(super) fn open_list(&mut self, v: View) {
        self.go(Screen::Library);
        if self.lib.view != v {
            self.set_view(v);
        }
        self.lib.opened = lib_page_ui::has_front();
    }

    /// Show another view, with the sort and filter it had last.
    pub(super) fn set_view(&mut self, v: View) {
        self.end_picking();
        self.lists.place = None;
        // Leaving a folder view puts it back at the top.
        self.file_view();
        self.lists.views[at(self.lib.view)].folder = None;
        if self.lib.view == View::Genres {
            self.lists.views[at(View::Genres)].close_genre();
        }
        let opened = self.lib.opened;
        self.lib = self.lists.views[at(v)];
        self.lib.scroll_px = 0;
        self.lib.opened = opened;
        self.hide = Default::default();
        if !matches!(v, View::Books | View::Folders) {
            self.lists.data.music = v;
        }
        self.sync_lib();
    }

    /// The view on show, as `lists` keeps it.
    pub(super) fn file_view(&mut self) {
        self.lists.views[at(self.lib.view)] = self.lib;
    }

    /// The songs a row stands for, in play order, and the one to start at.
    pub(super) fn row_songs(&self, k: usize) -> (Vec<i64>, usize) {
        let lib = &self.snap.library;
        let rows = &self.lists.order.rows;
        match self.lib.view {
            View::Folders => self.folder_songs(k),
            View::Genres if !self.lib.song_rows() => {
                let id = lib.genres[rows[k]].id;
                let of = lib.songs.iter().filter(|s| s.genre_id == id);
                (of.map(|s| s.object_id).collect(), 0)
            }
            View::Books => {
                let b = &lib.books[rows[k]];
                (b.chapters.iter().map(|c| c.object_id).collect(), 0)
            }
            View::Songs | View::Recent | View::Genres => {
                (rows.iter().map(|&i| lib.songs[i].object_id).collect(), k)
            }
            View::Albums => {
                let a = lib.albums_flat()[rows[k]];
                (a.track_list.iter().map(|t| t.object_id).collect(), 0)
            }
            View::Playlists => {
                let p = &self.snap.playlists[rows[k]];
                (p.track_list.iter().map(|t| t.object_id).collect(), 0)
            }
            View::Artists => (self.artist_songs(&lib.artists[rows[k]].name), 0),
        }
    }

    /// An artist's songs, in the order their row and a Search result play them.
    pub(super) fn artist_songs(&self, name: &str) -> Vec<i64> {
        let lib = &self.snap.library;
        cinder_ui::song_lists::song_order(lib, 5)
            .into_iter()
            .filter(|&i| lib.songs[i].group_artist() == name)
            .map(|i| lib.songs[i].object_id)
            .collect()
    }

    /// The scope the Library shuffle bar represents.
    pub(super) fn selection(&self) -> Vec<i64> {
        let lib = &self.snap.library;
        let rows = &self.lists.order.rows;
        match self.lib.view {
            View::Genres if !self.lib.song_rows() => lib
                .songs
                .iter()
                .filter(|s| lib.genres.iter().any(|g| g.id == s.genre_id))
                .map(|s| s.object_id)
                .collect(),
            View::Books => Vec::new(),
            View::Songs | View::Recent | View::Genres => {
                rows.iter().map(|&i| lib.songs[i].object_id).collect()
            }
            View::Albums => {
                let flat = lib.albums_flat();
                rows.iter()
                    .flat_map(|&i| flat[i].track_list.iter().map(|t| t.object_id))
                    .collect()
            }
            View::Artists => {
                let names: std::collections::HashSet<_> =
                    rows.iter().map(|&j| lib.artists[j].name.as_str()).collect();
                lib.songs
                    .iter()
                    .filter(|r| names.contains(r.group_artist()))
                    .map(|r| r.object_id)
                    .collect()
            }
            View::Folders => self.folder_all(),
            View::Playlists => rows
                .iter()
                .flat_map(|&i| self.snap.playlists[i].track_list.iter())
                .map(|t| t.object_id)
                .collect(),
        }
    }
    pub(super) fn shuffled(&self) -> Vec<i64> {
        let mut ids = self.selection();
        self.q().deal_ids(&mut ids, self.source().as_ref());
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{at_address, draw, test_ui};
    use std::collections::BTreeSet;

    /// A library still being read, or one that would not open, was said to hold no music (12-25).
    #[test]
    fn only_a_library_that_was_read_is_said_to_be_empty() {
        use LoadState::*;
        assert_eq!(
            [None, Loading, Failed(-3), Ready].map(empty_words),
            [
                "Loading…",
                "Loading…",
                "The library did not load",
                "No music yet"
            ]
        );
    }

    /// Back in the Library after two likes elsewhere: the second set can land where the first was.
    #[test]
    fn the_liked_filter_follows_likes_made_on_another_screen() {
        let _turn = crate::settings::fresh();
        let mut u = test_ui();
        let blank = Arc::new(Snapshot {
            library: Arc::new(cinder_ui::Library::sample()),
            ..Snapshot::default()
        });
        let liked = |n: i64| {
            let liked = Arc::new((0..n).collect::<BTreeSet<i64>>());
            Arc::new(Snapshot {
                liked,
                ..(*blank).clone()
            })
        };
        let first = liked(1);
        let freed = Arc::as_ptr(&first.liked) as usize;
        (u.lib.liked, u.screen) = (true, Screen::Library);
        draw(&mut u, &first);
        u.screen = Screen::NowPlaying;
        draw(&mut u, &liked(2));
        drop(first);
        let s = at_address(freed, || liked(3), |s| Arc::as_ptr(&s.liked) as usize);
        u.screen = Screen::Library;
        draw(&mut u, &s);
        assert_eq!(u.lists.order.rows.len(), 3);
    }

    /// Back in Playlists after lists were changed elsewhere: rows of the old ones are past the end.
    #[test]
    fn the_playlists_view_follows_lists_changed_on_another_screen() {
        let _turn = crate::settings::fresh();
        let mut u = test_ui();
        let blank = Arc::new(Snapshot::default());
        let lists = |n: i64| {
            let row = |id: i64| cinder_ui::model::PlaylistRow {
                id: -id,
                name: format!("List {id}"),
                user: true,
                ..Default::default()
            };
            let mut all = Vec::with_capacity(8);
            all.extend((1..=n).map(row));
            Arc::new(Snapshot {
                playlists: Arc::new(all),
                ..(*blank).clone()
            })
        };
        let first = lists(8);
        let freed = first.playlists.as_ptr() as usize;
        u.set_view(View::Playlists);
        u.screen = Screen::Library;
        draw(&mut u, &first);
        u.screen = Screen::NowPlaying;
        draw(&mut u, &lists(7));
        drop(first);
        let s = at_address(freed, || lists(2), |s| s.playlists.as_ptr() as usize);
        u.screen = Screen::Library;
        draw(&mut u, &s);
        assert_eq!(u.lists.order.rows.len(), 2);
    }
}
