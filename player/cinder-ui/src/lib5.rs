//! v0.5's Library (`docs/PLAN_v0.5.md` P3), drawn from the 2026-11-24 boards
//! (`docs/design/v0.5/Library.dc.html` for Big, `ProposalHugeLibrary.dc.html` for Huge).
//!
//! What changed from v0.4's: one header with the view's name as a picker (no tab strip), one bar
//! of chips (Shuffle, Sort, Filter) instead of a chip row per tab, bigger rows, and the
//! return bar at the bottom with its own play button. The chips are two rows (owner 12-16, canvas
//! "Library header"): Sort, Filter, layout and Search share the top row, Shuffle spans the one under
//! it (in Playlists it stops short of a + that makes a new one). The orders are v0.4's own functions
//! (`song_lists::song_order`, `album_display_order`), with fewer sorts on offer.
//!
//! Every number lives in [`Geo`]; [`render`] and [`hit`] both read it, so a target cannot drift
//! from what is drawn.

use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::model::{Library, PlaylistRow};
use crate::np5::Size;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{fill_rect, fit, right, sty};
use std::collections::BTreeSet;

/// What the list shows. The header's name opens a picker of these.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View {
    #[default]
    Songs,
    Albums,
    Artists,
    Playlists,
    Folders,
}

/// How a view lays out its rows (owner 12-01, after Spotify): a list with covers, a denser list of
/// names, or a grid of covers 1 to 5 across. The app remembers one per view.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Layout {
    #[default]
    List,
    Compact,
    Grid,
}

/// Album covers, 48 px, by album id.
pub type Thumbs = std::collections::HashMap<i64, std::sync::Arc<crate::art::Image>>;

/// Where an artist's own photo sits in [`Thumbs`] and the grid: a key of its own, so no cache
/// besides these two. Always negative, which no album id is (and a hash this big is nobody's
/// song cover either). Only in memory, so `DefaultHasher` need not be stable across releases.
pub fn artist_photo_key(name: &str) -> i64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    name.hash(&mut h);
    (h.finish() | 1 << 63) as i64
}

/// The same for a picture worn as a playlist's cover: its own key space (the hash is salted with
/// what it names, so it cannot equal an artist's key short of a 64-bit collision), in the same two
/// maps, so no further cache.
pub fn playlist_picture_key(path: &str) -> i64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    ("playlist picture", path).hash(&mut h);
    (h.finish() | 1 << 63) as i64
}

/// The id an artist's cover is drawn and asked for by: the photo's key when its photo is loaded
/// (a hidden one is not), else the first album's, so the artist falls back to album art.
pub fn artist_cover_id(thumbs: &Thumbs, a: &crate::model::ArtistRow) -> i64 {
    let photo = artist_photo_key(&a.name);
    match thumbs.contains_key(&photo) {
        true => photo,
        false => a.album_ids.first().copied().unwrap_or(0),
    }
}

/// What the screen reads.
#[derive(Clone, Copy)]
pub struct Src<'a> {
    pub lib: &'a Library,
    pub thumbs: &'a Thumbs,
    pub liked: &'a BTreeSet<i64>,
    pub playlists: &'a [PlaylistRow],
    /// Grid covers, already the cell's size, by album id (the app loads what the grid shows).
    pub grid: &'a Thumbs,
    /// `joined[k]`: list row `k` is kept with row `k + 1` (`glue5`). Short or empty: none.
    pub joined: &'a [bool],
}

impl View {
    pub const ALL: [View; 5] = [
        View::Songs,
        View::Albums,
        View::Artists,
        View::Playlists,
        View::Folders,
    ];

    pub fn name(self) -> &'static str {
        crate::i18n::text(match self {
            View::Songs => "Songs",
            View::Albums => "Albums",
            View::Artists => "Artists",
            View::Playlists => "Playlists",
            View::Folders => "Folders",
        })
    }

    /// The Sort sheet's choices, the default first (board "What each view offers", owner 11-30:
    /// Spotify and Apple Music as the baseline). Where v0.4 has the order, it is v0.4's.
    pub fn sorts(self) -> &'static [(&'static str, By)] {
        use By::*;
        match self {
            View::Songs => &[
                ("Title", V4(0)),
                ("Artist", V4(1)),
                ("Album", V4(5)),
                ("Recently added", V4(4)),
                ("Recently played", Played),
                ("Most played", Plays),
                ("Year", V4(6)),
            ],
            View::Albums => &[
                ("Artist", V4(0)),
                ("Title", V4(1)),
                ("Recently added", V4(2)),
                ("Recently played", Played),
                ("Most played", Plays),
                ("Release date", V4(3)),
            ],
            View::Artists => &[
                ("Name", V4(0)),
                ("Recently added", Added),
                ("Recently played", Played),
                ("Most played", Plays),
            ],
            View::Playlists => &[
                ("Recently played", Played),
                ("Title", V4(0)),
                ("Yours first", Own),
            ],
            View::Folders => &[("Name", V4(0))],
        }
    }

    /// The sorts the sheet offers for `lib` (indices into [`View::sorts`]): the play-count ones
    /// only once the library has play counts, so no choice quietly does nothing.
    pub fn sorts_for(self, lib: &Library) -> Vec<usize> {
        (0..self.sorts().len())
            .filter(|&i| {
                !matches!(self.sorts()[i].1, By::Played | By::Plays) || !lib.stats.is_empty()
            })
            .collect()
    }

    /// Albums open as a grid three across, the rest as lists (owner 12-01).
    pub fn default_layout(self) -> Layout {
        match self {
            View::Albums => Layout::Grid,
            _ => Layout::List,
        }
    }
}

/// One way to order a view: v0.4's order function with its index, or one v0.5 adds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum By {
    V4(usize),
    /// Last played, newest first (the library's play counts).
    Played,
    /// Most plays first.
    Plays,
    /// Newest song added, newest first (Artists).
    Added,
    /// Playlists this player owns first (Playlists).
    Own,
}

/// The Sort chip's word for a sort, and its reverse where a word fits: the board's short form.
pub fn sort_word(name: &str, desc: bool) -> &'static str {
    crate::i18n::text(match name {
        "Title" | "Name" if desc => "Z–A",
        "Most played" if desc => "Least",
        "Recently added" | "Recently played" | "Year" | "Release date" if desc => "Oldest",
        "Title" | "Name" => "A–Z",
        "Artist" => "Artist",
        "Album" => "Album",
        "Recently added" => "Added",
        "Recently played" => "Played",
        "Most played" => "Most",
        "Yours first" => "Yours",
        _ => "Year",
    })
}

/// The screen's state that taps change. Lives in the app; the order is [`Order`]'s.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct State {
    pub view: View,
    /// Index into `view.sorts()`.
    pub sort: usize,
    /// The other way round (Z–A, oldest or least first).
    pub desc: bool,
    /// Filter: only Hi-Res songs (and albums and artists with one).
    pub hires: bool,
    /// Filter: only liked songs (and albums and artists with one).
    pub liked: bool,
    /// Filter: only playlists this player owns (Playlists).
    pub own: bool,
    /// Filter: only smart playlists (Playlists).
    pub smart: bool,
    /// The folder open in Folders (`Library::folders`); None at the top.
    pub folder: Option<usize>,
    /// Filter: only this genre (`genres.id`).
    pub genre: Option<i64>,
    pub scroll_px: i32,
    pub layout: Layout,
    /// Covers across in [`Layout::Grid`], 1 to 5.
    pub across: u8,
    /// How far the chips are slid up behind the header, px, never past `scroll_px` (`hide5`).
    pub up: i32,
    /// How solid the A–Z rail or scroll bar is, 0 (away) to 255 (`hide5`: only around a scroll).
    pub rail: u8,
    /// Search is installed: its button shows. The app sets it before each draw, so taps match.
    pub search: bool,
}

impl State {
    pub fn set_sort(&mut self, i: usize) {
        self.sort = i.min(self.view.sorts().len() - 1);
        self.scroll_px = 0;
    }

    /// How many filters are on: the Filter chip's word.
    pub fn filters(&self) -> usize {
        self.liked as usize
            + self.hires as usize
            + self.genre.is_some() as usize
            + self.own as usize
            + self.smart as usize
    }

    /// A new view starts at its own defaults; the app puts back the layout it remembers.
    pub fn set_view(&mut self, v: View) {
        *self = State {
            view: v,
            layout: v.default_layout(),
            across: if matches!(v, View::Songs | View::Playlists) {
                2
            } else {
                3
            },
            ..State::default()
        };
    }

