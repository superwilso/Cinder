//! v0.5's settings screens (`docs/PLAN_v0.5.md` P4): one list of rows, drawn the same on every
//! page, from the playable board. The app says what the rows are; nothing here knows a setting.
//!
//! A choice shows every option, so one tap sets it and nothing cycles. [`lay`] places the rows
//! once; [`render`] and [`hit`] read it.

use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::lib5::{self, LibHit, Playing, Thumbs, SIDE};
use crate::np5::Size;
use crate::text::{self, Family, FontSet, TextStyle, Weight};
use crate::theme::Theme;
use crate::widgets::{center_in, disc, fill_rect, right, shrink, stroke_rect, sty};
use embedded_graphics::pixelcolor::Rgb888;

const CHIP_H: i32 = 56;
/// A step or a swatch.
const STEP_H: i32 = 56;
const PAD: i32 = 16;
/// The same over a page's songs ([`lay_above`]).
const TIGHT_PAD: i32 = 8;
/// Where a [`Kind::Door`]'s rule is: the switch's side is the switch and 24 px before it.
const DOOR_X: i32 = W as i32 - SIDE - crate::kit::SWITCH_W - 24;
/// A [`Kind::Bar`]'s thickness.
const BAR_H: i32 = 32;
/// A bar of several parts is read by its lengths, so it needs less.
const PARTS_H: i32 = 16;
/// A [`Kind::Slots`] tile's height.
const SLOT_H: i32 = 96;
/// What a [`Kind::Heard`] row adds for its bar.
const HEARD_H: i32 = 14;
/// A [`Kind::Tiles`] tile's height.
const TILE_H: i32 = 112;
/// The least a tile with an icon takes: the icon stays clear of the name at Huge too.
const ICON_TILE_H: i32 = 134;
/// Tiles with icons share out the room under them, up to this.
const TILE_MAX: i32 = 148;
/// A button on its own row, as tall as a page's Play.
const BTN_H: i32 = 72;
/// A card's icon tile, and where its words start after it.
const CARD_TILE: i32 = 64;
const CARD_LEAD: i32 = CARD_TILE + 16;
/// A [`Kind::Card`] button's height, and what its word is padded by each side.
const CARD_BTN_H: i32 = 48;
const CARD_BTN_PAD: f32 = 18.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A heading over the rows that follow.
    Sec,
    /// Opens a page or a sheet; its value, if it has one, before the chevron.
    Nav(String),
    /// A book: opens its page, and how much of it is heard (0 to 100) runs under its words.
    Heard(u8),
    /// A row of the Settings root: [`Nav`](Kind::Nav) with an accent icon and a taller row.
    Entry(String, Glyph),
    Toggle(bool),
    /// A switch whose words open its page: a tap left of the rule is `Opt(i, 0)`, right of it
    /// (the switch) `Row(i)`.
    Door(bool),
    /// One of these words.
    Pick(Vec<String>, usize),
    /// A level, 1..=n.
    Steps(usize, usize),
    /// One of these colours. One past the built-in accents is the listener's own: its dot opens the page.
    Colours(Vec<Rgb888>, usize),
    /// The page with every colour ([`crate::accent5`]), and the one in use if it is there.
    Accents(Vec<Rgb888>, Option<usize>),
    /// From lowest to highest, where it is now, and that in words.
    Slider(i32, i32, i32, String),
    /// Does something at once; `true` = it was tapped and asks.
    Act(bool),
    /// Only says something.
    Info(String),
    /// A paragraph in the dim colour, under the rows: how to get more.
    Note,
    /// The themes as small Now Playings; the one in use.
    Themes(Vec<crate::theme5::Mini>, usize),
    /// The palettes as tiles; the one in use.
    Swatches(Vec<crate::theme5::Swatch>, usize),
    /// The page's lead: an icon tile, the label large and the line under it (the live `hero`).
    Hero(Glyph),
    /// A figure and a bar under the label (the live `bar`): the figure in words, then each
    /// segment's share of the bar, in percent. The first is in the accent, the rest dimmer.
    Bar(String, Vec<u8>),
    /// The toolbar's buttons as tiles in one row (icon and name). A tap is that tile's.
    Slots(Vec<(crate::np5::Tool, String)>),
    /// A row of a sheet that asks what to do: its icon, dim, before the words, and no chevron.
    Choice(Glyph),
    /// A card: an icon, the label and the line under it, and the button word at its right. A tap
    /// anywhere on it is the button. No word, no button. `true`: it is the one in use (the network
    /// joined, the station playing), and its name says so in the accent.
    Card(Glyph, String, bool),
    /// Tiles five to a row, each an icon and a name; the one in use.
    Icons(Vec<(Glyph, String)>, Option<usize>),
    /// Tiles in two columns, each a name and a line (label, sub) under its icon, if it has one, and
    /// the one in use: a tap on one is that tile.
    Tiles(Vec<Tile>, Option<usize>),
    /// The label as a button (the live `btns`): `On` is the main action, filled; `Asking` was
    /// tapped once and waits for the second tap. Two such rows in a row share the width; of three
    /// the first takes all of it.
    Button(crate::parts5::Chip),
    /// FM radio's readout and dial ([`crate::fm5`]), the full width. A tap is the row;
    /// [`crate::fm5::hit`] says which part.
    Tuner(crate::fm5::Tuner),
    /// USB-DAC's panel where the cover sits ([`crate::dac5`]), the full width. Shows only.
    Panel(crate::dac5::Panel),
    /// The page's one round button, in its middle: Play, or Stop while it is `true`. The button is
    /// `Opt(i, 0)`; the rest of its row is nothing.
    Round(bool),
    /// A value between − (`Opt(i, 0)`) and + (`Opt(i, 1)`), with no label ([`crate::playfor5`]).
    Stepper(String),
    /// Values side by side, each between its − and its + ([`crate::step5`]): value `j`'s are
    /// `Opt(i, 2j)` and `Opt(i, 2j + 1)`.
    Step(Vec<crate::step5::Step>),
    /// The label as large figures with the line beside it. Shows only.
    Total,
    /// Up to three buttons in a row, the first the main one: play, mix again and save.
    Actions(Vec<String>),
}

/// A tile of [`Kind::Tiles`]: its icon, its name, the line under it.
pub type Tile = (Option<Glyph>, String, String);

/// The icon of a Settings root row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Size,
    Look,
    Playback,
    Liked,
    Sound,
    Library,
    Gestures,
    Power,
    Clock,
    System,
    /// A smart playlist's rules.
    Rules,
    Wifi,
    /// A network that wants a password.
    Lock,
    /// A computer on the cable (USB storage).
    Usb,
    Book,
    /// An internet radio station.
    Radio,
    /// A song and a folder on a media server.
    Note,
    Folder,
    /// A speaker on the network.
    Speaker,
    /// A phone.
    Phone,
    // The soundscapes.
    Rain,
    Storm,
    Beach,
    Stream,
    Wind,
    Fire,
    Night,
    Noise,
    // The moods, and their settings.
    Calm,
    Focus,
    Sun,
    Similar,
    Gear,
    // A page's buttons.
    Shuffle,
    Next,
    Later,
    Edit,
    Plus,
    Close,
    Server,
    Headphones,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub sub: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetHit {
    Back,
    Row(usize),
    /// Option, level or colour `k` of row `i`.
    Opt(usize, usize),
    Return,
    PlayPause,
}

struct Style {
    label: f32,
    sub: f32,
    min: i32,
}

/// The Settings root's rows: the live player's `setRow`, `setT` and `setS`.
fn entry_style(size: Size) -> Style {
    match size {
        Size::Big => Style {
            label: 28.0,
            sub: 22.0,
            min: 88,
        },
        Size::Huge => Style {
            label: 32.0,
            sub: 25.0,
            min: 104,
        },
    }
}

/// An icon's width plus the gap after it: where an entry's words start, from `SIDE`.
const ICON_W: i32 = 46;
const ICON_PX: f32 = 30.0;

fn entry_value(v: &str) -> String {
    v.to_uppercase()
}

fn entry_value_st(t: &Theme) -> TextStyle {
    sty(Family::Mono, Weight::Regular, 16.0, t.acc, 0.08)
}

