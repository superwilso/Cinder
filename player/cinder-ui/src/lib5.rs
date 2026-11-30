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
use crate::model::Library;
use crate::np5::Size;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{fill_rect, fit, right, sty};

/// What the list shows. The header's name opens a picker of these.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View {
    #[default]
    Songs,
    Albums,
    Artists,
}

impl View {
    pub const ALL: [View; 3] = [View::Songs, View::Albums, View::Artists];

    pub fn name(self) -> &'static str {
        crate::i18n::text(match self {
            View::Songs => "Songs",
            View::Albums => "Albums",
            View::Artists => "Artists",
        })
    }

    /// The Sort chip's choices: (word, index into v0.4's order function for this view). Fewer
    /// than v0.4 offers (owner 11-24: fewer options); v0.4's indices, so its orders are reused.
    pub fn sorts(self) -> &'static [(&'static str, usize)] {
        match self {
            View::Songs => &[
                ("A–Z", 0),
                ("Artist", 1),
                ("Album", 5),
                ("Added", 4),
                ("Year", 6),
            ],
            View::Albums => &[("Artist", 0), ("A–Z", 1), ("Added", 2), ("Year", 3)],
            View::Artists => &[("A–Z", 0)],
        }
    }

    /// Artists has one order and no Hi-Res axis, so only Shuffle shows there.
    fn chips(self) -> usize {
        if self == View::Artists {
            1
        } else {
            3
        }
    }
}

/// The screen's state that taps change. Lives in the app; the order is [`Order`]'s.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct State {
    pub view: View,
    /// Index into `view.sorts()`.
    pub sort: usize,
    /// Filter: only Hi-Res songs (and albums with one).
    pub hires: bool,
    pub scroll_px: i32,
}

impl State {
    pub fn next_sort(&mut self) {
        self.sort = (self.sort + 1) % self.view.sorts().len();
        self.scroll_px = 0;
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
    key: Option<(usize, usize, View, usize, bool)>,
    pub rows: Vec<usize>,
}

impl Order {
    pub fn update(&mut self, lib: &Library, st: &State) -> &[usize] {
        let key = (
            lib as *const Library as usize,
            lib.songs.len(),
            st.view,
            st.sort,
            st.hires,
        );
        if self.key != Some(key) {
            let s = st.view.sorts()[st.sort.min(st.view.sorts().len() - 1)].1;
            self.rows = match st.view {
                View::Songs => crate::library::song_order(lib, s)
                    .into_iter()
                    .filter(|&i| !st.hires || lib.songs[i].is_hires)
                    .collect(),
                View::Albums => {
                    let flat = lib.albums_flat();
                    crate::library::album_display_order(lib, s)
                        .into_iter()
                        .filter(|&i| !st.hires || flat[i].track_list.iter().any(|t| t.is_hires))
                        .collect()
                }
                View::Artists => (0..lib.artists.len()).collect(),
            };
            self.key = Some(key);
        }
        &self.rows
    }
}

/// One size's numbers, straight off its board.
struct Geo {
    top: i32,
    head_h: i32,
    head_px: f32,
    caret: f32,
    search: f32,
    chips_h: i32,
    chip_h: i32,
    chip_px: f32,
    chip_icon: f32,
    row_h: i32,
    cover: i32,
    gap: i32,
    title_px: f32,
    sub_px: f32,
    /// Title and second-line baselines below the row's top.
    title_base: i32,
    sub_base: i32,
    ret_h: i32,
    ret_cover: i32,
    ret_title_px: f32,
    ret_sub_px: f32,
    play: i32,
}

const BIG: Geo = Geo {
    top: 44,
    head_h: 64,
    head_px: 34.0,
    caret: 20.0,
    search: 26.0,
    chips_h: 72,
    chip_h: 56,
    chip_px: 17.0,
    chip_icon: 20.0,
    row_h: 78,
    cover: 56,
    gap: 14,
    title_px: 20.0,
    sub_px: 16.0,
    title_base: 35,
    sub_base: 58,
    ret_h: 80,
    ret_cover: 52,
    ret_title_px: 19.0,
    ret_sub_px: 16.0,
    play: 56,
};

const HUGE: Geo = Geo {
    top: 56,
    head_h: 72,
    head_px: 40.0,
    caret: 24.0,
    search: 30.0,
    chips_h: 80,
    chip_h: 64,
    chip_px: 20.0,
    chip_icon: 22.0,
    row_h: 96,
    cover: 72,
    gap: 16,
    title_px: 25.0,
    sub_px: 19.0,
    title_base: 42,
    sub_base: 70,
    ret_h: 96,
    ret_cover: 64,
    ret_title_px: 22.0,
    ret_sub_px: 18.0,
    play: 64,
};

fn geo(s: Size) -> &'static Geo {
    match s {
        Size::Big => &BIG,
        Size::Huge => &HUGE,
    }
}

