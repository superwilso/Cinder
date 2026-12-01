//! v0.5's two sheets over Now Playing (`docs/PLAN_v0.5.md` P2), from the boards
//! `NowPlayingMore.dc.html` (tap the title: this song's actions) and `ProposalPlaces.dc.html`
//! (Places: six tiles and a list of the rest). Both are a panel rising to a fixed top, a grab
//! handle, a header, their content, and a Close bar along the bottom.
//!
//! Each `*_hit` reads the same numbers as its draw, as everywhere else.

use crate::canvas::{Canvas, H, W};
use crate::kit::{self, Row};
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center, fill_rect, fit, hline, stroke_rect, sty};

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

/// Dim what is behind, then the panel from `top` down, its handle, and the Close bar. Returns the
/// y under the handle.
fn panel(c: &mut Canvas, t: &Theme, f: &FontSet, top: i32) -> i32 {
    panel_with(c, t, f, top, "Close")
}

/// [`panel`] with the bottom bar's word: "Done" on sheets that change a setting.
pub(crate) fn panel_with(c: &mut Canvas, t: &Theme, f: &FontSet, top: i32, close: &str) -> i32 {
    // The veil: the screen behind at a fifth of its light, so the sheet is plainly in front.
    for y in 0..top {
        for x in 0..W as i32 {
            c.blend(x, y, t.bg, 200);
        }
    }
    fill_rect(c, 0, top, W as i32, H as i32 - top, t.panel);
    hline(c, top, t.ctrl());
    fill_rect(c, W as i32 / 2 - 24, top + 8, 48, 4, t.ctrl());
    close_bar(c, t, f, close);
    top + 20
}

fn close_bar(c: &mut Canvas, t: &Theme, f: &FontSet, close: &str) {
    fill_rect(c, 0, CLOSE_TOP, W as i32, H as i32 - CLOSE_TOP, t.panel);
    hline(c, CLOSE_TOP, t.line);
    center(
        c,
        f,
        W as f32 / 2.0,
        (CLOSE_TOP + 39) as f32,
        crate::i18n::text(close),
        &sty(Family::Sans, Weight::Bold, crate::scale::ROW, t.ink, 0.0),
    );
}

fn common_hit(top: i32, y: i32) -> Option<SheetHit> {
    if y < top || y >= CLOSE_TOP {
        Some(SheetHit::Close)
    } else {
        None
    }
}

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
    title: &str,
    rows: &[crate::set5::Row],
    l: &crate::set5::Laid,
) {
    let y0 = panel(c, t, f, rows_top(l));
    head(c, t, f, y0, title);
    crate::set5::draw_rows(c, t, f, size, rows, l, 0, (y0 + HEAD, CLOSE_TOP));
}

/// What a tap on it landed on: None = close it.
pub fn rows_hit(
    rows: &[crate::set5::Row],
    l: &crate::set5::Laid,
    x: i32,
    y: i32,
) -> Option<Option<crate::set5::SetHit>> {
    let top = rows_top(l);
    match common_hit(top, y) {
        Some(_) => None,
        None => Some(crate::set5::rows_hit(rows, l, x, y - top - 20 - HEAD)),
    }
}

/// A short message over what is at the bottom of the screen: its foot is 12 px above `bot`.
pub fn toast(c: &mut Canvas, t: &Theme, f: &FontSet, bot: i32, words: &str) {
    let st = sty(Family::Sans, Weight::SemiBold, 20.0, t.ink, 0.0);
    let s = fit(f, words, &st, (W as i32 - 2 * SIDE - 48) as f32);
    let w = 48 + text::measure(f, &s, &st).ceil() as i32;
    let (x, y) = ((W as i32 - w) / 2, bot - 12 - 56);
    fill_rect(c, x, y, w, 56, t.panel);
    stroke_rect(c, x, y, w, 56, t.ctrl(), 1);
    center(c, f, W as f32 / 2.0, (y + 35) as f32, &s, &st);
}

// ── This song's actions ─────────────────────────────────────────────────────────────────────

