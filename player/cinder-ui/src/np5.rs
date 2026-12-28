//! v0.5's Now Playing (`docs/PLAN_v0.5.md` P2), drawn from the 2026-11-24 boards
//! (`docs/design/v0.5/NowPlaying.dc.html` for Big, `ProposalHugeNP.dc.html` for Huge).
//!
//! What changed from v0.4's: the title is bigger; the seek bar
//! always shows its thumb; the toolbar is icons alone and its slots are the owner's choice (default
//! Library, Up Next, Bluetooth, Places); and a tap on the title block opens this song's actions
//! (`Hit::Info`). The status bar is the app's, as on every screen.
//!
//! Every number lives in [`Geo`], and [`layout`] and [`render`] both read it, so a target cannot
//! drift from what is drawn. The `Layout`, `Hit` and `Shape` types are v0.4's, so the tap code is
//! the same code.

use crate::canvas::{Canvas, W};
use crate::icons;
use crate::look::parts::{self as look, T_ARTIST, T_RAIL, T_TIMES, T_TITLE};
use crate::now_playing::{Hit, Layout, NowPlaying, Rail, Shape};
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{fill_rect, right, stroke_rect, sty};
use embedded_graphics::pixelcolor::Rgb888;

/// Big is the default, with letters the stock player's size or larger (owner 12-13; `lib5::BIG`);
/// Huge is for anyone who wants it bigger still, or needs it. (Compact is v0.4's screen.)
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Size {
    #[default]
    Big,
    Huge,
}

/// Look ▸ Cover: what fills the cover's band. Crop is the width of the screen, so the cover's top
/// and bottom go; Whole keeps all of it, with the sides black.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Cover {
    /// The whole cover at both sizes: at Big it is the screen's width, 480 × 480 (owner 12-01).
    #[default]
    BySize,
    Crop,
    Whole,
}

/// How Now Playing is laid out: its size, whether its cover is cropped, and Night's own layout (a
/// small cover with the song beside it, and nothing bright above the controls).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shown {
    pub size: Size,
    pub crop: bool,
    pub small: bool,
    /// The other device has the transport (USB-DAC, the receiver): shuffle, previous, next, repeat
    /// and like do nothing, so they go, and Play is Stop.
    pub ends: bool,
}

pub fn shown(size: Size, cover: Cover) -> Shown {
    let crop = match cover {
        Cover::BySize | Cover::Whole => false,
        Cover::Crop => true,
    };
    Shown {
        size,
        crop,
        small: false,
        ends: false,
    }
}

crate::sizes::size_table! {
    /// One size's numbers, straight off its board, and how far a theme may move each (T3).
    pub(crate) struct Geo {
        top: i32 = 0..=120,
        /// The cover's band: its top and height. [`cover_rect`] says how much of the width it takes.
        cover_top: i32 = 0..=400,
        cover_h: i32 = 120..=760,
        title_top: i32 = 0..=780,
        title_px: f32 = 12..=72,
        title_lh: i32 = 16..=88,
        artist_px: f32 = 12..=40,
        heart: i32 = 44..=120,
        heart_icon: f32 = 16..=72,
        /// The seek bar's band, top and bottom: all of it takes a drag.
        rail_top: i32 = 0..=780,
        rail_bot: i32 = 0..=800,
        rail_h: i32 = 2..=16,
        thumb: i32 = 8..=48,
        times_px: f32 = 12..=32,
        times_base: i32 = 0..=800,
        row_top: i32 = 0..=800,
        row_h: i32 = 56..=200,
        /// Shuffle and repeat, previous and next, and Play: (target, icon) in px.
        side_w: i32 = 44..=160,
        side_icon: f32 = 16..=96,
        skip_w: i32 = 44..=160,
        skip_icon: f32 = 16..=96,
        play_w: i32 = 44..=200,
        play_icon: f32 = 16..=120,
        bar_top: i32 = 0..=800,
        bar_icon: f32 = 16..=64,
        /// Night's small cover.
        small: i32 = 64..=320,
    }
}

impl Geo {
    fn cover(&self) -> (i32, i32) {
        (self.cover_top, self.cover_h)
    }
    fn rail_band(&self) -> (i32, i32) {
        (self.rail_top, self.rail_bot)
    }
    /// shuffle, prev, play, next, repeat: (target, icon) in px.
    fn buttons(&self) -> [(i32, f32); 5] {
        let (side, skip) = ((self.side_w, self.side_icon), (self.skip_w, self.skip_icon));
        [side, skip, (self.play_w, self.play_icon), skip, side]
    }
}

// The prototype's numbers (12-01): the whole cover, 480 × 480, and the controls in what is left.
// The times are small and at the ends, so Play and the skips reach up between them (owner 12-14).
pub(crate) const BIG: Geo = Geo {
    top: 36,
    cover_top: 36,
    cover_h: 480,
    title_top: 516,
    title_px: 34.0,
    title_lh: 38,
    artist_px: 24.0,
    heart: 60,
    heart_icon: 34.0,
    rail_top: 585,
    rail_bot: 613,
    rail_h: 8,
    thumb: 26,
    times_px: 20.0,
    times_base: 632,
    row_top: 617,
    row_h: 100,
    side_w: 64,
    side_icon: 38.0,
    skip_w: 100,
    skip_icon: 68.0,
    play_w: 100,
    play_icon: 60.0,
    bar_top: 724,
    bar_icon: 38.0,
    small: 136,
};

// Look ▸ Cover ▸ Crop at Big: a 404 px band of the cover, so the controls get more room.
pub(crate) const BIG_CROP: Geo = Geo {
    top: 36,
    cover_top: 36,
    cover_h: 404,
    title_top: 450,
    title_px: 38.0,
    title_lh: 44,
    artist_px: 26.0,
    heart: 72,
    heart_icon: 40.0,
    rail_top: 534,
    rail_bot: 566,
    rail_h: 8,
    thumb: 28,
    times_px: 20.0,
    times_base: 585,
    row_top: 581,
    row_h: 120,
    side_w: 72,
    side_icon: 41.0,
    skip_w: 98,
    skip_icon: 70.0,
    play_w: 120,
    play_icon: 70.0,
    bar_top: 716,
    bar_icon: 40.0,
    small: 136,
};

pub(crate) const HUGE: Geo = Geo {
    top: 36,
    cover_top: 36,
    cover_h: 328,
    title_top: 374,
    title_px: 47.0,
    title_lh: 52,
    artist_px: 30.0,
    heart: 70,
    heart_icon: 48.0,
    rail_top: 464,
    rail_bot: 510,
    rail_h: 10,
    thumb: 28,
    times_px: 26.0,
    times_base: 537,
    row_top: 551,
    row_h: 132,
    side_w: 70,
    side_icon: 49.0,
    skip_w: 98,
    skip_icon: 70.0,
    play_w: 124,
    play_icon: 72.0,
    bar_top: 696,
    bar_icon: 48.0,
    small: 160,
};

/// The size table's column for `v`: Big, Big cropped, Huge.
pub(crate) fn col(v: Shown) -> usize {
    match (v.size, v.crop) {
        (Size::Big, false) => 0,
        (Size::Big, true) => 1,
        (Size::Huge, _) => 2,
    }
}

