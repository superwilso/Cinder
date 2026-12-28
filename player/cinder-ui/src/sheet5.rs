//! v0.5's two sheets over Now Playing (`docs/PLAN_v0.5.md` P2), from the boards
//! `NowPlayingMore.dc.html` (tap the title: this song's actions) and `ProposalPlaces.dc.html`
//! (Places: six tiles and a list of the rest). Both are a panel rising to a fixed top, a grab
//! handle, a header, their content, and a Close bar along the bottom.
//!
//! Each `*_hit` reads the same numbers as its draw, as everywhere else.

use crate::canvas::{Canvas, H, W};
use crate::kit::{self, Row};
use crate::parts5::Chip;
use crate::sizes::tall;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center_in, fill_rect, fit, hline, shrink, stroke_rect, sty};

pub(crate) mod grid;
pub mod pick;
pub mod viz;
use crate::np5::Size;
use crate::slots::Rect;
pub use grid::{Grid, IconAt};

/// The Close bar's top: the last 64 px of the screen.
pub const CLOSE_TOP: i32 = H as i32 - 64;
const SIDE: i32 = 24;

/// What a tap on a sheet means.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SheetHit {
    /// The panel's own blank space or header: nothing.
    Panel,
    /// Above the panel, or the Close bar: close it.
    Close,
    Item(usize),
}

/// Dim what is behind, then the panel from `top` down, its handle, and the bottom bar with its
/// word: "Done" on sheets that pick a setting, "Close" on action sheets. Returns the y under the
/// handle.
pub(crate) fn panel_with(c: &mut Canvas, t: &Theme, f: &FontSet, top: i32, close: &str) -> i32 {
    crate::parts5::sheet(c, t, f, top, close)
}

fn common_hit(top: i32, y: i32) -> Option<SheetHit> {
    if y < top || y >= CLOSE_TOP {
        Some(SheetHit::Close)
    } else {
        None
    }
}

/// The most a sheet of rows can hold: its handle and head under the status bar, down to Close.
pub(crate) const ROWS_ROOM: i32 = CLOSE_TOP - 20 - HEAD - crate::chrome::STATUS_H;

/// A sheet of settings rows (the quick panel, the power menu): as tall as they are.
pub fn rows_top(l: &crate::set5::Laid) -> i32 {
    (CLOSE_TOP - 20 - HEAD - l.h).max(crate::chrome::STATUS_H)
}

#[allow(clippy::too_many_arguments)]
pub fn rows(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: crate::np5::Size,
    head: (&str, &str, &str),
    rows: &[crate::set5::Row],
    l: &crate::set5::Laid,
) {
    rows_at(c, t, f, size, head, rows, l, 0);
}

/// How far a sheet of rows too tall for the screen scrolls.
pub fn rows_max_scroll(l: &crate::set5::Laid) -> i32 {
    (l.h - ROWS_ROOM).max(0)
}

/// [`rows`], scrolled `scroll` px down (no further than [`rows_max_scroll`]).
#[allow(clippy::too_many_arguments)]
pub fn rows_at(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: crate::np5::Size,
    (kicker, title, close): (&str, &str, &str),
    rows: &[crate::set5::Row],
    l: &crate::set5::Laid,
    scroll: i32,
) {
    let y0 = panel_with(c, t, f, rows_top(l), close);
    kicker_head(c, t, f, size, y0, kicker, title);
    let max = rows_max_scroll(l);
    // Rows that scroll stay between the head and Close.
    if max > 0 {
        c.set_clip_y(y0 + HEAD, CLOSE_TOP);
    }
    let at = (y0 + HEAD, CLOSE_TOP);
    crate::set5::draw_rows(c, t, f, size, rows, l, scroll.clamp(0, max), at);
    if max > 0 {
        c.clear_clip();
    }
}

/// What a tap on it landed on: None = close it.
pub fn rows_hit(
    rows: &[crate::set5::Row],
    l: &crate::set5::Laid,
    x: i32,
    y: i32,
) -> Option<Option<crate::set5::SetHit>> {
    rows_hit_at(rows, l, x, y, 0)
}

/// [`rows_hit`] on a sheet drawn with [`rows_at`].
pub fn rows_hit_at(
    rows: &[crate::set5::Row],
    l: &crate::set5::Laid,
    x: i32,
    y: i32,
    scroll: i32,
) -> Option<Option<crate::set5::SetHit>> {
    let top = rows_top(l);
    if common_hit(top, y).is_some() {
        return None;
    }
    // What has scrolled under the head is not there to tap.
    let cy = y - top - 20 - HEAD;
    let cy = (cy >= 0).then(|| cy + scroll.clamp(0, rows_max_scroll(l)));
    Some(cy.and_then(|cy| crate::set5::rows_hit(rows, l, x, cy)))
}

/// 24 px of type plus 14 px above and below, 12 px clear of the bar.
const TOAST_H: i32 = 52;
const TOAST_GAP: i32 = 12;
const TOAST_PAD: i32 = 16;
const TOAST_ACT: i32 = 112;

