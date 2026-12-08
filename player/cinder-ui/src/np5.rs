//! v0.5's Now Playing (`docs/PLAN_v0.5.md` P2), drawn from the 2026-11-24 boards
//! (`docs/design/v0.5/NowPlaying.dc.html` for Big, `ProposalHugeNP.dc.html` for Huge).
//!
//! What changed from v0.4's: the title is bigger; the seek bar
//! always shows its thumb; the toolbar is labelled and its slots are the owner's choice (default
//! Library, Up Next, Bluetooth, Places); and a tap on the title block opens this song's actions
//! (`Hit::Info`). The status bar is the app's, as on every screen.
//!
//! Every number lives in [`Geo`], and [`layout`] and [`render`] both read it, so a target cannot
//! drift from what is drawn. The `Layout`, `Hit` and `Shape` types are v0.4's, so the tap code is
//! the same code.

use crate::canvas::{Canvas, W};
use crate::icons;
use crate::now_playing::{Hit, Layout, NowPlaying, Rail, Shape};
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{fill_rect, right, stroke_rect, sty};

/// Big is the default and is meant at v0.4's 130 % text (owner 11-30: "130 % is the new 100");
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
    }
}

crate::sizes::size_table! {
    /// One size's numbers, straight off its board, and how far a theme may move each (T3).
    pub(crate) struct Geo {
        top: i32 = 0..=120,
        /// The cover's band: its top and height. [`cover_rect`] says how much of the width it takes.
        cover_top: i32 = 0..=400,
        cover_h: i32 = 120..=480,
        title_top: i32 = 0..=780,
        title_px: f32 = 16..=56,
        title_lh: i32 = 16..=72,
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
pub(crate) const BIG: Geo = Geo {
    top: 44,
    cover_top: 44,
    cover_h: 480,
    title_top: 524,
    title_px: 30.0,
    title_lh: 36,
    artist_px: 18.0,
    heart: 60,
    heart_icon: 34.0,
    rail_top: 584,
    rail_bot: 612,
    rail_h: 8,
    thumb: 26,
    times_px: 17.0,
    times_base: 630,
    row_top: 633,
    row_h: 88,
    side_w: 64,
    side_icon: 34.0,
    skip_w: 88,
    skip_icon: 50.0,
    play_w: 88,
    play_icon: 48.0,
    bar_top: 724,
    bar_icon: 26.0,
    small: 136,
};

// Look ▸ Cover ▸ Crop at Big: a 404 px band of the cover, so the controls get more room.
pub(crate) const BIG_CROP: Geo = Geo {
    top: 44,
    cover_top: 44,
    cover_h: 404,
    title_top: 458,
    title_px: 36.0,
    title_lh: 42,
    artist_px: 21.0,
    heart: 72,
    heart_icon: 40.0,
    rail_top: 530,
    rail_bot: 574,
    rail_h: 8,
    thumb: 28,
    times_px: 19.0,
    times_base: 592,
    row_top: 607,
    row_h: 100,
    side_w: 72,
    side_icon: 38.0,
    skip_w: 96,
    skip_icon: 56.0,
    play_w: 100,
    play_icon: 54.0,
    bar_top: 716,
    bar_icon: 28.0,
    small: 136,
};

pub(crate) const HUGE: Geo = Geo {
    top: 44,
    cover_top: 44,
    cover_h: 328,
    title_top: 382,
    title_px: 42.0,
    title_lh: 48,
    artist_px: 25.0,
    heart: 70,
    heart_icon: 48.0,
    rail_top: 464,
    rail_bot: 518,
    rail_h: 10,
    thumb: 28,
    times_px: 23.0,
    times_base: 540,
    row_top: 559,
    row_h: 124,
    side_w: 70,
    side_icon: 46.0,
    skip_w: 98,
    skip_icon: 66.0,
    play_w: 124,
    play_icon: 68.0,
    bar_top: 696,
    bar_icon: 34.0,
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

/// The active theme's slots for `v`.
fn slots(v: Shown) -> &'static Slots {
    &crate::look::active().sizes.np_slots[col(v)]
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

    pub(crate) fn icon(
        self,
        c: &mut Canvas,
        cx: f32,
        cy: f32,
        s: f32,
        col: embedded_graphics::pixelcolor::Rgb888,
    ) {
        match self {
            Tool::Library => icons::books(c, cx, cy, s, col),
            Tool::UpNext => icons::queue(c, cx, cy, s, col),
            Tool::Bluetooth => icons::bt(c, cx, cy, s, col),
            Tool::Places => icons::library(c, cx, cy, s, col),
            Tool::Sound => icons::eq(c, cx, cy, s, col),
            Tool::Sleep => icons::moon(c, cx, cy, s, col),
            Tool::Lyrics => icons::list_view(c, cx, cy, s, col),
            Tool::Settings => icons::settings(c, cx, cy, s, col),
            Tool::Shelf => icons::bookmark(c, cx, cy, s, col),
            Tool::Radio => icons::radio(c, cx, cy, s, col),
        }
    }
}

/// The transport row's centres: a theme's pitch about the middle, or the board's buttons spread
/// edge to edge 10 px in.
fn button_cx(g: &Geo, s: &Slots) -> [i32; 5] {
    if let Some(p) = s.pitch {
        return [-2, -1, 0, 1, 2].map(|i| W as i32 / 2 + i * p);
    }
    let total: i32 = g.buttons().iter().map(|b| b.0).sum();
    let gap = (W as i32 - 20 - total) / 4;
    let mut x = 10;
    let mut out = [0; 5];
    for (i, (w, _)) in g.buttons().iter().enumerate() {
        out[i] = x + w / 2;
        x += w + gap;
    }
    out
}

/// Where the toolbar starts with the default cover: what sits over it (a theme's trial bar)
/// covers nothing else.
pub fn bar_top(size: Size) -> i32 {
    geo(shown(size, Cover::BySize)).bar_top
}

/// The cover's width in px: what the app bakes or scales a cover to (square).
pub fn cover_edge(v: Shown) -> i32 {
    cover_rect(v).2
}

/// Where the cover is drawn: x, y, w, h.
fn cover_rect(v: Shown) -> (i32, i32, i32, i32) {
    cover_rect_of(geo(v), slots(v), v)
}

fn cover_rect_of(g: &Geo, s: &Slots, v: Shown) -> (i32, i32, i32, i32) {
    let (y, h) = g.cover();
    if v.small {
        return (SIDE, y + 20, g.small, g.small);
    }
    if let Some((x, w)) = s.cover {
        return (x, y, w, h);
    }
    let w = if v.crop { W as i32 } else { h.min(W as i32) };
    ((W as i32 - w) / 2, y, w, h)
}

/// The lyrics button: on the cover's corner, or level with the heart where the cover is small.
fn lyrics_rect(v: Shown) -> (i32, i32, i32, i32) {
    lyrics_rect_of(geo(v), slots(v), v)
}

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

fn heart_rect(g: &Geo, s: &Slots) -> (i32, i32, i32, i32) {
    let (x, y) = s
        .like
        .unwrap_or((W as i32 - SIDE - g.heart + 12, g.title_top));
    (x, y, g.heart, g.heart)
}

/// The title block's left edge and width: up to the heart, unless a theme places it.
fn title_x(g: &Geo, s: &Slots) -> (i32, i32) {
    s.title
        .unwrap_or_else(|| (SIDE, heart_rect(g, s).0 - SIDE - 8))
}

/// The title and artist lines' height, descenders in.
fn title_block_h(g: &Geo) -> i32 {
    g.title_lh + g.artist_px as i32 + 4
}

/// The seek bar's left end and width.
fn rail_x(s: &Slots) -> (i32, i32) {
    s.rail.unwrap_or((SIDE, W as i32 - 2 * SIDE))
}

/// The transport row's controls, left to right.
fn row_hits(s: &Slots) -> [Hit; 5] {
    let (a, b) = match s.swap_ends {
        false => (Hit::Shuffle, Hit::Repeat),
        true => (Hit::Repeat, Hit::Shuffle),
    };
    [a, Hit::Prev, Hit::PlayPause, Hit::Next, b]
}

/// Every part's box, top to bottom as Cinder stacks them, with the size key that moves it: what
/// the contract checks a theme's layout against.
pub(crate) fn parts(g: &Geo, s: &Slots, v: Shown) -> [(&'static str, (i32, i32, i32, i32)); 7] {
    let (tx, tw) = title_x(g, s);
    let (rx, rw) = rail_x(s);
    let xs = button_cx(g, s);
    let b = g.buttons();
    let (x0, x1) = (xs[0] - b[0].0 / 2, xs[4] + b[4].0 / 2);
    let play = g.row_top + g.row_h / 2 - g.play_w / 2;
    [
        ("cover_h", cover_rect_of(g, s, v)),
        ("title_top", (tx, g.title_top, tw, title_block_h(g))),
        ("heart", heart_rect(g, s)),
        ("rail_top", (rx, g.rail_top, rw, g.rail_bot - g.rail_top)),
        (
            "times_base",
            match s.times {
                Times::Hidden => (rx, g.times_base, 0, 0),
                _ => (rx, g.times_base - g.times_px as i32, rw, g.times_px as i32),
            },
        ),
        ("row_top", (x0, play, x1 - x0, g.play_w)),
        (
            "bar_top",
            (0, g.bar_top, W as i32, crate::canvas::H as i32 - g.bar_top),
        ),
    ]
}

/// What is where, for `v` with `tools` in the bar.
pub fn layout(v: Shown, lyrics: bool, tools: usize) -> Layout {
    layout_of(geo(v), slots(v), v, lyrics, tools)
}

/// [`layout`] with `g`'s numbers and `s`'s slots: how the contract lays out a theme before it is
/// in use.
pub(crate) fn layout_of(g: &Geo, s: &Slots, v: Shown, lyrics: bool, tools: usize) -> Layout {
    let (cy, ch) = g.cover();
    let (rx, rw) = rail_x(s);
    let rail = Rail {
        x0: rx,
        y: (g.rail_band().0 + g.rail_band().1 - g.rail_h) / 2,
        w: rw,
        h: g.rail_h,
        grab_top: g.rail_band().0,
        grab_bot: g.rail_band().1,
    };
    let mut l = Layout::new(rail, cy, cy + ch);
    if lyrics && s.lyrics != Corner::Hidden {
        let (x, y, w, h) = lyrics_rect_of(g, s, v);
        l.push(Shape::Rect { x, y, w, h }, Hit::Lyrics);
    }
    let (hx, hy, hw, hh) = heart_rect(g, s);
    l.push(
        Shape::Rect {
            x: hx,
            y: hy,
            w: hw,
            h: hh,
        },
        Hit::Like,
    );
    // The title block, from the cover's foot to the rail (beside the small cover, the whole
    // header): this song's actions.
    // A theme's title slot: the block itself.
    let (x, y, w, h) = match (v.small, s.title) {
        (true, _) => (0, cy + 8, W as i32, g.small + 24),
        (false, Some((tx, tw))) => (tx, g.title_top, tw, title_block_h(g)),
        (false, None) => {
            let y = cy + ch + 4;
            (0, y, hx, g.rail_band().0 - y)
        }
    };
    l.push(Shape::Rect { x, y, w, h }, Hit::Info);
    // The transport row as one band: each control owns the width to the midpoints with its
    // neighbours, from under the rail's times to the toolbar (v0.4's Big view rule).
    // A row a theme placed takes taps in its own band, wherever it is.
    let xs = button_cx(g, s);
    let (top, bot) = match s.row {
        true => (g.row_top, g.row_top + g.row_h),
        false => (g.times_base + 6, g.bar_top),
    };
    for (i, h) in row_hits(s).iter().enumerate() {
        let x0 = if i == 0 { 0 } else { (xs[i - 1] + xs[i]) / 2 };
        let x1 = xs.get(i + 1).map_or(W as i32, |n| (xs[i] + n) / 2);
        l.push(
            Shape::Rect {
                x: x0,
                y: top,
                w: x1 - x0,
                h: bot - top,
            },
            *h,
        );
    }
    let n = tools.clamp(2, 5) as i32;
    for i in 0..n {
        let (x0, x1) = (i * W as i32 / n, (i + 1) * W as i32 / n);
        l.push(
            Shape::Rect {
                x: x0,
                y: g.bar_top + 1,
                w: x1 - x0,
                h: crate::canvas::H as i32 - g.bar_top - 1,
            },
            Hit::Toolbar(i as u8),
        );
    }
    l
}

/// Draw Now Playing below the status bar.
pub fn render(c: &mut Canvas, t: &Theme, f: &FontSet, np: &NowPlaying, v: Shown, tools: &[Tool]) {
    let (g, sl) = (geo(v), slots(v));
    fill_rect(c, 0, g.top, W as i32, crate::canvas::H as i32 - g.top, t.bg);
    let (cx, cy, cw, ch) = cover_rect(v);
    // The visualiser takes the cover's place (or sits dimmed over it); Night's small cover stays.
    let (showing, over) = (np.viz_size != viz::OFF, np.viz_size == viz::OVER);
    let hides = showing && !over && !v.small;
    if hides {
    } else if np.title.is_empty() && np.artist.is_empty() {
        crate::widgets::center(
            c,
            f,
            240.0,
            (g.cover().0 + g.cover().1 / 2) as f32,
            crate::i18n::text("Nothing playing"),
            &sty(Family::Sans, Weight::Regular, g.artist_px + 4.0, t.dim, 0.0),
        );
    } else {
        // At a third in Night, or with the palette (not further) where the full cover was asked for.
        let op = match (t.night, v.small) {
            (true, false) => Theme::NIGHT_DIM_PCT as f32 / 100.0,
            _ => t.art_op(),
        };
        match np.art_full {
            Some(img) if img.w == cw as usize => {
                let skip = img.h.saturating_sub(ch as usize) / 2;
                crate::art::draw_image_rows(c, t, cx, cy, img, op, skip..skip + ch as usize)
            }
            _ => crate::art::block_cached(c, t, cx, cy, cw, ch, np.art, op),
        }
    }
    if showing {
        if over && !v.small {
            viz::veil(c, v);
        }
        viz::draw(c, t, f, np, v);
    }
    if np.lyrics && sl.lyrics != Corner::Hidden {
        let st = sty(Family::Mono, Weight::Regular, 13.0, t.ink, 0.14);
        let (x, y, w, h) = lyrics_rect(v);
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
        let x = cx + cw + 18;
        let block = g.title_lh + g.artist_px as i32 + 10;
        (x, cy + (ch - block) / 2, (W as i32 - SIDE - x) as f32)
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
    let tst = sty(Family::Sans, Weight::ExtraBold, g.title_px, t.ink, 0.0);
    let base = title_top + g.title_lh - (g.title_lh - g.title_px as i32) / 2 - 4;
    line(c, base, np.title, &tst);
    let ast = sty(Family::Sans, Weight::Regular, g.artist_px, t.dim, 0.0);
    let abase = title_top + g.title_lh + g.artist_px as i32 + 2;
    line(c, abase, np.artist, &ast);
    icons::heart(
        c,
        (hx + hw / 2) as f32,
        (hy + hh / 2) as f32,
        g.heart_icon,
        if np.liked { t.acc } else { t.faint },
    );

    // The rail, its thumb always shown: it is the thing to grab.
    let ry = (g.rail_band().0 + g.rail_band().1 - g.rail_h) / 2;
    let (rx, rw) = rail_x(sl);
    let thumb = if np.scrubbing { g.thumb + 8 } else { g.thumb };
    crate::parts5::seek_bar(c, t, rx, ry, rw, g.rail_h, np.progress, thumb);
    let ts = sty(Family::Mono, Weight::Regular, g.times_px, t.dim, 0.06);
    if sl.times == Times::Split {
        text::draw(c, f, rx as f32, g.times_base as f32, np.elapsed, &ts);
    }
    if sl.times != Times::Hidden {
        let (x, y) = ((rx + rw) as f32, g.times_base as f32);
        right(c, f, x, y, np.remaining, &ts);
    }

    // Transport. Shuffle and repeat trade ends when the theme says.
    let xs = button_cx(g, sl);
    let ty = (g.row_top + g.row_h / 2) as f32;
    let [(_, si), (_, pi), (pw, playi), (_, ni), (_, ri)] = g.buttons();
    let (sx, rpx) = match sl.swap_ends {
        false => (xs[0], xs[4]),
        true => (xs[4], xs[0]),
    };
    icons::shuffle(c, sx as f32, ty, si, if np.shuffle { t.acc } else { t.dim });
    icons::prev(c, xs[1] as f32, ty, pi, t.ink);
    crate::parts5::play(c, t, xs[2], ty, pw, playi, np.playing);
    icons::next(c, xs[3] as f32, ty, ni, t.ink);
    icons::repeat(
        c,
        rpx as f32,
        ty,
        ri,
        if np.repeat > 0 { t.acc } else { t.dim },
    );
    if np.repeat == 1 {
        fill_rect(c, rpx - 1, ty as i32 - 1, 3, 3, t.acc);
    }

    // The toolbar: equal slots.
    crate::parts5::toolbar(c, t, f, tools, g.bar_top, g.bar_icon, v.size);
}

/// Night's middle with "Next songs at night" on: the band between the small cover and the title,
/// which opens Up Next; under the lyric line when that is shown (`line`). Nothing at Day, or with
/// the big cover.
pub fn next_rect(v: Shown, line: bool) -> Option<(i32, i32, i32, i32)> {
    if !v.small {
        return None;
    }
    let g = geo(v);
    let top = match line {
        true => {
            let (_, y, _, h) = extras::line_rect_of(g, slots(v), v);
            y + h + 8
        }
        false => g.cover().0 + 20 + g.small + 16,
    };
    Some((SIDE, top, W as i32 - 2 * SIDE, g.title_top - 8 - top))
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
    let Some((x, y, w, h)) = next_rect(v, line) else {
        return;
    };
    // As many as fit at 64 px each: one at Huge under the lyric line.
    let n = match v.size {
        Size::Big => 3,
        Size::Huge => 2,
    }
    .min(h / 64)
    .max(1);
    let px = 22.0;
    let row = (h / n).min(88);
    let tst = sty(Family::Sans, Weight::Regular, px, t.dim, 0.0);
    let ast = sty(Family::Sans, Weight::Regular, px - 4.0, t.faint, 0.0);
    for (i, (title, artist)) in songs.iter().take(n as usize).enumerate() {
        let ry = y + i as i32 * row;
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
pub mod viz;
pub use extras::{line_rect, render_count, render_line};
pub(crate) mod slots;
pub use slots::Slots;
use slots::{Corner, Times};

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
mod tests;