/// The active theme's numbers for `v` (Cinder's unless it sets any).
fn geo(v: Shown) -> &'static Geo {
    &crate::look::active().sizes.now_playing[col(v)]
}

/// The active theme's slots for `v`, without the controls that do nothing where `v` ends a source.
fn slots(v: Shown) -> Slots {
    let mut s = crate::look::active().sizes.np_slots[col(v)];
    if v.ends {
        s.extras = Extras::Gone;
        s.gone |= none::PREV | none::NEXT;
    }
    s
}

const SIDE: i32 = 24;

/// What a toolbar slot opens. The owner picks two to five.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Library,
    UpNext,
    Bluetooth,
    Places,
    Sound,
    Sleep,
    Lyrics,
    Settings,
    Shelf,
    Radio,
}

impl Tool {
    pub const ALL: [Tool; 10] = [
        Tool::Library,
        Tool::UpNext,
        Tool::Bluetooth,
        Tool::Places,
        Tool::Sound,
        Tool::Sleep,
        Tool::Lyrics,
        Tool::Settings,
        Tool::Shelf,
        Tool::Radio,
    ];
    /// The default bar (owner 11-24: library in the bar, Places for the rest).
    pub const DEFAULT: [Tool; 4] = [Tool::Library, Tool::UpNext, Tool::Bluetooth, Tool::Places];

    pub fn label(self) -> &'static str {
        crate::i18n::text(match self {
            Tool::Library => "Library",
            Tool::UpNext => "Up Next",
            Tool::Bluetooth => "Bluetooth",
            Tool::Places => "Places",
            Tool::Sound => "Sound",
            Tool::Sleep => "Sleep",
            Tool::Lyrics => "Lyrics",
            Tool::Settings => "Settings",
            Tool::Shelf => "Shelf",
            Tool::Radio => "Radio",
        })
    }

    /// As the settings file stores it.
    pub fn token(self) -> &'static str {
        match self {
            Tool::Library => "library",
            Tool::UpNext => "upnext",
            Tool::Bluetooth => "bluetooth",
            Tool::Places => "places",
            Tool::Sound => "sound",
            Tool::Sleep => "sleep",
            Tool::Lyrics => "lyrics",
            Tool::Settings => "settings",
            Tool::Shelf => "shelf",
            Tool::Radio => "radio",
        }
    }

    pub fn from_token(s: &str) -> Option<Tool> {
        Tool::ALL.iter().copied().find(|t| t.token() == s.trim())
    }

    pub fn sign(self) -> crate::sheet5::Icon {
        match self {
            Tool::Library => icons::books,
            Tool::UpNext => icons::queue,
            Tool::Bluetooth => icons::bt,
            Tool::Places => icons::library,
            Tool::Sound => icons::eq,
            Tool::Sleep => icons::moon,
            Tool::Lyrics => icons::list_view,
            Tool::Settings => icons::settings,
            Tool::Shelf => icons::bookmark,
            Tool::Radio => icons::radio,
        }
    }

    pub(crate) fn icon(
        self,
        c: &mut Canvas,
        cx: f32,
        cy: f32,
        s: f32,
        col: embedded_graphics::pixelcolor::Rgb888,
    ) {
        self.sign()(c, cx, cy, s, col)
    }
}

/// The transport row, left to right: each control, its centre, its target's width and its icon.
/// Shuffle and repeat trade ends when the theme says; with them moved out (`extras`) the row is
/// previous, Play and next. Centres are a theme's pitch about the middle, or the buttons spread
/// edge to edge 10 px in.
fn row(g: &Geo, s: &Slots) -> Vec<(Hit, i32, i32, f32)> {
    let b = g.buttons();
    let (a, z) = match s.swap_ends {
        false => (Hit::Shuffle, Hit::Repeat),
        true => (Hit::Repeat, Hit::Shuffle),
    };
    let all = [
        (a, b[0]),
        (Hit::Prev, b[1]),
        (Hit::PlayPause, b[2]),
        (Hit::Next, b[3]),
        (z, b[4]),
    ];
    let keep: Vec<(Hit, (i32, f32))> = all
        .into_iter()
        .filter(|(h, _)| s.extras == Extras::Row || !matches!(h, Hit::Shuffle | Hit::Repeat))
        .filter(|(h, _)| !s.gone_hit(*h) && !s.gone(none::TRANSPORT))
        .collect();
    let n = keep.len() as i32;
    let total: i32 = keep.iter().map(|k| k.1 .0).sum();
    // One control alone stands in the middle; none leaves no row.
    let gap = if n > 1 {
        (W as i32 - 20 - total) / (n - 1)
    } else {
        0
    };
    let mut x = 10;
    keep.iter()
        .enumerate()
        .map(|(i, &(h, (w, icon)))| {
            let cx = match s.pitch {
                _ if s.column.is_some() => s.column.map_or(0, |c| c.0),
                _ if n == 1 => W as i32 / 2,
                Some(p) => W as i32 / 2 + (i as i32 - n / 2) * p,
                None => x + w / 2,
            };
            x += w + gap;
            (h, cx, w, icon)
        })
        .collect()
}

/// Each control's centre row: the row's middle, or down the column, each in a box as tall as it
/// is wide.
fn centres_y(g: &Geo, s: &Slots, r: &[(Hit, i32, i32, f32)]) -> Vec<i32> {
    match s.column {
        None => vec![g.row_top + g.row_h / 2; r.len()],
        Some((_, mut y)) => r
            .iter()
            .map(|&(_, _, w, _)| {
                y += w;
                y - w / 2
            })
            .collect(),
    }
}

/// The transport's box: x, y, w, h (nothing when it is gone).
pub(crate) fn transport_box(g: &Geo, s: &Slots) -> Rect {
    let r = row(g, s);
    let (Some(first), Some(last)) = (r.first(), r.last()) else {
        return (0, 0, 0, 0);
    };
    if s.column.is_some() {
        let ws = r.iter().map(|k| k.2);
        let wide = ws.clone().max().unwrap_or(0);
        return (first.1 - wide / 2, g.row_top, wide, ws.sum());
    }
    let (x0, x1) = (first.1 - first.2 / 2, last.1 + last.2 / 2);
    (
        x0,
        g.row_top + g.row_h / 2 - g.play_w / 2,
        x1 - x0,
        g.play_w,
    )
}

/// The toolbar's slots: the listener's buttons, then shuffle, like and repeat when a theme puts
/// them there (Big Art). Each slot's left edge and width.
fn bar_slots(s: &Slots, tools: usize) -> (i32, Vec<(i32, i32)>) {
    let n = tools.clamp(2, 5) as i32;
    let all = n + if s.extras == Extras::Toolbar { 3 } else { 0 };
    let cells = (0..all)
        .map(|i| {
            (
                i * W as i32 / all,
                (i + 1) * W as i32 / all - i * W as i32 / all,
            )
        })
        .collect();
    (n, cells)
}