/// A long notice can take a second line. Keep the bottom fixed above the bar.
pub fn toast(c: &mut Canvas, t: &Theme, f: &FontSet, bot: i32, words: &str) {
    let st = sty(Family::Sans, Weight::SemiBold, 19.0, t.bg, 0.0);
    let x = (SIDE + TOAST_PAD) as f32;
    let right = W as f32 - x;
    let line = 24.0;
    let extra = if text::measure(f, words, &st) > right - x {
        text::scaled(line).ceil() as i32
    } else {
        0
    };
    let h = TOAST_H + extra;
    let y = bot - TOAST_GAP - h;
    crate::parts5::tile(c, (SIDE, y, W as i32 - 2 * SIDE, h), t.ink);
    crate::widgets::draw_wrap2(c, f, x, (y + 33) as f32, words, &st, right, line);
}

/// An actionable notice keeps the same touch target for Undo in every language.
pub fn toast_with(c: &mut Canvas, t: &Theme, f: &FontSet, bot: i32, words: &str, action: &str) {
    let st = sty(Family::Sans, Weight::SemiBold, 19.0, t.bg, 0.0);
    let w = W as i32 - 2 * SIDE;
    let y = bot - TOAST_GAP - TOAST_H;
    let ax = SIDE + w - TOAST_ACT;
    let base = (y + 33) as f32;
    crate::parts5::tile(c, (SIDE, y, w, TOAST_H), t.ink);
    crate::widgets::draw_fit(
        c,
        f,
        (SIDE + TOAST_PAD) as f32,
        base,
        words,
        &st,
        (ax - TOAST_PAD) as f32,
    );
    fill_rect(c, ax, y + 10, 1, TOAST_H - 20, t.bg);
    let act = sty(Family::Sans, Weight::Bold, 19.0, t.bg, 0.0);
    let pad = TOAST_PAD / 2;
    center_in(c, f, (ax + pad, TOAST_ACT - 2 * pad), base, action, &act);
}

/// A tap on [`toast_with`]'s action, for the same `bot`.
pub fn toast_action_hit(bot: i32, x: i32, y: i32) -> bool {
    let (foot, right) = (bot - TOAST_GAP, W as i32 - SIDE);
    (foot - TOAST_H..foot).contains(&y) && (right - TOAST_ACT..right).contains(&x)
}

// ── This song's actions ─────────────────────────────────────────────────────────────────────

/// A row's height: the live player's `sRow`, less when there are many, so they all fit.
fn act_row(size: Size, n: usize) -> i32 {
    let nominal = match (size, n > 6) {
        (Size::Big, false) => 80,
        (Size::Huge, false) => 92,
        (Size::Big, true) => 72,
        (Size::Huge, true) => 82,
    };
    let room = CLOSE_TOP - 20 - HEAD - crate::chrome::STATUS_H;
    tall(nominal).min(room / n.max(1) as i32)
}

/// The board's top for six rows; a longer sheet rises, a shorter one sits lower.
fn act_top(size: Size, n: usize) -> i32 {
    CLOSE_TOP - (20 + HEAD + n as i32 * act_row(size, n))
}

/// The title tap's sheet: "THIS SONG", the title, then `rows` (Lyrics, Track info, Go to album,
/// Add to playlist, Sleep timer, Output: the app decides which apply), each with its icon.
pub fn song_actions(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    kicker: &str,
    title: &str,
    rows: &[Row],
) {
    let y = panel_with(c, t, f, act_top(size, rows.len()), "Close");
    kicker_head(c, t, f, size, y, kicker, title);
    let (lp, sp, _) = px(size);
    let (lst, sst) = (
        |w: &Theme, on| {
            sty(
                Family::Sans,
                Weight::SemiBold,
                lp,
                if on { w.acc } else { w.ink },
                0.0,
            )
        },
        sty(Family::Sans, Weight::Regular, sp, t.dim, 0.0),
    );
    let h = act_row(size, rows.len());
    let mut ry = y + HEAD;
    let room = (W as i32 - SIDE - TEXT_X) as f32;
    for r in rows {
        let words = match r.sel {
            true => crate::parts5::row_back(c, t, ry, h, true),
            false => *t,
        };
        if let Some(icon) = r.icon {
            icon(c, (SIDE + 12) as f32, (ry + h / 2) as f32, 24.0, words.dim);
        }
        let mut sst = sst;
        sst.color = words.dim;
        let (ts, ss) = (lst(&words, r.sel), fit(f, r.sub, &sst, room));
        // A row of one line sits level with its icon, not where a second line would push it.
        let two = lp * 1.2 + sp * 1.3;
        // Many rows at Huge are too short for two lines: the second goes to the right.
        let beside = !r.sub.is_empty() && two + 8.0 > h as f32;
        let tall = if r.sub.is_empty() || beside {
            lp * 1.2
        } else {
            two
        };
        let top = ry + (h - tall as i32) / 2;
        text::draw(
            c,
            f,
            TEXT_X as f32,
            top as f32 + lp * 0.92,
            &fit(f, r.title, &ts, room),
            &ts,
        );
        if beside {
            let left = room - text::measure(f, r.title, &ts) - 16.0;
            let (ss, base) = (fit(f, r.sub, &sst, left), top as f32 + lp * 0.92);
            crate::widgets::right(c, f, (W as i32 - SIDE) as f32, base, &ss, &sst);
        } else if !r.sub.is_empty() {
            text::draw(c, f, TEXT_X as f32, top as f32 + lp * 1.2 + sp, &ss, &sst);
        }
        crate::parts5::row_rule(c, t, 0, ry + h - 1, W as i32);
        ry += h;
    }
}

