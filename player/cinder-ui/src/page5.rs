//! v0.5's page: a header, a cover with its name, buttons, and what belongs to it, all in one
//! scrolling column (`docs/PLAN_v0.5.md` P3, the playable board's album, artist and Song info
//! screens). The app fills [`Page`]; nothing here knows which of them it is drawing.
//!
//! [`lay`] places everything once; [`render`] and [`hit`] read what it placed.

use crate::canvas::{Canvas, H, W};
use crate::lib5::{self, LibHit, Playing, Thumbs, SIDE};
use crate::model::SongRow;
use crate::np5::Size;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center, disc, fill_rect, fit, right, sty};

const SEC_H: i32 = 48;
// A thumb-sized row under the artwork. Reserve a little more than a square for +.
const CHIP_H: i32 = 72;
const QUEUE_W: i32 = CHIP_H + 16;
const CHIP_GAP: i32 = 8;
/// The "…" at a song row's right end.
pub const MORE_W: i32 = crate::rows5::MORE_W;
const STAR: i32 = 44;
/// The Delete button's height, and the box round it (12 px above and below).
pub const DELETE_H: i32 = 52;
const DELETE_BOX: i32 = DELETE_H + 24;

/// A button under the cover. The first is filled when `main`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub word: String,
    pub main: bool,
    /// "Add to Up Next": a plus in a square, no words.
    pub plus: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Related,
    /// A heading over the rows that follow.
    Sec(&'static str),
    /// A heading that is already words (an artist's or genre's name in it).
    Head(String),
    /// A song by id: its number in the album (no cover, no artist then), or cover and artist.
    Song(i64, Option<u32>),
    /// An album: id, name, what is under it.
    Album(i64, String, String),
    /// A fact: its name and its value, wrapped; short ones share a line.
    Field(&'static str, String),
    /// A fact that always has its own line (a path, a date, a rule).
    Line(&'static str, String),
    /// A strip of numbers, each a value over its label ("SONGS").
    Stats(Vec<(String, String)>),
    /// A line of a book page: a chapter or a bookmark, numbered by its chapter, with a word at
    /// its end ("Heard", "41 %"), lit when it is where the listener is. A bookmark (`del`) has a
    /// × at its end, which is [`PageHit::More`].
    Row {
        num: u32,
        title: String,
        end: String,
        on: bool,
        del: bool,
    },
    /// A tappable option: its name, and whether it is on (a book page's "Sleep at chapter end").
    Toggle(&'static str, bool),
    /// Delete from the player: an outlined button in the accent colour, its words as they stand.
    Delete(String),
}

pub struct Page<'a> {
    pub size: Size,
    pub head: &'a str,
    pub title: &'a str,
    pub sub: &'a str,
    /// Up to two mono lines of data under `sub`.
    pub facts: &'a [String],
    /// Album scroll indicator opacity, driven by the same fade as the Library.
    pub rail: u8,
    /// `sub` opens something.
    pub links: bool,
    /// An info screen: the data lines sit at the foot of the cover's box, not under the name.
    pub bottom: bool,
    /// An artist's: the cover is round.
    pub round: bool,
    /// A smart playlist's: no album cover, the live player's tile with an accent square.
    pub smart: bool,
    /// Related tracks use a short header to leave more of the list in view.
    pub small_cover: bool,
    /// The decoded cover at [`hero`] px, once there is one; else the album's thumbnail, else the
    /// gradient from `art`.
    pub cover: Option<&'a crate::art::Image>,
    pub album: i64,
    pub art: &'a str,
    /// Stars to tap, for a song.
    pub stars: Option<u8>,
    pub chips: &'a [Chip],
    pub items: &'a [Item],
    /// `joined[i]`: song item `i` is kept with item `i + 1` (`glue5`). Short or empty: none.
    pub joined: &'a [bool],
    /// What stands over the songs instead of a cover (Play for…); the name, facts and buttons are
    /// empty then. Empty: the cover.
    pub above: &'a [crate::set5::Row],
    pub scroll: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageHit {
    Back,
    Star(u8),
    /// The line under the title.
    Sub,
    /// The cover: it opens the page's info.
    Cover,
    Chip(usize),
    Item(usize),
    /// A song item's "…".
    More(usize),
    Return,
    PlayPause,
    /// One of the rows of [`Page::above`]: `Row` or `Opt`.
    Above(crate::set5::SetHit),
}

/// Where everything is, in content px.
pub struct Laid {
    title: Vec<String>,
    /// A title line's height, and where the line under it ends.
    lh: i32,
    sub_end: i32,
    /// Where the data lines start, and each one's height.
    facts_y: i32,
    facts_lh: i32,
    /// The title's size: smaller for a long one.
    title_px: f32,
    stars_y: i32,
    /// (x, y, w)
    chips: Vec<(i32, i32, i32)>,
    /// (x, y, w, h)
    items: Vec<(i32, i32, i32, i32)>,
    /// The rows of [`Page::above`], and where they end.
    above: Option<(crate::set5::Laid, i32)>,
    h: i32,
}

/// The strip of numbers: padding, the value, the label.
fn stat_h(g: &lib5::Geo) -> i32 {
    28 + ((g.sub_px + 2.0) * 1.2) as i32 + 16
}

/// A smart playlist's cover: the live player's dark tile with an accent square in its middle.
fn smart_tile(c: &mut Canvas, t: &Theme, x: i32, y: i32, size: i32) {
    let tile = embedded_graphics::pixelcolor::Rgb888::new(0x47, 0x43, 0x3e);
    fill_rect(c, x, y, size, size, tile);
    fill_rect(c, x + size / 4, y + size / 4, size / 2, size / 2, t.acc);
}

/// The page's cover, px.
fn cover_size(p: &Page) -> i32 {
    if p.small_cover {
        80
    } else {
        hero(p.size)
    }
}

pub fn hero(size: Size) -> i32 {
    match size {
        Size::Big => 164,
        Size::Huge => 176,
    }
}

/// The live player's rule: the size's title size, and 82 % of it for a long name.
fn title_st(t: &Theme, g: &lib5::Geo, p: &Page) -> text::TextStyle {
    let long = p.title.chars().count() > if p.size == Size::Huge { 22 } else { 34 };
    let px = g.title_px * if long { 0.82 } else { 1.0 };
    sty(Family::Sans, Weight::ExtraBold, px, t.ink, 0.0)
}

/// An info fact's name and value: the live player's `sS`, three px under the second line.
fn field_px(g: &lib5::Geo) -> f32 {
    g.sub_px - 3.0
}

fn field_st(t: &Theme, g: &lib5::Geo) -> text::TextStyle {
    sty(Family::Sans, Weight::Regular, field_px(g), t.ink, 0.0)
}

/// A fact's height: its lines and the padding round them, 50 px at least.
fn field_h(g: &lib5::Geo, lines: usize) -> i32 {
    ((lines as f32 * field_px(g) * 1.4) as i32 + 23).max(50)
}

const FIELD_X: i32 = SIDE + 126;
/// Half the width, for two short facts side by side.
const HALF: i32 = (W as i32 - 2 * SIDE - 32) / 2;

/// Primary buttons split the space left after the queue button and, for a playlist,
/// its editor. Equal shares on a page without a queue button (books, song info).
fn buttons(chips: &[Chip], y: i32) -> Vec<(i32, i32, i32)> {
    let n = chips.len() as i32;
    let available = W as i32 - 2 * SIDE - CHIP_GAP * (n - 1);
    let paired = (3..=4).contains(&n) && chips[2].plus;
    let mut x = SIDE;
    chips
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let w = match (i, paired) {
                _ if i + 1 == chips.len() => W as i32 - SIDE - x,
                (0 | 1, true) => (available - QUEUE_W * (n - 2)) / 2,
                (_, true) => QUEUE_W,
                _ => available / n,
            };
            let at = (x, y, w);
            x += w + CHIP_GAP;
            at
        })
        .collect()
}

/// The width at a bookmark's end that is its ×.
const DEL_W: i32 = 64;

/// A numbered song: one line, so less height than a row with an artist under it.
fn track_h(size: Size) -> i32 {
    match size {
        Size::Big => 64,
        Size::Huge => 76,
    }
}

/// `s` on at most `n` lines, the last one cut.
fn lines(f: &FontSet, s: &str, st: &text::TextStyle, w: f32, n: usize) -> Vec<String> {
    let all = crate::track_info::wrap(f, s, st, w);
    if all.len() <= n {
        return all;
    }
    let mut out = all[..n - 1].to_vec();
    out.push(fit(f, &all[n - 1..].concat(), st, w));
    out
}

pub fn top(size: Size) -> i32 {
    let g = lib5::geo(size);
    g.top + g.head_h + g.gap()
}

pub fn lay(f: &FontSet, t: &Theme, p: &Page) -> Laid {
    let g = lib5::geo(p.size);
    let hero = cover_size(p);
    let tx = SIDE + hero + 16;
    let st = title_st(t, g, p);
    let two = !p.facts.is_empty() || p.bottom;
    let title = lines(
        f,
        p.title,
        &st,
        (W as i32 - SIDE - tx) as f32,
        3 - two as usize,
    );
    let lh = (st.size * 1.16).round() as i32;
    let sub_h = if p.sub.is_empty() { 0 } else { 32 };
    let sub_end = title.len() as i32 * lh + sub_h;
    // Data lines: under the name, 6 px down and 20 px each; on an info screen 22 px each at the
    // foot of the cover's box.
    let n = p.facts.len().min(2) as i32;
    let (facts_lh, facts_y) = if p.bottom {
        (22, sub_end.max(hero - 22 * n))
    } else {
        (20, sub_end + 6)
    };
    // One mono line takes 28 px, two 44, as the live player's header does.
    let text_h = if p.bottom {
        facts_y + 22 * n
    } else {
        sub_end + [0, 28, 44][n as usize]
    };
    let end = W as i32 - SIDE;
    let stars_y = text_h.max(hero - STAR);
    let head = if p.stars.is_some() {
        stars_y + STAR
    } else {
        text_h
    };
    let chips = buttons(p.chips, hero.max(head) + 12);

    let foot = chips.last().map_or(0, |c| c.1 + CHIP_H);
    let above = (!p.above.is_empty()).then(|| {
        let l = crate::set5::lay_above(f, t, p.size, p.above);
        let end = l.row_y(p.above.len() - 1).map_or(0, |(y, h)| y + h);
        (l, end)
    });
    let mut y = match &above {
        Some((_, end)) => *end,
        None => foot.max(hero).max(text_h) + 12,
    };
    let fst = field_st(t, g);
    let nst = sty(Family::Sans, Weight::Regular, field_px(g), t.dim, 0.0);
    let mut items: Vec<(i32, i32, i32, i32)> = Vec::new();
    // A short fact waiting for another to share its line.
    let mut half = false;
    for it in p.items {
        let h = match it {
            Item::Sec(_) | Item::Head(_) => SEC_H,
            Item::Stats(_) => stat_h(g),
            Item::Delete(_) => DELETE_BOX,
            Item::Song(_, Some(_)) | Item::Row { .. } | Item::Toggle(..) | Item::Related => {
                track_h(p.size)
            }
            Item::Song(..) | Item::Album(..) => g.row_h,
            Item::Field(n, v) | Item::Line(n, v) => {
                let name = text::measure(f, crate::i18n::text(n), &nst);
                let h = field_h(g, 1);
                let short = name + 12.0 + text::measure(f, v, &fst) <= HALF as f32;
                if short && matches!(it, Item::Field(..)) {
                    let x = if half { end - HALF } else { SIDE };
                    if half {
                        y -= h;
                    }
                    items.push((x, y, HALF, h));
                    half = !half;
                    y += h;
                    continue;
                }
                let n = crate::track_info::wrap(f, v, &fst, (end - FIELD_X) as f32);
                field_h(g, n.len())
            }
        };
        half = false;
        items.push((0, y, W as i32, h));
        y += h;
    }
    let body = lib5::ret_top(p.size) - top(p.size);
    let grown = grow(p, g, &mut items, body - (y + 16));
    y += grown;
    Laid {
        title,
        lh,
        sub_end,
        facts_y,
        facts_lh,
        title_px: st.size,
        stars_y,
        chips,
        items,
        above,
        h: y + 16,
    }
}

/// A page shorter than the screen shares its spare height evenly among its song and album rows,
/// each growing at most to `row_max` (the row's own height plus what `row_max` adds to `row_h`).
/// Returns the height added.
fn grow(p: &Page, g: &lib5::Geo, items: &mut [(i32, i32, i32, i32)], spare: i32) -> i32 {
    let room = (g.row_max - g.row_h).max(0);
    let mut idx: Vec<usize> = (0..items.len())
        .filter(|&i| matches!(p.items[i], Item::Song(..) | Item::Album(..)))
        .collect();
    if spare <= 0 || room == 0 || idx.is_empty() {
        return 0;
    }
    let mut add = vec![0; items.len()];
    let mut left = spare;
    // Water-fill: rows are alike, so one pass at the even share, then the remainder in turn.
    let each = (left / idx.len() as i32).min(room);
    for &i in &idx {
        add[i] = each;
        left -= each;
    }
    idx.retain(|&i| add[i] < room);
    for &i in idx.iter().cycle().take(left.max(0) as usize) {
        if add[i] < room {
            add[i] += 1;
        }
    }
    let mut shift = 0;
    for (it, a) in items.iter_mut().zip(&add) {
        it.1 += shift;
        it.3 += a;
        shift += a;
    }
    shift
}

impl Laid {
    /// The chips' and the items' boxes on screen, the page unscrolled.
    pub(crate) fn rects(&self, size: Size) -> (Vec<crate::slots::Rect>, Vec<crate::slots::Rect>) {
        let tp = top(size);
        let chips = self.chips.iter().map(|&(x, y, w)| (x, tp + y, w, CHIP_H));
        let items = self.items.iter().map(|&(x, y, w, h)| (x, tp + y, w, h));
        (chips.collect(), items.collect())
    }

    /// The screen band (y, h) of item `i`, which a swipe moves.
    pub fn item_band(&self, size: Size, scroll: i32, i: usize) -> Option<(i32, i32)> {
        let &(_, y, _, h) = self.items.get(i)?;
        Some((top(size) + y - scroll, h))
    }

    pub fn max_scroll(&self, size: Size) -> i32 {
        (self.h - (lib5::ret_top(size) - top(size))).max(0)
    }
}

/// `ink` is what `parts5::chip` answered: a chip's words take its style's ink.
fn chip_st(g: &lib5::Geo, ink: embedded_graphics::pixelcolor::Rgb888) -> text::TextStyle {
    sty(Family::Sans, Weight::SemiBold, g.chip_px, ink, 0.0)
}

pub fn hit(p: &Page, l: &Laid, x: i32, y: i32) -> Option<PageHit> {
    let tp = top(p.size);
    if lib5::on_bar(p.size, top(p.size), y) {
        return Some(match lib5::return_hit(p.size, x) {
            LibHit::PlayPause => PageHit::PlayPause,
            _ => PageHit::Return,
        });
    }
    if y < tp {
        return (y >= lib5::geo(p.size).top && x < lib5::BACK_W * 2).then_some(PageHit::Back);
    }
    let cy = y - tp + p.scroll;
    if let Some((rows, _)) = l.above.as_ref().filter(|a| cy < a.1) {
        return crate::set5::rows_hit(p.above, rows, x, cy).map(PageHit::Above);
    }
    if l.above.is_none()
        && (SIDE..SIDE + cover_size(p)).contains(&x)
        && (0..cover_size(p)).contains(&cy)
    {
        return Some(PageHit::Cover);
    }
    if p.stars.is_some() && (l.stars_y..l.stars_y + STAR).contains(&cy) {
        let x0 = SIDE + cover_size(p) + 16;
        if let Some(n) = crate::kit::star_at(x0, STAR, x) {
            return Some(PageHit::Star(n));
        }
    }
    let sub_y = l.title.len() as i32 * l.lh;
    if p.links && x >= SIDE + cover_size(p) && (sub_y - 6..l.sub_end).contains(&cy) {
        return Some(PageHit::Sub);
    }
    if let Some(i) = l
        .chips
        .iter()
        .position(|&(cx, t, w)| (cx..cx + w).contains(&x) && (t..t + CHIP_H).contains(&cy))
    {
        return Some(PageHit::Chip(i));
    }
    let i = l
        .items
        .iter()
        .position(|&(l, t, w, h)| (l..l + w).contains(&x) && (t..t + h).contains(&cy))?;
    match p.items[i] {
        Item::Song(..) if crate::rows5::more_hit(p.size, 0, x) => Some(PageHit::More(i)),
        Item::Row { del: true, .. } if x >= W as i32 - DEL_W => Some(PageHit::More(i)),
        Item::Song(..) | Item::Album(..) | Item::Row { .. } | Item::Toggle(..) | Item::Related => {
            Some(PageHit::Item(i))
        }
        Item::Delete(_) if (SIDE..W as i32 - SIDE).contains(&x) => Some(PageHit::Item(i)),
        _ => None,
    }
}

/// The three dots of "more about this song", centred on (cx, cy).
pub fn dots(c: &mut Canvas, cx: i32, cy: i32, col: embedded_graphics::pixelcolor::Rgb888) {
    for dx in [-8, 0, 8] {
        disc(c, cx + dx, cy, 5, col);
    }
}

pub fn render<'a>(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    row: &dyn Fn(i64) -> Option<&'a SongRow>,
    p: &Page,
    l: &Laid,
    now: &Playing,
) {
    let g = lib5::geo(p.size);
    crate::look::clear_page(c, t, g.top, H as i32 - g.top);
    let (tp, rt) = (top(p.size), g.foot_now());
    let sy = |y: i32| tp + y - p.scroll;
    let hero = cover_size(p);
    if let Some((rows, _)) = &l.above {
        crate::set5::draw_rows(c, t, f, p.size, p.above, rows, p.scroll, (tp, rt));
    } else if p.scroll < hero {
        match p.cover.filter(|i| i.w == hero as usize && i.h == i.w) {
            Some(img) => crate::art::draw_image(c, t, SIDE, sy(0), img, t.art_op()),
            None if p.smart => smart_tile(c, t, SIDE, sy(0), hero),
            None => lib5::cover(c, t, thumbs, p.album, p.art, SIDE, sy(0), hero),
        }
        if p.round {
            lib5::round_corners(c, t, SIDE, sy(0), hero);
        }
    }
    let tx = SIDE + hero + 16;
    let st = sty(Family::Sans, Weight::ExtraBold, l.title_px, t.ink, 0.0);
    let lh = l.lh;
    for (i, s) in l.title.iter().enumerate() {
        let y = sy(i as i32 * lh) + (st.size * 0.95) as i32;
        text::draw(c, f, tx as f32, y as f32, s.trim_end(), &st);
    }
    // On an album and a song the line under the title is its artist: it opens them.
    let ink = if p.links { t.acc } else { t.dim };
    let sub = sty(Family::Sans, Weight::Regular, g.sub_px, ink, 0.0);
    // The line sits in a 32 px box, its text in the middle.
    let y = sy(l.title.len() as i32 * lh) + (16.0 + g.sub_px * 0.35) as i32;
    let s = fit(f, p.sub, &sub, (W as i32 - SIDE - tx) as f32);
    text::draw(c, f, tx as f32, y as f32, &s, &sub);
    let mono = sty(Family::Mono, Weight::Regular, 17.0, t.dim, 0.04);
    let fy = sy(l.facts_y);
    for (i, s) in p.facts.iter().enumerate() {
        let base = (fy + i as i32 * l.facts_lh + (l.facts_lh - 20) / 2 + 15) as f32;
        text::draw(
            c,
            f,
            tx as f32,
            base,
            &fit(f, s, &mono, (W as i32 - SIDE - tx) as f32),
            &mono,
        );
    }
    if let Some(n) = p.stars {
        crate::kit::stars(c, t, tx, sy(l.stars_y + STAR / 2), 30, STAR, n, true);
    }
    for (chip, &(x, y, w)) in p.chips.iter().zip(&l.chips) {
        let y = sy(y);
        // A button scrolled nearly out of sight is gone, not a sliver under the title bar.
        if y + CHIP_H - tp < CHIP_H / 2 {
            continue;
        }
        let state = [crate::parts5::Chip::Off, crate::parts5::Chip::On][chip.main as usize];
        let ink = crate::parts5::chip(c, t, x, y, w, CHIP_H, state);
        if chip.plus {
            crate::icons::plus(c, (x + w / 2) as f32, (y + CHIP_H / 2) as f32, 32.0, t.ink);
            continue;
        }
        // A word wider than its button is set smaller, never cut: no label may truncate.
        let mut st = chip_st(g, ink);
        let room = (w - 8) as f32;
        st.size *= (room / text::measure(f, &chip.word, &st)).min(1.0);
        let base = (y + CHIP_H / 2) as f32 + st.size * 0.35;
        center(c, f, (x + w / 2) as f32, base, &chip.word, &st);
    }
    for (i, (it, &(x, y, w, h))) in p.items.iter().zip(&l.items).enumerate() {
        let y = sy(y);
        if y >= rt {
            break;
        }
        if y + h > tp {
            item(c, t, f, thumbs, row, g, p.size, now, it, (x, w), y, h);
            let at = |k: Option<usize>| k.and_then(|k| p.joined.get(k)) == Some(&true);
            crate::glue5::bracket(c, t, SIDE - 14, y, h, at(i.checked_sub(1)), at(Some(i)));
        }
    }
    // What scrolled up past the body's top edge is cut off: the gap under the header is bare.
    crate::look::clear_page(c, t, g.top, tp - g.top);
    lib5::header(c, t, f, p.size, p.head);
    if p.rail > 0 {
        let rail = crate::rail5::for_page(p.size, l.max_scroll(p.size));
        crate::rail5::draw_faded(
            c,
            t,
            f,
            &rail,
            crate::rail5::page_area(p.size),
            p.scroll,
            p.rail,
        );
    }
    crate::parts5::return_bar(c, t, f, thumbs, p.size, tp, now);
}