/// The board's top for six rows; a longer sheet rises, a shorter one sits lower.
fn act_top(n: usize) -> i32 {
    CLOSE_TOP - (20 + ACT_HEAD + n as i32 * ACT_ROW)
}
const ACT_HEAD: i32 = 68;
const ACT_ROW: i32 = 72;

/// The title tap's sheet: "THIS SONG", the title, then `rows` (Lyrics, Track info, Go to album,
/// Add to playlist, Sleep timer, Output: the app decides which apply).
pub fn song_actions(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    kicker: &str,
    title: &str,
    rows: &[Row],
) {
    let y = panel(c, t, f, act_top(rows.len()));
    let lst = sty(Family::Mono, Weight::Regular, 13.0, t.faint, 0.16);
    text::draw(c, f, SIDE as f32, (y + 26) as f32, kicker, &lst);
    let tst = sty(Family::Sans, Weight::Bold, crate::scale::TITLE, t.ink, 0.0);
    let s = fit(f, title, &tst, (W as i32 - 2 * SIDE) as f32);
    text::draw(c, f, SIDE as f32, (y + 54) as f32, &s, &tst);
    hline(c, y + ACT_HEAD - 1, t.line);
    let mut ry = y + ACT_HEAD;
    for r in rows {
        ry = kit::row(c, t, f, ry, ACT_ROW, r);
    }
}

pub fn song_actions_hit(n: usize, y: i32) -> SheetHit {
    let top = act_top(n);
    if let Some(h) = common_hit(top, y) {
        return h;
    }
    let first = top + 20 + ACT_HEAD;
    let i = (y - first).div_euclid(ACT_ROW);
    if y >= first && (i as usize) < n {
        SheetHit::Item(i as usize)
    } else {
        SheetHit::Panel
    }
}

// ── Places ──────────────────────────────────────────────────────────────────────────────────

const PL_TOP: i32 = 44;
const TILE_TOP: i32 = PL_TOP + 20 + 46;
const TILE_H: i32 = 112;
const GAP: i32 = 8;
const TILE_W: i32 = (W as i32 - 2 * SIDE - GAP) / 2;
const LIST_TOP: i32 = TILE_TOP + 3 * TILE_H + 2 * GAP + 8;
/// A list row's least height, and what four rows of them share.
const LI_MIN: i32 = 56;
const LI_ALL: i32 = CLOSE_TOP - LIST_TOP - 1;

/// A list row's height: the rows share the room there is.
fn li_h(list: usize) -> i32 {
    let rows = list.min(list_fit()).div_ceil(2).max(1) as i32;
    (LI_ALL / rows).min(88)
}

/// A tile: a name and what is there now ("412 albums").
pub struct Tile<'a> {
    pub name: &'a str,
    pub sub: &'a str,
    pub icon: Option<Icon>,
}

pub type Icon = fn(&mut Canvas, f32, f32, f32, embedded_graphics::pixelcolor::Rgb888);