pub fn song_actions_hit(size: Size, n: usize, y: i32) -> SheetHit {
    let top = act_top(size, n);
    if let Some(h) = common_hit(top, y) {
        return h;
    }
    let (first, h) = (top + 20 + HEAD, act_row(size, n));
    let i = (y - first).div_euclid(h);
    if y >= first && (i as usize) < n {
        SheetHit::Item(i as usize)
    } else {
        SheetHit::Panel
    }
}

// ── Places ──────────────────────────────────────────────────────────────────────────────────

const PL_TOP: i32 = 44;
/// Where Places' scrolling part starts: under the title. It ends at the Close bar.
pub(crate) fn tile_top(g: &Grid) -> i32 {
    PL_TOP + 20 + g.title.map_or(8, |(px, _)| px + 15)
}
/// A list row's least height.
const LI_MIN: i32 = 56;

/// Where Places' parts sit with no scroll, from the theme's grid and how many places there are.
struct Lay<'a> {
    g: &'a Grid,
    /// How many places are tiles; the rest are the list.
    tiles: usize,
    list_top: i32,
    /// A list row's height: the theme's, or the rows sharing the room (up to 88 px).
    lh: i32,
    /// Where the last row ends.
    end: i32,
}

fn lay(g: &Grid, total: usize) -> Lay<'_> {
    let tiles = g.tiles.min(total);
    let trows = tiles.div_ceil(g.tile_cols as usize) as i32;
    let tiles_end = if tiles == 0 {
        tile_top(g) - 8
    } else {
        tile_top(g) + trows * g.tile_h + (trows - 1) * g.gap
    };
    let list_top = tiles_end + 8;
    let (n, cols) = (total - tiles, g.list_cols as usize);
    let room = CLOSE_TOP - list_top - 1;
    let lh = g.list_h.unwrap_or_else(|| {
        let fit = cols * (room / LI_MIN).max(0) as usize;
        (room / n.min(fit).div_ceil(cols).max(1) as i32).clamp(LI_MIN, 88)
    });
    let end = if n > 0 {
        list_top + 1 + n.div_ceil(cols) as i32 * lh
    } else {
        tiles_end
    };
    Lay {
        g,
        tiles,
        list_top,
        lh,
        end,
    }
}

/// A tile: a name and what is there now ("412 albums").
pub struct Tile<'a> {
    pub name: &'a str,
    pub sub: &'a str,
    pub icon: Option<Icon>,
}

pub type Icon = fn(&mut Canvas, f32, f32, f32, embedded_graphics::pixelcolor::Rgb888);

/// How far Places scrolls: what runs past the Close bar. Cinder's own grid fits.
pub fn places_max_scroll(size: Size, total: usize) -> i32 {
    (lay(grid::grid(size), total).end - CLOSE_TOP).max(0)
}

/// How many of `total` places start under the Close bar: they show only after a scroll.
pub(crate) fn places_below(g: &Grid, total: usize) -> usize {
    let l = lay(g, total);
    let under = |(y, h): (i32, i32)| y + h / 2 > CLOSE_TOP;
    let tiles = (0..l.tiles).filter(|&i| under((tile_at(&l, i).1, g.tile_h)));
    let list = (0..total - l.tiles).filter(|&j| under((li_at(&l, j).1, l.lh)));
    tiles.count() + list.count()
}

