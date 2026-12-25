//! Song names in Arabic, Hebrew, Devanagari and the like (feature `scripts`): right to left and
//! joined letters. `text/scripts.rs` says which script has which font; the joining is done by
//! `cinder_shape` ([`super::shape_lib`]).
//!
//! One step turns a string into items in the order they are drawn ([`Shaper::line`]). Measuring,
//! drawing and cutting all read it, so they agree. A string with none of these scripts, none whose
//! font file is there, or no library, never comes here and draws as it always did.

use super::scripts::{script_of, FONTS};
use super::shape_lib::{library, Face, Glyph, ShapeFn, NO_FONT};
use super::{blit, FontSet, Lazy, TextStyle, Weight, GLYPH_CACHE_MAX};
use crate::canvas::Canvas;
use ab_glyph::Font as _;
use fontdue::Metrics;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

/// Marks and joiners, which take the font of the letter before them.
fn joins(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036f | 0x200c | 0x200d | 0xfe00..=0xfe0f)
}

/// The most of one string that is shaped. A row shows under a hundred letters; a tag can hold any
/// number, and it is measured every frame.
const MAX_BYTES: usize = 2000;

/// Shaped strings kept before the cache starts over.
const LINES_MAX: usize = 512;

/// A Regular and a Bold per script; a font's number is `script * 2 + bold`.
const SLOTS: usize = 2 * FONTS.len();
const _: () = assert!(SLOTS < NO_FONT as usize);

struct ScriptFont {
    bytes: &'static [u8],
    raster: Lazy,
    /// Font units in an em.
    em: f32,
}

#[derive(Clone, Copy)]
pub(super) enum Item {
    /// A character of Cinder's (or Sony's) own fonts, as `draw` always drew it.
    Ch(char),
    /// A shaped glyph of script font `font`; the rest in ems.
    Glyph {
        font: u8,
        id: u16,
        advance: f32,
        dx: f32,
        dy: f32,
    },
}

pub(super) struct Line {
    /// In the order they are drawn, each with the byte where its cluster starts.
    items: Vec<(usize, Item)>,
    /// The string reads right to left.
    pub(super) rtl: bool,
    /// Where the shaped part of the string ends.
    end: usize,
}

impl Line {
    /// Every byte a prefix may end at: between whole clusters only.
    pub(super) fn cuts(&self) -> Vec<usize> {
        let mut at: Vec<usize> = self.items.iter().map(|i| i.0).filter(|&a| a > 0).collect();
        at.push(self.end);
        at.sort_unstable();
        at.dedup();
        at
    }
}

type Bitmap = (Metrics, Arc<Vec<u8>>);

pub(super) struct Shaper {
    /// The script fonts from here instead of [`crate::parts`]' own way (tests).
    #[cfg(test)]
    dir: Option<std::path::PathBuf>,
    fonts: [OnceCell<Option<Box<ScriptFont>>>; SLOTS],
    /// By weight (regular, bold), then string. None: the library would not have it.
    lines: RefCell<[HashMap<String, Option<Arc<Line>>>; 2]>,
    glyphs: RefCell<HashMap<(u8, u16, u32), Bitmap>>,
}

impl Default for Shaper {
    fn default() -> Self {
        Shaper {
            #[cfg(test)]
            dir: None,
            fonts: [const { OnceCell::new() }; SLOTS],
            lines: Default::default(),
            glyphs: Default::default(),
        }
    }
}

impl Shaper {
    /// Font `i`, read the first time a string needs it.
    fn font(&self, i: u8) -> Option<&ScriptFont> {
        self.fonts[i as usize]
            .get_or_init(|| {
                let part = &FONTS[i as usize / 2][i as usize % 2];
                #[cfg(test)]
                let bytes = self
                    .dir
                    .as_ref()
                    .map_or_else(|| part.read(), |d| part.load(d));
                #[cfg(not(test))]
                let bytes = part.read();
                let raster = Lazy(ab_glyph::FontRef::try_from_slice(bytes?).ok()?);
                Some(Box::new(ScriptFont {
                    bytes: bytes?,
                    em: raster.0.units_per_em()?,
                    raster,
                }))
            })
            .as_deref()
    }

    /// The font for a script at a weight; a missing Bold is the Regular.
    fn pick(&self, script: u8, bold: bool) -> Option<u8> {
        let regular = script * 2;
        let i = regular + bold as u8;
        if self.font(i).is_some() {
            Some(i)
        } else {
            self.font(regular).map(|_| regular)
        }
    }

    /// `s` shaped, or None where it draws the old way.
    pub(super) fn line(&self, s: &str, w: Weight) -> Option<Arc<Line>> {
        if s.is_ascii() || !s.chars().any(|c| script_of(c).is_some()) {
            return None;
        }
        let shape = library()?;
        let mut end = s.len().min(MAX_BYTES);
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        let s = &s[..end];
        let bold = matches!(w, Weight::SemiBold | Weight::Bold | Weight::ExtraBold);
        if let Some(l) = self.lines.borrow()[bold as usize].get(s) {
            return l.clone();
        }
        if !s
            .chars()
            .any(|c| script_of(c).is_some_and(|sc| self.pick(sc, bold).is_some()))
        {
            return None;
        }
        let line = self.build(shape, s, bold).map(Arc::new);
        let kept = &mut self.lines.borrow_mut()[bold as usize];
        if kept.len() >= LINES_MAX {
            kept.clear();
        }
        kept.insert(s.to_string(), line.clone());
        line
    }

