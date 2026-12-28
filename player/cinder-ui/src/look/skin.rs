//! `skin.<part>`: a theme's own pictures on every page but Now Playing (`docs/THEME_PICTURES.md`).
//! A piece of a sheet is scaled and dimmed to the box it dresses once, kept, and copied. A theme
//! without a `skin.` line draws exactly what Cinder does.

use super::parts::Ink;
use super::{files, DataLook, SelV};
use crate::canvas::{H, W};
use crate::palette;
use crate::scene::parse::{corner, piece};
use crate::scene::sheets::{self, SheetDef};
use crate::slots::Rect;
use crate::theme::{Accent, Theme, Tokens};
use embedded_graphics::pixelcolor::{Rgb888, RgbColor};

mod draw;
pub(crate) use draw::{button_words, draw, dressed, forget, mix, textured};
pub use draw::{page, words};

/// The parts `skin.` names, in the order of [`Part`].
pub const PARTS: [&str; 9] = [
    "page", "header", "button", "chip", "shuffle", "row", "switch", "sheet", "return",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Page,
    Header,
    Button,
    Chip,
    Shuffle,
    Row,
    Switch,
    Sheet,
    Return,
}

const ALL: [Part; 9] = [
    Part::Page,
    Part::Header,
    Part::Button,
    Part::Chip,
    Part::Shuffle,
    Part::Row,
    Part::Switch,
    Part::Sheet,
    Part::Return,
];

impl Part {
    fn name(self) -> &'static str {
        PARTS[self as usize]
    }

    /// Whether it has a chosen look of its own (`on`).
    fn has_on(self) -> bool {
        matches!(self, Part::Button | Part::Chip | Part::Row | Part::Switch)
    }
}

/// The largest page tile. It is drawn under every frame.
const PAGE_MOST: (i32, i32) = (W as i32, 160);

/// One `skin.` line.
#[derive(Clone, PartialEq, Debug)]
pub struct Skin {
    pub sheet: String,
    at: Option<Rect>,
    /// Left, top, right, bottom.
    edge: [i32; 4],
    tile: bool,
    sharp: bool,
    on: Option<(i32, i32)>,
    ink: Option<Ink>,
    on_ink: Option<Ink>,
    /// Where it was written, for what only the pictures can tell; `of` names a base's file.
    pub(super) line: usize,
    pub(super) of: Option<String>,
}

pub type Skins = [Option<Skin>; 9];

fn fits(edge: [i32; 4], (w, h): (i32, i32)) -> Result<(), String> {
    let [l, t, r, b] = edge;
    match l.saturating_add(r) < w && t.saturating_add(b) < h {
        true => Ok(()),
        false => Err(format!(
            "`edge` leaves no middle of its {w} x {h} piece: make the edges smaller"
        )),
    }
}

/// `skin.<part> = v`, on line `line`.
pub(super) fn set(all: &mut Skins, part: &str, v: &str, line: usize) -> Result<(), String> {
    let i = PARTS
        .iter()
        .position(|p| *p == part)
        .ok_or_else(|| format!("has no part `{part}`: {}", PARTS.join(" | ")))?;
    let part = ALL[i];
    if v == "none" {
        all[i] = None;
        return Ok(());
    }
    let mut it = v.split_whitespace();
    let sheet = it.next().filter(|n| sheets::name_ok(n)).ok_or(
        "wants `keys at 0,0 120x56 edge 12 on 0,56`, a sheet's name first (a-z, 0-9, -), or none",
    )?;
    let mut s = Skin {
        sheet: sheet.to_string(),
        at: None,
        edge: [0; 4],
        tile: part == Part::Page,
        sharp: false,
        on: None,
        ink: None,
        on_ink: None,
        line,
        of: None,
    };
    let colour = |v: Option<&str>, k: &str| {
        v.and_then(|v| Ink::any(if v == "dim" { "sub" } else { v }))
            .ok_or_else(|| format!("`{k}` wants {}", Ink::WORDS))
    };
    while let Some(k) = it.next() {
        match k {
            "at" => s.at = Some(piece(&mut it, "at")?),
            "edge" => {
                let n: Vec<i32> = (it.next().unwrap_or("").split(','))
                    .map(|n| n.parse().ok().filter(|n| (0..=4096).contains(n)))
                    .collect::<Option<_>>()
                    .ok_or("`edge` wants `12` or `12,8,12,8` (left, top, right, bottom)")?;
                s.edge = match n[..] {
                    [a] => [a; 4],
                    [l, t, r, b] => [l, t, r, b],
                    _ => return Err("`edge` wants one number or four".into()),
                };
            }
            "tile" => s.tile = true,
            "sharp" => s.sharp = true,
            "on" => s.on = Some(corner(&mut it, "on")?),
            "ink" => s.ink = Some(colour(it.next(), k)?),
            "on-ink" => s.on_ink = Some(colour(it.next(), k)?),
            _ => return Err(format!("does not know `{k}`")),
        }
    }
    if !part.has_on() && (s.on.is_some() || s.on_ink.is_some()) {
        return Err(
            "takes no `on` or `on-ink`: only button, chip, row and switch are chosen".into(),
        );
    }
    if part == Part::Page && (s.ink.is_some() || s.edge != [0; 4]) {
        return Err("is tiled whole and its words are the palette's: no `edge` or `ink`".into());
    }
    if part == Part::Switch {
        if s.on.is_none() {
            return Err("needs `on x,y`: off and on must not look alike".into());
        }
        if s.ink.is_some() || s.on_ink.is_some() {
            return Err("has no words: no `ink`".into());
        }
    }
    if let Some((_, _, w, h)) = s.at {
        fits(s.edge, (w, h))?;
    }
    all[i] = Some(s);
    Ok(())
}