/// Places: up to six tiles, then the rest as a two-column list. Opt-in places (SensMe, Preview,
/// Audiobooks) are in `list` only while they are switched on.
pub fn places(c: &mut Canvas, t: &Theme, f: &FontSet, tiles: &[Tile], list: &[&str]) {
    let y = panel(c, t, f, PL_TOP);
    let hst = sty(Family::Sans, Weight::ExtraBold, 28.0, t.ink, 0.0);
    text::draw(
        c,
        f,
        SIDE as f32,
        (y + 32) as f32,
        crate::i18n::text("Places"),
        &hst,
    );
    let nst = sty(Family::Sans, Weight::Bold, 24.0, t.ink, 0.0);
    let sst = sty(Family::Sans, Weight::Regular, 18.0, t.dim, 0.0);
    for (i, tile) in tiles.iter().take(6).enumerate() {
        let (x, ty) = tile_at(i);
        fill_rect(c, x, ty, TILE_W, TILE_H, t.bg);
        stroke_rect(c, x, ty, TILE_W, TILE_H, t.line, 1);
        if let Some(icon) = tile.icon {
            icon(c, (x + 30) as f32, (ty + 30) as f32, 30.0, t.acc);
        }
        let w = (TILE_W - 32) as f32;
        let name = fit(f, crate::i18n::text(tile.name), &nst, w);
        text::draw(
            c,
            f,
            (x + 16) as f32,
            (ty + TILE_H - 40) as f32,
            &name,
            &nst,
        );
        text::draw(
            c,
            f,
            (x + 16) as f32,
            (ty + TILE_H - 15) as f32,
            &fit(f, tile.sub, &sst, w),
            &sst,
        );
    }
    hline(c, LIST_TOP, t.line);
    let lst = sty(Family::Sans, Weight::SemiBold, 22.0, t.ink, 0.0);
    let h = li_h(list.len());
    for (i, name) in list.iter().take(list_fit()).enumerate() {
        let (x, ly) = li_at(i, h);
        let s = fit(f, crate::i18n::text(name), &lst, (TILE_W - 24) as f32);
        text::draw(c, f, (x + 12) as f32, (ly + h / 2 + 7) as f32, &s, &lst);
        fill_rect(c, x, ly + h - 1, TILE_W, 1, t.line);
    }
}

fn tile_at(i: usize) -> (i32, i32) {
    let (col, row) = ((i % 2) as i32, (i / 2) as i32);
    (SIDE + col * (TILE_W + GAP), TILE_TOP + row * (TILE_H + GAP))
}

fn li_at(i: usize, h: i32) -> (i32, i32) {
    let (col, row) = ((i % 2) as i32, (i / 2) as i32);
    (SIDE + col * (TILE_W + GAP), LIST_TOP + 1 + row * h)
}

/// How many list items fit above the Close bar.
pub fn list_fit() -> usize {
    (2 * (LI_ALL / LI_MIN)) as usize
}

/// A tap on Places: tiles are items `0..tiles`, list items follow them.
pub fn places_hit(tiles: usize, list: usize, x: i32, y: i32) -> SheetHit {
    if let Some(h) = common_hit(PL_TOP, y) {
        return h;
    }
    let inside = |(bx, by): (i32, i32), h: i32| {
        // Half the gap belongs to each neighbour, so there is no dead strip.
        x >= bx - GAP / 2 && x < bx + TILE_W + GAP / 2 && y >= by - GAP / 2 && y < by + h + GAP / 2
    };
    if let Some(i) = (0..tiles.min(6)).find(|&i| inside(tile_at(i), TILE_H)) {
        return SheetHit::Item(i);
    }
    let h = li_h(list);
    match (0..list.min(list_fit())).find(|&i| inside(li_at(i, h), h - GAP)) {
        Some(i) => SheetHit::Item(tiles.min(6) + i),
        None => SheetHit::Panel,
    }
}

// ---- Sort, Filter and Genre (boards "Sort · one sheet, every view", "Filter · …", 11-30) ----

/// The sheet's title line under the handle.
const HEAD: i32 = 48;
/// A Sort choice.
const OPT_H: i32 = 68;
/// The direction pair under the choices.
const SEG_H: i32 = 56;
/// A Filter row: a word, a line under it, and a switch or a chevron.
const FILT_H: i32 = 80;

pub(crate) fn head(c: &mut Canvas, t: &Theme, f: &FontSet, y: i32, title: &str) {
    let st = sty(Family::Sans, Weight::ExtraBold, 28.0, t.ink, 0.0);
    let s = fit(f, title, &st, (W as i32 - 2 * SIDE) as f32);
    text::draw(c, f, SIDE as f32, (y + 32) as f32, &s, &st);
}

/// The panel's top for `n` choices: as low as fits, so the list behind stays in view.
fn sort_top(n: usize, dir: bool) -> i32 {
    let pair = if dir { 16 + SEG_H + 16 } else { 0 };
    CLOSE_TOP - (20 + HEAD + n as i32 * OPT_H + pair)
}