    /// The layout as the settings file keeps it: `list`, `compact` or `grid1` to `grid5`.
    pub fn layout_word(&self) -> String {
        match self.layout {
            Layout::List => "list".into(),
            Layout::Compact => "compact".into(),
            Layout::Grid => format!("grid{}", self.across.clamp(1, 5)),
        }
    }

    /// Take a [`layout_word`](Self::layout_word), or v0.4's `grid` (keeps the across). Anything
    /// else leaves the layout as it is. Folders has no covers, so never a grid.
    pub fn set_layout_word(&mut self, w: &str) {
        if self.view == View::Folders && w.trim().starts_with("grid") {
            return;
        }
        match w.trim() {
            "list" => self.layout = Layout::List,
            "compact" => self.layout = Layout::Compact,
            "grid" => self.layout = Layout::Grid,
            g => {
                if let Some(n @ 1..=5) = g.strip_prefix("grid").and_then(|n| n.parse::<u8>().ok()) {
                    (self.layout, self.across) = (Layout::Grid, n);
                }
            }
        }
    }
}

/// The rows the list shows, in order: indices into `lib.songs`, `lib.albums_flat()` or
/// `lib.artists`. Built when the library, view, sort or filter change, never per frame: v0.4's
/// orders sort the whole library (4,944 songs on the reference player).
#[derive(Default)]
pub struct Order {
    key: Option<([usize; 3], [usize; 3], State)>,
    pub rows: Vec<usize>,
}

impl Order {
    pub fn update(&mut self, src: &Src, st: &State) -> &[usize] {
        let Src {
            lib,
            liked,
            playlists,
            ..
        } = *src;
        let mut k = *st;
        k.scroll_px = 0;
        // A like changes the list only while the filter is on.
        let likes = if st.liked {
            liked as *const BTreeSet<i64> as usize
        } else {
            0
        };
        let lists = playlists.as_ptr() as usize;
        let ptrs = [lib as *const Library as usize, lists, likes];
        // The counts too: a new library can land where the old one was.
        let counts = [lib.songs.len(), lib.album_count(), lib.artists.len()];
        let key = (ptrs, counts, k);
        if self.key != Some(key) {
            self.rows = build(src, st);
            self.key = Some(key);
        }
        &self.rows
    }
}

/// Sort `rows` by a key, largest first, keeping the order they came in for ties.
fn by_key_desc(rows: &mut [usize], key: impl Fn(usize) -> i64) {
    rows.sort_by_key(|&i| std::cmp::Reverse(key(i)));
}

fn build(src: &Src, st: &State) -> Vec<usize> {
    let (lib, liked) = (src.lib, src.liked);
    let by = st.view.sorts()[st.sort.min(st.view.sorts().len() - 1)].1;
    let v4 = |i| if let By::V4(i) = i { i } else { 0 };
    let keep = |s: &crate::model::SongRow| {
        (!st.hires || s.is_hires)
            && (!st.liked || liked.contains(&s.object_id))
            && st.genre.is_none_or(|g| s.genre_id == g)
    };
    let stat = |id: i64| lib.stat(id);
    let mut rows: Vec<usize> = match st.view {
        View::Songs => {
            let mut r: Vec<usize> = crate::song_lists::song_order(lib, v4(by))
                .into_iter()
                .filter(|&i| keep(&lib.songs[i]))
                .collect();
            match by {
                By::Played => by_key_desc(&mut r, |i| stat(lib.songs[i].object_id).last_played),
                By::Plays => by_key_desc(&mut r, |i| stat(lib.songs[i].object_id).plays as i64),
                _ => {}
            }
            r
        }
        View::Albums => {
            let flat = lib.albums_flat();
            let by_id: std::collections::HashMap<i64, &crate::model::SongRow> =
                lib.songs.iter().map(|s| (s.object_id, s)).collect();
            let mut r: Vec<usize> = crate::song_lists::album_display_order(lib, v4(by))
                .into_iter()
                .filter(|&i| {
                    st.filters() == 0
                        || flat[i]
                            .track_list
                            .iter()
                            .any(|t| by_id.get(&t.object_id).is_some_and(|s| keep(s)))
                })
                .collect();
            let agg = |i: usize, f: &dyn Fn(i64) -> i64| -> i64 {
                flat[i]
                    .track_list
                    .iter()
                    .map(|t| f(t.object_id))
                    .max()
                    .unwrap_or(0)
            };
            match by {
                By::Played => by_key_desc(&mut r, |i| agg(i, &|id| stat(id).last_played)),
                By::Plays => by_key_desc(&mut r, |i| {
                    flat[i]
                        .track_list
                        .iter()
                        .map(|t| stat(t.object_id).plays as i64)
                        .sum()
                }),
                _ => {}
            }
            r
        }
        View::Artists => {
            // One pass over the songs: each artist's newest add, last play and plays, and
            // whether any of their songs passes the filter.
            let mut per: std::collections::HashMap<&str, (bool, i64, i64, i64)> =
                std::collections::HashMap::new();
            for s in &lib.songs {
                let e = per.entry(s.group_artist()).or_default();
                let t = stat(s.object_id);
                *e = (
                    e.0 || keep(s),
                    e.1.max(s.added),
                    e.2.max(t.last_played),
                    e.3 + t.plays as i64,
                );
            }
            let filtered = st.filters() > 0;
            let get = |i: usize| {
                per.get(lib.artists[i].name.as_str())
                    .copied()
                    .unwrap_or_default()
            };
            let mut r: Vec<usize> = (0..lib.artists.len())
                .filter(|&i| !filtered || get(i).0)
                .collect();
            match by {
                By::Added => by_key_desc(&mut r, |i| get(i).1),
                By::Played => by_key_desc(&mut r, |i| get(i).2),
                By::Plays => by_key_desc(&mut r, |i| get(i).3),
                By::V4(_) | By::Own => {}
            }
            r
        }
        View::Folders => crate::folders5::rows(lib, st),
        View::Playlists => {
            let pl = src.playlists;
            // The "New smart playlist" row is always there.
            let shown = |p: &crate::model::PlaylistRow| {
                p.id == NEW_LIST || ((!st.own || p.user) && (!st.smart || p.smart))
            };
            let mut r: Vec<usize> = (0..pl.len()).filter(|&i| shown(&pl[i])).collect();
            let last = |i: usize| {
                let ids = pl[i].track_list.iter().map(|t| t.object_id);
                ids.map(|id| stat(id).last_played).max().unwrap_or(0)
            };
            match by {
                By::Played => by_key_desc(&mut r, last),
                By::Own => by_key_desc(&mut r, |i| pl[i].user as i64),
                _ => {}
            }
            r
        }
    };
    // Folders reverses only its subfolders: its tracks stay in play order.
    if st.desc && st.view != View::Folders {
        rows.reverse();
    }
    // "New smart playlist" stays first, whatever the order.
    if let (View::Playlists, Some(n)) =
        (st.view, src.playlists.iter().position(|p| p.id == NEW_LIST))
    {
        rows.retain(|&i| i != n);
        rows.insert(0, n);
    }
    rows
}

crate::sizes::size_table! {
    /// One size's numbers, straight off its board, and how far a theme may move each (T3).
    pub(crate) struct Geo {
        top: i32 = 0..=120,
        head_h: i32 = 44..=120,
        head_px: f32 = 16..=56,
        caret: f32 = 12..=40,
        search: f32 = 16..=48,
        chips_h: i32 = 56..=200,
        chip_h: i32 = 44..=120,
        chip_px: f32 = 12..=36,
        chip_icon: f32 = 12..=40,
        row_h: i32 = 56..=200,
        cover: i32 = 0..=160,
        gap: i32 = 0..=48,
        title_px: f32 = 14..=48,
        sub_px: f32 = 12..=40,
        /// Title and second-line baselines below the row's top.
        title_base: i32 = 0..=200,
        sub_base: i32 = 0..=200,
        ret_h: i32 = 56..=160,
        /// 0: the return bar at the foot; 1: right under each screen's header.
        ret_edge: i32 = 0..=1,
        ret_cover: i32 = 0..=140,
        ret_title_px: f32 = 12..=40,
        ret_sub_px: f32 = 12..=36,
        play: i32= 44..=140,
        /// The most a page's row grows when the page is shorter than the screen (album, artist
        /// and playlist rows; Settings rows).
        row_max: i32 = 56..=240,
    }
}