fn glyph(c: &mut Canvas, g: Glyph, cx: f32, cy: f32, col: Rgb888) {
    glyph_px(c, g, cx, cy, ICON_PX, col);
}

pub(crate) fn glyph_px(c: &mut Canvas, g: Glyph, cx: f32, cy: f32, px: f32, col: Rgb888) {
    icon_of(g)(c, cx, cy, px, col);
}

pub fn icon_of(g: Glyph) -> crate::sheet5::Icon {
    match g {
        Glyph::Size => icons::eq,
        Glyph::Look => icons::half_circle,
        Glyph::Playback => icons::play,
        Glyph::Liked => icons::heart,
        Glyph::Sound => icons::sound,
        Glyph::Library => icons::library,
        Glyph::Book => icons::book,
        Glyph::Gestures => icons::phone,
        Glyph::Power => icons::battery,
        Glyph::Clock => icons::clock,
        Glyph::System => icons::crosshair,
        Glyph::Rules => icons::lyrics,
        Glyph::Wifi => icons::wifi,
        Glyph::Lock => icons::padlock,
        Glyph::Usb => icons::monitor,
        Glyph::Radio => icons::radio,
        Glyph::Note => icons::note,
        Glyph::Folder => icons::folder,
        Glyph::Speaker => icons::speaker,
        Glyph::Phone => icons::phone,
        Glyph::Rain => icons::rain,
        Glyph::Storm => icons::storm,
        Glyph::Beach => icons::beach,
        Glyph::Stream => icons::waves,
        Glyph::Wind => icons::wind,
        Glyph::Fire => icons::fire,
        Glyph::Night => icons::moon,
        Glyph::Noise => icons::noise,
        Glyph::Calm => icons::calm,
        Glyph::Focus => icons::focus,
        Glyph::Sun => icons::sun,
        Glyph::Similar => icons::similar,
        Glyph::Gear => icons::gear,
        Glyph::Shuffle => icons::shuffle,
        Glyph::Next => icons::queue_next,
        Glyph::Later => icons::queue,
        Glyph::Edit => icons::pencil,
        Glyph::Plus => icons::plus,
        Glyph::Close => icons::close,
        Glyph::Server => icons::server,
        Glyph::Headphones => icons::headphones,
    }
}

/// The hero's tile, its label's px and its line height: the live player's 88 px tile and `heroF`.
const HERO_TILE: i32 = 88;
fn hero_st(t: &Theme, size: Size) -> TextStyle {
    let px = if size == Size::Huge { 38.0 } else { 33.0 };
    sty(Family::Sans, crate::look::title_weight(), px, t.ink, 0.0)
}

fn style(size: Size) -> Style {
    match size {
        Size::Big => Style {
            label: 28.0,
            sub: 21.0,
            min: 84,
        },
        Size::Huge => Style {
            label: 32.0,
            sub: 25.0,
            min: 96,
        },
    }
}

fn label_st(t: &Theme, s: &Style, ink: Rgb888) -> TextStyle {
    let _ = t;
    sty(
        crate::parts5::row_family(),
        crate::look::row_weight(),
        s.label,
        ink,
        0.0,
    )
}

fn sub_st(t: &Theme, s: &Style) -> TextStyle {
    sty(Family::Sans, Weight::Regular, s.sub, t.dim, 0.0)
}

/// `ink` is what `parts5::chip` answered: a chip's words take its style's ink.
fn chip_st(s: &Style, ink: Rgb888) -> TextStyle {
    // The live player's option: `sS` px at the row weight (600), 12 px each side plus its border.
    sty(Family::Sans, Weight::SemiBold, s.sub, ink, 0.0)
}

/// Where a row is, its wrapped lines, and its options' boxes (x, y from the row's top, w).
struct Laid1 {
    y: i32,
    h: i32,
    label: Vec<String>,
    sub: Vec<String>,
    opts: Vec<(i32, i32, i32)>,
    /// Each option's height, and the most it grows to fill the page (tiles).
    opt_h: i32,
    grow_to: i32,
    /// A band of an equalizer: its column (x, w).
    col: Option<(i32, i32)>,
}

pub struct Laid {
    /// Settings occupies the whole body. Source, Sound and playlist pages retain transport.
    transport: bool,
    rows: Vec<Laid1>,
    pub h: i32,
    /// Compact choice rows with no rules between them (Play for…, [`lay_above`]).
    tight: bool,
}

impl Laid {
    /// Row `i` is one of the bands side by side: its slider goes up and down.
    pub fn is_band(&self, i: usize) -> bool {
        self.rows[i].col.is_some()
    }

    /// Row `i`'s top (down the rows, before scrolling) and height.
    pub fn row_y(&self, i: usize) -> Option<(i32, i32)> {
        self.rows.get(i).map(|r| (r.y, r.h))
    }

    /// Row `i`'s options' boxes (x, y down the rows, w, h), before scrolling.
    pub(crate) fn opt_rects(&self, i: usize) -> Vec<crate::slots::Rect> {
        let Some(r) = self.rows.get(i) else {
            return Vec::new();
        };
        let o = r.opts.iter();
        o.map(|&(x, y, w)| (x, r.y + y, w, r.opt_h)).collect()
    }

    pub fn max_scroll(&self, size: Size) -> i32 {
        (self.h - body_height(size, self.transport)).max(0)
    }

    fn top(&self, size: Size) -> i32 {
        if self.transport {
            top(size)
        } else {
            lib5::page_top(size)
        }
    }

    fn foot(&self, size: Size) -> i32 {
        if self.transport {
            lib5::geo(size).foot_now()
        } else {
            H as i32
        }
    }
}

pub fn top(size: Size) -> i32 {
    let g = lib5::geo(size);
    g.top + g.head_h + g.gap()
}

const BANDS: usize = 5;
const BAND_X: i32 = 14;
/// Above and below a band's track: its value and its name.
const BAND_TOP: i32 = 52;
const BAND_FOOT: i32 = 48;

/// "1000 Hz" in a narrow column.
fn band_word(s: &str) -> String {
    s.trim_end_matches(" Hz").to_string()
}

/// A band's track: its y from the row's top, and its height.
fn band_track(h: i32) -> (i32, i32) {
    (BAND_TOP, h - BAND_TOP - BAND_FOOT)
}

fn bar_h(shares: &[u8]) -> i32 {
    if shares.len() > 1 {
        PARTS_H
    } else {
        BAR_H
    }
}

/// How far right of the margin a row's words start: past its icon.
fn lead(k: &Kind) -> i32 {
    match k {
        Kind::Entry(..) | Kind::Choice(_) => ICON_W,
        Kind::Card(..) => CARD_LEAD,
        _ => 0,
    }
}

/// The room a row's right end keeps for its switch, chevron or value.
fn trail_w(f: &FontSet, t: &Theme, s: &Style, k: &Kind) -> f32 {
    match k {
        Kind::Toggle(_) => crate::kit::SWITCH_W as f32 + 20.0,
        Kind::Door(_) => (W as i32 - SIDE - DOOR_X) as f32 + 34.0,
        Kind::Heard(_) => 36.0,
        Kind::Nav(v) if v.is_empty() => 36.0,
        Kind::Nav(v) => text::measure(f, v, &value_st(t, s)) + 52.0,
        Kind::Entry(v, _) => text::measure(f, &entry_value(v), &entry_value_st(t)) + 52.0,
        Kind::Slider(_, _, _, v) | Kind::Bar(v, _) => text::measure(f, v, &value_st(t, s)) + 20.0,
        Kind::Card(_, v, _) if v.is_empty() => 0.0,
        Kind::Card(_, v, _) => text::measure(f, v, &chip_st(s, t.ink)) + 2.0 * CARD_BTN_PAD + 20.0,
        Kind::Info(v) => {
            let w = text::measure(f, v, &sub_st(t, s)) + 20.0;
            // A long fact goes under its name instead.
            if w > 230.0 {
                0.0
            } else {
                w
            }
        }
        _ => 0.0,
    }
}

fn value_st(t: &Theme, s: &Style) -> TextStyle {
    sty(Family::Sans, Weight::SemiBold, s.sub, t.acc, 0.0)
}

