//! v0.5's page: a header, a cover with its name, buttons, and what belongs to it, all in one
//! scrolling column (`docs/PLAN_v0.5.md` P3, the playable board's album, artist and Song info
//! screens). The app fills [`Page`]; nothing here knows which of them it is drawing.
//!
//! [`lay`] places everything once; [`render`] and [`hit`] read what it placed.

use crate::canvas::{Canvas, H, W};
use crate::lib5::{self, LibHit, Playing, Thumbs, SIDE};
use crate::model::SongRow;
use crate::np5::Size;
use crate::set5::Glyph;
use crate::sizes::tall;
use crate::slots::Rect;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center_in, disc, fill_rect, fit, right, shrink, sty};

const SEC_H: i32 = 48;
/// A thumb-sized row under the artwork.
const CHIP_H: i32 = 72;
/// An info page is for its facts: its buttons are lower (the board, 12-21).
const INFO_CHIP_H: i32 = 56;
/// The second row, for what waits.
const LOW_CHIP_H: i32 = 60;
/// Beside the cover, or at the end of a bare page's line.
const SIDE_CHIP_H: i32 = STAR_H;
const BARE_SIDE_W: i32 = 140;
const CHIP_GAP: i32 = 8;
/// The "…" at a song row's right end.
pub const MORE_W: i32 = crate::rows5::MORE_W;
/// The stars fill the width beside the cover, at the foot of its box.
const STAR_H: i32 = 52;
/// The Moods page: air over its tiles, between them, and under them.
const TILE_AIR: [i32; 3] = [10, 8, 15];
const TILE_MIN: i32 = 132;
const TILE_MAX: i32 = 190;
/// The Delete button's height, and the box round it (12 px above and below).
pub const DELETE_H: i32 = 52;
const DELETE_BOX: i32 = DELETE_H + 24;

/// Where a button stands.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Spot {
    /// In the row under the cover.
    #[default]
    Row,
    /// In the lower row beneath that one.
    Low,
    /// Under the name, at the foot of the cover (Edit); on a bare page, after its line (Save).
    Side,
}