#[allow(clippy::too_many_arguments)]
fn item<'a>(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    row: &dyn Fn(i64) -> Option<&'a SongRow>,
    g: &lib5::Geo,
    size: Size,
    now: &Playing,
    it: &Item,
    (x0, w0): (i32, i32),
    y: i32,
    h: i32,
) {
    let line = |c: &mut Canvas| crate::parts5::row_rule(c, t, 0, y + h - 1, W as i32);
    // A grown row keeps its text in the middle.
    let d = (h - g.row_h).max(0) / 2;
    let sub_st = sty(Family::Sans, Weight::Regular, g.sub_px, t.dim, 0.0);
    match it {
        Item::Sec(_) | Item::Head(_) => {
            let st = sty(Family::Mono, Weight::Regular, 15.0, t.faint, 0.14);
            let s = match it {
                Item::Sec(words) => crate::i18n::text(words),
                Item::Head(s) => s,
                _ => unreachable!(),
            };
            text::draw(c, f, SIDE as f32, (y + 33) as f32, s, &st);
        }
        Item::Song(id, num) => {
            let s = row(*id);
            let name = s.map_or(crate::i18n::text("Not in the library"), |s| &s.title);
            let sec = s.and_then(|s| crate::rows5::second(size, &s.artist, &s.art, s.year));
            let r = crate::rows5::Row {
                y,
                h,
                x: (SIDE, 0),
                title: name,
                second: sec.as_deref().or_else(|| s.is_none().then_some("")),
                time: s.map_or("", |s| &s.dur),
                album: s.map_or(0, |s| s.album_id),
                art: s.map_or("", |s| &s.art),
                num: *num,
                end: crate::rows5::End::Dots,
                on: now.id == Some(*id),
                past: false,
                bars: true,
                gap: 12,
            };
            crate::rows5::song_row(c, t, f, thumbs, size, &r);
        }
        Item::Row {
            num,
            title,
            end,
            on,
            del,
        } => {
            let r = crate::rows5::Row {
                y,
                h,
                x: (SIDE, if *del { DEL_W } else { SIDE }),
                title,
                second: None,
                time: end,
                album: 0,
                art: "",
                num: Some(*num),
                end: crate::rows5::End::None,
                on: *on,
                past: false,
                bars: false,
                gap: 12,
            };
            crate::rows5::song_row(c, t, f, thumbs, size, &r);
            if *del {
                let (cx, cy) = (W as i32 - SIDE - 8, y + h / 2);
                crate::icons::close(c, cx as f32, cy as f32, 18.0, t.dim);
            }
        }
        Item::Related => {
            let st = sty(Family::Sans, Weight::SemiBold, g.title_px, t.acc, 0.0);
            text::draw(
                c,
                f,
                SIDE as f32,
                (y + h / 2) as f32 + g.title_px * 0.35,
                crate::i18n::text("Similar songs"),
                &st,
            );
            crate::icons::chevron(
                c,
                (W as i32 - SIDE - 12) as f32,
                (y + h / 2) as f32,
                20.0,
                t.acc,
            );
        }
        Item::Toggle(name, on) => {
            let tst = sty(Family::Sans, Weight::SemiBold, g.title_px, t.ink, 0.0);
            let base = (y + h / 2) as f32 + g.title_px * 0.35;
            text::draw(c, f, SIDE as f32, base, crate::i18n::text(name), &tst);
            let (word, ink) = if *on { ("On", t.acc) } else { ("Off", t.dim) };
            let st = sty(Family::Mono, Weight::Regular, 16.0, ink, 0.06);
            right(
                c,
                f,
                (W as i32 - SIDE) as f32,
                base,
                crate::i18n::text(word),
                &st,
            );
            line(c);
        }
        Item::Album(id, name, sub) => {
            let cy = y + (h - g.cover) / 2;
            lib5::cover(c, t, thumbs, *id, name, SIDE, cy, g.cover);
            let x = g.text_x() as f32;
            let w = (W as i32 - SIDE) as f32 - x;
            let st = sty(Family::Sans, Weight::SemiBold, g.title_px, t.ink, 0.0);
            let base = (y + d + g.title_base) as f32;
            text::draw(c, f, x, base, &fit(f, name, &st, w), &st);
            let base = (y + d + g.sub_base) as f32;
            text::draw(c, f, x, base, &fit(f, sub, &sub_st, w), &sub_st);
            line(c);
        }
        Item::Delete(words) => {
            let (bx, bw, by) = (SIDE, W as i32 - 2 * SIDE, y + 12);
            let r = crate::look::active().radius.min(DELETE_H / 2);
            crate::look::stroke_round(c, bx, by, bw, DELETE_H, r, t.acc, 1);
            // A word wider than the button is set smaller, never cut.
            let mut st = chip_st(g, t.ink);
            st.color = t.acc;
            st.size *= ((bw - 16) as f32 / text::measure(f, words, &st)).min(1.0);
            let base = (by + DELETE_H / 2) as f32 + st.size * 0.35;
            center(c, f, (bx + bw / 2) as f32, base, words, &st);
        }
        Item::Stats(cells) => {
            let (vs, ls) = (
                sty(Family::Sans, Weight::Bold, g.sub_px + 2.0, t.ink, 0.0),
                sty(Family::Mono, Weight::Regular, 14.0, t.faint, 0.12),
            );
            let cw =
                (W as i32 - 2 * SIDE - 8 * (cells.len() as i32 - 1)) / cells.len().max(1) as i32;
            for (i, (v, l)) in cells.iter().enumerate() {
                let x = (SIDE + i as i32 * (cw + 8)) as f32;
                let base = y + 14 + (vs.size * 0.95) as i32;
                text::draw(c, f, x, base as f32, &fit(f, v, &vs, cw as f32), &vs);
                let l = crate::i18n::text(l);
                text::draw(c, f, x, (base + 18) as f32, &fit(f, l, &ls, cw as f32), &ls);
            }
            line(c);
        }
        Item::Field(name, value) | Item::Line(name, value) => {
            let st = field_st(t, g);
            let nst = sty(Family::Sans, Weight::Regular, field_px(g), t.dim, 0.0);
            let lh = (st.size * 1.4) as i32;
            let base = y + 11 + (st.size * 0.95) as i32 + (lh - st.size as i32) / 4;
            if w0 == HALF {
                let name = crate::i18n::text(name);
                text::draw(c, f, x0 as f32, base as f32, name, &nst);
                right(c, f, (x0 + w0) as f32, base as f32, value, &st);
                crate::parts5::row_rule(c, t, x0, y + h - 1, w0);
                return;
            }
            let name = fit(
                f,
                crate::i18n::text(name),
                &nst,
                (FIELD_X - SIDE - 12) as f32,
            );
            text::draw(c, f, SIDE as f32, base as f32, &name, &nst);
            let w = (W as i32 - SIDE - FIELD_X) as f32;
            for (i, s) in crate::track_info::wrap(f, value, &st, w).iter().enumerate() {
                let y = base + i as i32 * lh;
                text::draw(c, f, FIELD_X as f32, y as f32, s.trim_end(), &st);
            }
            line(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every target answers where it is placed, scrolled or not; chips wrap inside the margins.
    #[test]
    fn taps_land_on_what_is_drawn() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let chip = |w: &str| Chip {
            word: w.into(),
            main: false,
            plus: false,
        };
        let chips = ["Like", "Add to playlist", "Album", "Artist"].map(chip);
        let mut items = vec![
            Item::Sec("ALBUMS"),
            Item::Album(1, "A".into(), "2020".into()),
        ];
        items.extend((0..12).map(|i| Item::Song(i, Some(i as u32 + 1))));
        items.push(Item::Field(
            "File",
            "/contents/MUSIC/A very long artist name/A longer album name/01 a song.flac".into(),
        ));
        for size in [Size::Big, Size::Huge] {
            let mut p = Page {
                size,
                head: "Song info",
                title: "A title that takes two lines at this width",
                sub: "Artist",
                facts: &[],
                rail: 0,
                links: true,
                bottom: false,
                round: false,
                smart: false,
                small_cover: false,
                cover: None,
                album: 0,
                art: "x",
                stars: Some(3),
                chips: &chips,
                items: &items,
                joined: &[],
                above: &[],
                scroll: 0,
            };
            let l = lay(&f, &t, &p);
            let tp = top(size);
            assert_eq!(hit(&p, &l, 30, tp - 20), Some(PageHit::Back));
            let x0 = SIDE + hero(size) + 16;
            let at = hit(&p, &l, x0 + 3 * STAR + 5, tp + l.stars_y + 10);
            assert_eq!(at, Some(PageHit::Star(4)));
            assert!(x0 + 5 * STAR <= W as i32, "five stars fit");
            for (i, &(x, y, w)) in l.chips.iter().enumerate() {
                assert!(x >= SIDE && x + w <= W as i32 - SIDE);
                assert_eq!(hit(&p, &l, x + 5, tp + y + 5), Some(PageHit::Chip(i)));
            }
            assert!(l.chips[0].1 >= l.stars_y + STAR);
            let last = l.items.len() - 1;
            assert!(l.items[last].3 > 60, "a long path wraps");
            p.scroll = l.max_scroll(size);
            assert!(p.scroll > 0);
            let y = tp + l.items[last - 1].1 - p.scroll + 10;
            assert_eq!(hit(&p, &l, 240, y), Some(PageHit::Item(last - 1)));
            assert_eq!(hit(&p, &l, 470, y), Some(PageHit::More(last - 1)));
            assert_eq!(hit(&p, &l, 470, 795), Some(PageHit::PlayPause));
            assert_eq!(hit(&p, &l, 100, 795), Some(PageHit::Return));
        }
    }

    /// Both sizes put the actions below the cover, including playlists with Edit.

    #[test]
    fn chip_row_fills_the_width_under_the_cover() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let chip = |w: &str, plus| Chip {
            word: w.into(),
            main: w == "Play",
            plus,
        };
        for size in [Size::Big, Size::Huge] {
            for n in [3, 4] {
                let all = [
                    chip("Play", false),
                    chip("Shuffle", false),
                    chip("", true),
                    chip("Rules", false),
                ];
                let p = Page {
                    size,
                    head: "Playlist",
                    title: "Walk home",
                    sub: "",
                    facts: &[],
                    rail: 0,
                    links: false,
                    bottom: false,
                    round: false,
                    smart: false,
                    small_cover: false,
                    cover: None,
                    album: 0,
                    art: "x",
                    stars: None,
                    chips: &all[..n],
                    items: &[],
                    joined: &[],
                    above: &[],
                    scroll: 0,
                };
                let l = lay(&f, &t, &p);
                let (y0, x0) = (l.chips[0].1, l.chips[0].0);
                let right = l.chips.last().map(|c| c.0 + c.2);
                assert!(l.chips.iter().all(|c| c.1 == y0), "one row");
                assert_eq!(right, Some(W as i32 - SIDE), "fills the row");
                assert_eq!(x0, SIDE);
                assert!(y0 >= hero(size));
                assert_eq!(l.chips[0].2, l.chips[1].2);
                assert!(l.chips[0].2 > l.chips[2].2 && l.chips[2].2 > CHIP_H);
                for (i, &(x, y, w)) in l.chips.iter().enumerate() {
                    let at = hit(&p, &l, x + w / 2, top(size) + y + CHIP_H / 2);
                    assert_eq!(at, Some(PageHit::Chip(i)));
                }
            }
        }
    }

    /// A page shorter than the screen grows its rows to fill it, none past `row_max`, and a tap
    /// lands on the row as drawn; a page that already fills the screen keeps its heights.
    #[test]
    fn a_short_page_fills_the_body() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        for size in [Size::Big, Size::Huge] {
            let g = lib5::geo(size);
            let body = lib5::ret_top(size) - top(size);
            let page = |items: &[Item]| {
                let p = Page {
                    size,
                    head: "Album",
                    title: "T",
                    sub: "",
                    facts: &[],
                    rail: 0,
                    links: false,
                    bottom: false,
                    round: false,
                    smart: false,
                    small_cover: false,
                    cover: None,
                    album: 0,
                    art: "x",
                    stars: None,
                    chips: &[],
                    items,
                    joined: &[],
                    above: &[],
                    scroll: 0,
                };
                let l = lay(&f, &t, &p);
                (p.items.to_vec(), l)
            };
            let few: Vec<Item> = (0..3)
                .map(|i| Item::Album(i, "A".into(), "2020".into()))
                .collect();
            let (items, l) = page(&few);
            assert!(
                l.items.iter().all(|r| r.3 <= g.row_max),
                "none past row_max"
            );
            assert!(l.items.iter().all(|r| r.3 > g.row_h), "all grew");
            let p = Page {
                size,
                head: "",
                title: "T",
                sub: "",
                facts: &[],
                rail: 0,
                links: false,
                bottom: false,
                round: false,
                smart: false,
                small_cover: false,
                cover: None,
                album: 0,
                art: "x",
                stars: None,
                chips: &[],
                items: &items,
                joined: &[],
                above: &[],
                scroll: 0,
            };
            let last = l.items[2];
            let y = top(size) + last.1 + last.3 - 4;
            assert_eq!(hit(&p, &l, 240, y), Some(PageHit::Item(2)));
            // Enough rows to fill the body leave nothing to share out.
            let many: Vec<Item> = (0..12)
                .map(|i| Item::Album(i, "A".into(), "2020".into()))
                .collect();
            let (_, l) = page(&many);
            assert!(l.items.iter().all(|r| r.3 == g.row_h));
            // Few enough that every row hits its cap: the rows end short of the body.
            let (_, l) = page(&few[..1]);
            assert_eq!(l.items[0].3, g.row_max);
            assert!(l.h < body);
            // In between, the body is filled exactly.
            let some: Vec<Item> = (0..4)
                .map(|i| Item::Album(i, "A".into(), "2020".into()))
                .collect();
            let (_, l) = page(&some);
            let (a, b) = (l.items[0], l.items[3]);
            assert!(b.1 + b.3 + 16 == l.h && l.h <= body && a.3 <= g.row_max);
        }
    }
}

