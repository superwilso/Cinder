//! v0.5's Library (`docs/PLAN_v0.5.md` P3), drawn from the 2026-11-24 boards
//! (`docs/design/v0.5/Library.dc.html` for Big, `ProposalHugeLibrary.dc.html` for Huge).
//!
//! What changed from v0.4's: one header with the view's name as a picker (no tab strip), one bar
//! of three chips (Shuffle, Sort, Filter) instead of a chip row per tab, bigger rows, and the
//! return bar at the bottom with its own play button. The orders are v0.4's own functions
//! (`library::song_order`, `album_display_order`), with fewer sorts on offer.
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
}

/// Album covers, 48 px, by album id.
pub type Thumbs = std::collections::HashMap<i64, std::sync::Arc<crate::art::Image>>;

/// What the screen reads.
#[derive(Clone, Copy)]
pub struct Src<'a> {
    pub lib: &'a Library,
    pub thumbs: &'a Thumbs,
    pub liked: &'a BTreeSet<i64>,
    pub playlists: &'a [PlaylistRow],
    /// Search is installed: its button shows.
    pub search: bool,
}

impl View {
    pub const ALL: [View; 4] = [View::Songs, View::Albums, View::Artists, View::Playlists];

    pub fn name(self) -> &'static str {
        crate::i18n::text(match self {
            View::Songs => "Songs",
            View::Albums => "Albums",
            View::Artists => "Artists",
            View::Playlists => "Playlists",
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

    /// Shuffle, Sort and Filter, in every view.
    fn chips(self) -> usize {
        3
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
    /// Filter: only this genre (`genres.id`).
    pub genre: Option<i64>,
    pub scroll_px: i32,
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
    }

    pub fn set_view(&mut self, v: View) {
        *self = State {
            view: v,
            ..State::default()
        };
    }
}

/// The rows the list shows, in order: indices into `lib.songs`, `lib.albums_flat()` or
/// `lib.artists`. Built when the library, view, sort or filter change, never per frame: v0.4's
/// orders sort the whole library (4,944 songs on the reference player).
#[derive(Default)]
pub struct Order {
    key: Option<([usize; 3], usize, State)>,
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
        let key = (ptrs, lib.songs.len(), k);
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
            let mut r: Vec<usize> = crate::library::song_order(lib, v4(by))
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
            let mut r: Vec<usize> = crate::library::album_display_order(lib, v4(by))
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
        View::Playlists => {
            let pl = src.playlists;
            let mut r: Vec<usize> = (0..pl.len()).filter(|&i| !st.own || pl[i].user).collect();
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
    if st.desc {
        rows.reverse();
    }
    rows
}

/// One size's numbers, straight off its board.
pub(crate) struct Geo {
    pub(crate) top: i32,
    pub(crate) head_h: i32,
    pub(crate) head_px: f32,
    pub(crate) caret: f32,
    pub(crate) search: f32,
    pub(crate) chips_h: i32,
    pub(crate) chip_h: i32,
    pub(crate) chip_px: f32,
    pub(crate) chip_icon: f32,
    pub(crate) row_h: i32,
    pub(crate) cover: i32,
    pub(crate) gap: i32,
    pub(crate) title_px: f32,
    pub(crate) sub_px: f32,
    /// Title and second-line baselines below the row's top.
    pub(crate) title_base: i32,
    pub(crate) sub_base: i32,
    pub(crate) ret_h: i32,
    pub(crate) ret_cover: i32,
    pub(crate) ret_title_px: f32,
    pub(crate) ret_sub_px: f32,
    pub(crate) play: i32,
}

// The title shares the status bar's row (owner 12-01: use the whole screen; boards "Space"), so a
// page has one row above its content, and a second only for controls.
// Big = v0.4's 130 % (owner 11-30, board "Big at 130 % · Library").
pub(crate) const BIG: Geo = Geo {
    top: 0,
    head_h: 60,
    head_px: 30.0,
    caret: 22.0,
    search: 28.0,
    chips_h: 68,
    chip_h: 56,
    chip_px: 20.0,
    chip_icon: 22.0,
    row_h: 88,
    cover: 64,
    gap: 16,
    title_px: 25.0,
    sub_px: 21.0,
    title_base: 40,
    sub_base: 67,
    ret_h: 72,
    ret_cover: 56,
    ret_title_px: 22.0,
    ret_sub_px: 18.0,
    play: 56,
};

// Huge = 150 %, for more or for easier reading (board "Huge at 150 % · Library").
pub(crate) const HUGE: Geo = Geo {
    top: 0,
    head_h: 68,
    head_px: 35.0,
    caret: 22.0,
    search: 28.0,
    chips_h: 76,
    chip_h: 64,
    chip_px: 23.0,
    chip_icon: 22.0,
    row_h: 104,
    cover: 76,
    gap: 16,
    title_px: 29.0,
    sub_px: 24.0,
    title_base: 47,
    sub_base: 77,
    ret_h: 84,
    ret_cover: 62,
    ret_title_px: 25.0,
    ret_sub_px: 20.0,
    play: 64,
};

pub(crate) fn geo(s: Size) -> &'static Geo {
    match s {
        Size::Big => &BIG,
        Size::Huge => &HUGE,
    }
}

pub(crate) const SIDE: i32 = 24;

impl Geo {
    fn chips_top(&self) -> i32 {
        self.top + self.head_h
    }
    fn list_top(&self) -> i32 {
        self.chips_top() + self.chips_h
    }
    pub(crate) fn ret_top(&self) -> i32 {
        H as i32 - self.ret_h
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
    Shuffle,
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
                _ if st.own => "Yours",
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
        sty(Family::Mono, Weight::Regular, 12.0, t.faint, 0.1),
    )
}

/// Each chip's (x, w): padding 16, the Shuffle icon and gap 8, the word, gap 8 and the caption.
/// Measured with the fonts, so render and hit share it.
fn chip_rects(f: &FontSet, t: &Theme, g: &Geo, st: &State) -> Vec<(i32, i32)> {
    let (word, cap) = chip_styles(t, g);
    let row = |caps: bool| {
        let mut x = SIDE;
        let mut out = Vec::new();
        for (i, (w, c)) in chip_words(st).iter().take(st.view.chips()).enumerate() {
            let mut inner = text::measure(f, w, &word);
            if i == 0 {
                inner += g.chip_icon + 8.0;
            } else if caps {
                inner += 8.0 + text::measure(f, c, &cap);
            }
            let wd = 32 + inner.ceil() as i32;
            out.push((x, wd));
            x += wd + 8;
        }
        (out, x)
    };
    let (out, end) = row(true);
    if end <= W as i32 - SIDE - g.chip_h {
        return out;
    }
    row(false).0
}

/// "12 songs".
pub fn n_songs(n: usize) -> String {
    match n {
        1 => crate::i18n::text("1 song").to_string(),
        n => crate::ui_format!("{n} songs", n = n),
    }
}

/// How far the list can scroll.
/// How much earlier rows end, to leave the right edge to the A–Z rail or scroll bar.
fn inset(rows: usize, size: Size) -> i32 {
    if crate::rail5::shown(rows, size) {
        crate::rail5::INSET
    } else {
        0
    }
}

pub fn max_scroll(size: Size, rows: usize) -> i32 {
    let g = geo(size);
    (rows as i32 * g.row_h - (g.ret_top() - g.list_top())).max(0)
}

pub fn hit(
    f: &FontSet,
    t: &Theme,
    size: Size,
    st: &State,
    rows: usize,
    x: i32,
    y: i32,
) -> Option<LibHit> {
    let g = geo(size);
    if y >= g.ret_top() {
        return Some(return_hit(size, x));
    }
    if y >= g.list_top() {
        let i = (y - g.list_top() + st.scroll_px) / g.row_h;
        let end = W as i32 - inset(rows, size);
        if x >= end {
            return None; // the rail's: the app asks `rail5` first
        }
        let more = st.view == View::Songs && x >= end - crate::page5::MORE_W;
        let at = if more { LibHit::More } else { LibHit::Row };
        return (i >= 0 && (i as usize) < rows).then_some(at(i as usize));
    }
    if y >= g.chips_top() {
        if x >= W as i32 - SIDE - g.chip_h {
            return Some(LibHit::Search);
        }
        let hits = [LibHit::Shuffle, LibHit::Sort, LibHit::Filter];
        return chip_rects(f, t, g, st)
            .iter()
            .position(|&(cx, w)| (cx..cx + w).contains(&x))
            .map(|i| hits[i]);
    }
    Some(LibHit::View)
}

/// What the return bar shows: the song playing now.
pub struct Playing<'a> {
    /// The playing song's object id, when the library has it: its row is marked.
    pub id: Option<i64>,
    pub title: &'a str,
    pub artist: &'a str,
    pub art: &'a str,
    pub album: i64,
    pub playing: bool,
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
    match thumbs.get(&album_id) {
        Some(img) if img.w == img.h => {
            crate::art::scaled_cached(c, t, x, y, album_id, img, size, t.art_op())
        }
        _ => crate::art::block_cached(c, t, x, y, size, size, name, t.art_op()),
    }
}

/// The three bars that mark the playing row, in an 18 px box centred on (cx, cy).
pub(crate) fn playing_bars(c: &mut Canvas, t: &Theme, cx: i32, cy: i32) {
    let (x, y) = (cx - 9, cy - 9);
    for (dx, dy, h) in [(1, 7, 10), (7, 2, 15), (13, 9, 8)] {
        fill_rect(c, x + dx, y + dy, 3, h, t.acc);
    }
}

#[allow(clippy::too_many_arguments)]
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
    fill_rect(c, 0, g.top, W as i32, H as i32 - g.top, t.bg);