/// Shuffle, like and repeat where a theme moved them (`extras`): each one's box. Empty when they
/// are Cinder's, in the transport row and beside the title.
fn extras_cells(g: &Geo, s: &Slots, tools: usize) -> Vec<(Hit, Rect)> {
    let (a, z) = match s.swap_ends {
        false => (Hit::Shuffle, Hit::Repeat),
        true => (Hit::Repeat, Hit::Shuffle),
    };
    let hits = [a, Hit::Like, z];
    let cells: Vec<(Hit, Rect)> = match s.extras {
        Extras::Row | Extras::Gone => Vec::new(),
        Extras::Band((x, y, w, h)) => (0..3)
            .map(|i| {
                (
                    hits[i as usize],
                    (x + i * w / 3, y, (i + 1) * w / 3 - i * w / 3, h),
                )
            })
            .collect(),
        Extras::Toolbar if s.gone(none::TOOLBAR) => Vec::new(),
        Extras::Toolbar => {
            let (n, cells) = bar_slots(s, tools);
            let h = crate::canvas::H as i32 - g.bar_top - 1;
            (cells[n as usize..].iter().zip(hits))
                .map(|(&(x, w), hit)| (hit, (x, g.bar_top + 1, w, h)))
                .collect()
        }
    };
    cells.into_iter().filter(|c| !s.gone_hit(c.0)).collect()
}

/// Where the album follows the artist, after a dot: at Big on a theme that leaves the title in
/// Cinder's place (owner 12-14). Night's small cover has no room for it.
fn names_album(v: Shown, s: &Slots) -> bool {
    v.size == Size::Big && !v.small && s.title.is_none() && s.facts.is_none()
}

/// The active theme shows the album (a facts block, or after the artist) in some column.
pub fn shows_album() -> bool {
    let z = &crate::look::active().sizes;
    z.np_slots
        .iter()
        .any(|s| s.facts.is_some() || s.title.is_none())
        || z.words_name("album")
}

/// The active theme shows today (a clock band) in some column.
pub fn shows_date() -> bool {
    let z = &crate::look::active().sizes;
    z.np_slots.iter().any(|s| s.clock.is_some()) || z.words_name("date")
}

/// Now Playing has no cover at any Size (turned, or `page = none`), so nothing that lies over one
/// is drawn or offered.
pub fn no_page(s: &crate::sizes::Sizes) -> bool {
    s.turned || s.np_slots.iter().all(|s| s.gone(none::PAGE))
}

/// The theme's pictures hide all of Now Playing's page (a Winamp skin, or a picture the size of
/// the panel, on a page without a cover), so Cover tint has nothing to colour.
pub fn no_tint(d: &crate::look::DataLook) -> bool {
    let whole = |p: &crate::scene::Pic| p.rect == (0, 0, W as i32, crate::canvas::H as i32);
    no_page(&d.sizes)
        && (d.art_from == crate::scene::sheets::ArtFrom::Wsz
            || (d.sizes.scene.iter()).all(|s| s.pics.iter().flatten().any(whole)))
}

/// A theme whose cover is already small (Ledger, Clock) keeps its own layout at night, and has
/// no Cover or night choices to adjust (owner 12-03).
pub fn small_cover(s: &crate::sizes::Sizes) -> bool {
    // A theme with parts of its own keeps them at night, as one with a small cover keeps its page.
    if s.turned || s.scene.iter().any(|s| !s.is_empty()) {
        return true;
    }
    s.np_slots
        .iter()
        .any(|s| s.cover.is_some_and(|(_, w)| w < 240))
}

/// Night starts with the small cover ([`Shown::small`]): the theme has none already and does not
/// ask for the big one.
pub fn small_at_night(d: &crate::look::DataLook) -> bool {
    !d.np[5] && !small_cover(&d.sizes)
}

/// Where the title and artist go beside Night's small cover.
fn small_title(g: &Geo, s: &Slots, v: Shown) -> Rect {
    let (cx, cy, cw, ch) = cover_rect_of(g, s, v);
    let x = cx + cw + 18;
    let block = g.title_lh + g.artist_px as i32 + 10;
    (x, cy + (ch - block) / 2, W as i32 - SIDE - x, block)
}

/// The cover runs under the status bar (Big Art): the app draws the bar again over it.
pub fn cover_under_bar(v: Shown) -> bool {
    let z = &crate::look::active().sizes;
    if v.small || z.turned || z.bar_hidden {
        return false;
    }
    let cover = !slots(v).gone(none::PAGE) && geo(v).cover_top < crate::chrome::BAR5_H;
    cover || z.scene[col(v)].top() < crate::chrome::BAR5_H
}

/// Where the toolbar starts with the default cover: what sits over it (a theme's trial bar)
/// covers nothing else.
pub fn bar_top(size: Size) -> i32 {
    toolbar_top(shown(size, Cover::BySize))
}

/// Messages must clear the active column's toolbar, including a cropped cover.
pub fn toolbar_top(v: Shown) -> i32 {
    geo(v).bar_top
}

/// Where the cover ends: a message that stays up while a song plays sits over the cover's foot, so
/// the transport under it keeps its taps.
pub fn cover_foot(v: Shown) -> i32 {
    let (_, y, _, h) = cover_rect(v);
    (y + h).min(toolbar_top(v))
}

/// The cover's square edge in px: what the app bakes or scales a cover to. A band shows the
/// square's middle: the full width (Crop), or the full height of a band taller than wide (Big Art).
pub fn cover_edge(v: Shown) -> i32 {
    let (_, _, w, h) = cover_rect(v);
    w.max(h)
}

/// Where the cover is drawn: x, y, w, h.
fn cover_rect(v: Shown) -> (i32, i32, i32, i32) {
    cover_rect_of(geo(v), &slots(v), v)
}

fn cover_rect_of(g: &Geo, s: &Slots, v: Shown) -> (i32, i32, i32, i32) {
    let (y, h) = g.cover();
    if v.small {
        // Below the status bar, wherever the day's cover starts (Big Art's at the top).
        return (SIDE, y.max(g.top) + 20, g.small, g.small);
    }
    if let Some((x, w)) = s.cover {
        return (x, y, w, h);
    }
    let w = if v.crop { W as i32 } else { h.min(W as i32) };
    ((W as i32 - w) / 2, y, w, h)
}

/// The back arrow's chip, in the lyrics chip's style and big enough for a thumb.
const BACK_W: i32 = 64;
const BACK_H: i32 = 56;
/// A chip this close to the glass takes taps up to it.
const REACH: i32 = 24;

fn back_chip_at(x: i32, y: i32) -> Rect {
    (x, y, BACK_W, BACK_H)
}

/// Where a theme put the back arrow: the chip drawn, and its target, out to a near side or foot of
/// the glass (the top is the status bar's). None with Night's small cover, where Cinder places the
/// parts itself.
fn back_of(s: &Slots, v: Shown) -> Option<(Rect, Rect)> {
    let (x, y) = s.back.filter(|_| !v.small)?;
    let chip = back_chip_at(x, y);
    let (w, h) = (W as i32, crate::canvas::H as i32);
    let x0 = if x <= REACH { 0 } else { x };
    let x1 = if w - (x + BACK_W) <= REACH {
        w
    } else {
        x + BACK_W
    };
    let y1 = if h - (y + BACK_H) <= REACH {
        h
    } else {
        y + BACK_H
    };
    Some((chip, (x0, y, x1 - x0, y1 - y)))
}

