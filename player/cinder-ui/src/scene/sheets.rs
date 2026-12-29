//! The pictures a [`Scene`] cuts from (`sheet.<name>`): what a theme says of them, how they are read,
//! and whether every cut lies inside its sheet.

use super::{letters::Cells, Scene, Src};
use crate::look::files::Decode;
use crate::look::import::Sheet;
use crate::slots::Rect;
use std::sync::Arc;

/// The most sheets a theme has.
const MOST: usize = 16;
/// 24 MB of pixels, 4 bytes each, over all of a theme's sheets.
pub const MOST_PIXELS: usize = 24 << 20 >> 2;

/// A sheet of a theme: the file it names, its cells if it is one of letters, and once read, its
/// pixels. An import brings its pixels with it and needs no file.
#[derive(Clone, PartialEq)]
pub struct SheetDef {
    pub name: String,
    pub file: Option<String>,
    pub cells: Option<Cells>,
    pub px: Option<Arc<Sheet>>,
}

impl std::fmt::Debug for SheetDef {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let size = self.px.as_ref().map(|p| (p.w, p.h));
        write!(
            f,
            "sheet {} {:?} {:?} {size:?}",
            self.name, self.file, self.cells
        )
    }
}

pub fn name_ok(n: &str) -> bool {
    (1..=16).contains(&n.len())
        && n.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The sheet `name`, added if it is new.
pub(crate) fn entry<'a>(
    all: &'a mut Vec<SheetDef>,
    name: &str,
) -> Result<&'a mut SheetDef, String> {
    if !name_ok(name) {
        return Err("names a sheet: a-z, 0-9, -, up to 16 letters".into());
    }
    let i = match all.iter().position(|s| s.name == name) {
        Some(i) => i,
        None if all.len() < MOST => {
            all.push(SheetDef {
                name: name.to_string(),
                file: None,
                cells: None,
                px: None,
            });
            all.len() - 1
        }
        None => return Err(format!("is one sheet too many: {MOST} at most")),
    };
    Ok(&mut all[i])
}

/// `sheet.<name> = file.png` and `sheet.<name>.cells = 9x13 digits`; `rest` follows `sheet.`.
pub(crate) fn key(all: &mut Vec<SheetDef>, rest: &str, v: &str) -> Result<(), String> {
    if let Some(name) = rest.strip_suffix(".cells") {
        let cells = Cells::parse(v)?;
        entry(all, name)?.cells = Some(cells);
        return Ok(());
    }
    if !crate::look::files::plain_name(v, &["png"]) {
        return Err("wants a file in the theme's own folder, a plain name ending .png".into());
    }
    let s = entry(all, rest)?;
    // Pixels an import brought stay: the file is the theme's own, which this one replaces.
    if s.px.is_none() {
        s.file = Some(v.to_string());
    }
    Ok(())
}

/// The width and height a PNG says it has, before any of it is decoded.
pub(crate) fn png_size(b: &[u8]) -> Option<(usize, usize)> {
    let at = |i: usize| Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize);
    (b.get(..8)? == b"\x89PNG\r\n\x1a\n" && b.get(12..16)? == b"IHDR").then_some(())?;
    Some((at(16)?, at(20)?))
}

fn too_big(name: &str, (w, h): (usize, usize), held: usize) -> Option<String> {
    let side = super::parse::SIDE as usize;
    if w == 0 || h == 0 || w > side || h > side {
        return Some(format!("{name} is {w} x {h}, at most {side} px a side"));
    }
    (held + w * h > MOST_PIXELS).then(|| {
        format!("{name} takes the sheets past 24 MB of pixels (4 bytes a pixel): make them smaller")
    })
}

/// Programs that make a PNG smaller often turn solid (255) into 254 or so. Nobody can see that, but a
/// pixel that is not quite solid is mixed again in every frame, where a solid one is copied.
fn solid(alpha: u8) -> u8 {
    if alpha >= 250 {
        255
    } else {
        alpha
    }
}

/// Read every sheet that names a file and has no pixels yet. `take(key, name)` gives the file.
pub(crate) fn load(
    all: &mut [SheetDef],
    take: &dyn Fn(&str, &str) -> Result<Vec<u8>, String>,
    decode: Decode,
    errs: &mut Vec<String>,
) {
    let mut held: usize = all
        .iter()
        .filter_map(|s| s.px.as_ref())
        .map(|p| p.px.len())
        .sum();
    for s in all.iter_mut().filter(|s| s.px.is_none()) {
        let Some(name) = s.file.as_deref() else {
            continue;
        };
        let key = format!("sheet.{}", s.name);
        let bytes = match take(&key, name) {
            Ok(b) => b,
            Err(e) => {
                errs.push(e);
                continue;
            }
        };
        if let Some(e) = png_size(&bytes).and_then(|d| too_big(name, d, held)) {
            errs.push(format!("`{key}`: {e}"));
            continue;
        }
        match decode(&bytes) {
            Err(e) => errs.push(format!("`{key}`: {name}: {e}")),
            Ok((w, h, rgba)) => {
                if let Some(e) = too_big(name, (w, h), held) {
                    errs.push(format!("`{key}`: {e}"));
                    continue;
                }
                let px: Vec<u32> = (rgba.as_chunks::<4>().0.iter())
                    .map(|c| u32::from_be_bytes([solid(c[3]), c[0], c[1], c[2]]))
                    .collect();
                if px.len() != w * h {
                    errs.push(format!("`{key}`: {name}: not a whole picture"));
                    continue;
                }
                held += w * h;
                s.px = Some(Arc::new(Sheet { w, h, px }));
            }
        }
    }
}