fn each(all: &Skins) -> impl Iterator<Item = (Part, &Skin)> {
    ALL.into_iter()
        .zip(all)
        .filter_map(|(p, s)| Some((p, s.as_ref()?)))
}

impl Skin {
    fn refuse(&self, part: Part, why: impl std::fmt::Display) -> String {
        let of = self
            .of
            .as_ref()
            .map_or(String::new(), |o| format!("in {o}: "));
        format!("{of}line {}: `skin.{}` {why}", self.line, part.name())
    }

    /// The plain or the chosen piece of a `w` x `h` sheet, when all of it is inside.
    fn cut(&self, on: bool, (w, h): (usize, usize)) -> Option<Rect> {
        let (x, y, pw, ph) = self.at.unwrap_or((0, 0, w as i32, h as i32));
        let (x, y) = match self.on {
            Some(on_at) if on => on_at,
            _ => (x, y),
        };
        // Each is at most 4096, so no overflow.
        (x + pw <= w as i32 && y + ph <= h as i32).then_some((x, y, pw, ph))
    }
}

/// Skins that name a sheet the theme does not set.
pub(super) fn undefined(all: &Skins, sheets: &[SheetDef]) -> Vec<String> {
    let set = |n: &str| sheets::find(sheets, n).is_some_and(|d| d.file.is_some() || d.px.is_some());
    each(all)
        .filter(|(_, s)| !set(&s.sheet))
        .map(|(p, s)| {
            s.refuse(
                p,
                format!("cuts from sheet `{0}`: set `sheet.{0}`", s.sheet),
            )
        })
        .collect()
}

/// What only the pictures can tell: every piece inside its sheet, its edges smaller than it, and
/// the page's small and opaque. A sheet not read is left alone.
pub(super) fn check(all: &Skins, defs: &[SheetDef]) -> Vec<String> {
    let mut out = Vec::new();
    for (part, s) in each(all) {
        let Some(sheet) = sheets::pixels(defs, &s.sheet) else {
            continue;
        };
        let size = (sheet.w, sheet.h);
        let why = match (s.cut(false, size), s.cut(true, size)) {
            (Some((x, y, w, h)), Some(on)) => fits(s.edge, (w, h)).err().or_else(|| {
                // Every half see-through pixel is mixed with the page again in every frame.
                let soft = |(x, y, w, h): Rect| {
                    let half =
                        samples(sheet, (x, y, w, h), 100).map(|(a, _)| (1..255).contains(&a));
                    let (n, all) = half.fold((0, 0), |(n, all), h| (n + u32::from(h), all + 1));
                    n * 4 > all
                };
                let page = all[Part::Page as usize].is_some();
                if part == Part::Row && page && (soft((x, y, w, h)) || soft(on)) {
                    return Some(
                        "is half see-through over more than a quarter of it, on a `skin.page`: \
                         that is slow. Make it clear or solid, soft only at its edges"
                            .into(),
                    );
                }
                if part != Part::Page {
                    return None;
                }
                if w > PAGE_MOST.0 || h > PAGE_MOST.1 {
                    return Some(format!(
                        "is tiled from a piece of at most {} x {}, this one is {w} x {h}",
                        PAGE_MOST.0, PAGE_MOST.1
                    ));
                }
                let row = |j: i32| {
                    let at = j as usize * sheet.w + x as usize;
                    &sheet.px[at..at + w as usize]
                };
                (y..y + h)
                    .any(|j| row(j).iter().any(|p| p >> 24 != 255))
                    .then(|| "must be opaque: nothing lies under the page".into())
            }),
            _ => Some(format!(
                "cuts outside sheet {} ({} x {})",
                s.sheet, sheet.w, sheet.h
            )),
        };
        out.extend(why.map(|w| s.refuse(part, w)));
    }
    out
}