/// The lyrics button: on the cover's corner, or level with the heart where the cover is small.
fn lyrics_rect_of(g: &Geo, s: &Slots, v: Shown) -> (i32, i32, i32, i32) {
    let (w, h) = (96, 44);
    if v.small {
        return (SIDE, g.title_top + (g.heart - h) / 2, w, h);
    }
    let (cx, cy, cw, ch) = cover_rect_of(g, s, v);
    let (l, t) = (cx + 12, cy + 12);
    let (r, b) = (cx + cw - 12 - w, cy + ch - 12 - h);
    let (x, y) = match s.lyrics {
        Corner::TopLeft | Corner::Hidden => (l, t),
        Corner::TopRight => (r, t),
        Corner::BottomLeft => (l, b),
        Corner::BottomRight => (r, b),
    };
    (x, y, w, h)
}

/// The heart beside the title, unless a theme moved like to its `extras`.
fn has_heart(s: &Slots) -> bool {
    s.extras == Extras::Row && !s.gone(none::LIKE)
}

fn heart_rect(g: &Geo, s: &Slots) -> (i32, i32, i32, i32) {
    let (x, y) = s
        .like
        .unwrap_or((W as i32 - SIDE - g.heart + 12, g.title_top));
    (x, y, g.heart, g.heart)
}

/// The title block's left edge and width: up to the heart, unless a theme places it.
fn title_x(g: &Geo, s: &Slots) -> (i32, i32) {
    s.title.unwrap_or_else(|| match has_heart(s) {
        true => (SIDE, heart_rect(g, s).0 - SIDE - 8),
        false => (SIDE, W as i32 - 2 * SIDE),
    })
}

/// The title and artist lines' height, descenders in.
fn title_block_h(g: &Geo) -> i32 {
    g.title_lh + g.artist_px as i32 + 4
}

/// The seek bar's left end and width.
fn rail_x(s: &Slots) -> (i32, i32) {
    s.rail.unwrap_or((SIDE, W as i32 - 2 * SIDE))
}

/// The codec line's box: `// NOW PLAYING [FLAC HR]` in 13 px mono fits; longer is cut to it.
const CODEC_H: i32 = 16;
pub(crate) const CODEC_W: i32 = 320;

/// Every part's box, top to bottom as Cinder stacks them, with the size key (or slot) that moves
/// it: what the contract checks a theme's layout against. A part the theme leaves out is 0 wide.
pub(crate) fn parts(g: &Geo, s: &Slots, v: Shown) -> Vec<(&'static str, Rect)> {
    let (tx, tw) = title_x(g, s);
    let (rx, rw) = rail_x(s);
    let row_box = transport_box(g, s);
    let none = (0, 0, 0, 0);
    let shown = |gone, b| if s.gone(gone) { none } else { b };
    vec![
        ("cover_h", shown(none::PAGE, cover_rect_of(g, s, v))),
        (
            "title_top",
            match s.facts {
                _ if s.gone(none::TITLE) => none,
                Some(_) => none,
                None => (tx, g.title_top, tw, title_block_h(g)),
            },
        ),
        ("heart", if has_heart(s) { heart_rect(g, s) } else { none }),
        (
            "rail_top",
            shown(none::RAIL, (rx, g.rail_top, rw, g.rail_bot - g.rail_top)),
        ),
        (
            "times_base",
            match s.times {
                Times::Hidden => (rx, g.times_base, 0, 0),
                _ => (rx, g.times_base - g.times_px as i32, rw, g.times_px as i32),
            },
        ),
        ("row_top", row_box),
        (
            "bar_top",
            shown(
                none::TOOLBAR,
                (0, g.bar_top, W as i32, crate::canvas::H as i32 - g.bar_top),
            ),
        ),
        (
            "codec",
            s.codec
                .map_or(none, |(x, y, _)| (x, y, CODEC_W.min(W as i32 - x), CODEC_H)),
        ),
        ("clock", s.clock.unwrap_or(none)),
        ("back", back_of(s, v).map_or(none, |b| b.0)),
        ("elapsed", s.elapsed.unwrap_or(none)),
        ("facts", s.facts.unwrap_or(none)),
        (
            "extras",
            match s.extras {
                Extras::Band(r) => r,
                _ => none,
            },
        ),
    ]
}

/// The row reaches up past the times' line without touching them: they sit at the rail's ends, so
/// Play may stand between them.
pub(crate) fn clears_the_times(g: &Geo, s: &Slots) -> bool {
    if s.column.is_some() {
        return false;
    }
    let (rx, rw) = rail_x(s);
    // `-1:02:03`, the longest a song shows.
    let text_w = (g.times_px * 0.66 * 8.0) as i32;
    let left = match s.times {
        Times::Split => rx.max(SIDE) + text_w,
        _ => 0,
    };
    let right = (rx + rw).min(W as i32 - SIDE) - text_w;
    let mid = g.row_top + g.row_h / 2;
    row(g, s).iter().all(|&(h, cx, w, icon)| {
        // What is drawn: Play's disc, or an icon (its ink is 2/3 of its box at most).
        let (half, up) = match h {
            Hit::PlayPause => (w / 2, w / 2),
            _ => (icon as i32 / 2, icon as i32 / 3),
        };
        mid - up >= g.times_base || (cx - half >= left && cx + half <= right)
    })
}

/// What is where, for `v` with `tools` in the bar.
pub fn layout(v: Shown, lyrics: bool, tools: usize) -> Layout {
    // Turned, none of Cinder's own parts are drawn, so none takes a tap.
    if crate::look::active().sizes.turned {
        let rail = Rail {
            x0: 0,
            y: 0,
            w: 0,
            h: 0,
            grab_top: 0,
            grab_bot: -1,
        };
        return Layout::new(rail, 0, 0);
    }
    layout_of(geo(v), &slots(v), v, lyrics, tools)
}