/// Places: every place in order, each with its icon and what is there now; the theme's grid says
/// how many of them are tiles and how they sit, the rest are list rows (name only). Opt-in places
/// (SensMe, Preview, Audiobooks) are passed only while they are switched on. `scroll` px down.
pub fn places(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, tiles: &[Tile], scroll: i32) {
    let y = panel_with(c, t, f, PL_TOP, "Close");
    let total = tiles.len();
    let l = lay(grid::grid(size), total);
    let g = l.g;
    if let Some((px, center)) = g.title {
        let st = sty(Family::Sans, Weight::ExtraBold, px as f32, t.ink, 0.0);
        let words = crate::i18n::text("Places");
        let base = (y + px + 1) as f32;
        let x = match center {
            true => (W as f32 - text::measure(f, words, &st)) / 2.0,
            false => SIDE as f32,
        };
        text::draw(c, f, x, base, words, &st);
    }
    let nst = sty(Family::Sans, Weight::Bold, g.name_px() as f32, t.ink, 0.0);
    let (w, h, pad) = (g.tile_w(), g.tile_h, g.pad());
    let left = g.icon == IconAt::Left;
    // From the tile's left: where its words start, and the room they have.
    let (tx, tw) = match left {
        true => (pad + g.icon_px + 22, w - 2 * pad - g.icon_px - 22),
        false => (pad, w - 2 * pad),
    };
    // One size for every second line, a little smaller when one is long: tiles side by side with
    // lines of different sizes look like a mistake.
    let mut sst = sty(Family::Sans, Weight::Regular, g.sub_px as f32, t.dim, 0.0);
    let subs: Vec<&str> = (tiles.iter().take(l.tiles))
        .map(|p| whole_parts(f, p.sub, &sst, tw as f32 / 0.95))
        .collect();
    let wide = subs.iter().map(|s| text::measure(f, s, &sst));
    sst.size *= ((tw - 1) as f32 / wide.fold(1.0, f32::max)).clamp(0.9, 1.0);
    c.set_clip_y(tile_top(g), CLOSE_TOP);
    for (i, (&Tile { name, icon, .. }, sub)) in tiles.iter().zip(&subs).enumerate() {
        let (x, ty) = tile_at(&l, i);
        let ty = ty - scroll;
        // A boxed tile is a button where the theme dresses those.
        let dressed = match g.under != grid::TileBox::Bare {
            true => crate::parts5::dressed_button(c, t, (x, ty, w, h), false),
            false => None,
        };
        if dressed.is_none() && g.under != grid::TileBox::Bare {
            crate::parts5::tile(c, (x, ty, w, h), t.bg);
        }
        if dressed.is_none() && g.under == grid::TileBox::Outline {
            crate::parts5::tile_edge(c, (x, ty, w, h), t.line, 1);
        }
        let words = dressed.unwrap_or(*t);
        let mut nst = nst;
        nst.color = words.ink;
        let mut sst = sst;
        sst.color = words.dim;
        let center = g.center && !left;
        if let (Some(icon), true) = (icon, g.icon != IconAt::Hidden) {
            let half = g.icon_px / 2;
            let (ix, iy) = match (left, center) {
                (true, _) => (pad + 3 + half, h / 2),
                (_, true) => (w / 2, 15 + half),
                _ => (pad - 1 + half, 15 + half),
            };
            let at = ((x + ix) as f32, (ty + iy) as f32);
            icon(c, at.0, at.1, g.icon_px as f32, words.acc);
        }
        let sub_px = g.sub_px as f32;
        let (ny, sy) = match (left, g.sub) {
            (true, true) => (h as f32 / 2.0 - 2.0, h as f32 / 2.0 - 2.0 + sub_px * 1.15),
            (true, false) => (h as f32 / 2.0 + nst.size * 0.33, 0.0),
            (false, true) => (h as f32 - sub_px * 1.9, h as f32 - sub_px * 0.7),
            (false, false) => (h as f32 - 18.0, 0.0),
        };
        let line = |c: &mut Canvas, words: &str, dy: f32, st: &crate::text::TextStyle| {
            let indent = match center {
                true => (tw as f32 - text::measure(f, words, st)) / 2.0,
                false => 0.0,
            };
            let base = (ty as f32 + dy).round();
            text::draw(c, f, (x + tx) as f32 + indent.max(0.0), base, words, st);
        };
        let name = crate::i18n::text(name);
        let nst = shrink(f, name, &nst, tw as f32);
        line(c, &fit(f, name, &nst, tw as f32), ny, &nst);
        if g.sub {
            line(c, &fit(f, sub, &sst, tw as f32), sy, &sst);
        }
    }
    if l.tiles > 0 {
        hline(c, l.list_top - scroll, t.line);
    }
    let px = g.list_px as f32;
    let lst = sty(Family::Sans, Weight::SemiBold, px, t.ink, 0.0);
    // Huge's long names need the room the icon's own margin takes at Big.
    let inset = [9, 5][usize::from(g.huge)];
    for j in 0..total - l.tiles {
        let (x, ly) = li_at(&l, j);
        let ly = ly - scroll;
        let i = l.tiles + j;
        let (name, mid) = (crate::i18n::text(tiles[i].name), (ly + l.lh / 2) as f32);
        let icon = tiles[i].icon.filter(|_| g.list_icons());
        if let Some(icon) = icon {
            let ip = g.list_icon_px;
            icon(c, (x + inset + ip / 2) as f32, mid, ip as f32, t.dim);
        }
        let tx = icon.map_or(12, |_| inset + g.list_icon_px + inset.max(8) + 2);
        let room = (g.list_w() - tx - 4) as f32;
        let lst = shrink(f, name, &lst, room);
        let s = fit(f, name, &lst, room);
        let base = mid + (px * 0.29).round();
        text::draw(c, f, (x + tx) as f32, base, &s, &lst);
        crate::parts5::row_rule(c, t, x, ly + l.lh - 1, g.list_w());
    }
    c.clear_clip();
}

/// "WH-1000XM5 · LDAC" in `w` px: whole parts from the front, at least the first.
fn whole_parts<'a>(f: &FontSet, mut s: &'a str, st: &crate::text::TextStyle, w: f32) -> &'a str {
    while text::measure(f, s, st) > w {
        let Some((front, _)) = s.rsplit_once(" · ") else {
            break;
        };
        s = front;
    }
    s
}

/// Where Places' tiles and list rows are with no scroll, and a list row's height, for `total`
/// places.
pub(crate) fn places_rects(size: Size, total: usize) -> (Vec<Rect>, Vec<Rect>, i32) {
    let l = lay(grid::grid(size), total);
    let g = l.g;
    let tiles = (0..l.tiles).map(|i| {
        let (x, y) = tile_at(&l, i);
        (x, y, g.tile_w(), g.tile_h)
    });
    let list = (0..total - l.tiles).map(|j| {
        let (x, y) = li_at(&l, j);
        (x, y, g.list_w(), l.lh)
    });
    (tiles.collect(), list.collect(), l.lh)
}

