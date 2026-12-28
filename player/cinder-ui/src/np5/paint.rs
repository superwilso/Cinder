//! What a v2 theme adds to Now Playing's drawing: its own ink, face and size for a part
//! (`colour.<part>`, `type.<part>.font`), the button pictures (`picture.icon.<button>`) and the
//! cover layer (round cover, frame, stickers).
//!
//! The layer is built once per cover and look, not each frame: the cover (masked round when the
//! theme says), the frame and the stickers are composited into one picture with its own alpha, and
//! a frame is a copy of that picture over the page. A new song, size, theme, night or dim bakes it
//! again (`Key`).

use crate::art::{self, Image};
use crate::canvas::{Canvas, H, W};
use crate::look::files::Frame;
use crate::look::{active, parts as p, shape, worn, FilterV, ShapeV};
use crate::now_playing::Hit;
use crate::text::{Family, TextStyle, Weight};
use crate::theme::Theme;
use crate::widgets::sty;
use embedded_graphics::pixelcolor::{Rgb888, RgbColor};
use std::sync::{Arc, Mutex};

/// `t`'s ink for `part`, or `default` when the theme names none.
pub(crate) fn ink(t: &Theme, part: usize, default: Rgb888) -> Rgb888 {
    active().parts[part].ink.map_or(default, |i| i.on(t))
}

/// A text style for `part`: the theme's face for it (any `type.font` word) in place of `fam`.
pub(crate) fn face(
    part: usize,
    fam: Family,
    w: Weight,
    size: f32,
    col: Rgb888,
    tr: f32,
) -> TextStyle {
    let size = active().parts[part]
        .size
        .filter(|_| part == p::T_TOOLBAR)
        .unwrap_or(size);
    styled(active().parts[part].font, fam, w, size, col, tr)
}

/// Text in `font`'s face, or `fam` as the theme has it when it names none.
pub(crate) fn styled(
    font: Option<crate::look::FontV>,
    fam: Family,
    w: Weight,
    size: f32,
    col: Rgb888,
    tr: f32,
) -> TextStyle {
    use crate::look::FontV;
    match font {
        None => sty(fam, w, size, col, tr),
        Some(FontV::Sans) => TextStyle {
            fam: Family::Sans,
            weight: w,
            size,
            color: col,
            tracking: tr,
        },
        Some(FontV::Mono) => sty(Family::Mono, w, size, col, tr),
        Some(f) => sty(
            crate::text::theme_font(f).map_or(Family::Sans, Family::Theme),
            w,
            size,
            col,
            tr,
        ),
    }
}

/// `t` with the rail's accent, the transport's ink (and Play's disc) or the toolbar's ink
/// swapped for the theme's `colour.` of that part.
pub(crate) fn tinted(t: &Theme, part: usize) -> Theme {
    let Some(i) = active().parts[part].ink else {
        return *t;
    };
    let c = i.on(t);
    match part {
        p::T_RAIL => Theme { acc: c, ..*t },
        p::T_TRANSPORT => Theme {
            ink: c,
            acc: c,
            ..*t
        },
        _ => Theme { ink: c, ..*t },
    }
}

/// The picture a button is drawn as, if the theme brings one.
pub(crate) fn icon(hit: Hit, playing: bool) -> Option<Arc<Frame>> {
    let i = match hit {
        Hit::PlayPause if playing => 1,
        Hit::PlayPause => 0,
        Hit::Next => 2,
        Hit::Prev => 3,
        Hit::Shuffle => 4,
        Hit::Repeat => 5,
        _ => return None,
    };
    worn().files.icons[i].clone()
}

/// `fr` as it is, centred on (`cx`, `cy`).
pub(crate) fn blit_centered(c: &mut Canvas, t: &Theme, fr: &Frame, cx: i32, cy: f32) {
    let (x0, y0) = (cx - fr.w as i32 / 2, cy as i32 - fr.h as i32 / 2);
    let dim = t.dim_pct.min(100);
    for (dy, runs) in fr.runs.iter().enumerate() {
        for &(a, b) in runs {
            // Only the part on the panel: a picture wider than its box may reach the edge.
            let (a, b) = (
                a.max((-x0).max(0) as usize),
                b.min((W as i32 - x0).max(0) as usize),
            );
            if a >= b {
                continue;
            }
            let Some((skip, dst)) = c.row_run(y0 + dy as i32, x0 + a as i32, b - a) else {
                continue;
            };
            for (i, d) in dst.iter_mut().enumerate() {
                let mut v = 0xff00_0000 | *d;
                over(&mut v, fr.px[dy * fr.w + a + skip + i], dim);
                *d = v & 0xff_ffff;
            }
        }
    }
}