// The title shares the status bar's row (owner 12-01: use the whole screen; boards "Space"), so a
// page has one row above its content, and a second only for controls.
// Big = the stock player's letters or a little larger (owner 12-13). Stock draws a row in SST at 26 px
// and its second line at 22; SST's letters are 7 % taller than Hanken's at the same size, so that is
// 28 and 24 here. It was v0.4's 130 % (25 and 21), 6 % (capitals) to 10 % (small letters) smaller than stock.
pub(crate) const BIG: Geo = Geo {
    top: 0,
    head_h: 60,
    head_px: 32.0,
    caret: 22.0,
    search: 28.0,
    chips_h: 148,
    chip_h: 64,
    chip_px: 22.0,
    chip_icon: 22.0,
    row_h: 88,
    cover: 64,
    gap: 16,
    title_px: 28.0,
    sub_px: 24.0,
    title_base: 39,
    sub_base: 68,
    ret_h: 72,
    ret_edge: 0,
    ret_cover: 56,
    ret_title_px: 25.0,
    ret_sub_px: 21.0,
    play: 56,
    row_max: 120,
};

// Huge = about 18 % over Big, for easier reading (owner 12-13: "a step up from that").
pub(crate) const HUGE: Geo = Geo {
    top: 0,
    head_h: 68,
    head_px: 38.0,
    caret: 22.0,
    search: 28.0,
    chips_h: 164,
    chip_h: 72,
    chip_px: 26.0,
    chip_icon: 22.0,
    row_h: 104,
    cover: 76,
    gap: 16,
    title_px: 33.0,
    sub_px: 28.0,
    title_base: 46,
    sub_base: 80,
    ret_h: 84,
    ret_edge: 0,
    ret_cover: 62,
    ret_title_px: 29.0,
    ret_sub_px: 24.0,
    play: 64,
    row_max: 136,
};

/// The active theme's numbers at size `s` (Cinder's unless it sets any), moved down under the
/// status bar while Look ▸ Top bar is on.
pub(crate) fn geo(s: Size) -> &'static Geo {
    let t = &crate::look::active().sizes;
    let t = if top_bar() {
        &t.library_bar
    } else {
        &t.library
    };
    &t[usize::from(s == Size::Huge)]
}

static TOP_BAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Look ▸ Top bar: the status bar (clock, badge, Places, the Shelf, battery) above every screen
/// but the lock screen, and each page's header under it without the clock. Set by the app.
pub fn set_top_bar(on: bool) {
    TOP_BAR.store(on, std::sync::atomic::Ordering::Relaxed);
    crate::chrome::set_bare_bar(!on);
}

pub fn top_bar() -> bool {
    TOP_BAR.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) const SIDE: i32 = 24;

impl Geo {
    pub(crate) fn chips_top(&self) -> i32 {
        self.top + self.head_h
    }
    /// Where the list starts: under the chips, and under the return bar when that sits there.
    pub(crate) fn list_top(&self) -> i32 {
        self.chips_top() + self.chips_h + self.gap()
    }
    /// What the return bar takes off the top of a list.
    pub(crate) fn gap(&self) -> i32 {
        if self.ret_edge == 1 {
            self.ret_h
        } else {
            0
        }
    }
    /// Where a list ends: the foot of the screen, or the return bar's top.
    pub(crate) fn foot(&self) -> i32 {
        H as i32 - self.ret_h + self.gap()
    }
    /// The return bar's top, for a screen whose list starts at `list` (below the bar if it is up top).
    pub(crate) fn bar_y(&self, list: i32) -> i32 {
        if self.ret_edge == 1 {
            list - self.ret_h
        } else {
            H as i32 - self.ret_h + crate::hide5::bar()
        }
    }
    /// Where the rows on screen end: [`Geo::foot`], further down while the return bar is away.
    /// How far a list scrolls keeps to `foot`.
    pub(crate) fn foot_now(&self) -> i32 {
        match self.ret_edge {
            1 => self.foot(),
            _ => self.foot() + crate::hide5::bar(),
        }
    }
    pub(crate) fn text_x(&self) -> i32 {
        SIDE + self.cover + self.gap
    }
}

/// What a tap landed on. `Row` is a position in [`Order::rows`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LibHit {
    View,
    Search,
    /// The layout icon beside Search: List, Compact or Grid.
    Layout,
    Shuffle,
    /// Playlists' + at Shuffle's right end: an empty playlist, named at once.
    New,
    Sort,
    Filter,
    Row(usize),
    /// A song row's "…".
    More(usize),
    Return,
    PlayPause,
}

/// The chips' words: Shuffle, then (word, caption) for Sort and Filter.
fn chip_words(st: &State) -> [(&'static str, &'static str); 3] {
    let sorts = st.view.sorts();
    [
        (crate::i18n::text("Shuffle"), ""),
        (
            sort_word(sorts[st.sort.min(sorts.len() - 1)].0, st.desc),
            crate::i18n::text("SORT"),
        ),
        (
            crate::i18n::text(match (st.filters(), st.hires, st.liked) {
                (0, ..) => "All",
                _ if st.own && st.smart => "2 on",
                _ if st.own => "Yours",
                _ if st.smart => "Smart",
                (1, true, _) => "Hi-Res",
                (1, _, true) => "Liked",
                (1, ..) => "Genre",
                (2, ..) => "2 on",
                _ => "3 on",
            }),
            crate::i18n::text("FILTER"),
        ),
    ]
}

fn chip_styles(t: &Theme, g: &Geo) -> (text::TextStyle, text::TextStyle) {
    (
        sty(Family::Sans, Weight::SemiBold, g.chip_px, t.ink, 0.0),
        sty(Family::Mono, Weight::Regular, 14.0, t.faint, 0.1),
    )
}

/// The top row of chips: Sort, Filter, the layout square and Search (when installed) share the
/// width equally, each (x, w, what it is). Render and hit both read it.
pub(crate) fn top_cells(search: bool) -> Vec<(i32, i32, LibHit)> {
    let mut hits = vec![LibHit::Sort, LibHit::Filter, LibHit::Layout];
    if search {
        hits.push(LibHit::Search);
    }
    let n = hits.len() as i32;
    let w = (W as i32 - 2 * SIDE - (n - 1) * CHIP_GAP) / n;
    hits.into_iter()
        .enumerate()
        .map(|(i, h)| {
            let x = SIDE + i as i32 * (w + CHIP_GAP);
            // The last takes what rounding left, so the row ends at the margin.
            let w = if i as i32 == n - 1 {
                W as i32 - SIDE - x
            } else {
                w
            };
            (x, w, h)
        })
        .collect()
}

const CHIP_GAP: i32 = 8;

/// The Shuffle chip's top: the row under the others, across the whole width.
pub(crate) fn shuffle_y(g: &Geo) -> i32 {
    g.chips_top() + g.chip_h + CHIP_GAP
}

/// The second row of chips, each (x, w, what it is): Shuffle, and in Playlists a + cut from its
/// right end, right under the top row's last square. Render and hit both read it.
pub(crate) fn low_cells(st: &State) -> Vec<(i32, i32, LibHit)> {
    let end = W as i32 - SIDE;
    if st.view != View::Playlists {
        return vec![(SIDE, end - SIDE, LibHit::Shuffle)];
    }
    let (x, w, _) = top_cells(st.search).pop().unwrap();
    vec![
        (SIDE, x - CHIP_GAP - SIDE, LibHit::Shuffle),
        (x, w, LibHit::New),
    ]
}

/// What Shuffle plays from, counted on its chip: "1,519 songs". Folders mix folders and songs, so
/// they get none.
fn shuffle_count(view: View, n: usize) -> Option<String> {
    let k = n as u32;
    Some(match view {
        View::Songs => n_songs(n),
        View::Albums => crate::song_lists::n_albums(k),
        View::Artists if k == 1 => crate::ui_format!("{} artist", k),
        View::Artists => crate::ui_format!("{} artists", k),
        View::Playlists if k == 1 => crate::ui_format!("{} playlist", k),
        View::Playlists => crate::ui_format!("{} playlists", k),
        View::Folders => return None,
    })
}

/// "12 songs".
pub fn n_songs(n: usize) -> String {
    match n {
        1 => crate::i18n::text("1 song").to_string(),
        n => crate::ui_format!("{n} songs", n = crate::song_lists::group_thousands(n)),
    }
}