    // The list first, so the header and the bars cover a row scrolled under them.
    let (lt, rt) = (g.list_top(), g.ret_top());
    let first = (st.scroll_px / g.row_h).max(0) as usize;
    let flat = (st.view == View::Albums).then(|| lib.albums_flat());
    let tx = g.text_x();
    let sub_st = sty(Family::Sans, Weight::Regular, g.sub_px, t.dim, 0.0);
    let dur_st = sty(Family::Mono, Weight::Regular, 14.0, t.faint, 0.06);
    for (k, &i) in rows.iter().enumerate().skip(first) {
        let y = lt + k as i32 * g.row_h - st.scroll_px;
        if y >= rt {
            break;
        }
        let (title, sub, trail, album, art, on): (&str, String, &str, i64, &str, bool) =
            match st.view {
                View::Songs => {
                    let s = &lib.songs[i];
                    let on = now.id == Some(s.object_id);
                    (&s.title, s.artist.clone(), &s.dur, s.album_id, &s.art, on)
                }
                View::Albums => {
                    let a = flat.as_ref().unwrap()[i];
                    let sub = match a.year.trim() {
                        "" | "0" => a.artist.clone(),
                        y => format!("{y} · {}", a.artist),
                    };
                    (&a.name, sub, "", a.album_id, &a.art, false)
                }
                View::Artists => {
                    let a = &lib.artists[i];
                    let sub = crate::library::n_albums(a.albums);
                    let id = a.album_ids.first().copied().unwrap_or(0);
                    (
                        &a.name,
                        sub,
                        "",
                        id,
                        a.arts.first().map_or("", |s| s),
                        false,
                    )
                }
                View::Playlists => {
                    let p = &src.playlists[i];
                    let sub = n_songs(p.tracks as usize);
                    (&p.name, sub, "", p.cover_album_id, &p.art, false)
                }
            };
        if on {
            fill_rect(c, 0, y, W as i32, g.row_h, t.row_sel);
        }
        cover(
            c,
            t,
            src.thumbs,
            album,
            art,
            SIDE,
            y + (g.row_h - g.cover) / 2,
            g.cover,
        );
        let mut bx = W as i32 - SIDE - inset(rows.len(), size);
        let cy = y + g.row_h / 2;
        if st.view == View::Songs {
            bx = W as i32 - inset(rows.len(), size) - crate::page5::MORE_W;
            crate::page5::dots(c, bx + crate::page5::MORE_W / 2, cy, t.dim);
        }
        let mut w = (bx - tx) as f32;
        if on {
            playing_bars(c, t, bx - 9, cy);
            w -= 18.0 + 14.0;
        } else if !trail.is_empty() {
            right(c, f, bx as f32, (cy + 5) as f32, trail, &dur_st);
            w -= text::measure(f, trail, &dur_st) + 14.0;
        }
        let tst = sty(
            Family::Sans,
            Weight::SemiBold,
            g.title_px,
            if on { t.acc } else { t.ink },
            0.0,
        );
        text::draw(
            c,
            f,
            tx as f32,
            (y + g.title_base) as f32,
            &fit(f, title, &tst, w),
            &tst,
        );
        text::draw(
            c,
            f,
            tx as f32,
            (y + g.sub_base) as f32,
            &fit(f, &sub, &sub_st, w),
            &sub_st,
        );
        fill_rect(c, 0, y + g.row_h - 1, W as i32, 1, t.line);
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
    }