/// [`lay`] for a sheet, which does not scroll: rows that would run under its bar (the Quick panel at
/// Huge) give up the air above and below their words until they fit.
pub fn lay_tight(f: &FontSet, t: &Theme, size: Size, rows: &[Row]) -> Laid {
    let mut l = lay(f, t, size, rows);
    let over = l.h - 16 - crate::sheet5::ROWS_ROOM;
    let bare = |r: &Laid1| r.opts.is_empty() && r.col.is_none();
    let n = l.rows.iter().filter(|r| bare(r)).count() as i32;
    if over <= 0 || n == 0 {
        return l;
    }
    let (s, cut) = (style(size), (over + n - 1) / n);
    let mut up = 0;
    for r in &mut l.rows {
        r.y -= up;
        if bare(r) {
            let words = r.label.len() as f32 * s.label * 1.2 + r.sub.len() as f32 * s.sub * 1.3;
            let take = cut.min(r.h - words as i32 - 8).max(0);
            r.h -= take;
            up += take;
        }
    }
    l.h -= up;
    l
}

fn body_height(size: Size, transport: bool) -> i32 {
    if transport {
        lib5::ret_top(size) - top(size)
    } else {
        H as i32 - lib5::page_top(size)
    }
}

pub fn lay(f: &FontSet, t: &Theme, size: Size, rows: &[Row]) -> Laid {
    layout(f, t, size, rows, true, false)
}

/// [`lay`] for rows that stand over a page's songs: choices close together, no rules between.
pub fn lay_above(f: &FontSet, t: &Theme, size: Size, rows: &[Row]) -> Laid {
    layout(f, t, size, rows, true, true)
}

/// A Settings page has no playing bar, even in themes that put it under the header.
pub fn settings(f: &FontSet, t: &Theme, size: Size, rows: &[Row]) -> Laid {
    layout(f, t, size, rows, false, false)
}

fn layout(f: &FontSet, t: &Theme, size: Size, rows: &[Row], transport: bool, tight: bool) -> Laid {
    let s = style(size);
    let wide = (W as i32 - 2 * SIDE) as f32;
    let sh = (s.sub * 1.3) as i32;
    let mut y = 0;
    let mut out = Vec::new();
    let slides = |r: &Row| matches!(r.kind, Kind::Slider(..));
    let mut i = 0;
    while let Some(r) = rows.get(i) {
        // Five sliders or more in a row are bands: side by side, all in view.
        let n = rows[i..].iter().take_while(|r| slides(r)).count();
        if n >= BANDS {
            let h = (body_height(size, transport) - y - 16).max(340);
            let w = (W as i32 - 2 * BAND_X) / n as i32;
            for k in 0..n as i32 {
                out.push(Laid1 {
                    y,
                    h,
                    label: vec![band_word(&rows[i + k as usize].label)],
                    sub: vec![],
                    opts: vec![],
                    opt_h: CHIP_H,
                    grow_to: 0,
                    col: Some((BAND_X + k * w, w)),
                });
            }
            y += h;
            i += n;
            continue;
        }
        i += 1;
        if r.kind == Kind::Sec {
            out.push(Laid1 {
                y,
                h: 52,
                label: vec![r.label.clone()],
                sub: vec![],
                opts: vec![],
                opt_h: CHIP_H,
                grow_to: 0,
                col: None,
            });
            y += 52;
            continue;
        }
        if let Some((cols, side, th, n)) = grid(size, &r.kind) {
            let w = (W as i32 - 2 * side - crate::theme5::GAP * (cols - 1)) / cols;
            let opts: Vec<(i32, i32, i32)> = (0..n as i32)
                .map(|k| {
                    let (cx, cy) = (k % cols, k / cols);
                    (
                        side + cx * (w + crate::theme5::GAP),
                        8 + cy * (th + crate::theme5::GAP),
                        w,
                    )
                })
                .collect();
            let h = opts.last().map_or(16, |o| o.1 + th + 14);
            out.push(Laid1 {
                y,
                h,
                label: vec![],
                sub: vec![],
                opts,
                opt_h: th,
                grow_to: grid_max(&r.kind),
                col: None,
            });
            y += h;
            continue;
        }
        // Drawn whole by their own files: the height, the target, and the part that grows (USB-DAC's
        // meters) with the most it takes.
        let drawn = match &r.kind {
            Kind::Tuner(_) => Some((crate::fm5::height(size), vec![], (CHIP_H, 0))),
            Kind::Panel(_) => {
                let meters = crate::dac5::METERS;
                Some((meters.0 + crate::dac5::words_h(size), vec![], meters))
            }
            Kind::Accents(v, _) => {
                use crate::accent5::{cells, height, CELL_H};
                Some((height(v.len()), cells(v.len()), (CELL_H, 0)))
            }
            Kind::Round(_) => {
                let b = crate::dac5::round_at();
                Some((crate::dac5::ROUND_H, vec![b], (b.2, 0)))
            }
            _ => None,
        };
        if let Some((h, opts, (opt_h, grow_to))) = drawn {
            out.push(Laid1 {
                y,
                h,
                label: vec![],
                sub: vec![],
                opts,
                opt_h,
                grow_to,
                col: None,
            });
            y += h;
            continue;
        }
        let note = rows.get(i).is_some_and(|n| n.kind == Kind::Note);
        if let Some(p) = crate::playfor5::place(size, &r.kind, note) {
            out.push(Laid1 {
                y,
                h: p.h,
                label: vec![],
                sub: vec![],
                opts: p.opts,
                opt_h: p.opt_h,
                grow_to: 0,
                col: None,
            });
            y += p.h;
            continue;
        }
        if let Kind::Hero(_) = r.kind {
            let (st, sub_s) = (hero_st(t, size), style(size));
            let tw = wide - (HERO_TILE + 20) as f32;
            let label = crate::widgets::wrap(f, &r.label, &st, tw);
            let sub = crate::widgets::wrap(f, &r.sub, &sub_st(t, &sub_s), tw);
            let text_h = label.len() as i32 * (st.size * 1.1) as i32
                + 6
                + sub.len() as i32 * (sub_s.sub * 1.3) as i32;
            let h = (text_h.max(HERO_TILE) + 36).min(190);
            out.push(Laid1 {
                y,
                h,
                label,
                sub,
                opts: vec![],
                opt_h: CHIP_H,
                grow_to: 0,
                col: None,
            });
            y += h;
            continue;
        }
        if let Kind::Button(_) = r.kind {
            let button = |r: &&Row| matches!(r.kind, Kind::Button(_));
            let more = rows[i..].iter().take_while(button).count();
            // Two at a time, the odd one first; the pair's rows have one y.
            let n = 1 + more % 2;
            let w = (wide as i32 - 8 * (n as i32 - 1)) / n as i32;
            for (k, r) in rows[i - 1..i - 1 + n].iter().enumerate() {
                out.push(Laid1 {
                    y,
                    h: BTN_H + 16,
                    label: vec![r.label.clone()],
                    sub: vec![],
                    opts: vec![(SIDE + k as i32 * (w + 8), 8, w)],
                    opt_h: BTN_H,
                    grow_to: 0,
                    col: None,
                });
            }
            y += BTN_H + 16;
            i += n - 1;
            continue;
        }
        if r.kind == Kind::Note {
            let lines = crate::widgets::wrap(f, &r.label, &sub_st(t, &s), wide);
            let h = lines.len() as i32 * sh + 28;
            out.push(Laid1 {
                y,
                h,
                label: lines,
                sub: vec![],
                opts: vec![],
                opt_h: CHIP_H,
                grow_to: 0,
                col: None,
            });
            y += h;
            continue;
        }
        let entry = matches!(r.kind, Kind::Entry(..));
        let s = if entry {
            entry_style(size)
        } else {
            style(size)
        };
        let (lh, sh) = ((s.label * 1.2) as i32, (s.sub * 1.3) as i32);
        let room = wide - lead(&r.kind) as f32 - trail_w(f, t, &s, &r.kind);
        let wrap = |v: &str, st: &TextStyle| crate::widgets::wrap(f, v, st, room);
        // No label (FM's step row): the choices start at the top, with no empty line above.
        let label = if r.label.is_empty() {
            vec![]
        } else if let Kind::Card(..) = r.kind {
            // Its name is someone else's (a network, a station): two lines of it are enough.
            crate::page5::lines(f, &r.label, &label_st(t, &s, t.ink), room, 2)
        } else {
            wrap(&r.label, &label_st(t, &s, t.ink))
        };
        let mut sub = if r.sub.is_empty() {
            vec![]
        } else {
            wrap(&r.sub, &sub_st(t, &s))
        };
        if let Kind::Info(v) = &r.kind {
            if trail_w(f, t, &s, &r.kind) == 0.0 && !v.is_empty() {
                sub.extend(wrap(v, &sub_st(t, &s)));
            }
        }
        let text_h = label.len() as i32 * lh + sub.len() as i32 * sh;
        let mut h = (text_h + 2 * PAD).max(s.min);
        if let Kind::Card(..) = r.kind {
            h = h.max(CARD_TILE + 28);
        }
        if let Kind::Heard(_) = r.kind {
            h += HEARD_H;
        }
        let mut opts = Vec::new();
        let pad = if tight { TIGHT_PAD } else { PAD };
        let oy = match (text_h, tight) {
            (0, true) => 0,
            (0, false) => 8,
            (_, true) => pad + text_h + 6,
            _ => pad + text_h + 10,
        };
        let n = match &r.kind {
            Kind::Pick(words, _) => {
                // The canvas rule: equal columns. Up to 3, or up to 5 short words, one line;
                // four with a long one 2x2; else 3 columns, or 2 when a word would be cut off.
                let k = words.len().max(1);
                let cols = if k <= 3 || (k <= 5 && words.iter().all(|w| w.chars().count() <= 7)) {
                    k
                } else if k == 4 {
                    2
                } else {
                    3
                };
                let width =
                    |cols: usize| (W as i32 - 2 * SIDE - 8 * (cols as i32 - 1)) / cols as i32;
                let st = chip_st(&s, t.ink);
                // A word a little too long is drawn a little smaller, not on a line of its own.
                let cut = |w: &String| text::measure(f, w, &st) * 0.86 > (width(cols) - 16) as f32;
                let cols = if cols > 2 && words.iter().any(cut) {
                    2
                } else {
                    cols
                };
                let w = width(cols);
                for i in 0..words.len() {
                    let (c, l) = ((i % cols) as i32, (i / cols) as i32);
                    opts.push((SIDE + c * (w + 8), oy + l * (CHIP_H + 8), w));
                }
                0
            }
            Kind::Steps(n, _) => *n,
            Kind::Colours(c, _) => c.len(),
            _ => 0,
        };
        for k in 0..n as i32 {
            let w = (W as i32 - 2 * SIDE - 8 * (n as i32 - 1)) / n as i32;
            opts.push((SIDE + k * (w + 8), oy, w));
        }
        if let Kind::Slider(..) = r.kind {
            opts.push((SIDE, PAD + text_h + 2, W as i32 - 2 * SIDE));
        }
        if let Kind::Bar(..) = r.kind {
            opts.push((SIDE, PAD + text_h + 6, W as i32 - 2 * SIDE));
        }
        if let Kind::Step(v) = &r.kind {
            opts = crate::step5::opts(v.len(), oy);
        }
        let tall = match &r.kind {
            Kind::Bar(_, shares) => bar_h(shares),
            Kind::Step(_) => crate::step5::height(size),
            _ => CHIP_H,
        };
        if let Some(last) = opts.last() {
            h = last.1 + tall + pad;
        }
        out.push(Laid1 {
            y,
            h,
            label,
            sub,
            opts,
            opt_h: tall,
            grow_to: 0,
            col: None,
        });
        y += h;
    }
    let room = body_height(size, transport) - 16;
    grow(&mut out, &mut y, room);
    Laid {
        transport,
        rows: out,
        h: y + 16,
        tight,
    }
}