/// [`layout`] with `g`'s numbers and `s`'s slots: how the contract lays out a theme before it is
/// in use.
///
/// Targets go in from the part drawn last to the part drawn first (`render`'s order), and the
/// first to hold a tap takes it: where two overlap, the one on top wins. A deleted part has none.
pub(crate) fn layout_of(g: &Geo, s: &Slots, v: Shown, lyrics: bool, tools: usize) -> Layout {
    let (cy, ch) = g.cover();
    let (rx, rw) = rail_x(s);
    let mut rail = Rail {
        x0: rx,
        y: (g.rail_band().0 + g.rail_band().1 - g.rail_h) / 2,
        w: rw,
        h: g.rail_h,
        grab_top: g.rail_band().0,
        grab_bot: g.rail_band().1,
    };
    if s.gone(none::RAIL) {
        // An empty band: nothing is grabbed.
        (rail.grab_top, rail.grab_bot) = (0, -1);
    }
    // The cover's swipes start below the status bar, wherever a theme puts the cover.
    let mut l = Layout::new(rail, cy.max(g.top), cy + ch);
    let rect = |l: &mut Layout, (x, y, w, h): Rect, hit| l.push(Shape::Rect { x, y, w, h }, hit);
    // The back arrow is drawn last, over everything, then the toolbar.
    if let Some((_, target)) = back_of(s, v) {
        rect(&mut l, target, Hit::Back);
    }
    let (n, cells) = bar_slots(s, tools);
    if !s.gone(none::TOOLBAR) {
        for (i, &(x, w)) in cells.iter().take(n as usize).enumerate() {
            let h = crate::canvas::H as i32 - g.bar_top - 1;
            rect(&mut l, (x, g.bar_top + 1, w, h), Hit::Toolbar(i as u8));
        }
    }
    for (hit, r) in extras_cells(g, s, tools) {
        rect(&mut l, r, hit);
    }
    // The transport row as one band: each control owns the width to the midpoints with its
    // neighbours, from under the rail's times to the toolbar (v0.4's Big view rule).
    // A row a theme placed takes taps in its own band, wherever it is.
    let r = row(g, s);
    let (top, bot) = match s.row {
        true => (g.row_top, g.row_top + g.row_h),
        // A row that reaches up between the times takes taps from its own top.
        false => (g.row_top.min(g.times_base + 6), g.bar_top),
    };
    if s.column.is_some() {
        // A column's controls take taps in the boxes drawn.
        for (&(h, cx, w, _), cy) in r.iter().zip(centres_y(g, s, &r)) {
            rect(&mut l, (cx - w / 2, cy - w / 2, w, w), h);
        }
    }
    for (i, &(h, cx, _, _)) in r.iter().enumerate().filter(|_| s.column.is_none()) {
        let x0 = if i == 0 { 0 } else { (r[i - 1].1 + cx) / 2 };
        let x1 = r.get(i + 1).map_or(W as i32, |n| (cx + n.1) / 2);
        rect(&mut l, (x0, top, x1 - x0, bot - top), h);
    }
    // The seek bar sits under all of those, and over what is drawn before it.
    l.rail_below_here();
    if has_heart(s) {
        rect(&mut l, heart_rect(g, s), Hit::Like);
    }
    // The title block, from the cover's foot to the rail (beside the small cover, the whole
    // header): this song's actions. A theme's title slot places the block itself, and a facts
    // block stands in for it (drawn under the Lyrics chip, where the title is over it).
    let (hx, _, _, _) = heart_rect(g, s);
    let title_info = match (v.small, s.facts, s.title) {
        (true, _, _) => Some((0, cover_rect_of(g, s, v).1 - 12, W as i32, g.small + 24)),
        (false, Some(_), _) => None,
        (false, None, Some((tx, tw))) => Some((tx, g.title_top, tw, title_block_h(g))),
        (false, None, None) => {
            let y = cy + ch + 4;
            let right = if has_heart(s) { hx } else { W as i32 };
            Some((0, y, right, g.rail_band().0 - y))
        }
    };
    if let Some(r) = title_info.filter(|_| !s.gone(none::TITLE)) {
        rect(&mut l, r, Hit::Info);
    }
    if lyrics && s.lyrics != Corner::Hidden && !s.gone(none::PAGE) {
        rect(&mut l, lyrics_rect_of(g, s, v), Hit::Lyrics);
    }
    if let (false, Some(r)) = (v.small, s.facts) {
        rect(&mut l, r, Hit::Info);
    }
    l
}

/// Draw Now Playing below the status bar.
pub fn render(c: &mut Canvas, t: &Theme, f: &FontSet, np: &NowPlaying, v: Shown, tools: &[Tool]) {
    render_of(c, t, f, np, v, tools, (geo(v), &slots(v)));
}