fn tile_at(l: &Lay, i: usize) -> (i32, i32) {
    let cols = l.g.tile_cols as usize;
    let (col, row) = ((i % cols) as i32, (i / cols) as i32);
    (
        SIDE + col * (l.g.tile_w() + l.g.gap),
        tile_top(l.g) + row * (l.g.tile_h + l.g.gap),
    )
}

/// List row `j` (the places after the tiles).
fn li_at(l: &Lay, j: usize) -> (i32, i32) {
    let cols = l.g.list_cols as usize;
    let (col, row) = ((j % cols) as i32, (j / cols) as i32);
    (
        SIDE + col * (l.g.list_w() + l.g.gap),
        l.list_top + 1 + row * l.lh,
    )
}

/// A tap on Places, `scroll` px down: tiles are items `0..`, list items follow them.
pub fn places_hit(size: Size, tiles: usize, list: usize, scroll: i32, x: i32, y: i32) -> SheetHit {
    places_hit_in(grid::grid(size), tiles + list, scroll, x, y)
}

fn places_hit_in(g: &Grid, total: usize, scroll: i32, x: i32, y: i32) -> SheetHit {
    if let Some(h) = common_hit(PL_TOP, y) {
        return h;
    }
    if y < tile_top(g) {
        return SheetHit::Panel;
    }
    let (l, y) = (lay(g, total), y + scroll);
    // Half the gap belongs to each neighbour, so there is no dead strip.
    let (near, far) = (g.gap / 2, (g.gap + 1) / 2);
    let in_x = |bx: i32, w: i32| x >= bx - near && x < bx + w + far;
    let tile = (0..l.tiles).find(|&i| {
        let (bx, by) = tile_at(&l, i);
        in_x(bx, g.tile_w()) && y >= by - near && y < by + g.tile_h + far
    });
    if let Some(i) = tile {
        return SheetHit::Item(i);
    }
    let row = (0..total - l.tiles).find(|&j| {
        let (bx, by) = li_at(&l, j);
        in_x(bx, g.list_w()) && y >= by && y < by + l.lh
    });
    row.map_or(SheetHit::Panel, |j| SheetHit::Item(l.tiles + j))
}

// ---- Sort, Filter and Genre (boards "Sort · one sheet, every view", "Filter · …", 11-30) ----

/// The sheet's kicker and title under the handle.
const HEAD: i32 = 66;
/// Where a row's words start when it has an icon on its left.
const TEXT_X: i32 = SIDE + 24 + 16;
/// A Sort choice.
const OPT_H: i32 = 68;
/// The direction pair under the choices.
const SEG_H: i32 = 56;
/// A Filter row: a word, a line under it, and a switch or a chevron.
const FILT_H: i32 = 80;

/// Row title, row subtitle and sheet title sizes: the live player's `sT`, `sS` and `sheetH`.
fn px(size: Size) -> (f32, f32, f32) {
    match size {
        Size::Big => (28.0, 21.0, 31.0),
        Size::Huge => (32.0, 25.0, 36.0),
    }
}

pub(crate) fn head(c: &mut Canvas, t: &Theme, f: &FontSet, y: i32, title: &str) {
    crate::parts5::sheet_title(c, t, f, y, title);
}

/// A small mono kicker over the title, both under the handle at `y`.
fn kicker_head(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    y: i32,
    kicker: &str,
    title: &str,
) {
    let k = sty(Family::Mono, Weight::Regular, 15.0, t.faint, 0.16);
    text::draw(c, f, SIDE as f32, (y + 14) as f32, kicker, &k);
    let st = sty(Family::Sans, Weight::Bold, px(size).2, t.ink, 0.0);
    let s = fit(f, title, &st, (W as i32 - 2 * SIDE) as f32);
    text::draw(c, f, SIDE as f32, y as f32 + 38.0 + st.size * 0.35, &s, &st);
}

/// The head's height: a sheet with no kicker (the view picker, Size) is 16 px shorter.
fn head_h(dir: bool) -> i32 {
    HEAD - if dir { 0 } else { 16 }
}

/// A choice's height: the live player squeezes seven plus the direction pair to 62. Without the
/// pair the rows grow at Huge as the song sheet's do (`act_row`), as far as the screen allows.
fn opt_h(size: Size, dir: bool, n: usize) -> i32 {
    if dir {
        return 62;
    }
    let nominal = match size {
        Size::Big => 80,
        Size::Huge => 92,
    };
    let room = CLOSE_TOP - 16 - head_h(dir) - crate::chrome::STATUS_H;
    tall(nominal).min(room / n.max(1) as i32)
}

/// From the last choice's foot to the direction pair: its kicker and "Order", then a gap.
const DIR_HEAD: i32 = 76;

/// The panel's top for `n` choices: as low as fits, so the list behind stays in view.
fn sort_top(size: Size, n: usize, dir: bool) -> i32 {
    let pair = if dir { DIR_HEAD + 16 + SEG_H + 19 } else { 0 };
    CLOSE_TOP - (16 + head_h(dir) + n as i32 * opt_h(size, dir, n) + pair)
}