/// The Sort sheet: one radio row per choice (`sel` marked), then the direction pair
/// (`dir[1]` is the reversed order, shown on when `desc`). No pair: the view picker.
pub fn sort(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    title: &str,
    opts: &[&str],
    sel: usize,
    desc: bool,
    dir: Option<[&str; 2]>,
) {
    let top = sort_top(opts.len(), dir.is_some());
    let y0 = panel_with(c, t, f, top, "Done");
    head(c, t, f, y0, title);
    let word = sty(Family::Sans, Weight::SemiBold, 23.0, t.ink, 0.0);
    let mut y = y0 + HEAD;
    for (i, o) in opts.iter().enumerate() {
        if i == sel {
            fill_rect(c, 0, y, W as i32, OPT_H, t.row_sel);
        }
        let (cx, cy) = (SIDE + 13, y + OPT_H / 2);
        crate::widgets::disc(c, cx, cy, 26, if i == sel { t.acc } else { t.ctrl() });
        crate::widgets::disc(c, cx, cy, 22, if i == sel { t.row_sel } else { t.panel });
        if i == sel {
            crate::widgets::disc(c, cx, cy, 12, t.acc);
        }
        let s = fit(
            f,
            crate::i18n::text(o),
            &word,
            (W as i32 - SIDE * 2 - 42) as f32,
        );
        text::draw(c, f, (SIDE + 42) as f32, (cy + 8) as f32, &s, &word);
        hline(c, y + OPT_H - 1, t.line);
        y += OPT_H;
    }
    for (i, d) in dir.iter().flatten().enumerate() {
        let (x, w) = seg_at(i);
        let on = (i == 1) == desc;
        let st = if on {
            fill_rect(c, x, y + 16, w, SEG_H, t.acc);
            sty(Family::Sans, Weight::SemiBold, 19.0, t.acc_ink, 0.0)
        } else {
            stroke_rect(c, x, y + 16, w, SEG_H, t.ctrl(), 1);
            sty(Family::Sans, Weight::SemiBold, 19.0, t.ink, 0.0)
        };
        let s = fit(f, crate::i18n::text(d), &st, (w - 16) as f32);
        center(
            c,
            f,
            (x + w / 2) as f32,
            (y + 16 + SEG_H / 2 + 7) as f32,
            &s,
            &st,
        );
    }
}

fn seg_at(i: usize) -> (i32, i32) {
    let w = (W as i32 - 2 * SIDE - 8) / 2;
    (SIDE + i as i32 * (w + 8), w)
}