pub(crate) fn find<'a>(all: &'a [SheetDef], name: &str) -> Option<&'a SheetDef> {
    all.iter().find(|s| s.name == name)
}

/// The pixels of sheet `name`, if it has been read.
pub(crate) fn pixels<'a>(all: &'a [SheetDef], name: &str) -> Option<&'a Sheet> {
    let s: &Sheet = find(all, name)?.px.as_ref()?;
    (s.w > 0 && s.w.checked_mul(s.h) == Some(s.px.len())).then_some(s)
}

/// Sheets a part names that the theme does not set, or sets without the cells letters need.
pub(crate) fn undefined(all: &[SheetDef], scenes: &[Scene]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (name, letters) in scenes.iter().flat_map(Scene::sheets) {
        let def = find(all, name);
        let e = if !def.is_some_and(|d| d.file.is_some() || d.px.is_some()) {
            format!("a part cuts from sheet `{name}`: set `sheet.{name}`")
        } else if letters && def.is_some_and(|d| d.cells.is_none()) {
            format!("letters are cut from sheet `{name}`: set `sheet.{name}.cells`")
        } else {
            continue;
        };
        if !out.contains(&e) {
            out.push(e);
        }
    }
    for s in all
        .iter()
        .filter(|s| s.cells.is_some() && s.file.is_none() && s.px.is_none())
    {
        out.push(format!("`sheet.{0}.cells` needs `sheet.{0}`", s.name));
    }
    out
}

fn inside((x, y, w, h): Rect, s: &Sheet) -> bool {
    // Each is at most 4096 (or a few thousand times that, for a strip), so no overflow.
    x as i64 + w as i64 <= s.w as i64 && y as i64 + h as i64 <= s.h as i64
}

/// Every cut that runs outside its sheet. A sheet not read is left alone.
pub(crate) fn check(all: &[SheetDef], scenes: &[Scene]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut hold = |slot: &str, sheet: &str, r: Rect| {
        let Some(s) = pixels(all, sheet) else { return };
        if !inside(r, s) {
            let (x, y, w, h) = r;
            let e = format!(
                "`{slot}`: {x},{y} {w}x{h} runs outside sheet {sheet} ({} x {})",
                s.w, s.h
            );
            if !out.contains(&e) {
                out.push(e);
            }
        }
    };
    let whole = |sheet: &str| pixels(all, sheet).map(|s| (0, 0, s.w as i32, s.h as i32));
    for scene in scenes {
        for (slot, p) in super::PIC_SLOTS.iter().zip(&scene.pics) {
            let Some(p) = p else { continue };
            let Src::Sheet(c) = &p.src else { continue };
            let Some((x, y, w, h)) = c.at.or_else(|| whole(&c.sheet)) else {
                continue;
            };
            let f = p
                .frames
                .map_or((1, 1), |f| (f.across, f.n.div_ceil(f.across)));
            hold(slot, &c.sheet, (x, y, w * f.0 as i32, h * f.1 as i32));
        }
        for (slot, b) in super::BUTTON_SLOTS.iter().zip(&scene.buttons) {
            let Some(f) = b.as_ref().and_then(|b| b.face.as_ref()) else {
                continue;
            };
            let Some(at) = f.cut.at else { continue };
            hold(slot, &f.cut.sheet, at);
            for (x, y) in f.other.iter().flatten() {
                hold(slot, &f.cut.sheet, (*x, *y, at.2, at.3));
            }
        }
        for (slot, s) in super::SLIDER_SLOTS.iter().zip(&scene.sliders) {
            let Some((s, c)) = s.as_ref().and_then(|s| Some((s, s.cut.as_ref()?))) else {
                continue;
            };
            let Some((x, y, w, h)) = c.at.or_else(|| whole(&c.sheet)) else {
                continue;
            };
            let below = s.levels.map_or(0, |(n, step)| (n as i32 - 1) * step);
            hold(slot, &c.sheet, (x, y, w, h + below));
            if let Some(t) = s.thumb {
                hold(slot, &c.sheet, t);
                if let Some((x, y)) = s.thumb_down {
                    hold(slot, &c.sheet, (x, y, t.2, t.3));
                }
            }
        }
        for (slot, l) in super::LETTER_SLOTS.iter().zip(&scene.letters) {
            let Some(l) = l else { continue };
            let cells = find(all, &l.sheet).and_then(|d| d.cells.as_ref());
            if let (Some(c), Some(s)) = (cells, pixels(all, &l.sheet)) {
                let (w, h) = c.needs(s.w as i32);
                hold(slot, &l.sheet, (0, 0, w, h));
            }
        }
    }
    out
}

/// `art.from`: what of the listener's takes the theme's pictures' place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArtFrom {
    #[default]
    None,
    Wsz,
    Tape,
}

impl ArtFrom {
    pub const WORDS: [&'static str; 3] = ["none", "wsz", "tape"];

    pub fn parse(v: &str) -> Option<ArtFrom> {
        let i = Self::WORDS.iter().position(|w| *w == v)?;
        Some([ArtFrom::None, ArtFrom::Wsz, ArtFrom::Tape][i])
    }
}
