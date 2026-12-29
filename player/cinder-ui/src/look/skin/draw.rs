//! The dressed parts on the glass: a piece made into its box once, kept, then copied.

use super::{middle, samples, Part, Skin, H, W};
use crate::canvas::Canvas;
use crate::look::import::Sheet;
use crate::look::{active, worn, DataLook};
use crate::np5::paint::Layer;
use crate::scene::{sheets, Buf};
use crate::slots::Rect;
use crate::theme::Theme;
use embedded_graphics::pixelcolor::{Rgb888, RgbColor};
use std::sync::{Arc, Mutex};

/// The most pixels of prepared pieces kept (8 MB): a screen's parts are under half of it, and no
/// theme, at any of the sizes rows and chips come in, can then take the player's memory.
pub(super) const MOST_KEPT: usize = 2_000_000;

pub(super) struct Ready {
    pub layer: Layer,
    pub px: usize,
    pub h: i32,
    /// The colour behind its words, for the fainter ones.
    pub mid: Mid,
}

/// The mean colour behind a piece's words, and whether the piece covers what lies under it there.
pub(crate) type Mid = (Rgb888, bool);

/// The look, the part, chosen, width, height (0 for the page), dim.
type Key = (usize, Part, bool, i32, i32, u32);
pub(super) static KEPT: Mutex<Vec<(Key, Arc<Ready>)>> = Mutex::new(Vec::new());

/// The colour behind the words of a part drawn elsewhere ([`words`]), sampled once: by look, part
/// and dim.
type Mids = Vec<((usize, Part, u32), Mid)>;
static MIDS: Mutex<Mids> = Mutex::new(Vec::new());

/// Drop what was prepared: a new look never uses it again.
pub(crate) fn forget() {
    KEPT.lock().unwrap_or_else(|e| e.into_inner()).clear();
    MIDS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

#[cfg(test)]
thread_local!(pub(super) static SAMPLED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });

fn skin(part: Part) -> Option<&'static Skin> {
    active().skins[part as usize].as_ref()
}

/// Whether the theme dresses `part`.
pub(crate) fn dressed(part: Part) -> bool {
    skin(part).is_some()
}

/// Whether a row's ground may be a picture, so "the colour under it" is not one colour.
pub(crate) fn textured() -> bool {
    dressed(Part::Page) || dressed(Part::Row)
}

/// Where the three spans of one side come from and go: the two edges keep their size, the middle
/// takes the rest. `(from, length, to, length)`; edges too big for the box share it.
fn spans(src: i32, a: i32, b: i32, dst: i32) -> [(i32, i32, i32, i32); 3] {
    let (da, db) = match a + b > dst {
        true => (dst * a / (a + b), dst - dst * a / (a + b)),
        false => (a, b),
    };
    [
        (0, a, 0, da),
        (a, src - a - b, da, dst - da - db),
        (src - b, b, dst - db, db),
    ]
}

/// The piece `cut` of `sheet` in a `w` x `h` box as `s` says.
fn prepare(s: &Skin, part: Part, sheet: &Sheet, cut: Rect, (w, h): (i32, i32), dim: u32) -> Ready {
    let (px, py, pw, ph) = cut;
    let [l, t, r, b] = s.edge;
    let mut buf = Buf::new(w, h);
    for (sy, sh, dy, dh) in spans(ph, t, b, h) {
        for (sx, sw, dx, dw) in spans(pw, l, r, w) {
            if sw <= 0 || sh <= 0 || dw <= 0 || dh <= 0 {
                continue;
            }
            let from = |cw, ch| (px + sx, py + sy, cw, ch);
            if !s.tile {
                buf.piece(sheet, from(sw, sh), (dx, dy, dw, dh), (s.sharp, false, dim));
                continue;
            }
            for ty in (0..dh).step_by(sh as usize) {
                for tx in (0..dw).step_by(sw as usize) {
                    let (cw, ch) = (sw.min(dw - tx), sh.min(dh - ty));
                    let to = (dx + tx, dy + ty, cw, ch);
                    buf.piece(sheet, from(cw, ch), to, (true, false, dim));
                }
            }
        }
    }
    let mid = mean(sheet, middle(s, part, cut), dim);
    Ready {
        layer: Layer::from_argb(0, 0, w as usize, &buf.px),
        px: buf.px.len(),
        h,
        mid,
    }
}