/// Item(i) for choice `i`; Item(n) for the first direction (A–Z), Item(n + 1) for the reverse.
pub fn sort_hit(n: usize, dir: bool, x: i32, y: i32) -> SheetHit {
    let top = sort_top(n, dir);
    if let Some(h) = common_hit(top, y) {
        return h;
    }
    let first = top + 20 + HEAD;
    let seg_y = first + n as i32 * OPT_H + 16;
    if y >= first && y < first + n as i32 * OPT_H {
        return SheetHit::Item(((y - first) / OPT_H) as usize);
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

pub fn filter(c: &mut Canvas, t: &Theme, f: &FontSet, title: &str, rows: &[Switch]) {
    let top = filter_top(rows.len());
    let y0 = panel_with(c, t, f, top, "Done");
    head(c, t, f, y0, title);
    let word = sty(Family::Sans, Weight::SemiBold, 23.0, t.ink, 0.0);
    let sub = sty(Family::Sans, Weight::Regular, 18.0, t.dim, 0.0);
    let mut y = y0 + HEAD;
    let room = (W as i32 - 2 * SIDE - kit::SWITCH_W - 16) as f32;
    for r in rows {
        let s = fit(f, crate::i18n::text(r.label), &word, room);
        text::draw(c, f, SIDE as f32, (y + 36) as f32, &s, &word);
        let s = fit(f, crate::i18n::text(r.sub), &sub, room);
        text::draw(c, f, SIDE as f32, (y + 62) as f32, &s, &sub);
        match r.on {
            Some(on) => kit::switch(
                c,
                t,
                W as i32 - SIDE - kit::SWITCH_W,
                y + (FILT_H - kit::SWITCH_H) / 2,
                on,
            ),
            None => crate::icons::chevron(
                c,
                (W as i32 - SIDE - 8) as f32,
                (y + FILT_H / 2) as f32,
                18.0,
                t.dim,
            ),
        }
        hline(c, y + FILT_H - 1, t.line);
        y += FILT_H;
    }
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
    title: &str,
    items: &[(&str, u32)],
    sel: usize,
    scroll: i32,
) {
    let (top, list) = (genre_top(items.len()), genre_list(items.len()));
    let y0 = panel_with(c, t, f, top, "Done");
    let num = sty(Family::Mono, Weight::Regular, 15.0, t.faint, 0.06);
    let first = (scroll / OPT_H).max(0) as usize;
    for (i, (name, n)) in items.iter().enumerate().skip(first) {
        let y = list + i as i32 * OPT_H - scroll;
        if y >= CLOSE_TOP {
            break;
        }
        if i == sel {
            fill_rect(c, 0, y, W as i32, OPT_H, t.row_sel);
        }
        let st = if i == sel {
            sty(Family::Sans, Weight::SemiBold, 23.0, t.acc, 0.0)
        } else {
            sty(Family::Sans, Weight::SemiBold, 23.0, t.ink, 0.0)
        };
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
        hline(c, y + OPT_H - 1, t.line);
    }
    // The header and the Done bar sit over rows that scrolled under them.
    fill_rect(c, 0, top + 20, W as i32, HEAD, t.panel);
    head(c, t, f, y0, title);
    close_bar(c, t, f, "Done");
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
    fn every_action_row_answers_where_it_is_drawn() {
        for n in [5, 8] {
            let top = act_top(n);
            assert!(top > crate::chrome::STATUS_H, "{n} rows fit");
            for i in 0..n {
                let y = top + 20 + ACT_HEAD + i as i32 * ACT_ROW + ACT_ROW / 2;
                assert_eq!(song_actions_hit(n, y), SheetHit::Item(i));
            }
            assert_eq!(song_actions_hit(n, top - 1), SheetHit::Close);
            assert_eq!(song_actions_hit(n, CLOSE_TOP + 10), SheetHit::Close);
            assert_eq!(song_actions_hit(n, top + 40), SheetHit::Panel);
        }
    }

    #[test]
    fn sort_filter_and_genre_answer_where_they_are_drawn() {
        for n in [4, 6, 7] {
            let first = sort_top(n, true) + 20 + HEAD;
            assert!(
                sort_top(n, true) > crate::chrome::STATUS_H,
                "{n} choices fit"
            );
            for i in 0..n {
                assert_eq!(
                    sort_hit(n, true, 240, first + i as i32 * OPT_H + 30),
                    SheetHit::Item(i)
                );
            }
            let seg = first + n as i32 * OPT_H + 16 + 20;
            assert_eq!(sort_hit(n, true, seg_at(0).0 + 10, seg), SheetHit::Item(n));
            assert_eq!(
                sort_hit(n, true, seg_at(1).0 + 10, seg),
                SheetHit::Item(n + 1)
            );
            assert_eq!(sort_hit(n, true, 240, CLOSE_TOP + 10), SheetHit::Close);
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

    #[test]
    fn every_place_answers_where_it_is_drawn() {
        let (tiles, list) = (6, 8);
        assert!(
            list_fit() >= 8,
            "the board's eight list items fit: {}",
            list_fit()
        );
        for i in 0..tiles {
            let (x, y) = tile_at(i);
            assert_eq!(
                places_hit(tiles, list, x + TILE_W / 2, y + TILE_H / 2),
                SheetHit::Item(i)
            );
        }
        for i in 0..list {
            let (x, y) = li_at(i, li_h(list));
            assert_eq!(
                places_hit(tiles, list, x + 20, y + li_h(list) / 2),
                SheetHit::Item(tiles + i)
            );
        }
        assert_eq!(places_hit(tiles, list, 240, 780), SheetHit::Close);
        assert_eq!(places_hit(tiles, list, 240, 20), SheetHit::Close);
    }
}