    // The header: the view's name with its caret (the picker).
    fill_rect(c, 0, g.top, W as i32, lt - g.top, t.bg);
    let end = title(c, t, f, size, st.view.name(), SIDE, g.caret as i32 + 10);
    let mid = (g.top + g.head_h / 2) as f32;
    icons::chevron_down(c, end + 10.0 + g.caret / 2.0, mid, g.caret, t.acc);

    // The chips: Shuffle filled, the others outlined with their caption.
    let (word, cap) = chip_styles(t, g);
    let cy = g.chips_top();
    if src.search {
        let x = W as i32 - SIDE - g.chip_h;
        crate::widgets::stroke_rect(c, x, cy, g.chip_h, g.chip_h, t.ctrl(), 1);
        let (mx, my) = (x + g.chip_h / 2, cy + g.chip_h / 2);
        icons::search(c, mx as f32, my as f32, g.search, t.dim);
    }
    let base = (cy + g.chip_h / 2) as f32 + g.chip_px * 0.35;
    for (i, ((x, w), (wd, cp))) in chip_rects(f, t, g, st)
        .into_iter()
        .zip(chip_words(st))
        .enumerate()
    {
        if i == 0 {
            fill_rect(c, x, cy, w, g.chip_h, t.acc);
            icons::shuffle(
                c,
                (x + 16) as f32 + g.chip_icon / 2.0,
                (cy + g.chip_h / 2) as f32,
                g.chip_icon,
                t.acc_ink,
            );
            let st0 = sty(Family::Sans, Weight::Bold, g.chip_px, t.acc_ink, 0.0);
            text::draw(c, f, (x + 16) as f32 + g.chip_icon + 8.0, base, wd, &st0);
        } else {
            crate::widgets::stroke_rect(c, x, cy, w, g.chip_h, t.ctrl(), 1);
            text::draw(c, f, (x + 16) as f32, base, wd, &word);
            let cx = (x + 16) as f32 + text::measure(f, wd, &word) + 8.0;
            // Beside Search the captions can have no room: the words alone, then.
            if cx + text::measure(f, cp, &cap) <= (x + w) as f32 {
                text::draw(c, f, cx, base, cp, &cap);
            }
        }
    }
    fill_rect(c, 0, lt - 1, W as i32, 1, t.line);