const SIDE: i32 = 24;

impl Geo {
    fn chips_top(&self) -> i32 {
        self.top + self.head_h
    }
    fn list_top(&self) -> i32 {
        self.chips_top() + self.chips_h
    }
    fn ret_top(&self) -> i32 {
        H as i32 - self.ret_h
    }
    fn text_x(&self) -> i32 {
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
    Return,
    PlayPause,
}

/// The chips' words: Shuffle, then (word, caption) for Sort and Filter.
fn chip_words(st: &State) -> [(&'static str, &'static str); 3] {
    let sorts = st.view.sorts();
    [
        (crate::i18n::text("Shuffle"), ""),
        (
            crate::i18n::text(sorts[st.sort.min(sorts.len() - 1)].0),
            crate::i18n::text("SORT"),
        ),
        (
            crate::i18n::text(if st.hires { "Hi-Res" } else { "All" }),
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
    let mut x = SIDE;
    let mut out = Vec::new();
    for (i, (w, c)) in chip_words(st).iter().take(st.view.chips()).enumerate() {
        let mut inner = text::measure(f, w, &word);
        if i == 0 {
            inner += g.chip_icon + 8.0;
        } else {
            inner += 8.0 + text::measure(f, c, &cap);
        }
        let wd = 32 + inner.ceil() as i32;
        out.push((x, wd));
        x += wd + 8;
    }
    out
}

/// How far the list can scroll.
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
        return Some(if x >= W as i32 - g.ret_h {
            LibHit::PlayPause
        } else {
            LibHit::Return
        });
    }
    if y >= g.list_top() {
        let i = (y - g.list_top() + st.scroll_px) / g.row_h;
        return (i >= 0 && (i as usize) < rows).then_some(LibHit::Row(i as usize));
    }
    if y >= g.chips_top() {
        let hits = [LibHit::Shuffle, LibHit::Sort, LibHit::Filter];
        return chip_rects(f, t, g, st)
            .iter()
            .position(|&(cx, w)| (cx..cx + w).contains(&x))
            .map(|i| hits[i]);
    }
    if y >= g.top {
        return Some(if x >= W as i32 - 8 - g.head_h {
            LibHit::Search
        } else {
            LibHit::View
        });
    }
    None
}

/// What the return bar shows: the song playing now.
pub struct Playing<'a> {
    /// The playing song's object id, when the library has it: its row is marked.
    pub id: Option<i64>,
    pub title: &'a str,
    pub art: &'a str,
    pub playing: bool,
}

/// A row's cover: the shell's 48 px thumbnail scaled once to `size` (kept by `art`), else the
/// generated gradient.
fn cover(
    c: &mut Canvas,
    t: &Theme,
    lib: &Library,
    album_id: i64,
    name: &str,
    x: i32,
    y: i32,
    size: i32,
) {
    match lib.thumbs.get(&album_id) {
        Some(img) if img.w == img.h => {
            crate::art::scaled_cached(c, t, x, y, album_id, img, size, 1.0)
        }
        _ => crate::art::block_cached(c, t, x, y, size, size, name, 1.0),
    }
}