fn mean(sheet: &Sheet, r: Rect, dim: u32) -> Mid {
    #[cfg(test)]
    SAMPLED.set(SAMPLED.get() + 1);
    let (mut sum, mut n, mut solid, mut all) = ([0u32; 3], 0, 0, 0);
    for (a, c) in samples(sheet, r, dim) {
        all += 1;
        solid += u32::from(a >= 128);
        if a > 0 {
            (0..3).for_each(|k| sum[k] += c[k]);
            n += 1;
        }
    }
    let [r, g, b] = sum.map(|v| (v / n.max(1)) as u8);
    (Rgb888::new(r, g, b), solid * 2 > all)
}

/// The piece of `part` for a `w` x `h` box (0 x 0: the page's tile, at its own height), made now if
/// it was not kept. None: the theme has none, or a skin from the drive took its sheet's place with a
/// smaller one.
fn ready(part: Part, on: bool, (w, h): (i32, i32), dim: u32) -> Option<Arc<Ready>> {
    let s = skin(part)?;
    let key = (active() as *const DataLook as usize, part, on, w, h, dim);
    let lock = || KEPT.lock().unwrap_or_else(|e| e.into_inner());
    {
        let mut kept = lock();
        if let Some(i) = kept.iter().position(|k| k.0 == key) {
            let hit = kept.remove(i);
            let ready = hit.1.clone();
            kept.push(hit);
            return Some(ready);
        }
    }
    let look = worn();
    let sheet = sheets::pixels(&look.sheets, &s.sheet)?;
    let cut = s.cut(on, (sheet.w, sheet.h))?;
    super::fits(s.edge, (cut.2, cut.3)).ok()?;
    let size = match part {
        Part::Page if cut.3 <= super::PAGE_MOST.1 => (W as i32, cut.3),
        Part::Page => return None,
        _ => (w, h),
    };
    let ready = Arc::new(prepare(s, part, sheet, cut, size, dim));
    let mut kept = lock();
    let mut held: usize = kept.iter().map(|k| k.1.px).sum();
    while held + ready.px > MOST_KEPT && !kept.is_empty() {
        held -= kept.remove(0).1.px;
    }
    kept.push((key, ready.clone()));
    Some(ready)
}

/// A part the theme has dressed, drawn.
pub(crate) struct Drawn {
    /// The words' colour the line names (`on-ink` for the chosen look).
    pub ink: Option<Rgb888>,
    /// The chosen look has a piece of its own.
    pub on_piece: bool,
    /// The colour behind the words.
    pub mid: Mid,
}

impl Drawn {
    /// `t` for words written on this part.
    pub(crate) fn words(&self, t: &Theme) -> Theme {
        match self.ink {
            None => *t,
            Some(ink) => inked(t, ink, self.mid),
        }
    }

    /// `t` with `ink` for its words, the fainter ones part way into the piece.
    pub(crate) fn words_in(&self, t: &Theme, ink: Rgb888) -> Theme {
        inked(t, ink, self.mid)
    }
}