/// [`render`] with `g`'s numbers and `s`'s slots, which the active theme need not hold: a test
/// draws a layout of its own.
pub(crate) fn render_of(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    np: &NowPlaying,
    v: Shown,
    tools: &[Tool],
    (g, sl): (&Geo, &Slots),
) {
    let sizes = &crate::look::active().sizes;
    let (own, scene) = (&sizes.decor[col(v)], &sizes.scene[col(v)]);
    // A hidden status bar leaves its rows to the page. A theme's picture over all of them leaves
    // nothing to clear.
    let top = if sizes.bar_hidden || sizes.turned {
        0
    } else {
        g.top
    };
    if crate::scene::covers_from(t, col(v)) > top {
        crate::look::clear_page(c, t, top, crate::canvas::H as i32 - top);
    }
    crate::scene::render(c, t, np, col(v));
    if sizes.turned {
        own.boxes(c, t, false);
        own.boxes(c, t, true);
        return;
    }
    // A theme's own boxes, where the usual cover is: Night's small one has a header of its own.
    if !v.small {
        own.boxes(c, t, false);
    }
    let (cx, cy, cw, ch) = cover_rect_of(g, sl, v);
    // The visualiser takes the cover's place (or sits dimmed over it); Night's small cover stays.
    let page = !sl.gone(none::PAGE);
    // A visualiser with a place of its own leaves the cover be.
    let showing = np.viz_size != viz::OFF && page && scene.viz.is_none();
    let over = np.viz_size == viz::OVER;
    let hides = showing && !over && !v.small;
    let nothing = np.title.is_empty() && np.artist.is_empty();
    // At a third in Night, or with the palette (not further) where the full cover was asked for.
    let op = match (t.night, v.small) {
        (true, false) => Theme::NIGHT_DIM_PCT as f32 / 100.0,
        _ => t.art_op(),
    };
    // A baked cover is a square `e` on a side: the band shows its middle.
    let e = cw.max(ch);
    let x = cx - (e - cw) / 2;
    let veiled = sl.veil.is_some() || cy < g.top;
    // The cover's own veils go into its layer when they lie wholly on it.
    let on_cover = |(x, y, w, h): Rect| x >= cx && y >= cy && x + w <= cx + cw && y + h <= cy + ch;
    let fold = page
        && !hides
        && !nothing
        && !v.small
        && sl.veil.is_none_or(on_cover)
        && (cy >= g.top || (cy <= 0 && cw == W as i32));
    let folded = fold && veiled;
    let layered = paint::wants_layer() || folded;
    if layered && (!veiled || fold) {
        // Round, framed, stickered or veiled: the cover, its veil, the frame and the stickers are
        // one picture, built once for this cover and copied each frame (`paint`).
        let cover = match np.art_full {
            _ if hides || !page || nothing => None,
            Some(img) if img.w == e as usize => Some(paint::Cover::Image(img, e)),
            _ => Some(paint::Cover::Name(np.art)),
        };
        let spec = paint::Spec {
            rect: (cx, cy, cw, ch),
            cover,
            frame: page && !hides,
            op,
            veil: sl.veil.filter(|_| folded),
            bar: if folded && cy < g.top { g.top } else { 0 },
        };
        paint::draw_layer(c, t, &spec);
        if page && !hides && nothing {
            nothing_playing(c, t, f, g);
        }
    } else if hides || !page {
    } else if nothing {
        nothing_playing(c, t, f, g);
    } else {
        crate::art::rounded(c, (cx, cy, cw, ch), |c| {
            c.set_clip_x(cx, cx + cw);
            match np.art_full {
                Some(img) if img.w == e as usize => {
                    let skip = img.h.saturating_sub(ch as usize) / 2;
                    crate::art::draw_image_rows(c, t, x, cy, img, op, skip..skip + ch as usize)
                }
                _ => crate::art::block_cached(c, t, cx, cy, cw, ch, np.art, op),
            }
            c.clear_clip_x();
        });
    }
    if !hides && !v.small && !folded {
        // Big Art: the cover darkens toward the page under the title, and under the status bar.
        if let Some((x, y, w, h)) = sl.veil {
            for i in 0..h {
                let a = (i * 220 / h.max(1)) as u8;
                c.veil_rect(x, y + i, w, 1, t.bg, a);
            }
        }
        if cy < g.top && page {
            let black = embedded_graphics::pixelcolor::Rgb888::new(0, 0, 0);
            c.veil_rect(0, 0, W as i32, g.top, black, 120);
        }
    }
    if veiled && !folded && paint::wants_layer() && !hides {
        // Drawn over the veil, as a frame always was.
        let spec = paint::Spec {
            rect: (cx, cy, cw, ch),
            cover: None,
            frame: page,
            op,
            veil: None,
            bar: 0,
        };
        paint::draw_layer(c, t, &spec);
    }
    if showing {
        if over && !v.small {
            viz::veil(c, v);
        }
        viz::draw(c, t, f, np, v);
    }
    if !v.small {
        own.boxes(c, t, true);
        parts_of_themes(c, t, f, np, g, sl);
    }
    if np.lyrics && sl.lyrics != Corner::Hidden && page {
        let st = sty(Family::Mono, Weight::Regular, 15.0, t.ink, 0.14);
        let (x, y, w, h) = lyrics_rect_of(g, sl, v);
        fill_rect(c, x, y, w, h, t.panel);
        stroke_rect(c, x, y, w, h, t.ctrl(), 1);
        crate::widgets::center(
            c,
            f,
            (x + w / 2) as f32,
            (y + 27) as f32,
            crate::i18n::text("LYRICS"),
            &st,
        );
    }

    // Title and artist, left of the heart (beside the small cover, as wide as the screen leaves).
    // The title scrolls rather than losing its end.
    let (hx, hy, hw, hh) = heart_rect(g, sl);
    let (tx, title_top, col_w) = if v.small {
        let (x, y, w, _) = small_title(g, sl, v);
        (x, y, w as f32)
    } else {
        let (x, w) = title_x(g, sl);
        (x, g.title_top, w as f32)
    };
    // Centred when the slot asks and the line fits; a long one scrolls from the left as ever.
    let line = |c: &mut Canvas, base: i32, s: &str, st: &text::TextStyle| {
        let w = text::measure(f, s, st);
        let x = match sl.center && !v.small && w <= col_w {
            true => tx as f32 + (col_w - w) / 2.0,
            false => tx as f32,
        };
        crate::widgets::marquee(c, f, x, base as f32, s, st, col_w);
    };
    if (sl.facts.is_none() || v.small) && !sl.gone(none::TITLE) {
        let tcol = paint::ink(t, T_TITLE, t.ink);
        let tst = paint::face(
            T_TITLE,
            Family::Sans,
            crate::look::title_weight(),
            g.title_px,
            tcol,
            0.0,
        );
        let base = title_top + g.title_lh - (g.title_lh - g.title_px as i32) / 2 - 4;
        let words = crate::look::cased(np.title);
        for (dx, dy, color) in title_effect(t, tcol) {
            c.shift(dx, |c| {
                line(c, base + dy, &words, &text::TextStyle { color, ..tst })
            });
        }
        line(c, base, &words, &tst);
        let acol = paint::ink(t, T_ARTIST, t.dim);
        let ast = paint::face(
            T_ARTIST,
            Family::Sans,
            Weight::Regular,
            g.artist_px,
            acol,
            0.0,
        );
        let abase = title_top + g.title_lh + g.artist_px as i32 + 2;
        // The artist alone scrolls when it is too long; with the album after it the line is cut,
        // or nearly every song would keep the screen repainting. The album needs its whole name or
        // the room of about five letters: not "L...".
        let both = format!("{} \u{b7} {}", np.artist, np.album);
        let room = col_w - text::measure(f, np.artist, &ast);
        let fits = room > g.artist_px * 3.5 || text::measure(f, &both, &ast) <= col_w;
        if names_album(v, sl) && !np.album.is_empty() && fits {
            line(c, abase, &crate::widgets::fit(f, &both, &ast, col_w), &ast);
        } else {
            line(c, abase, np.artist, &ast);
        }
    }
    if has_heart(sl) {
        icons::heart(
            c,
            (hx + hw / 2) as f32,
            (hy + hh / 2) as f32,
            g.heart_icon,
            if np.liked { t.acc } else { t.faint },
        );
    }

    // The rail, its thumb always shown: it is the thing to grab.
    let ry = (g.rail_band().0 + g.rail_band().1 - g.rail_h) / 2;
    let (rx, rw) = rail_x(sl);
    let thumb = if np.scrubbing { g.thumb + 8 } else { g.thumb };
    if !sl.gone(none::RAIL) {
        let tr = paint::tinted(t, T_RAIL);
        let style = crate::look::active().rail;
        crate::parts5::seek_bar(c, &tr, style, (rx, ry, rw, g.rail_h), np.progress, thumb);
    }
    let tcol = paint::ink(t, T_TIMES, t.dim);
    let ts = paint::face(
        T_TIMES,
        Family::Mono,
        Weight::Regular,
        g.times_px,
        tcol,
        0.06,
    );
    // Under a rail that runs to the screen's edge (Big Art), the times keep the margin.
    let (t0, t1) = (rx.max(SIDE), (rx + rw).min(W as i32 - SIDE));
    if sl.times == Times::Split {
        text::draw(c, f, t0 as f32, g.times_base as f32, np.elapsed, &ts);
    }
    if sl.times != Times::Hidden {
        let (x, y) = (t1 as f32, g.times_base as f32);
        right(c, f, x, y, np.remaining, &ts);
    }

    // Transport, then shuffle, like and repeat wherever the theme put them.
    let r = row(g, sl);
    for (&(hit, cx, w, icon), cy) in r.iter().zip(centres_y(g, sl, &r)) {
        control(c, t, f, (np, v.ends), hit, (cx, cy as f32), w, icon);
    }
    let (n, cells) = bar_slots(sl, tools.len());
    // Seven or eight in the bar: an icon keeps to its slot, with room either side.
    let bar_icon = g.bar_icon.min((cells[0].1 as f32 * 0.6).round());
    for (hit, (x, y, w, h)) in extras_cells(g, sl, tools.len()) {
        let icon = match sl.extras {
            Extras::Toolbar => bar_icon,
            _ => g.side_icon,
        };
        let at = (x + w / 2, (y + h / 2) as f32);
        control(c, t, f, (np, v.ends), hit, at, w, icon);
    }

    // The toolbar: equal slots, shuffle, like and repeat at its right end when a theme moved them.
    let bw = cells.iter().take(n as usize).map(|c| c.1).sum();
    if !sl.gone(none::TOOLBAR) {
        crate::parts5::toolbar(
            c,
            &paint::tinted(t, look::T_TOOLBAR),
            f,
            tools,
            0,
            bw,
            g.bar_top,
            bar_icon,
            v.size,
        );
    }

    // A theme's back arrow, in the lyrics chip's style.
    if let Some(((x, y, w, h), _)) = back_of(sl, v) {
        fill_rect(c, x, y, w, h, t.panel);
        stroke_rect(c, x, y, w, h, t.ctrl(), 1);
        let (cx, cy) = ((x + w / 2) as f32, (y + h / 2) as f32);
        icons::back(c, cx, cy, 30.0, t.ink);
    }
}