/// One line of the list: how many items it holds and how tall it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Line {
    pub per: usize,
    pub h: i32,
}

/// A grid's numbers for `across` (the prototype's): left edge, cover edge, gap, title and second
/// line sizes, and whether there is a second line (not at 4 and 5 across).
pub(crate) struct Cells {
    pub(crate) x0: i32,
    pub(crate) cell: i32,
    pub(crate) gap: i32,
    pub(crate) title_px: f32,
    pub(crate) sub_px: f32,
    pub(crate) sub: bool,
}

pub(crate) fn cells(size: Size, across: u8) -> Cells {
    let g = geo(size);
    let n = across.clamp(1, 5) as i32;
    let gap = match n {
        4 | 5 => 8,
        3 => 12,
        _ => 16,
    };
    let x0 = 14;
    let room = W as i32 - 2 * x0;
    let big = size == Size::Huge;
    let (title_px, sub_px) = match n {
        4 | 5 => (if big { 20.0 } else { 18.0 }, 0.0),
        3 => (if big { 24.0 } else { 21.0 }, if big { 21.0 } else { 18.0 }),
        _ => (g.title_px, g.sub_px),
    };
    Cells {
        x0,
        cell: (room - (n - 1) * gap) / n,
        gap,
        title_px,
        sub_px,
        sub: n < 4,
    }
}

/// The geometry of one line in this layout. Draw, taps, scrolling and the rail all read it.
pub fn line(size: Size, st: &State) -> Line {
    let g = geo(size);
    match st.layout {
        Layout::List => Line { per: 1, h: g.row_h },
        Layout::Compact => Line {
            per: 1,
            h: if size == Size::Huge { 72 } else { 60 },
        },
        Layout::Grid => {
            let k = cells(size, st.across);
            let text = k.title_px as i32 + 8 + if k.sub { k.sub_px as i32 + 6 } else { 0 };
            Line {
                per: st.across.clamp(1, 5) as usize,
                h: k.cell + 10 + text + 18,
            }
        }
    }
}

/// How many lines `rows` items take.
pub fn lines(size: Size, st: &State, rows: usize) -> usize {
    rows.div_ceil(line(size, st).per)
}

/// How many lines show between the chips and the return bar.
pub fn page_lines(size: Size, st: &State) -> usize {
    let g = geo(size);
    ((g.foot() - g.list_top()) / line(size, st).h).max(1) as usize
}

/// How far the list can scroll.
pub fn max_scroll(size: Size, st: &State, rows: usize) -> i32 {
    let g = geo(size);
    let l = line(size, st);
    (lines(size, st, rows) as i32 * l.h - (g.foot() - g.list_top())).max(0)
}

/// How much of the chips (with the return bar, when a theme has it up there) and of the return bar
/// at the foot hides while a list scrolls, px.
pub fn hides(size: Size) -> [i32; 2] {
    let g = geo(size);
    [
        g.chips_h + g.gap(),
        if g.ret_edge == 1 { 0 } else { g.ret_h },
    ]
}

pub fn hit(
    _f: &FontSet,
    _t: &Theme,
    size: Size,
    st: &State,
    rows: usize,
    x: i32,
    y: i32,
) -> Option<LibHit> {
    let g = geo(size);
    // The header first: what slides up goes behind it.
    if y < g.chips_top() {
        return Some(LibHit::View);
    }
    let top = g.list_top() - st.up;
    if on_bar(size, top, y) {
        return Some(return_hit(size, x));
    }
    if y >= top {
        // The app asks `rail5` before this.
        let l = line(size, st);
        let li = (y - g.list_top() + st.scroll_px) / l.h;
        let i = if st.layout == Layout::Grid {
            let k = cells(size, st.across);
            let col = (x - k.x0 + k.gap / 2).div_euclid(k.cell + k.gap);
            if !(0..l.per as i32).contains(&col) {
                return None;
            }
            li as usize * l.per + col as usize
        } else {
            li as usize
        };
        let more = match st.layout {
            _ if !matches!(st.view, View::Songs | View::Folders) => false,
            Layout::Grid => false,
            _ => crate::rows5::more_hit(size, 0, x),
        };
        let at = if more { LibHit::More } else { LibHit::Row };
        return (i < rows).then_some(at(i));
    }
    let y = y + st.up;
    let (row, cells) = if y >= shuffle_y(g) {
        (shuffle_y(g), low_cells(st))
    } else {
        (g.chips_top(), top_cells(st.search))
    };
    cells
        .into_iter()
        .find(|&(cx, w, _)| (cx..cx + w).contains(&x) && y < row + g.chip_h)
        .map(|c| c.2)
}

/// Makes the square cover just drawn at (x, y) round: the corners go back to the page colour.
/// Artists are round everywhere.
///
/// Each row is walked in from both ends to the circle and no further. Measuring every pixel of twenty
/// covers a frame made a fling through Artists stutter (50 to 100 ms a frame on the player, 12-22).
pub(crate) fn round_corners(
    c: &mut Canvas,
    under: embedded_graphics::pixelcolor::Rgb888,
    x: i32,
    y: i32,
    size: i32,
) {
    let r = size as f32 / 2.0;
    for py in 0..size {
        let dy = py as f32 + 0.5 - r;
        for px in 0..(size + 1) / 2 {
            let dx = px as f32 + 0.5 - r;
            let out = (dx * dx + dy * dy).sqrt() - r + 0.5;
            if out <= 0.0 {
                break;
            }
            let a = (out.min(1.0) * 255.0) as u8;
            c.blend(x + px, y + py, under, a);
            if size - 1 - px != px {
                c.blend(x + size - 1 - px, y + py, under, a);
            }
        }
    }
}

/// What the return bar shows: the song playing now.
pub struct Playing<'a> {
    /// The playing song's object id, when the library has it: its row is marked.
    pub id: Option<i64>,
    pub title: &'a str,
    pub artist: &'a str,
    pub art: &'a str,
    pub album: i64,
    /// The decoded cover and an id for it, when the song is not the library's: kept scaled once.
    pub cover: Option<(i64, &'a crate::art::Image)>,
    pub playing: bool,
    /// The other device has the transport (USB-DAC, the receiver): the button ends it.
    pub ends: bool,
    /// The song's elapsed time as shown ("1:47") and how far through it is, 0 to 1.
    pub elapsed: &'a str,
    pub progress: f32,
    /// Songs added to Up Next since it was last opened: a "+N" on the bar.
    pub up_new: u32,
}

/// A row's cover: the shell's 48 px thumbnail scaled once to `size` (kept by `art`), else the
/// generated gradient.
pub(crate) fn cover(
    c: &mut Canvas,
    t: &Theme,
    thumbs: &Thumbs,
    album_id: i64,
    name: &str,
    x: i32,
    y: i32,
    size: i32,
) {
    crate::art::rounded(c, (x, y, size, size), |c| match thumbs.get(&album_id) {
        Some(img) if img.w == img.h => {
            crate::art::scaled_cached(c, t, x, y, album_id, img, size, t.art_op())
        }
        _ => crate::art::block_cached(c, t, x, y, size, size, name, t.art_op()),
    })
}

/// The three bars that mark the playing row, in an 18 px box centred on (cx, cy).
pub(crate) fn playing_bars(c: &mut Canvas, t: &Theme, cx: i32, cy: i32) {
    crate::bars::draw(c, t, (cx - 9, cy - 9, 18, 18));
}

/// The id of the Playlists view's first row, which makes a new playlist (no real one has it).
pub const NEW_LIST: i64 = 0;

/// What one row or cell shows.
struct Item<'a> {
    title: &'a str,
    sub: String,
    /// A song's length, at the row's right end.
    trail: &'a str,
    album: i64,
    art: &'a str,
    /// The song playing now.
    on: bool,
    /// The "New smart playlist" row: no cover, the accent colour.
    new: bool,
    /// A folder: its icon where the cover goes.
    dir: bool,
}

impl<'a> Item<'a> {
    fn plain(title: &'a str, sub: String, album: i64, art: &'a str) -> Self {
        Item {
            title,
            sub,
            trail: "",
            album,
            art,
            on: false,
            new: false,
            dir: false,
        }
    }
}

