//! What a theme puts on Now Playing out of its own pictures (`docs/THEME_PICTURES.md`): pictures and
//! reels, buttons, sliders, letters cut from a sheet, a visualiser and an Up Next list
//! in places of their own. One [`Scene`] per size column, held in `Sizes` beside `decor`.
//!
//! `parse` reads the lines, `sheets` the pictures they cut from, `draw` and `live` draw them, `hit`
//! says what a finger is on. Places are in **page** pixels: the panel's own, or 800 × 480 with the
//! page turned ([`phys`], [`to_page`]).

use crate::canvas::{H, W};
use crate::look::parts::Ink;
use crate::slots::Rect;

mod draw;
mod hit;
mod letters;
mod live;
pub(crate) mod parse;
pub mod sheets;
#[cfg(test)]
mod tests;

pub use draw::{covers_from, forget, has_cover, render};
pub(crate) use draw::{dim, Buf};
pub use hit::{control_at, control_near, list_row, slide_value, slop, Control};
pub(crate) use live::render as render_live;
pub use live::{live, set_live, Live, Rows};

pub const PICS: usize = 24;
pub const BUTTONS: usize = 24;
pub const SLIDERS: usize = 4;
pub const LETTERS: usize = 6;
/// The most pictures that move at a size.
pub const MOVING: usize = 8;
/// The most pixels the prepared pieces of one size may hold (about 20 MB).
pub const MOST_PIXELS: u64 = 4 << 20;

#[rustfmt::skip]
pub const PIC_SLOTS: [&str; PICS] = [
    "pic.1", "pic.2", "pic.3", "pic.4", "pic.5", "pic.6", "pic.7", "pic.8", "pic.9", "pic.10",
    "pic.11", "pic.12", "pic.13", "pic.14", "pic.15", "pic.16", "pic.17", "pic.18", "pic.19",
    "pic.20", "pic.21", "pic.22", "pic.23", "pic.24",
];
#[rustfmt::skip]
pub const BUTTON_SLOTS: [&str; BUTTONS] = [
    "button.1", "button.2", "button.3", "button.4", "button.5", "button.6", "button.7", "button.8",
    "button.9", "button.10", "button.11", "button.12", "button.13", "button.14", "button.15",
    "button.16", "button.17", "button.18", "button.19", "button.20", "button.21", "button.22",
    "button.23", "button.24",
];
pub const SLIDER_SLOTS: [&str; SLIDERS] = ["slider.1", "slider.2", "slider.3", "slider.4"];
pub const LETTER_SLOTS: [&str; LETTERS] = [
    "letters.1",
    "letters.2",
    "letters.3",
    "letters.4",
    "letters.5",
    "letters.6",
];
/// The slots that are one of a kind.
pub const ONE: [&str; 2] = ["viz", "list"];

/// The active theme's parts where `v` shows them, and whether it turns the page.
pub fn here(v: crate::np5::Shown) -> (&'static Scene, bool) {
    let z = &crate::look::active().sizes;
    (&z.scene[crate::np5::col(v)], z.turned)
}

/// A picture of the theme's covers the whole page, so there is no page to clear under it.
pub fn covers_page(t: &crate::theme::Theme, v: crate::np5::Shown) -> bool {
    covers_from(t, crate::np5::col(v)) == 0
}

/// The active theme has a place for the visualiser beside the cover.
pub fn has_viz() -> bool {
    let z = &crate::look::active().sizes;
    z.scene.iter().any(|s| s.viz.is_some())
}

/// The active theme hides the status bar over Now Playing (a turned page has none either).
pub fn bar_hidden() -> bool {
    let z = &crate::look::active().sizes;
    z.bar_hidden || z.turned
}

/// Whether `slot` is one of these lines.
pub fn is(slot: &str) -> bool {
    [
        &PIC_SLOTS[..],
        &BUTTON_SLOTS,
        &SLIDER_SLOTS,
        &LETTER_SLOTS,
        &ONE,
    ]
    .iter()
    .any(|k| k.contains(&slot))
}

/// A page box as it lies on the panel. Turned, the page's top is at the panel's right.
pub fn phys(turned: bool, (x, y, w, h): Rect) -> Rect {
    match turned {
        true => (W as i32 - y - h, x, h, w),
        false => (x, y, w, h),
    }
}

/// A touch on the panel, in page pixels.
pub fn to_page(turned: bool, x: i32, y: i32) -> (i32, i32) {
    match turned {
        true => (y, W as i32 - 1 - x),
        false => (x, y),
    }
}

/// The page's size.
pub fn page(turned: bool) -> (i32, i32) {
    match turned {
        true => (H as i32, W as i32),
        false => (W as i32, H as i32),
    }
}