/// The three bars that mark the playing row, in an 18 px box centred on (cx, cy).
fn playing_bars(c: &mut Canvas, t: &Theme, cx: i32, cy: i32) {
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
    lib: &Library,
    rows: &[usize],
    st: &State,
    size: Size,
    now: &Playing,
) {
    let g = geo(size);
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
            };
        if on {
            fill_rect(c, 0, y, W as i32, g.row_h, t.row_sel);
        }
        cover(
            c,
            t,
            lib,
            album,
            art,
            SIDE,
            y + (g.row_h - g.cover) / 2,
            g.cover,
        );
        let mut w = (W as i32 - SIDE - tx) as f32;
        let (bx, cy) = (W as i32 - SIDE, y + g.row_h / 2);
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
            crate::i18n::text(if st.hires {
                "No Hi-Res music"
            } else {
                "No music yet"
            }),
            &sty(Family::Sans, Weight::Regular, g.sub_px + 2.0, t.dim, 0.0),
        );
    }

    // The header: the view's name with its caret (the picker), and search at the right.
    fill_rect(c, 0, g.top, W as i32, lt - g.top, t.bg);
    let mid = g.top + g.head_h / 2;
    let head = sty(Family::Sans, Weight::ExtraBold, g.head_px, t.ink, 0.0);
    let name = st.view.name();
    text::draw(
        c,
        f,
        SIDE as f32,
        (mid as f32 + g.head_px * 0.36).round(),
        name,
        &head,
    );
    let cx = SIDE as f32 + text::measure(f, name, &head) + 10.0 + g.caret / 2.0;
    icons::chevron_down(c, cx, mid as f32, g.caret, t.acc);
    icons::search(
        c,
        (W as i32 - 8 - g.head_h / 2) as f32,
        mid as f32,
        g.search,
        t.dim,
    );

    // The chips: Shuffle filled, the others outlined with their caption.
    let (word, cap) = chip_styles(t, g);
    let cy = g.chips_top() + (g.chips_h - g.chip_h) / 2;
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
            text::draw(c, f, cx, base, cp, &cap);
        }
    }
    fill_rect(c, 0, lt - 1, W as i32, 1, t.line);

    // The return bar: up chevron, the cover, the song, "Back to Now Playing", and Play/Pause.
    let rt = g.ret_top();
    fill_rect(c, 0, rt, W as i32, g.ret_h, t.panel);
    fill_rect(c, 0, rt, W as i32, 1, t.line);
    let rmid = rt + g.ret_h / 2;
    let chev = g.ret_cover as f32 * 0.42;
    icons::chevron_up(c, 16.0 + chev / 2.0, rmid as f32, chev, t.acc);
    let cvx = 16 + chev as i32 + 12;
    crate::art::block_cached(
        c,
        t,
        cvx,
        rmid - g.ret_cover / 2,
        g.ret_cover,
        g.ret_cover,
        now.art,
        1.0,
    );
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
        crate::i18n::text("Back to Now Playing"),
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

#[cfg(test)]
mod tests {
    use super::*;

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
                let n = o.update(&l, &st).len();
                assert!(n > 2, "{v:?} has rows");
                let at = |x, y| hit(&f, &t, size, &st, n, x, y);
                assert_eq!(at(40, g.top + 10), Some(LibHit::View));
                assert_eq!(at(470, g.top + 10), Some(LibHit::Search));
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
        let az = o.update(&l, &st).to_vec();
        assert_eq!(az, crate::library::song_order(&l, 0));
        st.next_sort();
        assert_eq!(
            o.update(&l, &st),
            crate::library::song_order(&l, 1).as_slice()
        );
        st.hires = true;
        let hi = o.update(&l, &st).to_vec();
        assert!(hi.iter().all(|&i| l.songs[i].is_hires));
        assert!(hi.len() < az.len());
        st.set_view(View::Albums);
        assert_eq!(
            o.update(&l, &st),
            crate::library::album_display_order(&l, 0).as_slice()
        );
        for _ in View::Albums.sorts() {
            st.next_sort();
        }
        assert_eq!(st.sort, 0, "the chip comes round");
    }

    #[test]
    fn scroll_stops_at_the_last_row() {
        let g = geo(Size::Big);
        assert_eq!(max_scroll(Size::Big, 3), 0);
        let room = g.ret_top() - g.list_top();
        assert_eq!(max_scroll(Size::Big, 100), 100 * g.row_h - room);
    }
}