/// The albums whose covers the grid shows now and one page further, and the cell's edge; None
/// when the list is not a grid. The app asks for these at the cell's size.
pub fn grid_wants(src: &Src, rows: &[usize], st: &State, size: Size) -> Option<(Vec<i64>, i32)> {
    if st.layout != Layout::Grid {
        return None;
    }
    let l = line(size, st);
    let first = ((st.scroll_px - st.up) / l.h).max(0) as usize * l.per;
    let n = (2 * page_lines(size, st) + 2) * l.per;
    let lib = src.lib;
    let flat = (st.view == View::Albums).then(|| lib.albums_flat());
    let albums = rows
        .iter()
        .skip(first)
        .take(n)
        .map(|&i| match st.view {
            View::Songs => lib.songs[i].album_id,
            View::Albums => flat.as_ref().unwrap()[i].album_id,
            View::Artists => artist_cover_id(src.thumbs, &lib.artists[i]),
            View::Playlists => src.playlists[i].cover_album_id,
            View::Folders => 0,
        })
        .collect();
    Some((albums, cells(size, st.across).cell))
}

/// A grid cell's cover: the app's cover at the cell's size; while it loads, the 48 px one scaled
/// (small cells, kept by `art`) or a plain square (big ones: scaling per frame costs too much); an
/// album with no picture gets its generated gradient.
fn grid_cover(c: &mut Canvas, t: &Theme, src: &Src, it: &Item, x: i32, y: i32, edge: i32) {
    let sized = |img: &crate::art::Image| img.w == edge as usize && img.h == edge as usize;
    match src.grid.get(&it.album) {
        Some(img) if sized(img) => crate::art::rounded(c, (x, y, edge, edge), |c| {
            crate::art::draw_image(c, t, x, y, img, t.art_op())
        }),
        _ if edge <= crate::art::CACHE_MAX_EDGE || !src.thumbs.contains_key(&it.album) => {
            cover(c, t, src.thumbs, it.album, it.art, x, y, edge)
        }
        _ => crate::art::rounded(c, (x, y, edge, edge), |c| {
            fill_rect(c, x, y, edge, edge, t.panel)
        }),
    }
}