/// The picture `src` (straight alpha, `0xAARRGGBB`, dimmed to `dim` per cent) over `dst`, which
/// may itself be see-through.
pub(crate) fn over(dst: &mut u32, src: u32, dim: u32) {
    let a = src >> 24;
    if a == 0 {
        return;
    }
    let s = |sh: u32| {
        let v = (src >> sh) & 255;
        if dim >= 100 {
            v
        } else {
            v * dim / 100
        }
    };
    let (sr, sg, sb) = (s(16), s(8), s(0));
    let da = *dst >> 24;
    if a == 255 {
        *dst = 0xff00_0000 | (sr << 16) | (sg << 8) | sb;
    } else if da == 255 {
        let m = |sc: u32, sh: u32| (sc * a + ((*dst >> sh) & 255) * (255 - a) + 127) / 255;
        *dst = 0xff00_0000 | (m(sr, 16) << 16) | (m(sg, 8) << 8) | m(sb, 0);
    } else {
        let oa = a + (da * (255 - a) + 127) / 255;
        let m = |sc: u32, sh: u32| {
            (sc * a * 255 + ((*dst >> sh) & 255) * da * (255 - a) + oa * 255 / 2) / (oa * 255)
        };
        *dst = (oa << 24) | (m(sr, 16) << 16) | (m(sg, 8) << 8) | m(sb, 0);
    }
}

// ── The cover layer ─────────────────────────────────────────────────────────────────────────

/// Whether the active theme has anything to put in the layer.
pub(crate) fn wants_layer() -> bool {
    let l = worn();
    l.cover_shape != ShapeV::Corners
        || l.filter != FilterV::None
        || l.files.frame.is_some()
        || l.files.stickers.iter().any(Option::is_some)
}

/// Where the cover's picture comes from.
#[derive(Clone, Copy)]
pub(crate) enum Cover<'a> {
    /// The baked square, `e` on a side; the band shows its middle rows.
    Image(&'a Image, i32),
    /// The gradient of this name, drawn by the cache `art` keeps.
    Name(&'a str),
}

/// What the layer holds: the cover (if shown) in `rect`, with the frame over it, and the stickers.
pub(crate) struct Spec<'a> {
    pub rect: (i32, i32, i32, i32),
    pub cover: Option<Cover<'a>>,
    pub frame: bool,
    pub op: f32,
    /// A veil on the cover (Big Art): its box, darkening toward the page under it.
    pub veil: Option<(i32, i32, i32, i32)>,
    /// Rows from the panel's top the status bar darkens, when the cover runs under it.
    pub bar: i32,
}

#[derive(PartialEq)]
struct Key {
    look: usize,
    rect: (i32, i32, i32, i32),
    src: u64,
    frame: bool,
    veil: Option<(i32, i32, i32, i32)>,
    bar: i32,
    op: u32,
    night: bool,
    dim: u32,
    bg: u32,
}

/// A cheap fingerprint of the cover: where it lives, how big, and 64 of its bytes.
pub(crate) fn fingerprint(c: Option<Cover>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |v: u64| h = (h ^ v).wrapping_mul(0x100_0000_01b3);
    match c {
        None => eat(0),
        Some(Cover::Name(n)) => {
            eat(crate::samples::rev());
            n.bytes().for_each(|b| eat(b as u64 + 1));
        }
        Some(Cover::Image(img, e)) => {
            eat(img.rgb.as_ptr() as u64);
            eat(img.rgb.len() as u64 ^ (e as u64) << 32 ^ (img.w as u64) << 48);
            let step = (img.rgb.len() / 64).max(1);
            img.rgb.iter().step_by(step).for_each(|&b| eat(b as u64));
        }
    }
    h
}

/// The composited picture, `w` columns from panel (`x`, `y`): `0x00RRGGBB` where it is solid (a copy)
/// and `0xAARRGGBB` where it is part see-through (a blend), and for each row the runs of both.
pub(crate) struct Layer {
    x: i32,
    y: i32,
    w: usize,
    px: Vec<u32>,
    rows: Vec<RowRuns>,
}