/// A piece of a sheet: the whole of it, or the box at `at`.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub sheet: String,
    pub at: Option<Rect>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Src {
    Sheet(Cut),
    /// The song's cover.
    Cover,
    /// A filled circle.
    Disc(Ink),
}

/// `when <state>`: the words, in order.
pub const WHEN: [&str; 7] = [
    "playing",
    "paused",
    "stopped",
    "shuffle",
    "repeat",
    "repeat-one",
    "liked",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frames {
    pub n: u32,
    pub across: u32,
    pub every: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pic {
    pub rect: Rect,
    pub src: Src,
    pub sharp: bool,
    pub circle: bool,
    /// Turns a minute; under zero the other way; zero stands still.
    pub turn: i32,
    pub frames: Option<Frames>,
    /// A disc's width at the song's start and at its end.
    pub size: Option<(i32, i32)>,
    /// An index into [`WHEN`].
    pub when: Option<usize>,
}

impl Pic {
    pub fn moves(&self) -> bool {
        self.runs() || self.size.is_some()
    }

    /// Whether it moves by the song's clock, frame after frame.
    fn runs(&self) -> bool {
        self.turn != 0 || self.frames.is_some()
    }
}

/// What a button does, by its word.
pub const DOES: [(&str, Do); 23] = [
    ("back", Do::Back),
    ("play-pause", Do::PlayPause),
    ("play", Do::Play),
    ("pause", Do::Pause),
    ("stop", Do::Stop),
    ("prev", Do::Prev),
    ("next", Do::Next),
    ("shuffle", Do::Shuffle),
    ("repeat", Do::Repeat),
    ("like", Do::Like),
    ("lyrics", Do::Lyrics),
    ("info", Do::Info),
    ("library", Do::Library),
    ("up-next", Do::UpNext),
    ("places", Do::Places),
    ("settings", Do::Settings),
    ("look", Do::Look),
    ("sound", Do::Sound),
    ("bluetooth", Do::Bluetooth),
    ("shelf", Do::Shelf),
    ("sleep", Do::Sleep),
    ("visualiser", Do::Visualiser),
    ("time", Do::Time),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Back,
    PlayPause,
    Play,
    Pause,
    Stop,
    Prev,
    Next,
    Shuffle,
    Repeat,
    Like,
    Lyrics,
    Info,
    Library,
    UpNext,
    Places,
    Settings,
    Look,
    Sound,
    Bluetooth,
    Shelf,
    Sleep,
    Visualiser,
    Time,
}

impl Do {
    pub fn word(self) -> &'static str {
        DOES.iter().find(|d| d.1 == self).map_or("", |d| d.0)
    }

    /// Whether it leads off Now Playing to somewhere the rest of the player can be reached from.
    pub fn way_out(self) -> bool {
        matches!(self, Do::Places | Do::Settings | Do::Library)
    }
}

/// A button's picture: the plain piece, and the corners of its other faces.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub cut: Cut,
    /// Pressed, on, both: in `FACES`' order.
    pub other: [Option<(i32, i32)>; 3],
}

pub const FACES: [&str; 3] = ["down", "on", "on-down"];

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub rect: Rect,
    pub act: Do,
    pub face: Option<Face>,
    pub sharp: bool,
}