/// The Sort sheet: one row per choice (`sel` ticked), then the direction pair
/// (`dir[1]` is the reversed order, shown on when `desc`). No pair: the view picker.
pub fn sort(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    (kicker, title): (&str, &str),
    opts: &[&str],
    sel: usize,
    desc: bool,
    dir: Option<[&str; 2]>,
) {
    let n = opts.len();
    let (top, oh) = (
        sort_top(size, n, dir.is_some()),
        opt_h(size, dir.is_some(), n),
    );
    let y0 = panel_with(c, t, f, top, "Done");
    kicker_head(
        c,
        t,
        f,
        size,
        y0 - (HEAD - head_h(dir.is_some())),
        kicker,
        title,
    );
    let mut y = y0 + head_h(dir.is_some());
    for (i, o) in opts.iter().enumerate() {
        let word = sty(
            Family::Sans,
            Weight::SemiBold,
            px(size).0,
            if i == sel { t.acc } else { t.ink },
            0.0,
        );
        let cy = y + oh / 2;
        if i == sel {
            crate::icons::check(c, (W as i32 - SIDE - 10) as f32, cy as f32, 24.0, t.acc);
        }
        let s = fit(
            f,
            crate::i18n::text(o),
            &word,
            (W as i32 - SIDE * 2 - 44) as f32,
        );
        text::draw(c, f, SIDE as f32, (cy + 8) as f32, &s, &word);
        crate::parts5::row_rule(c, t, 0, y + oh - 1, W as i32);
        y += oh;
    }
    if dir.is_some() {
        let k = sty(Family::Mono, Weight::Regular, 15.0, t.faint, 0.16);
        text::draw(
            c,
            f,
            SIDE as f32,
            (y + 31) as f32,
            &crate::i18n::text("Direction").to_uppercase(),
            &k,
        );
        let st = sty(Family::Sans, Weight::SemiBold, px(size).0, t.ink, 0.0);
        text::draw(
            c,
            f,
            SIDE as f32,
            (y + 75) as f32,
            crate::i18n::text("Order"),
            &st,
        );
        y += DIR_HEAD;
    }
    for (i, d) in dir.iter().flatten().enumerate() {
        let (x, w) = seg_at(i);
        let on = (i == 1) == desc;
        let state = if on { Chip::On } else { Chip::Off };
        let ink = crate::parts5::chip(c, t, x, y + 16, w, SEG_H, state);
        let st = sty(Family::Sans, Weight::SemiBold, 21.0, ink, 0.0);
        let base = (y + 16 + SEG_H / 2 + 7) as f32;
        center_in(c, f, (x + 8, w - 16), base, crate::i18n::text(d), &st);
    }
}

/// The direction pair: two equal buttons.
fn seg_at(i: usize) -> (i32, i32) {
    let w = (W as i32 - 2 * SIDE - 8) / 2;
    (SIDE + i as i32 * (w + 8), w)
}

/// Item(i) for choice `i`; Item(n) for the first direction (A–Z), Item(n + 1) for the reverse.
pub fn sort_hit(size: Size, n: usize, dir: bool, x: i32, y: i32) -> SheetHit {
    let top = sort_top(size, n, dir);
    if let Some(h) = common_hit(top, y) {
        return h;
    }
    let (first, oh) = (top + 16 + head_h(dir), opt_h(size, dir, n));
    let seg_y = first + n as i32 * oh + DIR_HEAD + 16;
    if y >= first && y < first + n as i32 * oh {
        return SheetHit::Item(((y - first) / oh) as usize);
    }
    if dir && y >= seg_y && y < seg_y + SEG_H {
        return SheetHit::Item(n + (x >= seg_at(1).0 - 4) as usize);
    }
    SheetHit::Panel
}

/// A Filter row: a switch when `on` is Some, else a chevron to a picker (`sub` is its value).
pub struct Switch<'a> {
    pub label: &'a str,
    pub sub: &'a str,
    pub on: Option<bool>,
}

fn filter_top(n: usize) -> i32 {
    CLOSE_TOP - (20 + HEAD + n as i32 * FILT_H + 24)
}

pub fn filter(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    (kicker, title): (&str, &str),
    rows: &[Switch],
) {
    let top = filter_top(rows.len());
    let y0 = panel_with(c, t, f, top, "Done");
    kicker_head(c, t, f, size, y0, kicker, title);
    let mut y = y0 + HEAD;
    for r in rows {
        switch_row(c, t, f, size, y, r);
        y += FILT_H;
    }
}

/// One Filter row at `y`: its word, the line under it, a switch or a chevron, and the rule.
pub(crate) fn switch_row(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, y: i32, r: &Switch) {
    let (lp, sp, _) = px(size);
    let word = sty(Family::Sans, Weight::SemiBold, lp, t.ink, 0.0);
    let sub = sty(Family::Sans, Weight::Regular, sp, t.dim, 0.0);
    let room = (W as i32 - 2 * SIDE - crate::parts5::SWITCH_W - 16) as f32;
    let s = fit(f, crate::i18n::text(r.label), &word, room);
    text::draw(c, f, SIDE as f32, (y + 36) as f32, &s, &word);
    let words = crate::i18n::text(r.sub);
    let sub = shrink(f, words, &sub, room);
    let s = fit(f, words, &sub, room);
    text::draw(c, f, SIDE as f32, (y + 62) as f32, &s, &sub);
    match r.on {
        Some(on) => {
            // A theme's own switch is the size Settings draws.
            let switch = match crate::look::skin::dressed(crate::look::skin::Part::Switch) {
                true => crate::parts5::switch,
                false => kit::switch,
            };
            switch(
                c,
                t,
                W as i32 - SIDE - kit::SWITCH_W,
                y + (FILT_H - kit::SWITCH_H) / 2,
                on,
            );
        }
        None => crate::icons::chevron(
            c,
            (W as i32 - SIDE - 8) as f32,
            (y + FILT_H / 2) as f32,
            18.0,
            t.dim,
        ),
    }
    crate::parts5::row_rule(c, t, 0, y + FILT_H - 1, W as i32);
}