#[derive(Default)]
struct RowRuns {
    /// First and last-plus-one column that is not see-through.
    span: (usize, usize),
    opaque: Vec<(usize, usize)>,
    soft: Vec<(usize, usize)>,
}

/// `v` (`0xAARRGGBB`) over `d` (`0x00RRGGBB`): `(v * a + d * (255 - a) + 127) / 255` a channel, to the
/// bit. Red and blue go together, and the division is `(t + 1 + (t >> 8)) >> 8`, exact below 65535.
#[inline]
fn blend(v: u32, d: u32) -> u32 {
    const RB: u32 = 0x00ff_00ff;
    let a = v >> 24;
    let (rb, g) = (
        (v & RB) * a + (d & RB) * (255 - a) + 0x007f_007f,
        ((v >> 8) & 255) * a + ((d >> 8) & 255) * (255 - a) + 127,
    );
    let rb = ((rb + 0x0001_0001 + ((rb >> 8) & RB)) >> 8) & RB;
    rb | (((g + 1 + (g >> 8)) >> 8) << 8)
}

/// How much a cover under the status bar is darkened: the clock is read on a white one too.
pub(crate) const BAR_VEIL: u8 = 185;

/// How dark row `i` of a veil `h` high is: most of it comes early, so a title at its top can be read
/// on a white cover too.
pub(crate) fn veil_at(i: i32, h: i32) -> u8 {
    let (h, up) = (h.max(1), h - i);
    (220 - 220 * up * up / (h * h)) as u8
}

fn bake(t: &Theme, s: &Spec) -> Layer {
    let look = worn();
    let (cx, cy, cw, ch) = s.rect;
    let shown = s.cover.is_some() || s.frame;
    let mut b = if shown {
        (cx, cy, cx + cw, cy + ch)
    } else {
        (W as i32, H as i32, 0, 0)
    };
    for (fr, at) in look.files.stickers.iter().zip(look.files.sticker_at) {
        if let Some(fr) = fr {
            b = (
                b.0.min(at.0),
                b.1.min(at.1),
                b.2.max(at.0 + fr.w as i32),
                b.3.max(at.1 + fr.h as i32),
            );
        }
    }
    let b = (b.0.max(0), b.1.max(0), b.2.min(W as i32), b.3.min(H as i32));
    let (w, h) = ((b.2 - b.0).max(0) as usize, (b.3 - b.1).max(0) as usize);
    let mut l = Layer {
        x: b.0,
        y: b.1,
        w,
        px: Vec::new(),
        rows: Vec::new(),
    };
    let mut px = vec![0u32; w * h];
    let dim = crate::scene::dim(t);
    if let (Some(src), true) = (s.cover, cw > 0 && ch > 0) {
        // The cover as `render` always drew it, on a canvas of its own, then masked.
        let mut sc = Canvas::new();
        match src {
            Cover::Image(img, e) => {
                let skip = img.h.saturating_sub(ch as usize) / 2;
                sc.set_clip_x(0, cw);
                art::draw_image_rows(
                    &mut sc,
                    t,
                    -(e - cw) / 2,
                    0,
                    img,
                    s.op,
                    skip..skip + ch as usize,
                );
            }
            Cover::Name(n) => art::block_cached(&mut sc, t, 0, 0, cw, ch, n, s.op),
        }
        // Big Art's veils, in the cover's own coordinates.
        if let Some((vx, vy, vw, vh)) = s.veil {
            for i in 0..vh {
                sc.veil_rect(vx - cx, vy - cy + i, vw, 1, t.bg, veil_at(i, vh));
            }
        }
        if s.bar > cy {
            sc.veil_rect(0, 0, cw, s.bar - cy, Rgb888::new(0, 0, 0), BAR_VEIL);
        }
        super::filter::apply(&mut sc, t, look.filter, (0, 0, cw, ch));
        for dy in 0..ch.min(H as i32) {
            let shape = shape::Row::new(look.cover_shape, dy, cw, ch);
            let Some((_, row)) = sc.row_run(dy, 0, cw as usize) else {
                continue;
            };
            let y = cy + dy - l.y;
            for (dx, &v) in row.iter().enumerate() {
                let x = cx + dx as i32 - l.x;
                if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
                    continue;
                }
                let a = match look.cover_shape {
                    ShapeV::Corners => art::corner(dx as i32, dy, cw, ch, art::radius(cw, ch)),
                    _ => shape.at(dx as i32),
                };
                let a = (a * 255.0).round() as u32;
                px[y as usize * w + x as usize] = (a << 24) | v;
            }
        }
    }
    if let (true, Some(fr)) = (s.frame, &look.files.frame) {
        // Scaled to the cover's box by the nearest pixel.
        let (fw, bw) = (fr.w, cw.max(1) as usize);
        let step = (fw << 16) / bw;
        for dy in 0..ch.max(0) {
            let sy = dy as usize * fr.h / ch as usize;
            for &(a, z) in &fr.runs[sy] {
                for dx in a * bw / fw..(z * bw).div_ceil(fw).min(bw) {
                    let (x, y) = (cx + dx as i32 - l.x, cy + dy - l.y);
                    if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
                        continue;
                    }
                    over(
                        &mut px[y as usize * w + x as usize],
                        fr.px[sy * fw + ((dx * step) >> 16)],
                        dim,
                    );
                }
            }
        }
    }
    for (fr, at) in look.files.stickers.iter().zip(look.files.sticker_at) {
        let Some(fr) = fr else { continue };
        for (sy, runs) in fr.runs.iter().enumerate() {
            for &(a, z) in runs {
                for sx in a..z {
                    let (x, y) = (at.0 + sx as i32 - l.x, at.1 + sy as i32 - l.y);
                    if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
                        continue;
                    }
                    over(
                        &mut px[y as usize * w + x as usize],
                        fr.px[sy * fr.w + sx],
                        dim,
                    );
                }
            }
        }
    }
    l.fill(&px);
    l
}