#[cfg(test)]
mod play_for_tests {
    use super::*;
    use crate::set5::{Kind, Row};

    fn rows(over: bool) -> Vec<Row> {
        let row = |label: &str, sub: &str, kind| Row {
            label: label.into(),
            sub: sub.into(),
            kind,
        };
        let w = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut r = vec![row(
            "How long",
            "",
            Kind::Pick(w(&["15 min", "30 min", "60 min", "Other"]), 3),
        )];
        r.push(row("", "", Kind::Stepper("10 min".into())));
        if over {
            r.push(row(
                "From",
                "",
                Kind::Pick(w(&["The Complete Village Vanguard Recordings, 1961"]), 0),
            ));
            r.push(row(
                "",
                "",
                Kind::Pick(w(&["Library", "Forgotten", "Unplayed"]), usize::MAX),
            ));
        } else {
            r.push(row(
                "From",
                "",
                Kind::Pick(w(&["Library", "Forgotten", "Unplayed"]), 0),
            ));
        }
        r.push(row("17:20", "1 song", Kind::Total));
        r.push(row(
            "Nothing here is as short as 10 minutes.",
            "",
            Kind::Note,
        ));
        r.push(row(
            "",
            "",
            Kind::Actions(w(&["Play", "Mix again", "Save"])),
        ));
        r
    }