/// Where a piece's words stand: all of a page's. A button's or a chip's inside its edges, else its
/// middle half. The wide parts write from side to side: their edges count only as far as Cinder's
/// own margin of 16 px, and with none, all but a sixteenth at each side.
fn middle(s: &Skin, part: Part, (x, y, w, h): Rect) -> Rect {
    let wide = !matches!(part, Part::Button | Part::Chip);
    let [l, t, r, b] = match (part, s.edge) {
        (Part::Page, _) => [0; 4],
        (_, [0, 0, 0, 0]) if wide => [w / 16, h / 4, w / 16, h / 4],
        (_, [0, 0, 0, 0]) => [w / 4, h / 4, w / 4, h / 4],
        (_, e) if wide => e.map(|v| v.min(16)),
        (_, e) => e,
    };
    (x + l, y + t, (w - l - r).max(1), (h - t - b).max(1))
}

/// The pixels of `r` of a sheet, a few hundred a side at most, as `(alpha, [r, g, b])`, the colours
/// dimmed to `dim` per cent.
fn samples(
    sheet: &crate::look::import::Sheet,
    (x, y, w, h): Rect,
    dim: u32,
) -> impl Iterator<Item = (u32, [u32; 3])> + '_ {
    let (sx, sy) = ((w / 200).max(1) as usize, (h / 200).max(1) as usize);
    (y..y + h).step_by(sy).flat_map(move |j| {
        (x..x + w).step_by(sx).map(move |i| {
            let p = sheet.px[j as usize * sheet.w + i as usize];
            (p >> 24, [16, 8, 0].map(|s| ((p >> s) & 255) * dim / 100))
        })
    })
}

/// Why the words of each dressed part cannot be read on its piece, by the floors palettes are held
/// to, day and night. Sheets not read are left alone.
pub(super) fn unreadable(d: &DataLook, tokens: &Tokens) -> Vec<(Part, String)> {
    let mut out = Vec::new();
    for (part, s) in each(&d.skins) {
        let Some(sheet) = sheets::pixels(&d.sheets, &s.sheet) else {
            continue;
        };
        if part == Part::Switch {
            continue;
        }
        for night in [false, true] {
            let (mode, f) = match night {
                true => ("night", palette::NIGHT),
                false => ("day", palette::DAY),
            };
            // Every accent a listener may pick, when the palette brings none.
            let accents = match tokens.accent {
                Some(_) => &[Accent::Amber][..],
                None => &Accent::ALL,
            };
            let base = tokens.theme(night, Accent::Amber);
            let under = if part == Part::Sheet {
                base.panel
            } else {
                base.bg
            };
            // The luminance range behind the words, on each of the piece's two looks.
            let spread = |on: bool| {
                let cut = s.cut(on, (sheet.w, sheet.h))?;
                fits(s.edge, (cut.2, cut.3)).ok()?;
                let under = [under.r(), under.g(), under.b()].map(u32::from);
                let px: Vec<u16> = samples(sheet, middle(s, part, cut), crate::scene::dim(&base))
                    .map(|(a, c)| {
                        let [r, g, b] =
                            [0, 1, 2].map(|k| (c[k] * a + under[k] * (255 - a) + 127) / 255);
                        ((r >> 3) << 11 | (g >> 2) << 5 | (b >> 3)) as u16
                    })
                    .collect();
                Some(files::spread(&px, 100))
            };
            let (Some(plain), Some(chosen)) = (spread(false), spread(s.on.is_some())) else {
                continue;
            };
            // The words that came out worst, one line for each.
            let mut worst: Vec<(&str, f32, f32)> = Vec::new();
            for &a in accents {
                let t = tokens.theme(night, a);
                for (on, name, col, need) in words_on(d, part, s, &t, &f) {
                    let got = files::against(col, if on { chosen } else { plain });
                    if got >= need {
                        continue;
                    }
                    match worst.iter_mut().find(|w| w.0 == name) {
                        Some(w) => w.1 = w.1.min(got),
                        None => worst.push((name, got, need)),
                    }
                }
            }
            out.extend(worst.into_iter().map(|(name, got, need)| {
                let why = format!(
                    "the {mode} {name} reaches contrast {got:.2} on its piece, needs {need:.2}: \
                     make the piece plainer or give it another ink"
                );
                (part, s.refuse(part, why))
            }));
        }
    }
    out
}