impl Layer {
    /// A layer of straight-alpha `px`, `w` to a row, with its corner at (`x`, `y`).
    pub(crate) fn from_argb(x: i32, y: i32, w: usize, px: &[u32]) -> Layer {
        let mut l = Layer {
            x,
            y,
            w,
            px: Vec::new(),
            rows: Vec::new(),
        };
        l.fill(px);
        l
    }

    fn fill(&mut self, px: &[u32]) {
        self.rows = px
            .chunks(self.w.max(1))
            .map(|row| {
                let mut r = RowRuns::default();
                for (x, &v) in row.iter().enumerate() {
                    let runs = match v >> 24 {
                        0 => continue,
                        255 => &mut r.opaque,
                        _ => &mut r.soft,
                    };
                    match runs.last_mut() {
                        Some(o) if o.1 == x => o.1 = x + 1,
                        _ => runs.push((x, x + 1)),
                    }
                    r.span = (if r.span.1 == 0 { x } else { r.span.0 }, x + 1);
                }
                r
            })
            .collect();
        let solid = |v: u32| if v >> 24 == 255 { v & 0xff_ffff } else { v };
        self.px = px.iter().map(|&v| solid(v)).collect();
    }

    /// Row `dy`, `0x00RRGGBB` where it is opaque.
    pub(crate) fn row(&self, dy: usize) -> &[u32] {
        &self.px[dy * self.w..(dy + 1) * self.w]
    }

    /// The row of the panel from which this covers everything to the foot; 800 when it does not.
    pub(crate) fn solid_from(&self) -> i32 {
        let foot = self.y + self.rows.len() as i32;
        if self.x != 0 || self.w != W || foot != H as i32 {
            return H as i32;
        }
        let solid = |r: &&RowRuns| r.opaque.first() == Some(&(0, W));
        foot - self.rows.iter().rev().take_while(solid).count() as i32
    }

    pub(crate) fn draw(&self, c: &mut Canvas) {
        self.draw_at(c, self.x, self.y);
    }

    /// Draw with its corner at (`x`, `y`) instead.
    pub(crate) fn draw_at(&self, c: &mut Canvas, x0: i32, y0: i32) {
        for (dy, row) in self.rows.iter().enumerate() {
            let (lo, hi) = row.span;
            let Some((skip, dst)) =
                c.row_run(y0 + dy as i32, x0 + lo as i32, hi.saturating_sub(lo))
            else {
                continue;
            };
            let (from, to) = (lo + skip, lo + skip + dst.len());
            let src = &self.px[dy * self.w..(dy + 1) * self.w];
            for &(s, e) in &row.opaque {
                let (s, e) = (s.max(from), e.min(to));
                if s < e {
                    dst[s - from..e - from].copy_from_slice(&src[s..e]);
                }
            }
            for &(s, e) in &row.soft {
                let (s, e) = (s.max(from), e.min(to));
                if s < e {
                    for (d, &v) in dst[s - from..e - from].iter_mut().zip(&src[s..e]) {
                        *d = blend(v, *d);
                    }
                }
            }
        }
    }
}