    /// Every target of the header answers where it is drawn, scrolled or not; the cover's old
    /// place is not the cover; songs below still answer.
    #[test]
    fn the_header_answers_where_it_is_drawn() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let items: Vec<Item> = (0..8).map(|i| Item::Song(i, None)).collect();
        for size in [Size::Big, Size::Huge] {
            for over in [false, true] {
                let above = rows(over);
                for scroll in [0, 90] {
                    let p = Page {
                        size,
                        head: "Play for…",
                        title: "",
                        sub: "",
                        facts: &[],
                        rail: 0,
                        links: false,
                        bottom: false,
                        round: false,
                        smart: false,
                        small_cover: false,
                        cover: None,
                        album: 0,
                        art: "",
                        stars: None,
                        chips: &[],
                        items: &items,
                        joined: &[],
                        above: &above,
                        scroll,
                    };
                    let l = lay(&f, &t, &p);
                    let (tp, rt) = (top(size), lib5::ret_top(size));
                    let (a, _) = l.above.as_ref().unwrap();
                    let mut boxes = Vec::new();
                    for i in 0..above.len() {
                        for (k, (x, y, w, h)) in a.opt_rects(i).into_iter().enumerate() {
                            assert!(x >= SIDE && x + w <= W as i32 - SIDE, "{size:?} row {i}");
                            assert!(h >= 56, "{size:?} row {i} is {h} high");
                            let sy = tp + y - scroll;
                            if sy >= tp && sy + h <= rt {
                                let got = hit(&p, &l, x + w / 2, sy + h / 2);
                                let want = PageHit::Above(crate::set5::SetHit::Opt(i, k));
                                assert_eq!(got, Some(want), "{size:?} scroll {scroll} row {i}");
                            }
                            boxes.push((x, y, w, h));
                        }
                    }
                    for (n, a) in boxes.iter().enumerate() {
                        for b in &boxes[n + 1..] {
                            let apart = a.0 + a.2 <= b.0
                                || b.0 + b.2 <= a.0
                                || a.1 + a.3 <= b.1
                                || b.1 + b.3 <= a.1;
                            assert!(apart, "{size:?} {a:?} overlaps {b:?}");
                        }
                    }
                    if scroll == 0 {
                        assert_ne!(hit(&p, &l, SIDE + 10, tp + 10), Some(PageHit::Cover));
                    }
                    let (_, its) = l.rects(size);
                    for (i, &(x, y, w, h)) in its.iter().enumerate() {
                        let sy = y - scroll;
                        if sy >= tp && sy + h <= rt {
                            assert_eq!(hit(&p, &l, x + 100, sy + h / 2), Some(PageHit::Item(i)));
                            assert_eq!(hit(&p, &l, x + w - 20, sy + h / 2), Some(PageHit::More(i)));
                        }
                    }
                }
            }
        }
    }
}
