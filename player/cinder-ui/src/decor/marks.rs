//! A theme's own seek bars and signs (`bar.N`, `icon.N`), next to its words and boxes:
//!
//! ```text
//! layout.big.lock.bar.1  = 24,736 432x24 style wave colour accent   # no style: the theme's `rail`
//! layout.big.lock.icon.1 = 24,60 size 32 heart colour accent
//! ```
//!
//! They only show: the song is moved on Now Playing's own bar. A sign for a state (a heart, shuffle,
//! repeat) is there only while the state is.

use super::ink;
use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::look::parts::Ink;
use crate::look::RailV;
use crate::now_playing::NowPlaying;
use crate::slots::{at, within, Rect};
use crate::theme::Theme;
use embedded_graphics::pixelcolor::Rgb888;

/// Nothing goes on the status bar.
const TOP: i32 = crate::chrome::BAR5_H;

/// How far the song is, in a box: the rail is a third of its height, its thumb all of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub rect: Rect,
    style: Option<RailV>,
    ink: Ink,
}

type Glyph = fn(&mut Canvas, f32, f32, f32, Rgb888);

/// Each sign, by its word. `state` is the song's: a triangle while it plays, bars while it waits.
const SIGNS: [(&str, Glyph); 12] = [
    ("state", icons::play),
    ("heart", icons::heart),
    ("shuffle", icons::shuffle),
    ("repeat", icons::repeat),
    ("note", icons::note),
    ("headphones", icons::headphones),
    ("padlock", icons::padlock),
    ("sun", icons::sun),
    ("moon", icons::moon),
    ("bolt", icons::bolt),
    ("fire", icons::fire),
    ("waves", icons::waves),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Icon {
    x: i32,
    y: i32,
    size: i32,
    /// Which of [`SIGNS`].
    sign: usize,
    ink: Ink,
}

pub(super) fn bar(v: &str) -> Result<Bar, String> {
    const WANT: &str = "`24,736 432x24`, with `style` and `colour` if you like";
    let mut it = v.split_whitespace();
    let (x, y, w, h) = super::area(&mut it, WANT, false)?;
    let mut b = Bar {
        rect: (x, y, within(w, 40, W as i32 - x, "width")?, h),
        style: None,
        ink: Ink::Accent,
    };
    within(h, 4, 80, "height")?;
    while let Some(k) = it.next() {
        match k {
            "colour" => b.ink = ink(it.next())?,
            "style" => {
                let s = it.next().and_then(RailV::parse);
                b.style = Some(s.ok_or_else(|| format!("`style` wants {}", RailV::words()))?);
            }
            _ => return Err(format!("does not know `{k}`")),
        }
    }
    Ok(b)
}

pub(super) fn icon(v: &str) -> Result<Icon, String> {
    let want = || {
        let names: Vec<&str> = SIGNS.iter().map(|s| s.0).collect();
        format!("`24,60 size 32 heart`: one of {}", names.join(" | "))
    };
    let mut it = v.split_whitespace();
    let (x, y) = at(it.next(), &want())?;
    let y = within(y, TOP, H as i32 - 12, "y")?;
    let (mut size, mut sign, mut col) = (28, None, Ink::Ink);
    while let Some(k) = it.next() {
        match k {
            "size" => {
                let px = it.next().and_then(|n| n.parse().ok());
                size = within(px.ok_or("`size` wants whole pixels")?, 12, 160, "size")?;
            }
            "colour" => col = ink(it.next())?,
            _ => {
                let i = SIGNS.iter().position(|s| s.0 == k);
                sign = Some(i.ok_or_else(|| format!("does not know `{k}`"))?);
            }
        }
    }
    within(x + size, 0, W as i32, "its right side")?;
    within(y + size, 0, H as i32, "its foot")?;
    Ok(Icon {
        x,
        y,
        size,
        sign: sign.ok_or_else(|| format!("wants {}", want()))?,
        ink: col,
    })
}

impl Bar {
    pub(super) fn line(&self) -> String {
        let (x, y, w, h) = self.rect;
        let style = (self.style).map_or(String::new(), |s| format!("style {} ", s.token()));
        format!("{x},{y} {w}x{h} {style}colour {}", self.ink.word())
    }

    pub(super) fn draw(&self, c: &mut Canvas, t: &Theme, np: &NowPlaying) {
        if np.title.is_empty() {
            return;
        }
        let (x, y, w, h) = self.rect;
        let style = match self.style.unwrap_or(crate::look::active().rail) {
            RailV::Ticks if h < 14 => RailV::Thin, // no room for a ruler's marks
            s => s,
        };
        let t = Theme {
            acc: self.ink.on(t),
            ..*t
        };
        // The box holds all of it: a round thumb's halves at both ends, the ruler's taller mark.
        let (rail, thumb, inset) = match style {
            RailV::Edge | RailV::Cells => (h, 0, 0),
            RailV::Ticks => (2, (h - 8).max(4), 3),
            RailV::Line | RailV::Wave => ((h / 3).max(2), h, h / 2),
            RailV::Thin => ((h / 3).max(2), h, 2),
            RailV::Dots => ((h / 3).max(2), h, 0),
        };
        let top = y + (h - rail) / 2;
        let at = (x + inset, top, w - 2 * inset, rail);
        crate::parts5::seek_bar(c, &t, style, at, np.progress, thumb);
    }
}

impl Icon {
    pub(super) fn line(&self) -> String {
        let (name, ink) = (SIGNS[self.sign].0, self.ink.word());
        format!(
            "{},{} size {} {name} colour {ink}",
            self.x, self.y, self.size
        )
    }

    pub(super) fn rect(&self) -> Rect {
        (self.x, self.y, self.size, self.size)
    }

    pub(super) fn draw(&self, c: &mut Canvas, t: &Theme, np: &NowPlaying) {
        let (name, glyph) = SIGNS[self.sign];
        let there = !np.title.is_empty();
        let glyph = match name {
            "state" if !np.playing => icons::pause,
            _ => glyph,
        };
        let on = match name {
            "state" => there,
            "heart" => there && np.liked,
            "shuffle" => np.shuffle,
            "repeat" => np.repeat > 0,
            _ => true,
        };
        if on {
            let s = self.size as f32;
            let (cx, cy) = (self.x as f32 + s / 2.0, self.y as f32 + s / 2.0);
            glyph(c, cx, cy, s, self.ink.on(t));
        }
    }
}