/// The last two layers (about 1 MB each): this song's, and the one a skip back returns to.
static CACHE: Mutex<Vec<(Key, Arc<Layer>)>> = Mutex::new(Vec::new());
const KEPT: usize = 2;

/// Drop every kept layer: a new look never reuses one, so a switch frees them (about 1 MB each).
pub(crate) fn forget() {
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).clear();
    crate::scene::forget();
    crate::look::skin::forget();
}

/// Draw the layer for `s`: from the cache when the cover and the look are the ones it was
/// built for, else built first.
pub(crate) fn draw_layer(c: &mut Canvas, t: &Theme, s: &Spec) {
    let key = Key {
        look: active() as *const crate::look::DataLook as usize,
        rect: s.rect,
        src: fingerprint(s.cover),
        frame: s.frame,
        veil: s.veil,
        bar: s.bar,
        op: s.op.to_bits(),
        night: t.night,
        dim: t.dim_pct,
        bg: (t.bg.r() as u32) << 16 | (t.bg.g() as u32) << 8 | t.bg.b() as u32,
    };
    let held = {
        let g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        g.iter().find(|(k, _)| *k == key).map(|(_, l)| l.clone())
    };
    let layer = held.unwrap_or_else(|| {
        let l = Arc::new(bake(t, s));
        let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() == KEPT {
            g.remove(0);
        }
        g.push((key, l.clone()));
        l
    });
    layer.draw(c);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every alpha and every pair of values, against the plain sum.
    #[test]
    fn a_blend_is_the_plain_sum_to_the_bit() {
        for a in 1..255u32 {
            for v in 0..=255u32 {
                for d in 0..=255u32 {
                    let m = (v * a + d * (255 - a) + 127) / 255;
                    // Its neighbour the other way round, so one channel spilling into the next shows.
                    let n = (d * a + v * (255 - a) + 127) / 255;
                    let (src, dst) = (v << 16 | d << 8 | v, d << 16 | v << 8 | d);
                    assert_eq!(
                        blend(a << 24 | src, dst),
                        m << 16 | n << 8 | m,
                        "{a} {v} {d}"
                    );
                }
            }
        }
    }

    /// A white sticker and a white frame by the bed: as dark as Night makes a cover.
    #[test]
    fn a_themes_pictures_are_dimmed_at_night() {
        let _turn = crate::text::scale_guard();
        let white = crate::look::files::Frame::plain(8, 8, 0xffff_ffff);
        let mut d = crate::look::builtins().remove(0);
        d.files.stickers[0] = Some(std::sync::Arc::new(white));
        d.files.sticker_at[0] = (100, 100);
        let spec = || Spec {
            rect: (0, 0, 0, 0),
            cover: None,
            frame: false,
            op: 1.0,
            veil: None,
            bar: 0,
        };
        let at = |t: &Theme| crate::look::with_active(&d, || bake(t, &spec()).px[0] & 255);
        assert_eq!(at(&Theme::day()), 255);
        assert_eq!(at(&Theme::night()), 255 * Theme::NIGHT_DIM_PCT / 100);
    }

    /// Big Art's shade: a white title a third of the way down it reads on a white cover (3:1, large
    /// letters), and the smaller artist line below at 4.5:1.
    #[test]
    fn a_title_on_a_white_cover_can_be_read() {
        let lum = |v: f32| match v / 255.0 {
            v if v <= 0.040_45 => v / 12.92,
            v => ((v + 0.055) / 1.055).powf(2.4),
        };
        let ratio = |row: i32| {
            let under = 255.0 * (1.0 - veil_at(row, 116) as f32 / 255.0);
            1.05 / (lum(under) + 0.05)
        };
        assert!(ratio(116 / 3) >= 3.0, "{}", ratio(116 / 3));
        assert!(ratio(66) >= 4.5, "{}", ratio(66));
        assert_eq!((veil_at(0, 116), veil_at(116, 116)), (0, 220));
    }
}