/// `of` parts of 16 of `a`, the rest `b`.
pub(crate) fn mix(a: Rgb888, b: Rgb888, of: u32) -> Rgb888 {
    let m = |a: u8, b: u8| ((a as u32 * of + b as u32 * (16 - of)) / 16) as u8;
    Rgb888::new(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// `ink` for the words. Where the piece covers what was under it, the boxes Cinder still draws
/// itself there (a chip, a tile, a pin) are filled with its colour too, so the ink reads on them.
fn inked(t: &Theme, ink: Rgb888, (mid, solid): Mid) -> Theme {
    let ground = |own| if solid { mid } else { own };
    Theme {
        bg: ground(t.bg),
        panel: ground(t.panel),
        ink,
        dim: mix(ink, mid, 13),
        faint: mix(ink, mid, 11),
        ..*t
    }
}

/// Draw `part`'s piece over `rect`, its chosen look with `on`, when the theme has one.
pub(crate) fn draw(
    c: &mut Canvas,
    t: &Theme,
    part: Part,
    (x, y, w, h): Rect,
    on: bool,
) -> Option<Drawn> {
    let s = skin(part)?;
    if !(1..=W as i32).contains(&w) || !(1..=H as i32).contains(&h) {
        return None;
    }
    let on_piece = on && s.on.is_some();
    let ready = ready(part, on_piece, (w, h), crate::scene::dim(t))?;
    if c.sees(y, h) {
        ready.layer.draw_at(c, x, y);
    }
    let ink = if on { s.on_ink } else { s.ink };
    Some(Drawn {
        ink: ink.map(|i| i.on(t)),
        on_piece,
        mid: ready.mid,
    })
}

/// The words of a button or a chip: its ink, or what Cinder writes there. A primary one without a
/// chosen piece is told apart by the accent.
pub(crate) fn button_words(d: &Drawn, t: &Theme, primary: bool) -> Rgb888 {
    d.ink.unwrap_or(match (primary, d.on_piece) {
        (false, _) => t.ink,
        (true, true) => t.acc_ink,
        (true, false) => t.acc,
    })
}

/// The colour behind the words of `part`'s plain piece.
fn mid_of(part: Part, s: &Skin, dim: u32) -> Option<Mid> {
    let key = (active() as *const DataLook as usize, part, dim);
    let mut mids = MIDS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = mids.iter().find(|m| m.0 == key) {
        return Some(m.1);
    }
    let look = worn();
    let sheet = sheets::pixels(&look.sheets, &s.sheet)?;
    let cut = s.cut(false, (sheet.w, sheet.h))?;
    let mid = mean(sheet, middle(s, part, cut), dim);
    mids.push((key, mid));
    Some(mid)
}

/// `t` for words written on `part`, where the part is drawn elsewhere: `t` itself unless the theme
/// names an ink for it. A chip's and a header's accent marks (an icon, "Sort" with a filter on, the
/// chosen tab) are then in that ink too: the accent is only held to be readable on a piece that
/// names none.
pub fn words(t: &Theme, part: Part) -> Theme {
    let Some((s, ink)) = skin(part).and_then(|s| Some((s, s.ink?))) else {
        return *t;
    };
    let Some(mid) = mid_of(part, s, crate::scene::dim(t)) else {
        return *t;
    };
    let mut words = inked(t, ink.on(t), mid);
    if matches!(part, Part::Chip | Part::Header) {
        words.acc = words.ink;
    }
    let floor = match t.night {
        true => crate::palette::NIGHT.accent,
        false => crate::palette::DAY.accent,
    };
    if part == Part::Sheet && crate::palette::contrast(words.acc, mid.0) < floor {
        (words.acc, words.acc_ink) = (words.ink, mid.0);
    }
    words
}

/// The page's tile over `(x, y, w, h)`, from the panel's top left, when the theme has one.
pub fn page(c: &mut Canvas, t: &Theme, (x, y, w, h): Rect) -> bool {
    if !dressed(Part::Page) {
        return false;
    }
    let Some(tile) = ready(Part::Page, false, (0, 0), crate::scene::dim(t)) else {
        return false;
    };
    for yy in y.max(0)..(y + h).min(H as i32) {
        let row = tile.layer.row((yy % tile.h) as usize);
        if let Some((skip, dst)) = c.row_run(yy, x, w.max(0) as usize) {
            let from = x.max(0) as usize + skip.saturating_sub((-x.min(0)) as usize);
            if let Some(src) = row.get(from..from + dst.len()) {
                dst.copy_from_slice(src);
            }
        }
    }
    true
}