    let rail = crate::rail5::for_list(src, rows, st, size);
    crate::rail5::draw(c, t, f, &rail, size, st.scroll_px);
    return_bar(c, t, f, src.thumbs, size, now);
}

/// The room the clock and battery keep at the header's right end.
pub fn clock_w(size: Size) -> i32 {
    match size {
        Size::Big => 140,
        Size::Huge => 152,
    }
}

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
    let w = (W as i32 - clock_w(size) - x - room) as f32;
    let mut st = sty(Family::Sans, Weight::ExtraBold, g.head_px, t.ink, 0.0);
    while st.size > g.head_px * 0.7 && text::measure(f, words, &st) > w {
        st.size -= 1.0;
    }
    let base = ((g.top + g.head_h / 2) as f32 + st.size * 0.36).round();
    text::draw(c, f, x as f32, base, &fit(f, words, &st, w), &st)
}

/// A page's header: the way back, and its name.
pub fn header(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, words: &str) {
    let g = geo(size);
    fill_rect(c, 0, g.top, W as i32, g.head_h, t.bg);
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

pub fn status(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, s: &Status) {
    let g = geo(size);
    let mid = g.top + g.head_h / 2;
    // The sound service is gone: that outranks a title (`chrome::status_bar` says the same).
    if crate::chrome::ipc_dead() {
        let st = sty(Family::Sans, Weight::Bold, 18.0, t.acc_ink, 0.0);
        let x = BACK_W;
        let w = W as i32 - clock_w(size) - x;
        fill_rect(c, x, mid - 18, w, 36, t.acc);
        let words = crate::i18n::text("AUDIO STOPPED \u{2014} RESTART");
        let words = fit(f, words, &st, (w - 16) as f32);
        text::draw(c, f, (x + 8) as f32, (mid + 6) as f32, &words, &st);
    }
    let px = g.ret_sub_px - 2.0;
    let base = (mid as f32 + px * 0.36).round();
    let (bx, bw, bh) = (W as i32 - 16 - 22, 20, 12);
    crate::widgets::stroke_rect(c, bx, mid - bh / 2, bw, bh, t.faint, 1);
    fill_rect(c, bx + bw, mid - 2, 2, 4, t.faint);
    let full = (bw - 4) * s.battery.min(100) as i32 / 100;
    fill_rect(c, bx + 2, mid - bh / 2 + 2, full, bh - 4, t.faint);
    let st = sty(Family::Mono, Weight::Regular, px - 2.0, t.faint, 0.0);
    let n = s.battery.to_string();
    right(c, f, (bx - 6) as f32, base - 1.0, &n, &st);
    let x = (bx - 14) as f32 - text::measure(f, "100", &st);
    let st = sty(Family::Mono, Weight::Regular, px, t.dim, 0.0);
    right(c, f, x, base, s.clock, &st);
    if let Some(phase) = s.busy {
        let x = x as i32 - text::measure(f, s.clock, &st) as i32 - 14;
        crate::widgets::spinner(c, x, mid, 7, 3, phase, t.acc);
    }
}

/// The clock, where a tap goes to Now Playing.
pub fn clock_hit(size: Size, x: i32, y: i32) -> bool {
    y < page_top(size) && x >= W as i32 - clock_w(size)
}

/// The bar along the bottom of every screen but Now Playing: the song, the way back to it, and
/// Play/Pause.
pub fn return_bar(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    size: Size,
    now: &Playing,
) {
    let g = geo(size);
    // Up chevron, the cover, the song and its artist, and Play/Pause.
    let rt = g.ret_top();
    fill_rect(c, 0, rt, W as i32, g.ret_h, t.panel);
    fill_rect(c, 0, rt, W as i32, 1, t.line);
    let rmid = rt + g.ret_h / 2;
    let chev = g.ret_cover as f32 * 0.42;
    icons::chevron_up(c, 16.0 + chev / 2.0, rmid as f32, chev, t.acc);
    let cvx = 16 + chev as i32 + 12;
    let cvy = rmid - g.ret_cover / 2;
    cover(c, t, thumbs, now.album, now.art, cvx, cvy, g.ret_cover);
    let rx = (cvx + g.ret_cover + 12) as f32;
    let rw = (W as i32 - g.ret_h - 12) as f32 - rx;
    let title = if now.title.is_empty() {
        crate::i18n::text("Nothing playing")
    } else {
        now.title
    };
    let rts = sty(Family::Sans, Weight::SemiBold, g.ret_title_px, t.ink, 0.0);
    text::draw(c, f, rx, (rmid - 4) as f32, &fit(f, title, &rts, rw), &rts);
    let rss = sty(Family::Sans, Weight::Regular, g.ret_sub_px, t.dim, 0.0);
    text::draw(
        c,
        f,
        rx,
        (rmid + 20) as f32,
        &fit(f, now.artist, &rss, rw),
        &rss,
    );
    let px = W as i32 - g.ret_h + (g.ret_h - g.play) / 2;
    fill_rect(c, px, rmid - g.play / 2, g.play, g.play, t.acc);
    let (pcx, ic) = ((px + g.play / 2) as f32, g.play as f32 * 0.4);
    if now.playing {
        icons::pause(c, pcx, rmid as f32, ic, t.acc_ink);
    } else {
        icons::play(c, pcx + 2.0, rmid as f32, ic, t.acc_ink);
    }
}

/// The return bar's top; below it a tap is [`return_hit`]'s.
pub fn ret_top(size: Size) -> i32 {
    geo(size).ret_top()
}

pub fn return_hit(size: Size, x: i32) -> LibHit {
    if x >= W as i32 - geo(size).ret_h {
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
            search: true,
        }
    }

    fn lib() -> Library {
        let mut l = Library::sample();
        l.prepare_order();
        l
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
                let mut o = Order::default();
                let n = o.update(&src(&l), &st).len();
                assert!(n > 2, "{v:?} has rows");
                let at = |x, y| hit(&f, &t, size, &st, n, x, y);
                assert_eq!(at(40, g.top + 10), Some(LibHit::View));
                assert_eq!(at(440, g.chips_top() + 10), Some(LibHit::Search));
                assert!(!clock_hit(size, 300, 20) && clock_hit(size, 400, 20));
                let rects = chip_rects(&f, &t, g, &st);
                assert_eq!(rects.len(), v.chips());
                assert_eq!(
                    at(rects[0].0 + 4, g.chips_top() + 30),
                    Some(LibHit::Shuffle)
                );
                if v != View::Artists {
                    assert_eq!(at(rects[1].0 + 4, g.chips_top() + 30), Some(LibHit::Sort));
                    assert_eq!(at(rects[2].0 + 4, g.chips_top() + 30), Some(LibHit::Filter));
                    assert!(
                        rects[2].0 + rects[2].1 <= W as i32 - SIDE,
                        "{v:?} chips fit"
                    );
                }
                assert_eq!(at(240, g.list_top() + 1), Some(LibHit::Row(0)));
                assert_eq!(at(240, g.list_top() + g.row_h), Some(LibHit::Row(1)));
                let more = [LibHit::Row(0), LibHit::More(0)][(v == View::Songs) as usize];
                assert_eq!(at(450, g.list_top() + 1), Some(more));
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

    /// The sorts are v0.4's orders; the filter keeps Hi-Res only; the order is rebuilt only when
    /// something it depends on changes.
    #[test]
    fn the_order_follows_sort_and_filter() {
        let l = lib();
        let mut st = State::default();
        let mut o = Order::default();
        let az = o.update(&src(&l), &st).to_vec();
        assert_eq!(az, crate::library::song_order(&l, 0));
        st.set_sort(1);
        assert_eq!(
            o.update(&src(&l), &st),
            crate::library::song_order(&l, 1).as_slice()
        );
        st.desc = true;
        let mut rev = crate::library::song_order(&l, 1);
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
            crate::library::album_display_order(&l, 0).as_slice()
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
        assert_eq!(max_scroll(Size::Big, 3), 0);
        let room = g.ret_top() - g.list_top();
        assert_eq!(max_scroll(Size::Big, 100), 100 * g.row_h - room);
    }
}