pub fn filter_hit(n: usize, y: i32) -> SheetHit {
    let top = filter_top(n);
    if let Some(h) = common_hit(top, y) {
        return h;
    }
    let first = top + 20 + HEAD;
    if y >= first && y < first + n as i32 * FILT_H {
        SheetHit::Item(((y - first) / FILT_H) as usize)
    } else {
        SheetHit::Panel
    }
}

/// The Genre picker's top: as low as its rows let it be, up to the whole height, where the list
/// scrolls (a player has ~100 genres).
fn genre_top(n: usize) -> i32 {
    (CLOSE_TOP - 20 - HEAD - n as i32 * OPT_H).max(52)
}

/// Where its first row starts.
fn genre_list(n: usize) -> i32 {
    genre_top(n) + 20 + HEAD
}

pub fn genre_max_scroll(n: usize) -> i32 {
    (n as i32 * OPT_H - (CLOSE_TOP - genre_list(n))).max(0)
}

/// `items`: (name, songs); `sel` is marked; `scroll` px down the list.
pub fn genres(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    (kicker, title): (&str, &str),
    items: &[(&str, u32)],
    sel: usize,
    scroll: i32,
) {
    let (top, list) = (genre_top(items.len()), genre_list(items.len()));
    let y0 = panel_with(c, t, f, top, "Done");
    let num = sty(Family::Mono, Weight::Regular, 17.0, t.faint, 0.06);
    let first = (scroll / OPT_H).max(0) as usize;
    for (i, (name, n)) in items.iter().enumerate().skip(first) {
        let y = list + i as i32 * OPT_H - scroll;
        if y >= CLOSE_TOP {
            break;
        }
        let words = match i == sel {
            true => crate::parts5::row_back(c, t, y, OPT_H, true),
            false => *t,
        };
        let col = if i == sel { words.acc } else { words.ink };
        let st = sty(Family::Sans, Weight::SemiBold, px(size).0, col, 0.0);
        let mut num = num;
        if i == sel {
            num.color = words.faint;
        }
        let s = fit(f, name, &st, (W as i32 - 2 * SIDE - 80) as f32);
        text::draw(c, f, SIDE as f32, (y + OPT_H / 2 + 8) as f32, &s, &st);
        if *n > 0 {
            crate::widgets::right(
                c,
                f,
                (W as i32 - SIDE) as f32,
                (y + OPT_H / 2 + 6) as f32,
                &n.to_string(),
                &num,
            );
        }
        crate::parts5::row_rule(c, t, 0, y + OPT_H - 1, W as i32);
    }
    // The header and the Done bar sit over rows that scrolled under them.
    crate::parts5::sheet_rows(c, t, top, top + 20, HEAD);
    kicker_head(c, t, f, size, y0, kicker, title);
    crate::parts5::sheet_foot(c, t, f, top, "Done");
}