    /// Ask the library: a font for each character in, glyphs in the order they are drawn out.
    fn build(&self, shape: ShapeFn, s: &str, bold: bool) -> Option<Line> {
        let mut last = NO_FONT;
        let font_of: Vec<u8> = s
            .chars()
            .map(|c| {
                last = match script_of(c).and_then(|sc| self.pick(sc, bold)) {
                    Some(f) => f,
                    None if joins(c) => last,
                    None => NO_FONT,
                };
                last
            })
            .collect();
        // Every font read so far: `font_of` names no other.
        let faces: [Face; SLOTS] = std::array::from_fn(|i| match self.fonts[i].get() {
            Some(Some(f)) => Face {
                data: f.bytes.as_ptr(),
                len: f.bytes.len(),
            },
            _ => Face {
                data: std::ptr::null(),
                len: 0,
            },
        });
        // Far more than the glyphs a font makes of this much text; past it the answer is -1.
        let room = s.len() * 4 + 16;
        let mut out: Vec<Glyph> = Vec::with_capacity(room);
        let mut rtl = false;
        // SAFETY: each pointer goes with its length, the fonts are never freed (`Part::read`),
        // `out` has `room` places and `rtl` is a bool.
        let n = unsafe {
            shape(
                s.as_ptr(),
                s.len(),
                font_of.as_ptr(),
                font_of.len(),
                faces.as_ptr(),
                faces.len(),
                out.as_mut_ptr(),
                room,
                &mut rtl,
            )
        };
        let n = usize::try_from(n).ok().filter(|&n| n <= room)?;
        // SAFETY: the library wrote `n` glyphs.
        unsafe { out.set_len(n) };
        let items = out
            .iter()
            .filter_map(|g| {
                let item = if g.font == NO_FONT {
                    Item::Ch(char::from_u32(g.id)?)
                } else {
                    let em = self.font(g.font)?.em;
                    Item::Glyph {
                        font: g.font,
                        id: g.id as u16,
                        advance: g.advance as f32 / em,
                        dx: g.dx as f32 / em,
                        dy: g.dy as f32 / em,
                    }
                };
                Some((g.at as usize, item))
            })
            .collect();
        Some(Line {
            items,
            rtl,
            end: s.len(),
        })
    }

    fn glyph(&self, font: u8, id: u16, size: f32) -> Option<Bitmap> {
        let key = (font, id, size.to_bits());
        if let Some(hit) = self.glyphs.borrow().get(&key) {
            return Some(hit.clone());
        }
        let (m, bitmap) = self
            .font(font)?
            .raster
            .rasterize_id(ab_glyph::GlyphId(id), size);
        let entry = (m, Arc::new(bitmap));
        let mut kept = self.glyphs.borrow_mut();
        if kept.len() >= GLYPH_CACHE_MAX {
            kept.clear();
        }
        kept.insert(key, entry.clone());
        Some(entry)
    }
}

/// The width of a shaped line. Letter-spacing is for Cinder's own letters only: it would break the
/// joins.
pub(super) fn width(fonts: &FontSet, line: &Line, st: &TextStyle) -> f32 {
    let size = super::scaled(st.size);
    line.items
        .iter()
        .map(|&(_, item)| match item {
            Item::Ch(c) => {
                let (_, font) = fonts.resolve(st.fam, st.weight, c);
                font.advance(c, size) + st.tracking * size
            }
            Item::Glyph { advance, .. } => advance * size,
        })
        .sum()
}

/// Draw a shaped line from `x`; the pen after.
pub(super) fn draw(
    canvas: &mut Canvas,
    fonts: &FontSet,
    (x, baseline): (f32, f32),
    line: &Line,
    st: &TextStyle,
) -> f32 {
    let size = super::scaled(st.size);
    let audit = canvas.tracking_text();
    let mut pen = x;
    for &(_, item) in &line.items {
        match item {
            Item::Ch(c) => {
                let (m, bitmap) = fonts.glyph(st.fam, st.weight, c, size);
                blit(canvas, (&m, &bitmap), (pen, baseline), st.color, audit);
                pen += m.advance_width + st.tracking * size;
            }
            Item::Glyph {
                font,
                id,
                advance,
                dx,
                dy,
            } => {
                if let Some((m, bitmap)) = fonts.shaper.glyph(font, id, size) {
                    let at = (pen + dx * size, baseline - dy * size);
                    blit(canvas, (&m, &bitmap), at, st.color, audit);
                }
                pen += advance * size;
            }
        }
    }
    pen
}

/// `(up, down)` of a shaped line, as [`FontSet::ink_reach`].
pub(super) fn ink_reach(fonts: &FontSet, line: &Line, st: &TextStyle) -> (i32, i32) {
    let size = super::scaled(st.size);
    line.items.iter().fold((0, 0), |(up, down), &(_, item)| {
        let (m, lift) = match item {
            Item::Ch(c) => (fonts.glyph(st.fam, st.weight, c, size).0, 0),
            Item::Glyph { font, id, dy, .. } => match fonts.shaper.glyph(font, id, size) {
                Some((m, _)) => (m, (dy * size).round() as i32),
                None => return (up, down),
            },
        };
        if m.height == 0 {
            return (up, down);
        }
        (
            up.max(m.height as i32 + m.ymin + lift),
            down.max(-m.ymin - lift),
        )
    })
}

#[cfg(test)]
#[path = "shape_tests.rs"]
mod tests;