/// The albums (or songs, artists, playlists) as covers `st.across` wide, the name under each.
#[allow(clippy::too_many_arguments)]
fn grid<'a>(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    src: &Src,
    rows: &[usize],
    st: &State,
    size: Size,
    first: usize,
    item: &dyn Fn(usize) -> Item<'a>,
) {
    let g = geo(size);
    let (lt, rt) = (g.list_top(), g.foot_now());
    let l = line(size, st);
    let k = cells(size, st.across);
    for (n, &i) in rows.iter().enumerate().skip(first) {
        let y = lt + (n / l.per) as i32 * l.h - st.scroll_px + 10;
        if y >= rt {
            break;
        }
        let x = k.x0 + (n % l.per) as i32 * (k.cell + k.gap);
        let it = item(i);
        grid_cover(c, t, src, &it, x, y, k.cell);
        if st.view == View::Artists {
            round_corners(c, t.bg, x, y, k.cell);
        }
        let ink = if it.on { t.acc } else { t.ink };
        let tst = sty(
            Family::Sans,
            crate::look::row_weight(),
            k.title_px,
            ink,
            0.0,
        );
        let tb = y + k.cell + 8 + k.title_px as i32;
        let w = k.cell as f32;
        text::draw(c, f, x as f32, tb as f32, &fit(f, it.title, &tst, w), &tst);
        if k.sub {
            let sst = sty(Family::Sans, Weight::Regular, k.sub_px, t.dim, 0.0);
            let sb = tb + 6 + k.sub_px as i32;
            text::draw(c, f, x as f32, sb as f32, &fit(f, &it.sub, &sst, w), &sst);
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// Row `k`'s piece of a Keep with next bracket, in the left margin.
fn join_mark(c: &mut Canvas, t: &Theme, joined: &[bool], k: usize, y: i32, h: i32) {
    let at = |k: Option<usize>| k.and_then(|k| joined.get(k)) == Some(&true);
    crate::glue5::bracket(c, t, SIDE - 14, y, h, at(k.checked_sub(1)), at(Some(k)));
}

pub fn render(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    src: &Src,
    rows: &[usize],
    st: &State,
    size: Size,
    now: &Playing,
) {
    let g = geo(size);
    let lib = src.lib;
    crate::look::clear_page(c, t, g.top, H as i32 - g.top);

    // The list first, so the header and the bars cover a row scrolled under them.
    let (lt, rt) = (g.list_top(), g.foot_now());
    let l = line(size, st);
    let first = ((st.scroll_px - st.up) / l.h).max(0) as usize * l.per;
    let flat = (st.view == View::Albums).then(|| lib.albums_flat());
    // The song a row stands for: every Songs row, and a Folders row that is a track.
    let song = |i: usize| match st.view {
        View::Songs => Some(&lib.songs[i]),
        View::Folders => crate::folders5::song(lib, st, i),
        _ => None,
    };
    let item = |i: usize| -> Item {
        match st.view {
            // A Folders row that is no track is a subfolder.
            View::Songs | View::Folders => match song(i) {
                Some(s) => Item {
                    title: &s.title,
                    sub: s.artist.clone(),
                    trail: &s.dur,
                    album: s.album_id,
                    art: &s.art,
                    on: now.id == Some(s.object_id),
                    ..Item::plain("", String::new(), 0, "")
                },
                None => {
                    let d = &lib.folders[i];
                    Item {
                        dir: true,
                        ..Item::plain(crate::folders5::label(d), n_songs(d.total as usize), 0, "")
                    }
                }
            },
            View::Albums => {
                let a = flat.as_ref().unwrap()[i];
                let sub = match a.year.trim() {
                    "" | "0" => a.artist.clone(),
                    y => format!("{} · {y}", a.artist),
                };
                Item::plain(&a.name, sub, a.album_id, &a.art)
            }
            View::Artists => {
                let a = &lib.artists[i];
                let id = artist_cover_id(src.thumbs, a);
                let art = a.arts.first().map_or("", |s| s);
                Item::plain(&a.name, crate::song_lists::n_albums(a.albums), id, art)
            }
            View::Playlists => {
                let p = &src.playlists[i];
                let text = crate::i18n::text;
                let (name, sub) = match p.id {
                    NEW_LIST => (
                        text("New smart playlist"),
                        text("Fills itself from rules").into(),
                    ),
                    _ if p.smart => (&*p.name, p.rules.clone()),
                    _ => (&*p.name, n_songs(p.tracks as usize)),
                };
                Item {
                    new: p.id == NEW_LIST,
                    ..Item::plain(name, sub, p.cover_album_id, &p.art)
                }
            }
        }
    };
    if st.layout == Layout::Grid {
        grid(c, t, f, src, rows, st, size, first, &item);
    } else {
        let compact = st.layout == Layout::Compact;
        let tx = if compact { SIDE } else { g.text_x() };
        let sub_st = sty(Family::Sans, Weight::Regular, g.sub_px, t.dim, 0.0);
        let dur_st = sty(Family::Mono, Weight::Regular, 16.0, t.faint, 0.06);
        for (k, &i) in rows.iter().enumerate().skip(first) {
            let y = lt + k as i32 * l.h - st.scroll_px;
            if y >= rt {
                break;
            }
            if let (Some(s), false) = (song(i), compact) {
                let sec = crate::rows5::second(size, &s.artist, &s.art, s.year);
                let r = crate::rows5::Row {
                    y,
                    h: l.h,
                    x: (SIDE, 0),
                    title: &s.title,
                    second: sec.as_deref(),
                    time: &s.dur,
                    album: s.album_id,
                    art: &s.art,
                    num: None,
                    end: crate::rows5::End::Dots,
                    on: now.id == Some(s.object_id),
                    past: false,
                    bars: true,
                    gap: 14,
                };
                crate::rows5::song_row_liked(
                    c,
                    t,
                    f,
                    src.thumbs,
                    size,
                    &r,
                    src.liked.contains(&s.object_id),
                );
                join_mark(c, t, src.joined, k, y, l.h);
                continue;
            }
            let mut it = item(i);
            let songs = song(i).is_some();
            // Compact songs take the row slots but the cover (compact has none by design).
            let rs = (compact && songs).then(|| crate::rows5::compact(size, 0));
            let mark = it.on.then(|| {
                rs.as_ref()
                    .map_or(crate::rows5::Mark::Bars, |r| r.0.playing)
            });
            crate::parts5::row_back(c, t, y, l.h, mark == Some(crate::rows5::Mark::Bars));
            if mark == Some(crate::rows5::Mark::Bar) {
                fill_rect(c, 0, y, 4, l.h, t.acc);
            }
            if !compact && !it.new {
                let cy = y + (l.h - g.cover) / 2;
                if it.dir {
                    let (mx, my) = (SIDE + g.cover / 2, cy + g.cover / 2);
                    icons::folder(c, mx as f32, my as f32, g.cover as f32 * 0.6, t.acc);
                } else {
                    cover(c, t, src.thumbs, it.album, it.art, SIDE, cy, g.cover);
                }
                if st.view == View::Artists {
                    round_corners(c, crate::parts5::row_ground(t), SIDE, cy, g.cover);
                }
            }
            let mut bx = W as i32 - SIDE;
            let (mut tx, cy) = (if it.new { SIDE } else { tx }, y + l.h / 2);
            if let Some((s, ly)) = &rs {
                (tx, bx) = (ly.text, ly.end);
                if let Some(m) = ly.more {
                    crate::page5::dots(c, m + crate::rows5::MORE_W / 2, cy, t.dim);
                }
                if !s.time {
                    it.trail = "";
                }
                let s = song(i).unwrap();
                it.sub = crate::rows5::second(size, &s.artist, &s.art, s.year).unwrap_or_default();
            } else if songs {
                bx = W as i32 - crate::page5::MORE_W;
                crate::page5::dots(c, bx + crate::page5::MORE_W / 2, cy, t.dim);
            }
            let mut w = (bx - tx) as f32;
            if mark == Some(crate::rows5::Mark::Bars) {
                playing_bars(c, t, bx - 9, cy);
                w -= 18.0 + 14.0;
            } else if !it.trail.is_empty() {
                right(c, f, bx as f32, (cy + 5) as f32, it.trail, &dur_st);
                w -= text::measure(f, it.trail, &dur_st) + 14.0;
            }
            let ink = if it.on || it.new { t.acc } else { t.ink };
            let face = crate::parts5::row_family();
            let tst = sty(face, crate::look::row_weight(), g.title_px, ink, 0.0);
            if compact {
                // One line: the name, then the second line's words after a dot, dimmer.
                let base = (cy as f32 + g.title_px * 0.35).round();
                let name = fit(f, it.title, &tst, w);
                text::draw(c, f, tx as f32, base, &name, &tst);
                let used = text::measure(f, &name, &tst);
                let rest = w - used - 12.0;
                if !it.sub.is_empty() && rest > 40.0 && name == it.title {
                    let more = format!("·  {}", it.sub);
                    let sx = tx as f32 + used + 12.0;
                    text::draw(c, f, sx, base, &fit(f, &more, &sub_st, rest), &sub_st);
                }
            } else {
                let tb = (y + g.title_base) as f32;
                text::draw(c, f, tx as f32, tb, &fit(f, it.title, &tst, w), &tst);
                let sb = (y + g.sub_base) as f32;
                text::draw(c, f, tx as f32, sb, &fit(f, &it.sub, &sub_st, w), &sub_st);
            }
            crate::parts5::row_rule(c, t, 0, y + l.h - 1, W as i32);
            if songs {
                join_mark(c, t, src.joined, k, y, l.h);
            }
        }
    }
    if rows.is_empty() {
        crate::widgets::center(
            c,
            f,
            240.0,
            (lt + 80) as f32,
            crate::i18n::text(if st.filters() > 0 {
                "Nothing matches the filter"
            } else if st.view == View::Playlists {
                "No playlists yet"
            } else {
                "No music yet"
            }),
            &sty(Family::Sans, Weight::Regular, g.sub_px + 2.0, t.dim, 0.0),
        );
        if lib.only_books() {
            crate::widgets::center(
                c,
                f,
                240.0,
                (lt + 80) as f32 + (g.sub_px + 2.0) * 1.6,
                crate::i18n::text("Your audiobooks are in Places"),
                &sty(Family::Sans, Weight::Regular, g.sub_px + 2.0, t.ink, 0.0),
            );
        }
    }

    // The chips: Sort, Filter, layout and Search outlined, Shuffle filled under them.
    let top = lt - st.up;
    crate::look::clear_page(c, t, g.chips_top(), top - g.chips_top());
    let (word, cap) = chip_styles(t, g);
    let cy = g.chips_top() - st.up;
    let words = chip_words(st);
    // The top row: Sort and Filter as a word over its caption, then the layout and Search squares.
    for (x, w, what) in top_cells(st.search) {
        let ink = crate::parts5::chip(c, t, x, cy, w, g.chip_h, crate::parts5::Chip::Off);
        let (mx, my) = (x + w / 2, cy + g.chip_h / 2);
        match what {
            LibHit::Sort | LibHit::Filter => {
                let (wd, cp) = words[1 + (what == LibHit::Filter) as usize];
                let on = what == LibHit::Filter && st.filters() > 0;
                let word = text::TextStyle {
                    color: if on { t.acc } else { ink },
                    ..word
                };
                let base = my as f32 + g.chip_px * 0.2;
                let wx = mx as f32 - text::measure(f, wd, &word) / 2.0;
                text::draw(c, f, wx, base, wd, &word);
                let cx = mx as f32 - text::measure(f, cp, &cap) / 2.0;
                text::draw(c, f, cx, base + g.chip_px * 0.75, cp, &cap);
            }
            LibHit::Layout => layout_icon(c, t, st.layout, mx, my),
            _ => icons::search(c, mx as f32, my as f32, g.search, t.dim),
        }
    }
    // Under it, Shuffle, with how much it plays from, and Playlists' +.
    let sy = shuffle_y(g) - st.up;
    let my = (sy + g.chip_h / 2) as f32;
    let low = low_cells(st);
    let (sx, sw, _) = low[0];
    if let Some(&(x, w, _)) = low.get(1) {
        crate::parts5::chip(c, t, x, sy, w, g.chip_h, crate::parts5::Chip::Off);
        icons::plus(c, (x + w / 2) as f32, my, g.search, t.acc);
    }
    let ink = crate::parts5::chip(c, t, sx, sy, sw, g.chip_h, crate::parts5::Chip::On);
    icons::shuffle(
        c,
        (SIDE + 20) as f32 + g.chip_icon / 2.0,
        my,
        g.chip_icon,
        ink,
    );
    let base = my + g.chip_px * 0.35;
    let bold = sty(Family::Sans, Weight::Bold, g.chip_px, ink, 0.0);
    let word_x = (SIDE + 20) as f32 + g.chip_icon + 10.0;
    text::draw(c, f, word_x, base, words[0].0, &bold);
    // "New smart playlist" is a row, not a playlist.
    let new = st.view == View::Playlists && rows.iter().any(|&i| src.playlists[i].id == NEW_LIST);
    let count = rows.len() - new as usize;
    if let Some(mut n) = shuffle_count(st.view, count) {
        let small = sty(Family::Mono, Weight::Regular, g.chip_px * 0.75, ink, 0.0);
        let at = |n: &str| (sx + sw - 20) as f32 - text::measure(f, n, &small);
        // Beside the + the words can be too wide at Huge: the number alone, then.
        if at(&n) < word_x + text::measure(f, words[0].0, &bold) + 10.0 {
            n = crate::song_lists::group_thousands(count);
        }
        let nx = at(&n);
        text::draw(c, f, nx, base, &n, &small);
    }

    if st.rail > 0 {
        let rail = crate::rail5::for_list(src, rows, st, size);
        crate::rail5::draw_faded(
            c,
            t,
            f,
            &rail,
            crate::rail5::area(size),
            st.scroll_px,
            st.rail,
        );
    }

    crate::parts5::return_bar(c, t, f, src.thumbs, size, top, now);

    // The header last, over the chips on their way up: the view's name with its caret (the picker).
    crate::look::clear_page(c, t, g.top, g.head_h);
    if let Some(name) = crate::folders5::title(lib, st).filter(|_| st.view == View::Folders) {
        // Inside a folder the header names it and Back goes up.
        header(c, t, f, size, name);
    } else {
        let end = title(c, t, f, size, st.view.name(), SIDE, g.caret as i32 + 10);
        let mid = (g.top + g.head_h / 2) as f32;
        icons::chevron_down(c, end + 10.0 + g.caret / 2.0, mid, g.caret, t.acc);
    }
    let rule = (top - g.gap()).max(g.chips_top()) - 1;
    fill_rect(c, 0, rule, W as i32, 1, t.line);
}

/// The layout square's picture: four squares for a grid, four lines for Compact, covers with lines
/// for List (the prototype's).
fn layout_icon(c: &mut Canvas, t: &Theme, l: Layout, cx: i32, cy: i32) {
    let col = t.dim;
    let (x, y) = (cx - 11, cy - 11);
    match l {
        Layout::Grid => {
            for (dx, dy) in [(0, 0), (12, 0), (0, 12), (12, 12)] {
                crate::widgets::stroke_rect(c, x + dx, y + dy, 10, 10, col, 2);
            }
        }
        Layout::Compact => {
            for dy in [1, 7, 13, 19] {
                fill_rect(c, x, y + dy, 22, 2, col);
            }
        }
        Layout::List => {
            for dy in [1, 13] {
                crate::widgets::stroke_rect(c, x, y + dy, 8, 8, col, 2);
                fill_rect(c, x + 12, y + dy + 3, 10, 2, col);
            }
        }
    }
}

/// The room the link icon, clock and battery keep at the header's right end (none under the top bar).
pub fn clock_w(size: Size) -> i32 {
    if top_bar() {
        return 16;
    }
    let link = crate::chrome::link_w();
    match size {
        Size::Big => 140 + link,
        Size::Huge => 156 + link,
    }
}

/// Clear space between a header's title and the clock.
const TITLE_GAP: i32 = 12;

/// A header's title from `x`, `room` px kept after it. Returns where it ends. A long one steps down
/// in size before it loses its end.
pub fn title(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    words: &str,
    x: i32,
    room: i32,
) -> f32 {
    let g = geo(size);
    let w = (W as i32 - clock_w(size) - TITLE_GAP - x - room) as f32;
    let look = crate::look::active();
    let upper =
        look.title_case == crate::look::CaseV::Upper || look.header == crate::look::HeaderV::Caps;
    let words = &*if upper {
        words.to_uppercase()
    } else {
        words.to_string()
    };
    let mut st = sty(
        Family::Sans,
        crate::look::title_weight(),
        g.head_px,
        t.ink,
        0.0,
    );
    while st.size > g.head_px * 0.7 && text::measure(f, words, &st) > w {
        st.size -= 1.0;
    }
    let base = ((g.top + g.head_h / 2) as f32 + st.size * 0.36).round();
    let words = fit(f, words, &st, w);
    // `header = center` is for a page's header; the caret header keeps its place.
    let x = match look.header == crate::look::HeaderV::Center && x == BACK_W {
        true => centred(text::measure(f, &words, &st), x as f32, w),
        false => x as f32,
    };
    text::draw(c, f, x, base, &words, &st)
}

/// Where words `wide` px long start: about the screen's middle, or as near to it as they get
/// inside the `room` px from `left`.
fn centred(wide: f32, left: f32, room: f32) -> f32 {
    ((W as f32 - wide) / 2.0).min(left + room - wide).max(left)
}

/// A page's header: the way back, and its name.
pub fn header(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, words: &str) {
    let g = geo(size);
    crate::look::clear_page(c, t, g.top, g.head_h);
    icons::back(c, 32.0, (g.top + g.head_h / 2) as f32, 26.0, t.ink);
    title(c, t, f, size, words, BACK_W, 0);
}

/// Where a page's content starts.
pub fn page_top(size: Size) -> i32 {
    geo(size).top + geo(size).head_h
}

/// The way back, at the header's left.
pub const BACK_W: i32 = 60;

/// What the status bar says, at the right end of a header.
pub struct Status<'a> {
    pub clock: &'a str,
    pub battery: u8,
    /// The busy ring's phase.
    pub busy: Option<f32>,
}

/// The "audio stopped" banner's type, and the width its words have.
pub(crate) fn ipc_dead_st(t: &Theme) -> crate::text::TextStyle {
    sty(Family::Sans, Weight::Bold, 16.0, t.acc_ink, 0.0)
}
pub(crate) fn ipc_dead_room(size: Size) -> f32 {
    (W as i32 - clock_w(size) - BACK_W - 16) as f32
}

pub fn status(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, s: &Status) {
    let g = geo(size);
    let mid = g.top + g.head_h / 2;
    // The sound service is gone: that outranks a title (`chrome::status_bar` says the same).
    if crate::chrome::ipc_dead() {
        let st = ipc_dead_st(t);
        let x = BACK_W;
        let w = W as i32 - clock_w(size) - x;
        fill_rect(c, x, mid - 18, w, 36, t.acc);
        let words = fit(f, crate::chrome::ipc_dead_text(), &st, ipc_dead_room(size));
        text::draw(c, f, (x + 8) as f32, (mid + 6) as f32, &words, &st);
    }
    // The clock and the battery stand on Now Playing's line, not the title's: going from one screen
    // to the other must not move them (owner, 12-22).
    let mid = g.top + crate::chrome::BAR5_H / 2;
    let px = crate::chrome::bar_px(size == Size::Huge);
    let base = crate::chrome::bar_base(mid, px);
    // The number alone, dim like the clock, at the right margin (no battery icon).
    let st = sty(Family::Mono, Weight::Regular, px, t.dim, 0.0);
    let xr = (W as i32 - 16) as f32;
    right(c, f, xr, base, &s.battery.to_string(), &st);
    let num = text::measure(f, &s.battery.to_string(), &st);
    crate::chrome::bolt(c, t, xr - num, base, px);
    let x = xr - text::measure(f, "100", &st) - 14.0 - crate::chrome::bolt_w(px);
    right(c, f, x, base, s.clock, &st);
    let x = x as i32 - text::measure(f, s.clock, &st) as i32 - 14;
    crate::chrome::link(c, t, x, mid, s.busy);
}

/// The clock, where a tap goes to Now Playing.
pub fn clock_hit(size: Size, x: i32, y: i32) -> bool {
    !top_bar() && y < page_top(size) && x >= W as i32 - clock_w(size)
}

/// Where a list ends: the foot of the screen, or the return bar's top when the bar is at the foot.
pub fn ret_top(size: Size) -> i32 {
    geo(size).foot()
}

/// The return bar's height, wherever it sits.
pub fn ret_h(size: Size) -> i32 {
    geo(size).ret_h
}

/// Whether a tap at `y` is on the return bar, for a screen whose list starts at `list`; then
/// [`return_hit`] says where.
pub fn on_bar(size: Size, list: i32, y: i32) -> bool {
    let g = geo(size);
    (g.bar_y(list)..g.bar_y(list) + g.ret_h).contains(&y)
}

/// A tap on the return bar: Play where the theme put it, else the bar's own, which opens Now Playing.
pub fn return_hit(size: Size, x: i32) -> LibHit {
    if crate::parts5::ret::play_hit(size, x) {
        LibHit::PlayPause
    } else {
        LibHit::Return
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(lib: &Library) -> Src<'_> {
        static NONE: BTreeSet<i64> = BTreeSet::new();
        static BARE: std::sync::OnceLock<Thumbs> = std::sync::OnceLock::new();
        Src {
            lib,
            thumbs: BARE.get_or_init(Default::default),
            liked: &NONE,
            playlists: &lib.playlists,
            grid: BARE.get_or_init(Default::default),
            joined: &[],
        }
    }

    fn lib() -> Library {
        let mut l = Library::sample();
        l.prepare_order();
        l
    }

    /// "Similar songs" at Huge was centred over the clock.
    #[test]
    fn a_centred_title_stops_before_the_clock() {
        let (left, room) = (60.0, 250.0); // up to 310
        assert_eq!(centred(100.0, left, room), 190.0, "short: the middle");
        assert_eq!(centred(230.0, left, room), 80.0, "long: ends at 310");
        assert_eq!(centred(250.0, left, room), 60.0, "full: starts after Back");
    }

    /// Every tap lands on what the screen drew there, at both sizes and in every view.
    #[test]
    fn taps_land_on_what_is_drawn() {
        let _scale = crate::text::scale_guard();
        let (f, t, l) = (FontSet::load(), Theme::day(), lib());
        for size in [Size::Big, Size::Huge] {
            let g = geo(size);
            for v in View::ALL {
                let mut st = State::default();
                st.set_view(v);
                st.layout = Layout::List; // the grid has its own test
                                          // The sample's top level has two folders: open one, whose rows are tracks.
                st.folder = (v == View::Folders).then_some(1);
                let mut o = Order::default();
                let n = o.update(&src(&l), &st).len();
                assert!(n > 2, "{v:?} has rows");
                let at = |x, y| hit(&f, &t, size, &st, n, x, y);
                assert_eq!(at(40, g.top + 10), Some(LibHit::View));
                assert!(!clock_hit(size, 300, 20) && clock_hit(size, 400, 20));
                // Both rows of chips, with and without Search installed.
                for search in [false, true] {
                    st.search = search;
                    let at = |x, y| hit(&f, &t, size, &st, n, x, y);
                    let cells = top_cells(search);
                    assert_eq!(cells.len(), 3 + search as usize);
                    for &(x, w, what) in &cells {
                        assert_eq!(at(x + w / 2, g.chips_top() + 10), Some(what), "{v:?}");
                    }
                    let (x, w, _) = *cells.last().unwrap();
                    assert_eq!(x + w, W as i32 - SIDE, "the top row fills the width");
                    for x in [SIDE + 1, 240] {
                        assert_eq!(at(x, shuffle_y(g) + 10), Some(LibHit::Shuffle));
                    }
                    // Under the last square: the + in Playlists, Shuffle everywhere else.
                    let end = [LibHit::Shuffle, LibHit::New][(v == View::Playlists) as usize];
                    for x in [x + 1, W as i32 - SIDE - 1] {
                        assert_eq!(at(x, shuffle_y(g) + 10), Some(end), "{v:?}");
                    }
                    assert!(shuffle_y(g) + g.chip_h <= g.chips_top() + g.chips_h);
                }
                st.search = false;
                let at = |x, y| hit(&f, &t, size, &st, n, x, y);
                assert_eq!(at(240, g.list_top() + 1), Some(LibHit::Row(0)));
                assert_eq!(at(240, g.list_top() + g.row_h), Some(LibHit::Row(1)));
                let more = [LibHit::Row(0), LibHit::More(0)]
                    [matches!(v, View::Songs | View::Folders) as usize];
                assert_eq!(at(440, g.list_top() + 1), Some(more));
                assert_eq!(at(100, H as i32 - 2), Some(LibHit::Return));
                assert_eq!(at(470, H as i32 - 2), Some(LibHit::PlayPause));
                st.scroll_px = g.row_h;
                assert_eq!(
                    hit(&f, &t, size, &st, n, 240, g.list_top() + 1),
                    Some(LibHit::Row(1)),
                    "scrolled one row"
                );
            }
        }
    }

    /// Shuffle counts what it plays from, in each view's own word; Folders mix folders and songs.
    #[test]
    fn shuffle_counts_its_view() {
        assert_eq!(
            shuffle_count(View::Songs, 1519).as_deref(),
            Some("1,519 songs")
        );
        assert_eq!(shuffle_count(View::Albums, 1).as_deref(), Some("1 album"));
        assert_eq!(
            shuffle_count(View::Artists, 2).as_deref(),
            Some("2 artists")
        );
        assert_eq!(
            shuffle_count(View::Playlists, 1).as_deref(),
            Some("1 playlist")
        );
        assert_eq!(shuffle_count(View::Folders, 9), None);
    }

    /// The settings words go round; junk and out-of-range across leave the layout alone; v0.4's
    /// `grid` keeps the view's across.
    #[test]
    fn layout_words_round_trip() {
        let mut st = State::default();
        st.set_view(View::Artists);
        for w in ["list", "compact", "grid1", "grid5", "grid3"] {
            st.set_layout_word(w);
            assert_eq!(st.layout_word(), w);
        }
        for junk in ["grid0", "grid6", "grid", "tiles", ""] {
            let was = st;
            st.set_layout_word(junk);
            if junk == "grid" {
                assert_eq!((st.layout, st.across), (Layout::Grid, 3));
            } else {
                assert_eq!(st, was, "{junk:?}");
            }
        }
    }

    /// A grid tap lands on the cell under it, at every across; the gap between lines and the
    /// layout square beside Search answer too.
    #[test]
    fn grid_taps_land_on_cells() {
        let (f, t) = (FontSet::load(), Theme::day());
        for size in [Size::Big, Size::Huge] {
            let g = geo(size);
            for across in 1..=5u8 {
                let mut st = State::default();
                st.set_view(View::Albums);
                assert_eq!(st.layout, Layout::Grid);
                st.across = across;
                let k = cells(size, across);
                let l = line(size, &st);
                // Half a line scrolled, so the second line is on screen even one across.
                st.scroll_px = l.h / 2;
                let at = |x, y| hit(&f, &t, size, &st, 100, x, y);
                for col in 0..across as i32 {
                    let x = k.x0 + col * (k.cell + k.gap) + k.cell / 2;
                    let row1 = g.list_top() + l.h - st.scroll_px + 4;
                    assert_eq!(at(x, row1), Some(LibHit::Row(l.per + col as usize)));
                }
                assert!(
                    k.x0 + across as i32 * k.cell + (across as i32 - 1) * k.gap <= W as i32 - 14
                );
                let (x, _, what) = top_cells(false)[2];
                assert_eq!(
                    (at(x + 4, g.chips_top() + 10), what),
                    (Some(what), LibHit::Layout)
                );
            }
        }
    }

    /// Three across is the Library's usual grid: its covers must fit the cache, or each one is a
    /// plain square until its own picture is in.
    #[test]
    fn three_across_fits_the_cover_cache() {
        for size in [Size::Big, Size::Huge] {
            assert!(cells(size, 3).cell <= crate::art::CACHE_MAX_EDGE);
        }
    }

    /// The sorts are v0.4's orders; the filter keeps Hi-Res only; the order is rebuilt only when
    /// something it depends on changes.
    #[test]
    fn the_order_follows_sort_and_filter() {
        let l = lib();
        let mut st = State::default();
        let mut o = Order::default();
        let az = o.update(&src(&l), &st).to_vec();
        assert_eq!(az, crate::song_lists::song_order(&l, 0));
        st.set_sort(1);
        assert_eq!(
            o.update(&src(&l), &st),
            crate::song_lists::song_order(&l, 1).as_slice()
        );
        st.desc = true;
        let mut rev = crate::song_lists::song_order(&l, 1);
        rev.reverse();
        assert_eq!(
            o.update(&src(&l), &st),
            rev.as_slice(),
            "Z–A is the same order reversed"
        );
        st.desc = false;
        st.hires = true;
        let hi = o.update(&src(&l), &st).to_vec();
        assert!(hi.iter().all(|&i| l.songs[i].is_hires));
        assert!(hi.len() < az.len());
        st.set_view(View::Albums);
        assert_eq!(
            o.update(&src(&l), &st),
            crate::song_lists::album_display_order(&l, 0).as_slice()
        );
        // A genre keeps only its songs, and the albums and artists that have one.
        let g = l.songs[0].genre_id;
        st.set_view(View::Songs);
        st.genre = Some(g);
        assert!(o
            .update(&src(&l), &st)
            .iter()
            .all(|&i| l.songs[i].genre_id == g));
        st.view = View::Artists;
        let names: Vec<_> = o
            .update(&src(&l), &st)
            .iter()
            .map(|&i| l.artists[i].name.clone())
            .collect();
        assert!(names
            .iter()
            .all(|n| l.songs.iter().any(|s| &s.artist == n && s.genre_id == g)));
        // Liked keeps what is liked, and the albums and artists with one.
        let one = l.songs[0].clone();
        let mut st = State {
            liked: true,
            ..State::default()
        };
        let set = BTreeSet::from([one.object_id]);
        let n = |st: &State| {
            let s = Src {
                liked: &set,
                ..src(&l)
            };
            Order::default().update(&s, st).to_vec()
        };
        assert_eq!(n(&st), [0]);
        st.view = View::Artists;
        let got = n(&st);
        assert_eq!(got.len(), 1);
        assert_eq!(l.artists[got[0]].name, one.group_artist());
        // Play-count sorts are offered only once there are play counts.
        let mut l2 = lib();
        l2.stats.clear();
        assert!(View::Songs
            .sorts_for(&l2)
            .iter()
            .all(|&i| !matches!(View::Songs.sorts()[i].1, By::Played | By::Plays)));
    }

    #[test]
    fn scroll_stops_at_the_last_row() {
        let g = geo(Size::Big);
        assert_eq!(max_scroll(Size::Big, &State::default(), 3), 0);
        let room = g.foot() - g.list_top();
        assert_eq!(
            max_scroll(Size::Big, &State::default(), 100),
            100 * g.row_h - room
        );
    }
}