/// A button. It is filled when `main`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub word: String,
    pub main: bool,
    /// Drawn before the word.
    pub icon: Option<Glyph>,
    pub at: Spot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A way to another page: its icon, its words, a chevron.
    Link(Glyph, &'static str),
    /// A mood's tile, two to a line: its icon, its name, what is under it.
    Tile(Glyph, &'static str, String),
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
    /// The header is the page's name, so there is no cover and no title: `sub`, the buttons, a
    /// rule and the list. The Moods pages.
    pub bare: bool,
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

impl Page<'_> {
    fn has_side(&self) -> bool {
        self.chips.iter().any(|c| c.at == Spot::Side)
    }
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
    chips: Vec<Rect>,
    /// The end of the lowest button.
    foot: i32,
    items: Vec<Rect>,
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
    fill_rect(c, x, y, size, size, t.scale_color(tile));
    fill_rect(c, x + size / 4, y + size / 4, size / 2, size / 2, t.acc);
}

/// The page's cover, px.
fn cover_size(p: &Page) -> i32 {
    if p.bare {
        0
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
    sty(Family::Sans, crate::look::title_weight(), px, t.ink, 0.0)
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

/// Where a fact's value starts: past its name, whose letters the size sets.
fn field_x(g: &lib5::Geo) -> i32 {
    SIDE + (field_px(g) * 6.0) as i32
}

/// Half the width, for two short facts side by side.
const HALF: i32 = (W as i32 - 2 * SIDE - 32) / 2;

/// Where the words beside the cover start.
fn text_x(p: &Page) -> i32 {
    SIDE + cover_size(p) + 16
}

fn star_pitch(p: &Page) -> i32 {
    (W as i32 - SIDE - text_x(p)) / 5
}

fn chip_h(p: &Page) -> i32 {
    if p.bottom {
        INFO_CHIP_H
    } else {
        CHIP_H
    }
}

/// The buttons' boxes: the first row in equal shares, what waits (Play next, Play later) in a
/// second one under it, and a [`Spot::Side`] button at `side`.
fn buttons(p: &Page, y: i32, side: i32) -> Vec<Rect> {
    let count = |at| p.chips.iter().filter(|c| c.at == at).count() as i32;
    let share = |at| (W as i32 - 2 * SIDE - CHIP_GAP * (count(at) - 1)) / count(at);
    let end = W as i32 - SIDE;
    let mut x = [SIDE; 2];
    let mut place = |at, y, h| {
        let x = &mut x[(at == Spot::Low) as usize];
        let left = *x;
        *x += share(at) + CHIP_GAP;
        // The last one takes the odd pixels.
        let w = if *x > end { end - left } else { share(at) };
        (left, y, w, h)
    };
    let low = y + if count(Spot::Row) > 0 {
        chip_h(p) + CHIP_GAP
    } else {
        0
    };
    p.chips
        .iter()
        .map(|c| match c.at {
            Spot::Row => place(c.at, y, chip_h(p)),
            Spot::Low => place(c.at, low, LOW_CHIP_H),
            Spot::Side => {
                let x = if p.bare { end - BARE_SIDE_W } else { text_x(p) };
                (x, side, end - x, SIDE_CHIP_H)
            }
        })
        .collect()
}

/// The width at a bookmark's end that is its ×.
const DEL_W: i32 = 64;

/// A numbered song: one line, so less height than a row with an artist under it.
fn track_h(size: Size) -> i32 {
    tall(match size {
        Size::Big => 64,
        Size::Huge => 76,
    })
}

/// `s` on at most `n` lines, the last one cut.
pub(crate) fn lines(f: &FontSet, s: &str, st: &text::TextStyle, w: f32, n: usize) -> Vec<String> {
    let all = crate::widgets::wrap(f, s, st, w);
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
    let tx = text_x(p);
    let st = title_st(t, g, p);
    let two = !p.facts.is_empty() || p.bottom;
    let title = if p.bare {
        vec![]
    } else {
        lines(
            f,
            p.title,
            &st,
            (W as i32 - SIDE - tx) as f32,
            3 - two as usize,
        )
    };
    let lh = (st.size * 1.16).round() as i32;
    let sub_h = match (p.sub.is_empty(), p.bare) {
        (true, _) => 0,
        (_, true) => 10 + (field_px(g) * 1.3) as i32,
        _ => 32,
    };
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
    let text_h = if p.bottom && n > 0 {
        facts_y + 22 * n
    } else {
        sub_end + [0, 28, 44][n as usize]
    };
    let end = W as i32 - SIDE;
    let stars_y = text_h.max(hero - STAR_H);
    let side_y = if p.bare {
        0
    } else {
        (text_h + 8).max(hero - SIDE_CHIP_H)
    };
    let head = if p.stars.is_some() {
        stars_y + STAR_H
    } else if p.has_side() {
        side_y + SIDE_CHIP_H
    } else {
        text_h
    };
    let chips = buttons(p, hero.max(head) + 12, side_y);
    let foot = chips.iter().map(|c| c.1 + c.3).max().unwrap_or(0);
    let above = (!p.above.is_empty()).then(|| {
        let l = crate::set5::lay_above(f, t, p.size, p.above);
        let end = l.row_y(p.above.len() - 1).map_or(0, |(y, h)| y + h);
        (l, end)
    });
    let mut y = match &above {
        Some((_, end)) => *end,
        None if p.bare && chips.is_empty() => 0,
        None if p.bare => foot + 16,
        None => foot.max(hero).max(text_h) + 12,
    };
    let fst = field_st(t, g);
    let nst = sty(Family::Sans, Weight::Regular, field_px(g), t.dim, 0.0);
    let mut items: Vec<(i32, i32, i32, i32)> = Vec::new();
    // A short fact, or a tile, waiting for another to share its line.
    let mut half = false;
    let body = lib5::ret_top(p.size) - top(p.size);
    let tile_h = tile_h(p, body);
    for it in p.items {
        let h = match it {
            Item::Sec(_) | Item::Head(_) => SEC_H,
            Item::Stats(_) => stat_h(g),
            Item::Delete(_) => DELETE_BOX,
            Item::Song(_, Some(_)) | Item::Row { .. } | Item::Toggle(..) => track_h(p.size),
            Item::Link(..) => link_h(p.size),
            Item::Tile(..) => {
                let [over, gap, under] = TILE_AIR;
                let w = (W as i32 - 2 * SIDE - gap) / 2;
                if half {
                    items.push((SIDE + w + gap, y - under - tile_h, w, tile_h));
                } else {
                    // Under the first line there is one gap, not both airs.
                    y += if items.is_empty() { over } else { gap - under };
                    items.push((SIDE, y, w, tile_h));
                    y += tile_h + under;
                }
                half = !half;
                continue;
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
                let n = crate::widgets::wrap(f, v, &fst, (end - field_x(g)) as f32);
                field_h(g, n.len())
            }
        };
        half = false;
        items.push((0, y, W as i32, h));
        y += h;
    }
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
        foot,
        items,
        above,
        h: y + 16,
    }
}

fn link_h(size: Size) -> i32 {
    tall(match size {
        Size::Big => 84,
        Size::Huge => 96,
    })
}

/// A tile's height: the Moods page fills the screen exactly, down to the return bar.
fn tile_h(p: &Page, body: i32) -> i32 {
    let tiles = p.items.iter().filter(|i| matches!(i, Item::Tile(..)));
    let rows = (tiles.count() as i32 + 1) / 2;
    if rows == 0 {
        return 0;
    }
    let links = p.items.iter().filter(|i| matches!(i, Item::Link(..)));
    let [over, gap, under] = TILE_AIR;
    let rest = over + gap * (rows - 1) + under + link_h(p.size) * links.count() as i32 + 16;
    ((body - rest) / rows).clamp(TILE_MIN, TILE_MAX)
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
        let on = |r: &[Rect]| r.iter().map(|&(x, y, w, h)| (x, tp + y, w, h)).collect();
        (on(&self.chips), on(&self.items))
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
    if p.stars.is_some() && (l.stars_y..l.stars_y + STAR_H).contains(&cy) {
        if let Some(n) = crate::kit::star_at(text_x(p), star_pitch(p), x) {
            return Some(PageHit::Star(n));
        }
    }
    if let Some(i) = l
        .chips
        .iter()
        .position(|&(cx, t, w, h)| (cx..cx + w).contains(&x) && (t..t + h).contains(&cy))
    {
        return Some(PageHit::Chip(i));
    }
    // 52 px for a finger at least, into the title above it: that one does nothing.
    let sub_y = (l.title.len() as i32 * l.lh - 6).min(l.sub_end - 52);
    if p.links && x >= SIDE + cover_size(p) && (sub_y..l.sub_end).contains(&cy) {
        return Some(PageHit::Sub);
    }
    let i = l
        .items
        .iter()
        .position(|&(l, t, w, h)| (l..l + w).contains(&x) && (t..t + h).contains(&cy))?;
    match p.items[i] {
        Item::Song(..) if crate::rows5::more_hit(p.size, 0, x) => Some(PageHit::More(i)),
        Item::Row { del: true, .. } if x >= W as i32 - DEL_W => Some(PageHit::More(i)),
        Item::Song(..)
        | Item::Album(..)
        | Item::Row { .. }
        | Item::Toggle(..)
        | Item::Link(..)
        | Item::Tile(..) => Some(PageHit::Item(i)),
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
        let art = |c: &mut Canvas| match p.cover.filter(|i| i.w == hero as usize && i.h == i.w) {
            Some(img) => crate::art::rounded(c, (SIDE, sy(0), hero, hero), |c| {
                crate::art::draw_image(c, t, SIDE, sy(0), img, t.art_op())
            }),
            None if p.smart => smart_tile(c, t, SIDE, sy(0), hero),
            None => lib5::cover(c, t, thumbs, p.album, p.art, SIDE, sy(0), hero),
        };
        match p.round {
            true => lib5::round_cover(c, t.bg, (SIDE, sy(0), hero), art),
            false => art(c),
        }
    }
    let tx = if p.bare { SIDE } else { text_x(p) };
    let st = sty(
        Family::Sans,
        crate::look::title_weight(),
        l.title_px,
        t.ink,
        0.0,
    );
    let lh = l.lh;
    for (i, s) in l.title.iter().enumerate() {
        let y = sy(i as i32 * lh) + (st.size * 0.95) as i32;
        text::draw(c, f, tx as f32, y as f32, s.trim_end(), &st);
    }
    // On an album and a song the line under the title is its artist: it opens them.
    let ink = if p.links { t.acc } else { t.dim };
    let px = if p.bare { field_px(g) } else { g.sub_px };
    let sub = sty(Family::Sans, Weight::Regular, px, ink, 0.0);
    // The line sits in a 32 px box, its text in the middle; on a bare page level with its button,
    // or 8 px under the header.
    let (y, end) = if p.bare && p.has_side() {
        let y = sy(SIDE_CHIP_H / 2) + (px * 0.35) as i32;
        (y, W as i32 - SIDE - BARE_SIDE_W - 16)
    } else if p.bare {
        (sy(8) + px as i32, W as i32 - SIDE)
    } else {
        let y = sy(l.title.len() as i32 * lh) + (16.0 + px * 0.35) as i32;
        (y, W as i32 - SIDE)
    };
    // A rule is ours, so it is read whole; an artist's name is cut like any other.
    let sub = if p.smart {
        shrink(f, p.sub, &sub, (end - tx) as f32)
    } else {
        sub
    };
    let s = fit(f, p.sub, &sub, (end - tx) as f32);
    text::draw(c, f, tx as f32, y as f32, &s, &sub);
    let mono = sty(Family::Mono, Weight::Regular, 17.0, t.dim, 0.04);
    let fy = sy(l.facts_y);
    for (i, s) in p.facts.iter().enumerate() {
        let base = (fy + i as i32 * l.facts_lh + (l.facts_lh - 20) / 2 + 15) as f32;
        let w = (W as i32 - SIDE - tx) as f32;
        let mono = shrink(f, s, &mono, w);
        text::draw(c, f, tx as f32, base, &fit(f, s, &mono, w), &mono);
    }
    if let Some(n) = p.stars {
        for i in 0..5 {
            // Each at the left of its share, so the first is under the name.
            let cx = (tx + i * star_pitch(p) + 15) as f32;
            let cy = sy(l.stars_y + STAR_H / 2) as f32;
            crate::icons::star(c, cx, cy, 30.0, t.acc, i < n as i32);
        }
    }
    for (chip, &(x, y, w, h)) in p.chips.iter().zip(&l.chips) {
        let y = sy(y);
        // A button scrolled nearly out of sight is gone, not a sliver under the title bar.
        if y + h - tp < h / 2 {
            continue;
        }
        // The main one is the Play bar, `skin.shuffle`'s as the Library's Shuffle is.
        let ink = match chip.main {
            true => crate::parts5::shuffle(c, t, x, y, w, h),
            false => crate::parts5::chip(c, t, x, y, w, h, crate::parts5::Chip::Off),
        };
        if let Some(icon) = chip.icon {
            let st = sty(Family::Sans, Weight::Bold, g.sub_px, ink, 0.0);
            let icon = (crate::set5::icon_of(icon), ink, 24);
            crate::parts5::icon_word(c, f, (x, y, w, h), icon, &chip.word, st, (8, 8));
            continue;
        }
        let st = chip_st(g, ink);
        let base = (y + h / 2) as f32 + st.size * 0.35;
        center_in(c, f, (x + 4, w - 8), base, &chip.word, &st);
    }
    if p.bare && l.foot > 0 {
        crate::parts5::row_rule(c, t, 0, sy(l.foot) + 15, W as i32);
    }
    for (i, (it, &(x, y, w, h))) in p.items.iter().zip(&l.items).enumerate() {
        let y = sy(y);
        if y >= rt {
            break;
        }
        // Tiles have no rule of their own: what follows them brings one.
        let after_tile = i > 0 && matches!(p.items[i - 1], Item::Tile(..));
        if after_tile && !matches!(it, Item::Tile(..)) && y >= tp {
            crate::parts5::row_rule(c, t, 0, y - 1, W as i32);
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
    let face = crate::parts5::row_family();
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
                round: false,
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
                round: false,
            };
            crate::rows5::song_row(c, t, f, thumbs, size, &r);
            if *del {
                let (cx, cy) = (W as i32 - SIDE - 8, y + h / 2);
                crate::icons::close(c, cx as f32, cy as f32, 18.0, t.dim);
            }
        }
        Item::Link(icon, name) => {
            let t = &crate::parts5::row_back(c, t, y, h, false);
            let cy = (y + h / 2) as f32;
            crate::set5::glyph_px(c, *icon, (SIDE + 14) as f32, cy, 28.0, t.acc);
            let st = sty(face, crate::look::row_weight(), g.title_px, t.ink, 0.0);
            let base = cy + g.title_px * 0.35;
            let name = crate::i18n::text(name);
            text::draw(c, f, (SIDE + 44) as f32, base, name, &st);
            crate::icons::chevron(c, (W as i32 - SIDE - 12) as f32, cy, 20.0, t.dim);
            line(c);
        }
        Item::Tile(icon, name, sub) => {
            let t = &match crate::parts5::dressed_button(c, t, (x0, y, w0, h), false) {
                Some(words) => words,
                None => {
                    crate::parts5::tile(c, (x0, y, w0, h), t.panel);
                    crate::parts5::tile_edge(c, (x0, y, w0, h), t.line, 1);
                    *t
                }
            };
            let (x, w) = (x0 + 16, (w0 - 32) as f32);
            crate::set5::glyph_px(c, *icon, (x + 15) as f32, (y + 32) as f32, 30.0, t.acc);
            let px = field_px(g);
            let sst = sty(Family::Sans, Weight::Regular, px, t.dim, 0.0);
            let base = (y + h - 15) as f32 - px * 0.3;
            text::draw(c, f, x as f32, base, &fit(f, sub, &sst, w), &sst);
            let nst = sty(Family::Sans, Weight::Bold, g.title_px - 2.0, t.ink, 0.0);
            let name = fit(f, crate::i18n::text(name), &nst, w);
            text::draw(c, f, x as f32, base - px * 1.45, &name, &nst);
        }
        Item::Toggle(name, on) => {
            let t = &crate::parts5::row_back(c, t, y, h, false);
            let tst = sty(face, crate::look::row_weight(), g.title_px, t.ink, 0.0);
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
            let plain = t;
            let t = &crate::parts5::row_back(c, t, y, h, false);
            let mut sub_st = sub_st;
            sub_st.color = t.dim;
            let cy = y + (h - g.cover) / 2;
            lib5::cover(c, plain, thumbs, *id, name, SIDE, cy, g.cover);
            let x = g.text_x() as f32;
            let w = (W as i32 - SIDE) as f32 - x;
            let st = sty(face, crate::look::row_weight(), g.title_px, t.ink, 0.0);
            let base = (y + d + g.title_base) as f32;
            let shown = crate::song_lists::album_shown(name);
            text::draw(c, f, x, base, &fit(f, shown, &st, w), &st);
            let base = (y + d + g.sub_base) as f32;
            text::draw(c, f, x, base, &fit(f, sub, &sub_st, w), &sub_st);
            line(c);
        }
        Item::Delete(words) => {
            let (bx, bw, by) = (SIDE, W as i32 - 2 * SIDE, y + 12);
            let r = crate::look::active().radius.min(DELETE_H / 2);
            crate::look::stroke_round(c, bx, by, bw, DELETE_H, r, t.acc, 1);
            let st = chip_st(g, t.acc);
            let base = (by + DELETE_H / 2) as f32 + st.size * 0.35;
            center_in(c, f, (bx + 8, bw - 16), base, words, &st);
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
                let vs = shrink(f, v, &vs, cw as f32);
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
                (field_x(g) - SIDE - 12) as f32,
            );
            text::draw(c, f, SIDE as f32, base as f32, &name, &nst);
            let w = (W as i32 - SIDE - field_x(g)) as f32;
            for (i, s) in crate::widgets::wrap(f, value, &st, w).iter().enumerate() {
                let y = base + i as i32 * lh;
                text::draw(c, f, field_x(g) as f32, y as f32, s.trim_end(), &st);
            }
            line(c);
        }
    }
}

#[cfg(test)]
#[path = "page5_tests.rs"]
mod tests;