/// What is written on a dressed part, in theme `t`: on the chosen look or the plain one, what to call
/// it, its colour, and the floor it is held to. Words on a filled button are held as the accent's are.
fn words_on(
    d: &DataLook,
    part: Part,
    s: &Skin,
    t: &Theme,
    f: &palette::Floors,
) -> Vec<(bool, &'static str, Rgb888, f32)> {
    let mut out = Vec::new();
    let ink = s.ink.map(|i| i.on(t));
    let on_ink = s.on_ink.map(|i| i.on(t));
    match part {
        Part::Switch => return out,
        Part::Shuffle => match ink {
            Some(c) => out.push((false, "words (ink)", c, f.accent)),
            None => out.push((false, "words (accent_ink)", t.acc_ink, f.accent)),
        },
        Part::Button | Part::Chip => {
            out.push((false, "words (ink)", ink.unwrap_or(t.ink), f.ink));
            // With no ink of its own it writes in that of what it lies on.
            for (of, name) in [
                (Part::Header, "header's ink"),
                (Part::Row, "row's ink"),
                (Part::Sheet, "sheet's ink"),
            ] {
                let theirs = d.skins[of as usize].as_ref().and_then(|s| s.ink);
                if let (None, Some(c)) = (ink, theirs) {
                    out.push((false, name, c.on(t), f.ink));
                }
            }
            // A card's second line, a caption: in Cinder's dim where the part has no ink. Its icons
            // and marks are then in the accent.
            if ink.is_none() {
                out.push((false, "second words (dim)", t.dim, f.dim));
                out.push((false, "icons (accent)", t.acc, f.accent));
            }
        }
        _ => match ink {
            Some(c) => out.push((false, "words (ink)", c, f.ink)),
            None => {
                out.push((false, "words (ink)", t.ink, f.ink));
                out.push((false, "second words (dim)", t.dim, f.dim));
            }
        },
    }
    // The song playing on a plain row and an "On" at its end are in the accent; on the page, and a
    // header, return bar or sheet that names no ink, so are the marks. A sheet with an ink writes
    // its chosen line in that where the accent cannot be read ([`words`]).
    if part == Part::Row
        || matches!(part, Part::Page | Part::Header | Part::Return | Part::Sheet) && ink.is_none()
    {
        out.push((false, "accent words", t.acc, f.accent));
    }
    let on = s.on.is_some();
    match part {
        Part::Button | Part::Chip => out.push(match (on_ink, on) {
            (Some(c), _) => (true, "chosen words (on-ink)", c, f.accent),
            (None, true) => (true, "chosen words (accent_ink)", t.acc_ink, f.accent),
            (None, false) => (true, "chosen words (accent)", t.acc, f.accent),
        }),
        Part::Row => match on_ink {
            Some(c) => out.push((true, "chosen words (on-ink)", c, f.accent)),
            // A wash covers the plain piece with Cinder's own ground.
            None if on || d.sel != SelV::Wash => {
                out.push((true, "chosen words (accent)", t.acc, f.accent));
            }
            None => {}
        },
        _ => {}
    }
    out
}

/// `d` with the skins that `tokens`' words cannot be read on left out: the listener's choice of
/// another palette may bring colours the pieces were not made for.
pub fn readable_for(d: &mut DataLook, tokens: &Tokens) {
    for (part, _) in unreadable(d, tokens) {
        d.skins[part as usize] = None;
    }
}

#[cfg(test)]
mod tests;