/// A page with few tiles and room under them: its tiles (or USB-DAC's meters) grow into it, so
/// nothing is left empty.
fn grow(rows: &mut [Laid1], y: &mut i32, room: i32) {
    let spare = room - *y;
    let Some(i) = rows.iter().position(|r| r.grow_to > r.opt_h) else {
        return;
    };
    let r = &mut rows[i];
    let tops: std::collections::BTreeSet<i32> = r.opts.iter().map(|o| o.1).collect();
    let lines = tops.len().max(1) as i32;
    let dh = (spare / lines).min(r.grow_to - r.opt_h);
    if spare <= 0 || dh <= 0 {
        return;
    }
    let step = r.opt_h + crate::theme5::GAP;
    for o in &mut r.opts {
        let line = (o.1 - 8) / step;
        o.1 = 8 + line * (step + dh);
    }
    r.opt_h += dh;
    r.h += dh * lines;
    for later in &mut rows[i + 1..] {
        later.y += dh * lines;
    }
    *y += dh * lines;
}

fn grid_max(k: &Kind) -> i32 {
    match k {
        Kind::Themes(..) => crate::theme5::theme_tile_max(),
        Kind::Swatches(..) | Kind::Icons(..) => crate::theme5::SWATCH_MAX,
        Kind::Tiles(t, _) if t.iter().any(|t| t.0.is_some()) => TILE_MAX,
        _ => 0,
    }
}

/// A grid of tiles: (columns, side margin, tile height, how many).
fn grid(size: Size, k: &Kind) -> Option<(i32, i32, i32, usize)> {
    use crate::theme5::*;
    match k {
        Kind::Themes(m, _) => Some((THEME_COLS, THEME_SIDE, theme_tile_h(size), m.len())),
        Kind::Swatches(s, _) => Some((SWATCH_COLS, SIDE, SWATCH_H, s.len())),
        Kind::Slots(t) => Some((t.len().max(1) as i32, SIDE, SLOT_H, t.len())),
        // Three tiles share the width; more go five to a row.
        Kind::Icons(t, _) => Some((t.len().clamp(3, 5) as i32, SIDE, SLOT_H, t.len())),
        // One tile takes the width: half a row of nothing is a dead band.
        Kind::Tiles(t, _) => {
            let icons = t.iter().any(|t| t.0.is_some());
            let h = if icons { ICON_TILE_H } else { TILE_H };
            Some((t.len().clamp(1, 2) as i32, SIDE, h, t.len()))
        }
        _ => None,
    }
}

pub fn hit(size: Size, rows: &[Row], l: &Laid, scroll: i32, x: i32, y: i32) -> Option<SetHit> {
    if l.transport && lib5::on_bar(size, top(size), y) {
        return Some(match lib5::return_hit(size, x) {
            LibHit::PlayPause => SetHit::PlayPause,
            _ => SetHit::Return,
        });
    }
    if y < l.top(size) {
        return (y >= lib5::geo(size).top && x < lib5::BACK_W * 2).then_some(SetHit::Back);
    }
    rows_hit(rows, l, x, y - l.top(size) + scroll)
}

/// Is `x` on a card's button, for the cards whose button and words do different things?
pub fn on_card_button(f: &FontSet, t: &Theme, size: Size, r: &Row, x: i32) -> bool {
    let w = trail_w(f, t, &style(size), &r.kind) as i32;
    matches!(r.kind, Kind::Card(..)) && x >= W as i32 - SIDE - w
}

/// The slider at screen (x, y), if one is: a finger down there takes it.
pub fn slider_at(
    size: Size,
    rows: &[Row],
    l: &Laid,
    scroll: i32,
    (x, y): (i32, i32),
) -> Option<usize> {
    if y < l.top(size) || y >= l.foot(size) {
        return None;
    }
    let cy = y - l.top(size) + scroll;
    rows.iter().zip(&l.rows).position(|(r, at)| {
        if let Some((cx, w)) = at.col {
            return (cx..cx + w).contains(&x) && (at.y..at.y + at.h).contains(&cy);
        }
        let track = at.opts.first().map(|o| at.y + o.1);
        let on = track.is_some_and(|t| (t..t + CHIP_H).contains(&cy));
        on && matches!(r.kind, Kind::Slider(..))
    })
}