/// What `type.title.effect` draws behind the title: how far off, and in which colour. Every copy is
/// moved sideways, so the text audits leave it out ([`Canvas::text_run`]).
fn title_effect(t: &Theme, ink: Rgb888) -> Vec<(i32, i32, Rgb888)> {
    use crate::look::EffectV;
    match crate::look::active().effect {
        EffectV::None => Vec::new(),
        EffectV::Shadow => vec![(3, 3, t.line)],
        // A title in the accent is printed on the dim ink, or the two would run together.
        EffectV::Print => vec![(3, 2, if ink == t.acc { t.dim } else { t.acc })],
        EffectV::Outline => [(-2, -1), (2, -1), (-2, 1), (2, 1)]
            .map(|(x, y)| (x, y, t.line))
            .to_vec(),
    }
}

/// The song's place in Up Next: which one it is, from 1, of how many, and the title after it.
#[derive(Clone, Copy, Default)]
pub struct Place<'a> {
    pub n: usize,
    pub count: usize,
    pub next: &'a str,
    /// The song's release year and its number on its album; 0 where the library has none.
    pub year: i32,
    pub track: i32,
    /// The file's sample rate and bit rate, in thousands a second; 0 where they are not known.
    pub khz: u32,
    pub kbps: u32,
}

/// A theme's own seek bars, signs and words, over everything [`render`] drew.
pub fn render_words(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    np: &NowPlaying,
    v: Shown,
    place: Place,
) {
    if !v.small {
        let own = &crate::look::active().sizes.decor[col(v)];
        let mut values = values(np, place);
        if crate::scene::live(|l| l.time_left) {
            // `do time`: played and left change places.
            values.0.swap(8, 9);
        }
        // The theme's controls lie over Cinder's parts, under its words.
        crate::scene::render_live(c, t, f, np, &values, col(v));
        own.over(c, t, f, np, &values, true);
    }
}

/// What `own` draws over a screen, its live fields filled from `np` and `place`.
pub(crate) fn draw_own(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    own: &crate::decor::Decor,
    np: &NowPlaying,
    place: Place,
    slide: bool,
) {
    own.over(c, t, f, np, &values(np, place), slide);
}

/// The live fields of a theme's own words, in `decor::FIELDS`' order.
pub(crate) fn values(np: &NowPlaying, place: Place) -> crate::decor::Values {
    let some = |n: usize| if n > 0 { n.to_string() } else { String::new() };
    let playing = !np.title.is_empty();
    let song = |s: String| if playing { s } else { String::new() };
    crate::decor::Values([
        np.title.into(),
        np.artist.into(),
        np.album.into(),
        song(some(place.n)),
        song(some(place.count)),
        np.badge.into(),
        np.clock.into(),
        np.date.into(),
        song(np.elapsed.into()),
        song(np.remaining.trim_start_matches(['-', '\u{2212}']).into()),
        song(total(np.elapsed, np.remaining).unwrap_or_default()),
        song(place.next.into()),
        format!("{}%", np.battery),
        song(some(place.year.max(0) as usize)),
        song(some(place.track.max(0) as usize)),
        song(some(place.khz as usize)),
        song(some(place.kbps as usize)),
    ])
}

/// "Nothing playing" in the cover's place.
fn nothing_playing(c: &mut Canvas, t: &Theme, f: &FontSet, g: &Geo) {
    crate::widgets::center(
        c,
        f,
        240.0,
        (g.cover().0 + g.cover().1 / 2) as f32,
        crate::i18n::text("Nothing playing"),
        &sty(Family::Sans, Weight::Regular, g.artist_px + 4.0, t.dim, 0.0),
    );
}

/// One control, centred on `at`: `w` is its target's width (Play's disc), `icon` its size.
#[allow(clippy::too_many_arguments)]
fn control(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    (np, ends): (&NowPlaying, bool),
    hit: Hit,
    at: (i32, f32),
    w: i32,
    icon: f32,
) {
    let (cx, cy) = at;
    let sign = crate::parts5::Sign::of(np.playing, ends);
    // A theme brings pictures for Play and Pause, not for Stop.
    let own = paint::icon(hit, np.playing).filter(|_| hit != Hit::PlayPause || !ends);
    if let Some(fr) = own {
        return paint::blit_centered(c, t, &fr, cx, cy);
    }
    let own = paint::tinted(t, look::T_TRANSPORT);
    let t = if matches!(hit, Hit::Prev | Hit::Next | Hit::PlayPause) {
        &own
    } else {
        t
    };
    if crate::parts5::words_transport() {
        let on = match hit {
            Hit::Shuffle => np.shuffle,
            Hit::Repeat => np.repeat > 0,
            Hit::Like => np.liked,
            _ => false,
        };
        // The words a little under the icon's size, so `|| PAUSE` fits Play's target.
        let px = (icon * 0.5).clamp(16.0, 24.0);
        crate::parts5::transport_word(c, t, f, hit, cx, cy, px, on, sign);
        return;
    }
    let on = |b: bool| if b { t.acc } else { t.dim };
    let x = cx as f32;
    match hit {
        Hit::Shuffle => icons::shuffle(c, x, cy, icon, on(np.shuffle)),
        Hit::Prev => icons::prev(c, x, cy, icon, t.ink),
        Hit::PlayPause => crate::parts5::play(c, t, cx, cy, w, icon, sign),
        Hit::Next => icons::next(c, x, cy, icon, t.ink),
        Hit::Repeat => {
            icons::repeat(c, x, cy, icon, on(np.repeat > 0));
            if np.repeat == 1 {
                fill_rect(c, cx - 1, cy as i32 - 1, 3, 3, t.acc);
            }
        }
        Hit::Like => icons::heart(c, x, cy, icon, if np.liked { t.acc } else { t.faint }),
        _ => {}
    }
}

/// Seconds in `1:47`, `-2:45` or `1:02:03`.
fn secs(s: &str) -> Option<u32> {
    let s = s.trim().trim_start_matches(['-', '\u{2212}']);
    if s.is_empty() {
        return None;
    }
    s.split(':').try_fold(0u32, |acc, p| {
        Some(acc * 60 + p.trim().parse::<u32>().ok()?)
    })
}

/// `4:32` from the time played and the time left: the song's length.
fn total(elapsed: &str, remaining: &str) -> Option<String> {
    let t = secs(elapsed)? + secs(remaining)?;
    Some(match t / 3600 {
        0 => format!("{}:{:02}", t / 60, t % 60),
        h => format!("{h}:{:02}:{:02}", t / 60 % 60, t % 60),
    })
}