pub fn genre_hit(n: usize, scroll: i32, y: i32) -> SheetHit {
    if let Some(h) = common_hit(genre_top(n), y) {
        return h;
    }
    let list = genre_list(n);
    if y < list {
        return SheetHit::Panel;
    }
    let i = ((y - list + scroll) / OPT_H) as usize;
    if i < n {
        SheetHit::Item(i)
    } else {
        SheetHit::Panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_keeps_its_margins_and_only_the_button_takes_undo() {
        use crate::canvas::to_u32;
        let f = FontSet::load();
        for t in [Theme::day(), Theme::night()] {
            let mut c = Canvas::new();
            let bot = crate::np5::bar_top(Size::Huge);
            let foot = bot - 12;
            c.fill(t.bg);
            toast(
                &mut c,
                &t,
                &f,
                bot,
                "A long notice should fit above the toolbar even when the words need two lines",
            );
            let pixel = |x: i32, y: i32| c.buf[y as usize * W + x as usize];
            assert_eq!(pixel(23, foot - 1), to_u32(t.bg));
            assert_eq!(pixel(24, foot - 1), to_u32(t.ink));
            assert_eq!(
                pixel(24, foot - 60),
                to_u32(t.ink),
                "long text wraps upward"
            );
            assert_eq!(pixel(24, foot), to_u32(t.bg));
            assert!(toast_action_hit(bot, 400, foot - 1));
            assert!(!toast_action_hit(bot, 400, foot));
            assert!(!toast_action_hit(bot, 240, foot - 20));
            assert!(!toast_action_hit(bot, 456, foot - 20));
        }
    }

    #[test]
    fn every_action_row_answers_where_it_is_drawn() {
        for size in [Size::Big, Size::Huge] {
            for n in [5, 8, 10] {
                let (top, h) = (act_top(size, n), act_row(size, n));
                assert!(top >= crate::chrome::STATUS_H, "{n} rows fit");
                for i in 0..n {
                    let y = top + 20 + HEAD + i as i32 * h + h / 2;
                    assert_eq!(song_actions_hit(size, n, y), SheetHit::Item(i));
                }
                assert_eq!(song_actions_hit(size, n, top - 1), SheetHit::Close);
                assert_eq!(song_actions_hit(size, n, CLOSE_TOP + 10), SheetHit::Close);
                assert_eq!(song_actions_hit(size, n, top + 10), SheetHit::Panel);
            }
        }
    }

    #[test]
    fn sort_filter_and_genre_answer_where_they_are_drawn() {
        for n in [4, 6, 7] {
            let (first, oh) = (
                sort_top(Size::Big, n, true) + 16 + HEAD,
                opt_h(Size::Big, true, n),
            );
            assert!(
                sort_top(Size::Big, n, true) > crate::chrome::STATUS_H,
                "{n} choices fit"
            );
            for i in 0..n {
                assert_eq!(
                    sort_hit(Size::Big, n, true, 240, first + i as i32 * oh + 30),
                    SheetHit::Item(i)
                );
            }
            let seg = first + n as i32 * oh + DIR_HEAD + 16 + 20;
            assert_eq!(
                sort_hit(Size::Big, n, true, seg_at(0).0 + 10, seg),
                SheetHit::Item(n)
            );
            assert_eq!(
                sort_hit(Size::Big, n, true, seg_at(1).0 + 10, seg),
                SheetHit::Item(n + 1)
            );
            assert_eq!(
                sort_hit(Size::Big, n, true, 240, CLOSE_TOP + 10),
                SheetHit::Close
            );
        }
        let first = filter_top(3) + 20 + HEAD;
        for i in 0..3 {
            assert_eq!(
                filter_hit(3, first + i as i32 * FILT_H + 40),
                SheetHit::Item(i)
            );
        }
        assert_eq!(genre_hit(50, 0, genre_list(50) + 5), SheetHit::Item(0));
        assert_eq!(
            genre_hit(50, OPT_H, genre_list(50) + 5),
            SheetHit::Item(1),
            "scrolled one row"
        );
        assert_eq!(genre_hit(3, 0, CLOSE_TOP - 5), SheetHit::Item(2));
        assert_eq!(
            genre_hit(3, 0, 300),
            SheetHit::Close,
            "a short one is short"
        );
        assert_eq!(genre_max_scroll(3), 0);
        assert!(genre_max_scroll(100) > 0);
    }

    fn board_grid() -> Grid {
        let mut g = Grid::of(Size::Big);
        grid::set(&mut g, "tiles", "9 cols 3 h104 icon top sub none").unwrap();
        grid::set(&mut g, "list", "cols 1 h64").unwrap();
        g
    }

    #[test]
    fn every_place_answers_where_it_is_drawn() {
        // Cinder's own: six tiles and eight rows, nothing scrolls.
        for size in [Size::Big, Size::Huge] {
            answers(&Grid::of(size), 14);
        }
    }

    fn answers(g: &Grid, total: usize) {
        let l = lay(g, total);
        assert!(l.end <= CLOSE_TOP, "the board's eight list items fit");
        for i in 0..l.tiles {
            let (x, y) = tile_at(&l, i);
            let at = |s| places_hit_in(g, total, s, x + g.tile_w() / 2, y + g.tile_h / 2);
            assert_eq!(at(0), SheetHit::Item(i));
        }
        for j in 0..total - l.tiles {
            let (x, y) = li_at(&l, j);
            let hit = places_hit_in(g, total, 0, x + 20, y + l.lh / 2);
            assert_eq!(hit, SheetHit::Item(l.tiles + j));
        }
        assert_eq!(places_hit_in(g, total, 0, 240, 780), SheetHit::Close);
        assert_eq!(places_hit_in(g, total, 0, 240, 20), SheetHit::Close);
    }

    #[test]
    fn a_scrolled_places_sheet_hits_what_is_drawn() {
        let (g, total) = (board_grid(), 20);
        let l = lay(&g, total);
        assert_eq!((l.tiles, l.lh), (9, 64));
        assert!(l.end > CLOSE_TOP, "the list runs past Close, so it scrolls");
        let (x, y) = tile_at(&l, 0);
        let (mx, my) = (x + g.tile_w() / 2, y + g.tile_h / 2);
        assert_eq!(places_hit_in(&g, total, 0, mx, my), SheetHit::Item(0));
        // One tile row down: the tile that was under the finger is now the one a row below.
        let one_row = g.tile_h + g.gap;
        assert_eq!(places_hit_in(&g, total, one_row, mx, my), SheetHit::Item(3));
        // A row scrolled under the title is not tapped through it.
        assert_eq!(places_hit_in(&g, total, one_row, mx, 80), SheetHit::Panel);
        // The last place is reachable at the far end.
        let max = l.end - CLOSE_TOP;
        let (lx, ly) = li_at(&l, total - l.tiles - 1);
        assert_eq!(
            places_hit_in(&g, total, max, lx + 20, ly - max + l.lh / 2),
            SheetHit::Item(total - 1)
        );
    }
}