/// The value a finger at screen (x, y) gives row `i`'s slider.
pub fn slider_value(
    size: Size,
    l: &Laid,
    scroll: i32,
    i: usize,
    (lo, hi): (i32, i32),
    (x, y): (i32, i32),
) -> i32 {
    let at = &l.rows[i];
    let part = if at.col.is_some() {
        let (ty, th) = band_track(at.h);
        let down = y - l.top(size) + scroll - at.y - ty;
        1.0 - down.clamp(0, th) as f32 / th as f32
    } else {
        let w = W as i32 - 2 * SIDE;
        (x - SIDE).clamp(0, w) as f32 / w as f32
    };
    lo + (part * (hi - lo) as f32).round() as i32
}

/// [`hit`] for the rows alone, `cy` px down them: a sheet that holds some.
pub fn rows_hit(rows: &[Row], l: &Laid, x: i32, cy: i32) -> Option<SetHit> {
    // Two buttons share a line: the second one's half starts midway between them.
    let mine = |k: usize, r: &Laid1| {
        !matches!(rows.get(k).map(|r| &r.kind), Some(Kind::Button(_)))
            || r.opts
                .iter()
                .all(|&(bx, _, w)| (bx - 4..bx + w + 4).contains(&x.clamp(SIDE, W as i32 - SIDE)))
    };
    let i = (l.rows.iter().enumerate())
        .position(|(k, r)| (r.y..r.y + r.h).contains(&cy) && mine(k, r))?;
    let r = &l.rows[i];
    match rows.get(i)?.kind {
        // A slider is dragged (`slider_at`), not tapped.
        Kind::Sec
        | Kind::Info(_)
        | Kind::Slider(..)
        | Kind::Note
        | Kind::Hero(_)
        | Kind::Panel(_)
        | Kind::Total
        | Kind::Bar(..) => None,
        Kind::Pick(..)
        | Kind::Steps(..)
        | Kind::Colours(..)
        | Kind::Accents(..)
        | Kind::Themes(..)
        | Kind::Swatches(..)
        | Kind::Slots(..)
        | Kind::Icons(..)
        | Kind::Stepper(_)
        | Kind::Step(_)
        | Kind::Round(_)
        | Kind::Actions(_)
        | Kind::Tiles(..) => r
            .opts
            .iter()
            .position(|&(ox, oy, w)| {
                // Half the gap belongs to each neighbour.
                (ox - 5..ox + w + 5).contains(&x)
                    && (oy - 5..oy + r.opt_h + 5).contains(&(cy - r.y))
            })
            .map(|k| SetHit::Opt(i, k)),
        Kind::Door(_) if x < DOOR_X => Some(SetHit::Opt(i, 0)),
        _ => Some(SetHit::Row(i)),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    size: Size,
    title: &str,
    rows: &[Row],
    l: &Laid,
    scroll: i32,
    now: &Playing,
) {
    let g = lib5::geo(size);
    crate::look::clear_page(c, t, g.top, H as i32 - g.top);
    draw_rows(c, t, f, size, rows, l, scroll, (l.top(size), l.foot(size)));
    lib5::header(c, t, f, size, title);
    if l.transport {
        crate::parts5::return_bar(c, t, f, thumbs, size, top(size), now);
    }
}

/// The switch of a row at `y`, `h` tall: the square one's box (the pill and the tick stand in it).
pub(crate) fn switch_rect(y: i32, h: i32) -> (i32, i32, i32, i32) {
    let (w, sh) = (crate::kit::SWITCH_W, crate::kit::SWITCH_H);
    (W as i32 - SIDE - w, y + h / 2 - sh / 2, w, sh)
}

/// The rows in the window `(tp, rt)`.
#[allow(clippy::too_many_arguments)]
pub fn draw_rows(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    rows: &[Row],
    l: &Laid,
    scroll: i32,
    (tp, rt): (i32, i32),
) {
    let rx = W as i32 - SIDE;
    for (r, at) in rows.iter().zip(&l.rows) {
        let y = tp + at.y - scroll;
        if y >= rt {
            break;
        }
        if y + at.h <= tp {
            continue;
        }
        let entry = matches!(r.kind, Kind::Entry(..));
        let s = if entry {
            entry_style(size)
        } else {
            style(size)
        };
        let (lh, sh) = ((s.label * 1.2) as i32, (s.sub * 1.3) as i32);
        let tx = SIDE + lead(&r.kind);
        if r.kind == Kind::Sec {
            let st = sty(Family::Mono, Weight::Regular, 16.0, t.faint, 0.12);
            text::draw(c, f, SIDE as f32, (y + 36) as f32, &r.label, &st);
            continue;
        }
        match &r.kind {
            Kind::Tuner(v) => {
                crate::fm5::draw(c, t, f, size, (y, at.h), v);
                continue;
            }
            Kind::Accents(v, sel) => {
                crate::accent5::draw(c, t, f, size, y, (&r.label, &r.sub), v, *sel);
                continue;
            }
            Kind::Panel(v) => {
                crate::dac5::draw(c, t, f, size, (y, at.opt_h), v);
                continue;
            }
            Kind::Round(on) => {
                crate::dac5::round(c, t, y, *on);
                continue;
            }
            Kind::Stepper(_) | Kind::Total | Kind::Actions(_) => {
                crate::playfor5::draw(c, t, f, size, y, r);
                continue;
            }
            _ => {}
        }
        if let Kind::Step(v) = &r.kind {
            crate::step5::draw(c, t, f, size, y, v, &at.opts);
        }
        if let Kind::Hero(g) = r.kind {
            let mid = y + 16 + (at.h - 36) / 2;
            let tile = (SIDE, mid - HERO_TILE / 2, HERO_TILE, HERO_TILE);
            crate::parts5::tile(c, tile, t.panel);
            glyph_px(c, g, (SIDE + HERO_TILE / 2) as f32, mid as f32, 46.0, t.acc);
            let (st, sst2) = (hero_st(t, size), sub_st(t, &s));
            let (lh2, sh2) = ((st.size * 1.1) as i32, (s.sub * 1.3) as i32);
            let block = at.label.len() as i32 * lh2 + 6 + at.sub.len() as i32 * sh2;
            let (tx2, mut base) = ((SIDE + HERO_TILE + 20) as f32, mid - block / 2);
            for line in &at.label {
                text::draw(
                    c,
                    f,
                    tx2,
                    (base as f32 + st.size * 0.9).round(),
                    line.trim_end(),
                    &st,
                );
                base += lh2;
            }
            base += 6;
            for line in &at.sub {
                text::draw(
                    c,
                    f,
                    tx2,
                    (base as f32 + s.sub).round(),
                    line.trim_end(),
                    &sst2,
                );
                base += sh2;
            }
            continue;
        }
        match &r.kind {
            Kind::Note => {
                let st = sub_st(t, &s);
                for (k, line) in at.label.iter().enumerate() {
                    let base = (y + 12 + k as i32 * sh) as f32 + s.sub;
                    text::draw(c, f, SIDE as f32, base, line.trim_end(), &st);
                }
                continue;
            }
            Kind::Themes(minis, sel) => {
                for (k, (m, &(x, oy, w))) in minis.iter().zip(&at.opts).enumerate() {
                    let px = s.sub - 1.0;
                    let at = (x, y + oy, w, at.opt_h);
                    crate::theme5::mini(c, t, f, size, at, m, k == *sel, px);
                }
                continue;
            }
            Kind::Slots(tools) => {
                let st = sty(Family::Sans, Weight::SemiBold, s.sub - 3.0, t.ink, 0.0);
                for ((tool, name), &(x, oy, w)) in tools.iter().zip(&at.opts) {
                    let (y, room) = (y + oy, (w - 16) as f32);
                    crate::parts5::tile(c, (x, y, w, at.opt_h), t.panel);
                    crate::parts5::tile_edge(c, (x, y, w, at.opt_h), t.ctrl(), 1);
                    // The tiles' order: the icon top left, the name at the foot.
                    tool.icon(c, (x + 25) as f32, (y + 29) as f32, ICON_PX, t.acc);
                    let st = shrink(f, name, &st, room);
                    let name = crate::widgets::fit(f, name, &st, room);
                    let base = (y + at.opt_h - 16) as f32;
                    text::draw(c, f, (x + 10) as f32, base, &name, &st);
                }
                continue;
            }
            Kind::Icons(tiles, sel) => {
                for (k, ((g, name), &(x, oy, w))) in tiles.iter().zip(&at.opts).enumerate() {
                    let (y, on) = (y + oy, *sel == Some(k));
                    let (bg, line, ink, icon) = match on {
                        true => (t.acc, t.acc, t.acc_ink, t.acc_ink),
                        false => (t.panel, t.line, t.ink, t.acc),
                    };
                    crate::parts5::tile(c, (x, y, w, at.opt_h), bg);
                    crate::parts5::tile_edge(c, (x, y, w, at.opt_h), line, 1);
                    let mid = (x + w / 2) as f32;
                    glyph(c, *g, mid, (y + at.opt_h / 2 - 14) as f32, icon);
                    let st = sty(Family::Sans, Weight::SemiBold, s.sub - 2.0, ink, 0.0);
                    center_in(c, f, (x + 4, w - 8), (y + at.opt_h - 14) as f32, name, &st);
                }
                continue;
            }
            Kind::Tiles(tiles, on) => {
                for (k, ((icon, name, sub), &(x, oy, w))) in tiles.iter().zip(&at.opts).enumerate()
                {
                    let y = y + oy;
                    let (mut nst, mut sst2) = (label_st(t, &s, t.ink), sub_st(t, &s));
                    let (mut bg, mut edge) = (t.panel, t.line);
                    if *on == Some(k) {
                        (bg, edge) = (t.acc, t.acc);
                        (nst.color, sst2.color) = (t.acc_ink, t.acc_ink);
                    }
                    crate::parts5::tile(c, (x, y, w, at.opt_h), bg);
                    crate::parts5::tile_edge(c, (x, y, w, at.opt_h), edge, 1);
                    let room = (w - 2 * PAD) as f32;
                    let mut base = (y + 20) as f32 + s.label * 0.92;
                    if let Some(g) = icon {
                        // The Places tiles' order: the icon on top, the words at the foot.
                        let ink = if *on == Some(k) { t.acc_ink } else { t.acc };
                        glyph(c, *g, (x + PAD + 14) as f32, (y + 32) as f32, ink);
                        base = (y + at.opt_h - 20) as f32 - s.sub * 1.4;
                    }
                    let nst = shrink(f, name, &nst, room);
                    let name = crate::widgets::fit(f, name, &nst, room);
                    text::draw(c, f, (x + PAD) as f32, base, &name, &nst);
                    let sst2 = shrink(f, sub, &sst2, room);
                    let sub = crate::widgets::fit(f, sub, &sst2, room);
                    let base = (y + at.opt_h - 20) as f32;
                    text::draw(c, f, (x + PAD) as f32, base, &sub, &sst2);
                }
                continue;
            }
            Kind::Button(state) => {
                let (x, oy, w) = at.opts[0];
                let ink = crate::parts5::chip(c, t, x, y + oy, w, BTN_H, *state);
                let st = chip_st(&s, ink);
                let base = (y + oy + BTN_H / 2) as f32 + st.size * 0.35;
                center_in(c, f, (x + 12, w - 24), base, &at.label[0], &st);
                continue;
            }
            Kind::Swatches(sw, sel) => {
                for (k, (p, &(x, oy, w))) in sw.iter().zip(&at.opts).enumerate() {
                    let at = (x, y + oy, w, at.opt_h);
                    crate::theme5::swatch(c, t, f, at, p, k == *sel, s.sub);
                }
                continue;
            }
            _ => {}
        }
        if let (Some((x, w)), Kind::Slider(lo, hi, v, words)) = (at.col, &r.kind) {
            let (cx, (ty, th)) = (x + w / 2, band_track(at.h));
            let py = |n: i32| y + ty + th - (n - lo) * th / (hi - lo).max(1);
            fill_rect(c, cx - 3, y + ty, 6, th, t.line);
            let (a, b) = (py(0).min(py(*v)), py(0).max(py(*v)));
            fill_rect(c, cx - 3, a, 6, b - a, t.acc);
            fill_rect(c, cx - 9, py(0) - 1, 18, 2, t.ctrl());
            disc(c, cx, py(*v), 30, t.acc);
            let num = words.trim_end_matches(" dB");
            let st = sty(Family::Sans, Weight::SemiBold, s.sub - 1.0, t.acc, 0.0);
            center_in(c, f, (x, w), (y + 26) as f32, num, &st);
            let st = sty(Family::Sans, Weight::Regular, s.sub - 2.0, t.dim, 0.0);
            center_in(c, f, (x, w), (y + at.h - 14) as f32, &at.label[0], &st);
            continue;
        }
        if !l.tight {
            crate::parts5::row_back(c, t, y, at.h, false);
        }
        let asks = matches!(r.kind, Kind::Act(true) | Kind::Card(_, _, true));
        let st = label_st(t, &s, if asks { t.acc } else { t.ink });
        let text_h = at.label.len() as i32 * lh + at.sub.len() as i32 * sh;
        // Rows without options centre their words; the rest start at the top.
        let foot = if matches!(r.kind, Kind::Heard(_)) {
            HEARD_H
        } else {
            0
        };
        let mut ty = if at.opts.is_empty() {
            y + (at.h - foot - text_h) / 2
        } else {
            y + if l.tight { TIGHT_PAD } else { PAD }
        };
        for line in &at.label {
            let base = ty as f32 + s.label * 0.92;
            text::draw(c, f, tx as f32, base, line.trim_end(), &st);
            ty += lh;
        }
        let sst = sub_st(t, &s);
        for line in &at.sub {
            let base = ty as f32 + s.sub;
            text::draw(c, f, tx as f32, base, line.trim_end(), &sst);
            ty += sh;
        }
        let mid = y + at.h / 2;
        match &r.kind {
            Kind::Toggle(on) | Kind::Door(on) => {
                if matches!(r.kind, Kind::Door(_)) {
                    icons::chevron(c, (DOOR_X - 18) as f32, mid as f32, 18.0, t.dim);
                    fill_rect(c, DOOR_X, mid - 20, 1, 40, t.ctrl());
                }
                crate::parts5::switch(
                    c,
                    t,
                    rx - crate::kit::SWITCH_W,
                    mid - crate::kit::SWITCH_H / 2,
                    *on,
                )
            }
            Kind::Heard(p) => {
                let (w, by) = (W as i32 - 2 * SIDE, y + at.h - HEARD_H - 2);
                icons::chevron(c, (rx - 8) as f32, mid as f32, 18.0, t.dim);
                fill_rect(c, SIDE, by, w, 6, t.line);
                fill_rect(c, SIDE, by, w * (*p).min(100) as i32 / 100, 6, t.acc);
            }
            Kind::Nav(v) => {
                icons::chevron(c, (rx - 8) as f32, mid as f32, 18.0, t.dim);
                let st = value_st(t, &s);
                let base = mid as f32 + s.sub * 0.35;
                right(c, f, (rx - 30) as f32, base, v, &st);
            }
            Kind::Entry(v, g) => {
                glyph(c, *g, (SIDE + ICON_W / 2 - 8) as f32, mid as f32, t.acc);
                crate::icons::chevron(c, (rx - 8) as f32, mid as f32, 18.0, t.faint);
                right(
                    c,
                    f,
                    (rx - 30) as f32,
                    mid as f32 + 5.0,
                    &entry_value(v),
                    &entry_value_st(t),
                );
            }
            Kind::Choice(g) => glyph(c, *g, (SIDE + ICON_W / 2 - 8) as f32, mid as f32, t.dim),
            Kind::Card(g, action, _) => {
                fill_rect(c, SIDE, mid - CARD_TILE / 2, CARD_TILE, CARD_TILE, t.panel);
                glyph(c, *g, (SIDE + CARD_TILE / 2) as f32, mid as f32, t.ink);
                if !action.is_empty() {
                    let st = chip_st(&s, t.ink);
                    let w = text::measure(f, action, &st) as i32 + 2 * CARD_BTN_PAD as i32;
                    let x = rx - w;
                    let by = mid - CARD_BTN_H / 2;
                    crate::parts5::chip(c, t, x, by, w, CARD_BTN_H, crate::parts5::Chip::Off);
                    let base = mid as f32 + st.size * 0.35;
                    center_in(c, f, (x, w), base, action, &st);
                }
            }
            Kind::Info(v) if trail_w(f, t, &s, &r.kind) > 0.0 => {
                right(c, f, rx as f32, mid as f32 + s.sub * 0.35, v, &sst);
            }
            Kind::Pick(words, sel) => {
                for (k, (word, &(x, oy, w))) in words.iter().zip(&at.opts).enumerate() {
                    let on = k == *sel;
                    let state = [crate::parts5::Chip::Off, crate::parts5::Chip::On][on as usize];
                    let ink = crate::parts5::chip(c, t, x, y + oy, w, CHIP_H, state);
                    let st = chip_st(&s, ink);
                    let base = (y + oy + CHIP_H / 2) as f32 + st.size * 0.35;
                    let st = shrink(f, word, &st, (w - 16) as f32);
                    center_in(c, f, (x + 8, w - 16), base, word, &st);
                }
            }
            Kind::Bar(value, shares) => {
                right(
                    c,
                    f,
                    rx as f32,
                    (y + PAD) as f32 + s.label * 0.92,
                    value,
                    &TextStyle {
                        color: t.dim,
                        ..value_st(t, &s)
                    },
                );
                let ((x, oy, w), tall) = (at.opts[0], bar_h(shares));
                fill_rect(c, x, y + oy, w, tall, t.line);
                let mut from = x;
                for (k, &p) in shares.iter().enumerate() {
                    let to = (from + w * p.min(100) as i32 / 100).min(x + w);
                    fill_rect(
                        c,
                        from,
                        y + oy,
                        to - from,
                        tall,
                        [t.acc, t.dim, t.faint][k.min(2)],
                    );
                    from = to;
                }
            }
            Kind::Slider(lo, hi, v, words) => {
                let st = value_st(t, &s);
                let base = (y + PAD) as f32 + s.label * 0.92;
                right(c, f, rx as f32, base, words, &st);
                let (x, oy, w) = at.opts[0];
                let cy = y + oy + CHIP_H / 2;
                fill_rect(c, x, cy - 3, w, 6, t.line);
                let px = |n: i32| x + (n - lo) * w / (hi - lo).max(1);
                // From the middle for a slider that goes both ways, else from its low end. The
                // balance is 0 to 100 with words of its own; a plain number is a volume's.
                let zero = px(if *lo < 0 {
                    0
                } else if *hi == 100 && words.parse::<u32>().is_err() {
                    50
                } else {
                    *lo
                });
                let (a, b) = (zero.min(px(*v)), zero.max(px(*v)));
                fill_rect(c, a, cy - 3, b - a, 6, t.acc);
                if zero > x {
                    fill_rect(c, zero - 1, cy - 10, 2, 20, t.ctrl());
                }
                disc(c, px(*v), cy, 28, t.acc);
            }
            Kind::Steps(_, at_level) => {
                // Bars that grow: the level reads without a number.
                for (k, &(x, oy, w)) in at.opts.iter().enumerate() {
                    let bh = STEP_H * (k as i32 + 2) / (at.opts.len() as i32 + 1);
                    let on = k < *at_level;
                    let col = if on { t.acc } else { t.ctrl() };
                    let by = y + oy + STEP_H - bh;
                    if on {
                        fill_rect(c, x, by, w, bh, col);
                    } else {
                        stroke_rect(c, x, by, w, bh, col, 1);
                    }
                }
            }
            Kind::Colours(cols, sel) => {
                for (k, (col, &(x, oy, w))) in cols.iter().zip(&at.opts).enumerate() {
                    let (cx, cy) = (x + w / 2, y + oy + STEP_H / 2);
                    if k == *sel {
                        disc(c, cx, cy, 54, t.ink);
                        disc(c, cx, cy, 48, t.bg);
                    }
                    if k == crate::theme::Accent::COUNT {
                        crate::accent5::dot(c, t, cx, cy, *col);
                    } else {
                        disc(c, cx, cy, 40, *col);
                    }
                }
            }
            _ => {}
        }
        if !l.tight {
            crate::parts5::row_rule(c, t, 0, y + at.h - 1, W as i32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Quick panel, Wi-Fi included, ends above the sheet's Close bar at both sizes.
    #[test]
    fn a_sheet_keeps_its_last_row() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let row = |label: &str, sub: &str, kind| Row {
            label: label.into(),
            sub: sub.into(),
            kind,
        };
        let sleep = ["Off", "15", "30", "45", "60", "Song end"];
        let rows = [
            row("Brightness", "", Kind::Steps(5, 3)),
            row("Night", "", Kind::Toggle(false)),
            row(
                "Sleep timer",
                "",
                Kind::Pick(sleep.map(String::from).into(), 2),
            ),
            row("Bluetooth", "WH-1000XM5", Kind::Door(true)),
            row("Wi-Fi", "Home", Kind::Door(true)),
        ];
        for size in [Size::Big, Size::Huge] {
            let l = lay_tight(&f, &t, size, &rows);
            let last = l.rows.last().unwrap();
            assert!(last.y + last.h <= crate::sheet5::ROWS_ROOM, "{size:?}");
            for w in l.rows.windows(2) {
                assert_eq!(w[0].y + w[0].h, w[1].y, "no gap, no overlap");
            }
        }
    }

    #[test]
    fn settings_reclaim_the_playing_bars_space_and_touches() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let rows = (0..15)
            .map(|i| Row {
                label: i.to_string(),
                sub: String::new(),
                kind: Kind::Toggle(false),
            })
            .collect::<Vec<_>>();
        for size in [Size::Big, Size::Huge] {
            let full = settings(&f, &t, size, &rows);
            let other = lay(&f, &t, size, &rows);
            let end = full.max_scroll(size);
            assert_eq!(other.max_scroll(size) - end, lib5::ret_h(size));
            for x in [60, 450] {
                assert_eq!(
                    hit(size, &rows, &full, end, x, H as i32 - 24),
                    Some(SetHit::Row(14))
                );
            }
            assert_eq!(hit(size, &rows, &full, end, 450, H as i32 - 1), None);
        }
    }

    #[test]
    fn taps_land_on_what_is_drawn() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let row = |label: &str, kind| Row {
            label: label.into(),
            sub: "A line under it that says what the row is for, long enough to wrap".into(),
            kind,
        };
        let words = [
            "Library",
            "Up Next",
            "Bluetooth",
            "Places",
            "Sound",
            "Lyrics",
        ];
        let pick = Kind::Pick(words.map(String::from).into(), 1);
        let rows = [
            row("Brightness", Kind::Steps(5, 3)),
            row("Switch", Kind::Toggle(true)),
            row("NOW PLAYING", Kind::Sec),
            row("Button 1", pick),
            row("Page", Kind::Nav("Huge".into())),
            row("Fact", Kind::Info("short".into())),
            row("Restart", Kind::Act(false)),
            row("Balance", Kind::Slider(-20, 20, 6, "+3 dB".into())),
            row("Wi-Fi", Kind::Door(true)),
        ];
        for size in [Size::Big, Size::Huge] {
            let l = lay(&f, &t, size, &rows);
            let tp = top(size);
            let at = |i: usize| (tp + l.rows[i].y, &l.rows[i]);
            let tap = |x, y| hit(size, &rows, &l, 0, x, y);
            assert_eq!(tap(20, tp - 20), Some(SetHit::Back));
            for i in [0, 3] {
                let (y, r) = at(i);
                let want = [5, 0, 0, 6][i];
                assert_eq!(r.opts.len(), want);
                for (k, &(x, oy, w)) in r.opts.iter().enumerate() {
                    assert!(x >= SIDE && x + w <= W as i32 - SIDE + 4, "option {k} fits");
                    let scroll = (y + oy + 10 - 600).max(0);
                    let h = hit(size, &rows, &l, scroll, x + w / 2, y + oy + 10 - scroll);
                    assert_eq!(h, Some(SetHit::Opt(i, k)));
                }
            }
            let (y, r) = at(1);
            assert_eq!(tap(240, y + 10), Some(SetHit::Row(1)));
            assert!(r.sub.len() > 1, "a long line wraps");
            assert_eq!(tap(240, at(2).0 + 10), None, "a heading is not a target");
            assert_eq!(tap(470, 790), Some(SetHit::PlayPause));
            let door = |x| rows_hit(&rows, &l, x, l.rows[8].y + 10);
            assert_eq!(door(40), Some(SetHit::Opt(8, 0)), "its words");
            assert_eq!(
                door(W as i32 - SIDE - 5),
                Some(SetHit::Row(8)),
                "its switch"
            );
            let (y, r) = at(7);
            let track = y + r.opts[0].1 + 10;
            let s = (track - 500).max(0);
            let on = |y: i32| slider_at(size, &rows, &l, s, (240, y - s));
            assert_eq!((on(track), on(y + 4)), (Some(7), None));
            assert_eq!(hit(size, &rows, &l, s, 240, track - s), None);
            let value = |x| slider_value(size, &l, s, 7, (-20, 20), (x, 0));
            assert_eq!((value(0), value(240), value(479)), (-20, 0, 20));
            // Ten in a row stand side by side, in view, each answering its own column.
            let bands: Vec<Row> = (0..10)
                .map(|i| row("32 Hz", Kind::Slider(-20, 20, i, "+1 dB".into())))
                .collect();
            let l = lay(&f, &t, size, &bands);
            assert_eq!(l.max_scroll(size), 0);
            for i in 0..10 {
                let (x, w) = l.rows[i].col.unwrap();
                let (ty, th) = band_track(l.rows[i].h);
                let y = |part: i32| top(size) + ty + th * part / 2;
                assert_eq!(slider_at(size, &bands, &l, 0, (x + w / 2, y(1))), Some(i));
                let at = |y| slider_value(size, &l, 0, i, (-20, 20), (x, y));
                assert_eq!((at(y(0)), at(y(1)), at(y(2))), (20, 0, -20));
                assert_eq!(hit(size, &bands, &l, 0, x + w / 2, y(1)), None);
            }
        }
    }

    /// A short Settings page keeps its rows' own heights: `sRow` 80/92, the root's `setRow` 88/96.
    #[test]
    fn rows_keep_their_height() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let row = |kind| Row {
            label: "Row".into(),
            sub: String::new(),
            kind,
        };
        for (size, plain, root) in [(Size::Big, 84, 88), (Size::Huge, 96, 104)] {
            let rows = [
                row(Kind::Nav(String::new())),
                row(Kind::Entry("Big".into(), Glyph::Size)),
            ];
            let l = lay(&f, &t, size, &rows);
            assert_eq!((l.rows[0].h, l.rows[1].h), (plain, root));
            for (i, r) in l.rows.iter().enumerate() {
                let y = top(size) + r.y + r.h - 3;
                assert_eq!(hit(size, &rows, &l, 0, 240, y), Some(SetHit::Row(i)));
            }
        }
    }

    /// A bar row is a label line and a thin bar: its segments stay in the bar and it is no tap.
    #[test]
    fn a_bar_row_holds_its_segments() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let rows = [Row {
            label: "Player".into(),
            sub: String::new(),
            kind: Kind::Bar("11.2 GB / 14.6 GB".into(), vec![60, 30, 20]),
        }];
        for size in [Size::Big, Size::Huge] {
            let l = lay(&f, &t, size, &rows);
            let (x, oy, w) = l.rows[0].opts[0];
            assert!(x >= SIDE && x + w <= W as i32 - SIDE);
            assert_eq!(l.rows[0].h, oy + PARTS_H + PAD);
            let y = top(size) + l.rows[0].y + oy;
            assert_eq!(hit(size, &rows, &l, 0, 240, y), None);
            let mut c = Canvas::new();
            draw_rows(&mut c, &t, &f, size, &rows, &l, 0, (top(size), H as i32));
        }
    }

    /// The toolbar's tiles share one row inside the margins, and a tap on one is that slot.
    #[test]
    fn slot_tiles_are_one_row_and_a_tap_opens_one() {
        use crate::np5::Tool;
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        for n in 2..=5 {
            let tools = Tool::ALL[..n].iter().map(|t| (*t, t.label().to_string()));
            let rows = [Row {
                label: String::new(),
                sub: String::new(),
                kind: Kind::Slots(tools.collect()),
            }];
            for size in [Size::Big, Size::Huge] {
                let l = lay(&f, &t, size, &rows);
                let o = &l.rows[0].opts;
                assert_eq!(o.len(), n);
                assert!(o.iter().all(|c| c.1 == o[0].1), "one row");
                for (k, &(x, y, w)) in o.iter().enumerate() {
                    assert!(x >= SIDE && x + w <= W as i32 - SIDE, "tile {k} in bounds");
                    let hit = rows_hit(&rows, &l, x + w / 2, y + SLOT_H / 2);
                    assert_eq!(hit, Some(SetHit::Opt(0, k)));
                }
                let mut c = Canvas::new();
                draw_rows(&mut c, &t, &f, size, &rows, &l, 0, (top(size), H as i32));
            }
        }
    }

    /// Cards answer a tap anywhere on them; two-column tiles are 112 px and a tap on one is that
    /// tile.
    #[test]
    fn cards_and_tiles_lay_out_and_answer() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let tiles: Vec<Tile> = (0..3)
            .map(|i| (None, format!("T{i}"), "a line".into()))
            .collect();
        let rows = [
            Row {
                label: "A long network name that has to wrap or be cut".into(),
                sub: "Joined, strong".into(),
                kind: Kind::Card(Glyph::Wifi, "Networks".into(), true),
            },
            Row {
                label: String::new(),
                sub: String::new(),
                kind: Kind::Tiles(tiles, None),
            },
        ];
        for size in [Size::Big, Size::Huge] {
            let l = lay(&f, &t, size, &rows);
            let first = rows_hit(&rows, &l, 240, l.rows[0].y + 10);
            assert_eq!(first, Some(SetHit::Row(0)));
            assert_eq!(l.rows[1].opt_h, TILE_H);
            let o = &l.rows[1].opts;
            assert_eq!(o.iter().filter(|c| c.1 == o[0].1).count(), 2, "two columns");
            for (k, &(x, y, w)) in o.iter().enumerate() {
                assert!(x >= SIDE && x + w <= W as i32 - SIDE, "tile {k} in bounds");
                let at = rows_hit(&rows, &l, x + w / 2, l.rows[1].y + y + TILE_H / 2);
                assert_eq!(at, Some(SetHit::Opt(1, k)));
            }
            let mut c = Canvas::new();
            draw_rows(&mut c, &t, &f, size, &rows, &l, 0, (top(size), H as i32));
        }
    }

    /// Pick chips sit in equal columns, 56 px tall, inside the page margins and clear of each other.
    #[test]
    fn pick_chips_are_an_equal_grid() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let short = |n: usize| (0..n).map(|i| format!("O{i}")).collect::<Vec<_>>();
        let mut four_long = short(4);
        four_long[2] = "A long option".into();
        for size in [Size::Big, Size::Huge] {
            for (words, cols) in [
                (short(2), 2),
                (short(3), 3),
                (short(4), 4),
                (four_long.clone(), 2),
                (short(5), 5),
                (short(7), 3),
            ] {
                let n = words.len();
                let rows = [Row {
                    label: "Pick".into(),
                    sub: String::new(),
                    kind: Kind::Pick(words, 0),
                }];
                let l = lay(&f, &t, size, &rows);
                let o = &l.rows[0].opts;
                assert_eq!((o.len(), l.rows[0].opt_h), (n, CHIP_H));
                assert!(o.iter().all(|c| c.2 == o[0].2), "{n} chips share a width");
                assert_eq!(o.iter().filter(|c| c.1 == o[0].1).count(), cols);
                for (k, &(x, y, w)) in o.iter().enumerate() {
                    assert!(x >= SIDE && x + w <= W as i32 - SIDE, "chip {k} in bounds");
                    for &(x2, y2, w2) in &o[k + 1..] {
                        let apart =
                            x + w <= x2 || x2 + w2 <= x || y + CHIP_H <= y2 || y2 + CHIP_H <= y;
                        assert!(apart, "chips overlap");
                    }
                }
            }
        }
    }
}