/// The parts only some themes place: the codec line, the clock band, the time played large, and
/// the labelled facts. None is a target but the facts (this song's actions, in `layout_of`).
fn parts_of_themes(c: &mut Canvas, t: &Theme, f: &FontSet, np: &NowPlaying, g: &Geo, sl: &Slots) {
    use crate::i18n::text as tr;
    if let Some((x, y, brackets)) = sl.codec {
        let st = sty(Family::Mono, Weight::Regular, 15.0, t.faint, 0.14);
        let words = match (brackets, np.badge.is_empty()) {
            (true, true) => format!("// {}", tr("NOW PLAYING")),
            (true, false) => format!("// {} [{}]", tr("NOW PLAYING"), np.badge),
            (false, _) => np.badge.to_string(),
        };
        let w = CODEC_W.min(W as i32 - x) as f32;
        let words = crate::widgets::fit(f, &words, &st, w);
        text::draw(c, f, x as f32, (y + 13) as f32, &words, &st);
    }
    if let Some((x, y, w, h)) = sl.clock {
        // As big as the band takes: the date under it a fifth of that.
        let px = (h as f32 * 0.52).min(w as f32 / 3.2).min(160.0);
        let mid = (x + w / 2) as f32;
        let st = sty(Family::Sans, Weight::Light, px, t.ink, 0.0);
        crate::widgets::center(c, f, mid, y as f32 + h as f32 * 0.62, np.clock, &st);
        let ds = sty(
            Family::Sans,
            Weight::Regular,
            (px / 5.0).max(16.0),
            t.dim,
            0.0,
        );
        let date = crate::widgets::fit(f, np.date, &ds, w as f32);
        crate::widgets::center(c, f, mid, y as f32 + h as f32 * 0.9, &date, &ds);
    }
    if let Some((x, y, w, h)) = sl.elapsed {
        let px = (h as f32 * 0.78).min(120.0);
        let st = sty(Family::Mono, Weight::Light, px, t.ink, 0.0);
        let base = y as f32 + h as f32 * 0.82;
        let end = text::draw(c, f, x as f32, base, np.elapsed, &st);
        if let Some(len) = total(np.elapsed, np.remaining) {
            let os = sty(Family::Mono, Weight::Regular, g.times_px, t.dim, 0.1);
            let of = crate::ui_format!("OF {len}", len = len);
            if end + 16.0 + text::measure(f, &of, &os) <= (x + w) as f32 {
                text::draw(c, f, end + 16.0, base, &of, &os);
            }
        }
    }
    if let Some((x, y, w, h)) = sl.facts {
        let ls = sty(Family::Mono, Weight::Regular, 14.0, t.faint, 0.14);
        let row = h / 3;
        let px = (row as f32 * 0.4).min(g.artist_px + 2.0);
        let vs = sty(Family::Sans, Weight::Regular, px, t.ink, 0.0);
        let rows = [
            (tr("TITLE"), np.title),
            (tr("ARTIST"), np.artist),
            (tr("ALBUM"), np.album),
        ];
        for (i, (label, value)) in rows.into_iter().enumerate() {
            let ry = (y + i as i32 * row) as f32;
            text::draw(c, f, x as f32, ry + 14.0, label, &ls);
            let value = crate::widgets::fit(f, value, &vs, w as f32);
            text::draw(c, f, x as f32, ry + 20.0 + px, &value, &vs);
        }
    }
}

/// Night's middle with "Next songs at night" on: the band between the small cover and the title,
/// which opens Up Next; under the lyric line when that is shown (`line`). Nothing at Day, or with
/// the big cover.
pub fn next_rect(v: Shown, line: bool) -> Option<(i32, i32, i32, i32)> {
    if !v.small || crate::look::active().sizes.turned {
        return None;
    }
    let g = geo(v);
    let top = match line {
        true => {
            let (_, y, _, h) = extras::line_rect_of(g, &slots(v), v);
            y + h + 8
        }
        false => cover_rect_of(g, &slots(v), v).1 + g.small + 16,
    };
    Some((SIDE, top, W as i32 - 2 * SIDE, g.title_top - 8 - top))
}

/// Row rectangles shared by drawing and gestures. Leave any space after the last row blank.
pub fn next_rows(v: Shown, line: bool) -> impl Iterator<Item = (i32, i32, i32, i32)> {
    let (x, y, w, h) = next_rect(v, line).unwrap_or_default();
    // As many as fit at 64 px each: one at Huge under the lyric line.
    let limit = match v.size {
        Size::Big => 3,
        Size::Huge => 2,
    };
    let n = (h / 64).clamp(1, limit);
    let row = (h / n).min(88);
    (0..if row > 0 { n } else { 0 }).map(move |i| (x, y + i * row, w, row))
}

/// The next songs (title, artist), dim, one under another: three at Big, two at Huge.
pub fn render_next(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    v: Shown,
    line: bool,
    songs: &[(&str, &str)],
) {
    // A turned page has only the theme's own parts.
    if crate::look::active().sizes.turned {
        return;
    }
    let px = 22.0;
    let tst = sty(Family::Sans, Weight::Regular, px, t.dim, 0.0);
    let ast = sty(Family::Sans, Weight::Regular, px - 4.0, t.faint, 0.0);
    for ((x, ry, w, row), (title, artist)) in next_rows(v, line).zip(songs) {
        fill_rect(c, x, ry, w, 1, t.line);
        let line = |s: &str, st| crate::widgets::fit(f, s, st, w as f32);
        text::draw(
            c,
            f,
            x as f32,
            (ry + row / 2 - 2) as f32,
            &line(title, &tst),
            &tst,
        );
        text::draw(
            c,
            f,
            x as f32,
            (ry + row - 10) as f32,
            &line(artist, &ast),
            &ast,
        );
    }
}

/// The board's song, for previews and tests.
pub fn sample() -> NowPlaying<'static> {
    NowPlaying {
        date: "Tuesday 1 December",
        album: "Last Smoke Before the Snowstorm",
        title: "Atlas Hands",
        artist: "Benjamin Francis Leftwich",
        codec: "FLAC · 24bit / 96.0 kHz",
        badge: "FLAC 24/96",
        clock: "14:32",
        battery: 78,
        elapsed: "1:47",
        remaining: "-2:45",
        progress: 0.4,
        art: "kind",
        art_full: None,
        art_thumb: None,
        liked: true,
        playing: true,
        shuffle: false,
        repeat: 2,
        viz_seed: 0.0,
        viz_kind: 0,
        viz_size: 0,
        viz_levels: None,
        viz_peaks: None,
        viz_sig: None,
        page: 0,
        scrubbing: false,
        lyrics: false, // Cinder draws no lyrics button (owner 12-02)
        skin: None,
        tape: None,
    }
}

mod extras;
pub(crate) mod filter;
pub(crate) mod paint;
pub mod viz;
pub use extras::{line_rect, render_count, render_line};
pub(crate) mod none;
pub(crate) mod slots;
pub use slots::Slots;
use slots::{Corner, Extras, Rect, Times};

/// The toolbar the active theme suggests (its first column that names one), for a listener who
/// has not picked their own.
pub fn theme_tools() -> Option<Vec<Tool>> {
    tools_of(&crate::look::active().sizes)
}

pub(crate) fn tools_of(sizes: &crate::sizes::Sizes) -> Option<Vec<Tool>> {
    sizes
        .np_slots
        .iter()
        .map(|s| s.tools.iter().flatten().copied().collect::<Vec<_>>())
        .find(|t| !t.is_empty())
}

#[cfg(test)]
mod back_tests;
#[cfg(test)]
mod none_tests;
#[cfg(test)]
mod tests;