pub const SLIDES: [&str; 3] = ["seek", "volume", "balance"];
pub const SEEK: usize = 0;
pub const VOLUME: usize = 1;
pub const BALANCE: usize = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct Slider {
    pub rect: Rect,
    /// An index into [`SLIDES`].
    pub does: usize,
    pub cut: Option<Cut>,
    pub thumb: Option<Rect>,
    pub thumb_down: Option<(i32, i32)>,
    /// How many backgrounds, and how far apart down the sheet.
    pub levels: Option<(u32, i32)>,
    pub colour: Option<Ink>,
    pub sharp: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Letters {
    pub at: (i32, i32),
    pub w: i32,
    pub sheet: String,
    pub size: i32,
    /// An index into `parse::ALIGN`.
    pub align: usize,
    pub slide: bool,
    pub sharp: bool,
    pub words: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Viz {
    pub rect: Rect,
    /// Top to bottom; empty takes the theme's.
    pub colours: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct List {
    pub rect: Rect,
    pub row: i32,
    pub size: i32,
    pub colour: Option<Ink>,
    pub now: Option<Ink>,
    pub on: Option<Ink>,
    pub ground: Option<Ink>,
}

/// One size's parts, by number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub pics: [Option<Pic>; PICS],
    pub buttons: [Option<Button>; BUTTONS],
    pub sliders: [Option<Slider>; SLIDERS],
    pub letters: [Option<Letters>; LETTERS],
    pub viz: Option<Viz>,
    pub list: Option<List>,
}

impl Scene {
    pub fn is_empty(&self) -> bool {
        self.pics.iter().all(Option::is_none)
            && !self.has_controls()
            && self.viz.is_none()
            && self.letters.iter().all(Option::is_none)
    }

    fn has_controls(&self) -> bool {
        self.buttons.iter().any(Option::is_some)
            || self.sliders.iter().any(Option::is_some)
            || self.list.is_some()
    }

    /// Whether something moves by the song's clock (a turning or a many-framed picture).
    pub fn animated(&self) -> bool {
        self.pics.iter().flatten().any(Pic::runs)
    }

    /// The panel's rows, first and end, that hold all that moves by the clock.
    pub fn moving_rows(&self, turned: bool) -> Option<(i32, i32)> {
        (self.pics.iter().flatten().filter(|p| p.runs()))
            .map(|p| phys(turned, p.rect))
            .map(|(_, y, _, h)| (y, y + h))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    /// The visualiser's rows.
    pub fn viz_rows(&self, turned: bool) -> Option<(i32, i32)> {
        let (_, y, _, h) = phys(turned, self.viz.as_ref()?.rect);
        Some((y, y + h))
    }

    /// Whether a button does `act`.
    pub fn does(&self, act: Do) -> bool {
        self.buttons.iter().flatten().any(|b| b.act == act)
    }

    /// The sheets named, each with whether it has to be one of letters.
    pub fn sheets(&self) -> impl Iterator<Item = (&str, bool)> {
        let pics = self.pics.iter().flatten().filter_map(|p| match &p.src {
            Src::Sheet(c) => Some(c.sheet.as_str()),
            _ => None,
        });
        let buttons =
            (self.buttons.iter().flatten()).filter_map(|b| Some(&b.face.as_ref()?.cut.sheet));
        let sliders = (self.sliders.iter().flatten()).filter_map(|s| Some(&s.cut.as_ref()?.sheet));
        let cuts = pics.chain(buttons.chain(sliders).map(String::as_str));
        cuts.map(|s| (s, false)).chain(
            self.letters
                .iter()
                .flatten()
                .map(|l| (l.sheet.as_str(), true)),
        )
    }

    /// The highest row any part reaches; 800 with none.
    pub fn top(&self) -> i32 {
        let pics = self.pics.iter().flatten().map(|p| p.rect.1);
        let buttons = self.buttons.iter().flatten().map(|b| b.rect.1);
        let sliders = self.sliders.iter().flatten().map(|s| s.rect.1);
        let letters = self.letters.iter().flatten().map(|l| l.at.1);
        let one = [
            self.viz.as_ref().map(|v| v.rect.1),
            self.list.map(|l| l.rect.1),
        ];
        (pics.chain(buttons).chain(sliders).chain(letters))
            .chain(one.into_iter().flatten())
            .min()
            .unwrap_or(H as i32)
    }

    /// Whether some letters hold the live field `field`.
    pub(crate) fn names(&self, field: &str) -> bool {
        (self.letters.iter().flatten()).any(|l| crate::decor::names(&l.words, field))
    }

    /// Pictures that move.
    pub fn moving(&self) -> usize {
        self.pics.iter().flatten().filter(|p| p.moves()).count()
    }

    /// The pixels the prepared pieces hold: moving pictures, button faces, slider pieces, and the
    /// still pictures, joined into runs as they are baked (`draw`).
    pub fn pixels(&self) -> u64 {
        let area = |(_, _, w, h): Rect| w as u64 * h as u64;
        let mut all = 0;
        let mut run: Option<(Rect, Option<usize>)> = None;
        for p in self.pics.iter().flatten() {
            let frames = p.frames.map_or(1, |f| f.n as u64);
            if p.moves() || p.src == Src::Cover {
                all += run.take().map_or(0, |(r, _)| area(r));
                all += area(p.rect) * frames;
                continue;
            }
            run = Some(match run {
                Some((r, when)) if when == p.when => (join(r, p.rect), when),
                other => {
                    all += other.map_or(0, |(r, _)| area(r));
                    (p.rect, p.when)
                }
            });
        }
        all += run.map_or(0, |(r, _)| area(r));
        for b in self.buttons.iter().flatten() {
            if let Some(f) = &b.face {
                all += area(b.rect) * (1 + f.other.iter().flatten().count() as u64);
            }
        }
        for s in self.sliders.iter().flatten() {
            all += area(s.rect) * s.levels.map_or(1, |l| l.0 as u64);
        }
        all
    }
}

/// The box round both.
pub(crate) fn join((ax, ay, aw, ah): Rect, (bx, by, bw, bh): Rect) -> Rect {
    let (x, y) = (ax.min(bx), ay.min(by));
    (x, y, (ax + aw).max(bx + bw) - x, (ay + ah).max(by + bh) - y)
}
