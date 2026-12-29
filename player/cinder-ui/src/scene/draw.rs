//! A [`Scene`]'s pictures, prepared once and then copied: scaled, dimmed and turned into the panel's
//! way when the look, the size or night changes, so a frame is copies (`np5::paint::Layer`) and, for a
//! turning picture, one nearest-pixel pass. Still pictures that follow each other are one layer.

use super::letters::sample;
use super::sheets::pixels;
use super::*;
use crate::art::{self, Image};
use crate::canvas::Canvas;
use crate::look::{active, DataLook};
use crate::now_playing::NowPlaying;
use crate::np5::paint::{self, over, Layer};
use crate::theme::Theme;
use embedded_graphics::pixelcolor::RgbColor;
use std::sync::{Arc, Mutex};

/// One step of drawing the pictures, in number order. `usize` is the picture's number.
enum Item {
    Still(Layer, Option<usize>),
    /// Straight-alpha pixels, the panel's way up.
    Turn(usize, Vec<u32>, Rect),
    Frames(usize, Vec<Layer>),
    Disc(usize),
    Cover(usize),
}

#[derive(Default)]
pub(super) struct Built {
    items: Vec<Item>,
    /// A button's faces: plain, down, on, on-down.
    pub buttons: Vec<[Option<Layer>; 4]>,
    pub sliders: Vec<Pieces>,
}

#[derive(Default)]
pub(super) struct Pieces {
    /// One for each level.
    pub back: Vec<Layer>,
    /// The thumb and the held thumb, at 0,0, and the thumb's size on the page.
    pub thumb: Option<Layer>,
    pub down: Option<Layer>,
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    look: usize,
    col: usize,
    night: bool,
    dim: u32,
    inks: [u32; 3],
}

fn key(t: &Theme, col: usize) -> Key {
    let rgb = |c: embedded_graphics::pixelcolor::Rgb888| {
        (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32
    };
    Key {
        look: active() as *const DataLook as usize,
        col,
        night: t.night,
        dim: t.dim_pct,
        inks: [rgb(t.acc), rgb(t.ink), rgb(t.panel)],
    }
}

type Kept<K, V> = Mutex<Vec<(K, Arc<V>)>>;
static BUILT: Kept<Key, Built> = Mutex::new(Vec::new());
static COVERS: Kept<(Key, usize, u64), Layer> = Mutex::new(Vec::new());

fn kept<K: PartialEq, V>(
    cache: &Kept<K, V>,
    most: usize,
    key: K,
    make: impl FnOnce() -> V,
) -> Arc<V> {
    let held = {
        let g = cache.lock().unwrap_or_else(|e| e.into_inner());
        g.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())
    };
    held.unwrap_or_else(|| {
        let v = Arc::new(make());
        let mut g = cache.lock().unwrap_or_else(|e| e.into_inner());
        while g.len() >= most {
            g.remove(0);
        }
        g.push((key, v.clone()));
        v
    })
}

/// How bright a theme's pictures are, per cent: as covers are, which at night also lose what Night's
/// full cover does.
pub(crate) fn dim(t: &Theme) -> u32 {
    let night = if t.night { Theme::NIGHT_DIM_PCT } else { 100 };
    t.dim_pct.min(100) * night / 100
}

/// Drop what was prepared: a new look never uses it again.
pub fn forget() {
    BUILT.lock().unwrap_or_else(|e| e.into_inner()).clear();
    COVERS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    super::live::forget();
}

pub(super) fn built(t: &Theme, col: usize) -> Arc<Built> {
    // Two: day and night, or the two sizes, change places without building again.
    kept(&BUILT, 2, key(t, col), || build(t, col))
}

/// Straight alpha, `0xAARRGGBB`, `w` × `h` on the page.
pub(crate) struct Buf {
    w: i32,
    h: i32,
    pub(crate) px: Vec<u32>,
}

impl Buf {
    pub(crate) fn new(w: i32, h: i32) -> Buf {
        Buf {
            w,
            h,
            px: vec![0; (w.max(0) * h.max(0)) as usize],
        }
    }

    /// `argb` over what is at (`x`, `y`), dimmed to `dim` per cent.
    fn over(&mut self, x: i32, y: i32, argb: u32, dim: u32) {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) {
            over(&mut self.px[(y * self.w + x) as usize], argb, dim);
        }
    }

    /// A piece of a sheet over the box `(x, y, w, h)` of this, cut round with `circle`.
    pub(crate) fn piece(
        &mut self,
        s: &crate::look::import::Sheet,
        cut: Rect,
        (x, y, w, h): Rect,
        (sharp, circle, dim): (bool, bool, u32),
    ) {
        sample(s, cut, (w, h), sharp, |i, j, a, rgb| {
            if a == 0 {
                return;
            }
            let [r, g, b] = rgb.map(|c| ((c + a / 2) / a).min(255));
            let a = match circle {
                true => (a as f32 * round_at(i, j, w, h)) as u32,
                false => a,
            };
            self.over(x + i, y + j, a << 24 | r << 16 | g << 8 | b, dim);
        });
    }

    /// The panel's way up: turned, the page's top goes to the panel's right.
    fn upright(self, turned: bool) -> Buf {
        if !turned {
            return self;
        }
        let mut out = Buf::new(self.h, self.w);
        for y in 0..self.h {
            for x in 0..self.w {
                out.px[(x * out.w + (self.h - 1 - y)) as usize] =
                    self.px[(y * self.w + x) as usize];
            }
        }
        out
    }

    /// As a layer for the page box `rect`.
    fn layer(self, turned: bool, rect: Rect) -> Layer {
        let (x, y, ..) = phys(turned, rect);
        let b = self.upright(turned);
        Layer::from_argb(x, y, b.w as usize, &b.px)
    }
}

/// How much of pixel (`i`, `j`) of a `w` × `h` box lies in the circle it holds.
pub(super) fn round_at(i: i32, j: i32, w: i32, h: i32) -> f32 {
    let (dx, dy) = (
        i as f32 + 0.5 - w as f32 / 2.0,
        j as f32 + 0.5 - h as f32 / 2.0,
    );
    (w.min(h) as f32 / 2.0 + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0)
}

/// A picture that is a sheet's piece or a disc, onto `buf` at `rect` (page places less `from`).
fn paint_pic(buf: &mut Buf, t: &Theme, p: &Pic, frame: u32, from: (i32, i32)) {
    let (x, y, w, h) = p.rect;
    let rect = (x - from.0, y - from.1, w, h);
    let dim = dim(t);
    match &p.src {
        Src::Sheet(c) => {
            let look = crate::look::worn();
            let Some(s) = pixels(&look.sheets, &c.sheet) else {
                return;
            };
            let mut cut = c.at.unwrap_or((0, 0, s.w as i32, s.h as i32));
            if let Some(f) = p.frames {
                cut.0 += (frame % f.across) as i32 * cut.2;
                cut.1 += (frame / f.across) as i32 * cut.3;
            }
            buf.piece(s, cut, rect, (p.sharp, p.circle, dim));
        }
        Src::Disc(ink) => {
            let col = ink.on(t);
            let rgb = (col.r() as u32) << 16 | (col.g() as u32) << 8 | col.b() as u32;
            for j in 0..h {
                for i in 0..w {
                    let a = (round_at(i, j, w, h) * 255.0).round() as u32;
                    buf.over(rect.0 + i, rect.1 + j, a << 24 | rgb, 100);
                }
            }
        }
        Src::Cover => {}
    }
}

fn build(t: &Theme, col: usize) -> Built {
    let look = crate::look::worn();
    let turned = look.sizes.turned;
    let scene = &look.sizes.scene[col];
    let dim = dim(t);
    let mut items = Vec::new();
    // Still pictures waiting to be baked together, their box and their `when`.
    let mut run: (Vec<&Pic>, Rect, Option<usize>) = (Vec::new(), (0, 0, 0, 0), None);
    let flush = |run: &mut (Vec<&Pic>, Rect, Option<usize>), items: &mut Vec<Item>| {
        if run.0.is_empty() {
            return;
        }
        let (x, y, w, h) = run.1;
        let mut buf = Buf::new(w, h);
        for p in run.0.drain(..) {
            paint_pic(&mut buf, t, p, 0, (x, y));
        }
        items.push(Item::Still(buf.layer(turned, run.1), run.2));
    };
    for (i, p) in scene.pics.iter().enumerate() {
        let Some(p) = p else { continue };
        if !p.moves() && p.src != Src::Cover {
            if run.2 != p.when {
                flush(&mut run, &mut items);
            }
            run.1 = match run.0.is_empty() {
                true => p.rect,
                false => join(run.1, p.rect),
            };
            run.2 = p.when;
            run.0.push(p);
            continue;
        }
        flush(&mut run, &mut items);
        let (x, y, w, h) = p.rect;
        let one = |frame| {
            let mut buf = Buf::new(w, h);
            paint_pic(&mut buf, t, p, frame, (x, y));
            buf
        };
        items.push(match (&p.src, p.frames) {
            (Src::Cover, _) => Item::Cover(i),
            (Src::Disc(_), _) if p.size.is_some() => Item::Disc(i),
            (_, Some(f)) => {
                Item::Frames(i, (0..f.n).map(|n| one(n).layer(turned, p.rect)).collect())
            }
            _ => Item::Turn(i, one(0).upright(turned).px, phys(turned, p.rect)),
        });
    }
    flush(&mut run, &mut items);

    let sheet = |name: &str| pixels(&look.sheets, name);
    let face = |rect: Rect, s, cut: Rect, sharp| {
        let mut buf = Buf::new(rect.2, rect.3);
        buf.piece(s, cut, (0, 0, rect.2, rect.3), (sharp, false, dim));
        buf.layer(turned, rect)
    };
    let buttons = (scene.buttons.iter())
        .map(|b| {
            let mut out: [Option<Layer>; 4] = Default::default();
            let Some(b) = b else { return out };
            let Some(f) = &b.face else { return out };
            let Some(s) = sheet(&f.cut.sheet) else {
                return out;
            };
            let at = f.cut.at.unwrap_or((0, 0, s.w as i32, s.h as i32));
            out[0] = Some(face(b.rect, s, at, b.sharp));
            for (o, c) in out[1..].iter_mut().zip(f.other) {
                *o = c.map(|(x, y)| face(b.rect, s, (x, y, at.2, at.3), b.sharp));
            }
            out
        })
        .collect();
    let sliders = (scene.sliders.iter())
        .map(|sl| {
            let mut out = Pieces::default();
            let Some(sl) = sl else { return out };
            let Some(c) = &sl.cut else { return out };
            let Some(s) = sheet(&c.sheet) else { return out };
            let at = c.at.unwrap_or((0, 0, s.w as i32, s.h as i32));
            let (n, step) = sl.levels.unwrap_or((1, 0));
            out.back = (0..n as i32)
                .map(|k| face(sl.rect, s, (at.0, at.1 + k * step, at.2, at.3), sl.sharp))
                .collect();
            if let Some(th) = sl.thumb {
                let (w, h) = thumb_size(sl);
                let at_origin = |cut| {
                    let mut buf = Buf::new(w, h);
                    buf.piece(s, cut, (0, 0, w, h), (sl.sharp, false, dim));
                    let b = buf.upright(turned);
                    Layer::from_argb(0, 0, b.w as usize, &b.px)
                };
                out.thumb = Some(at_origin(th));
                out.down = sl.thumb_down.map(|(x, y)| at_origin((x, y, th.2, th.3)));
            }
            out
        })
        .collect();
    Built {
        items,
        buttons,
        sliders,
    }
}

/// A slider's thumb on the page: scaled as its background is, and no larger than the slider.
pub(super) fn thumb_size(s: &Slider) -> (i32, i32) {
    let (Some(t), Some(at)) = (s.thumb, s.cut.as_ref().and_then(|c| c.at)) else {
        return (0, 0);
    };
    let scaled = |v: i32, to: i32, from: i32| {
        ((v as i64 * to as i64 + from as i64 / 2) / from.max(1) as i64).clamp(1, to.max(1) as i64)
            as i32
    };
    (scaled(t.2, s.rect.2, at.2), scaled(t.3, s.rect.3, at.3))
}

/// Whether [`WHEN`]`[w]` holds.
fn holds(w: Option<usize>, np: &NowPlaying) -> bool {
    let stopped = np.title.is_empty() || (!np.playing && np.progress <= 0.0);
    match w.map(|w| WHEN[w]) {
        Some("playing") => np.playing,
        Some("paused") => !np.playing && !stopped,
        Some("stopped") => !np.playing && stopped,
        Some("shuffle") => np.shuffle,
        Some("repeat") => np.repeat > 0,
        Some("repeat-one") => np.repeat == 1,
        Some("liked") => np.liked,
        _ => true,
    }
}

/// The row of the panel from which the lowest picture covers everything to the foot: nothing under
/// it need be cleared. 800 when none does.
pub fn covers_from(t: &Theme, col: usize) -> i32 {
    if active().sizes.scene[col].is_empty() {
        return crate::canvas::H as i32;
    }
    match built(t, col).items.first() {
        Some(Item::Still(l, None)) => l.solid_from(),
        _ => crate::canvas::H as i32,
    }
}

/// Whether the theme's parts at `col` show the song's cover.
pub fn has_cover(col: usize) -> bool {
    let pics = &active().sizes.scene[col].pics;
    pics.iter().flatten().any(|p| p.src == Src::Cover)
}

/// The song's cover in `p`'s box, its middle kept when the box is not square.
fn cover(t: &Theme, p: &Pic, np: &NowPlaying, turned: bool) -> Layer {
    let (x, y, w, h) = p.rect;
    let side = w.max(h) as usize;
    let scaled: Image = match np.art_full {
        Some(img) if img.w > 0 && img.h > 0 => img.scaled_to(side, side),
        _ => art::gradient_image(t, side as i32, side as i32, np.art, 1.0),
    };
    let (sx, sy) = ((side - w as usize) / 2, (side - h as usize) / 2);
    let mut buf = Buf::new(w, h);
    for j in 0..h {
        for i in 0..w {
            let at = ((sy + j as usize) * scaled.w + sx + i as usize) * 3;
            let Some(&[r, g, b]) = scaled.rgb.get(at..at + 3) else {
                continue;
            };
            let a = match p.circle {
                true => (round_at(i, j, w, h) * 255.0).round() as u32,
                false => 255,
            };
            let argb = a << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32;
            buf.over(i, j, argb, dim(t));
        }
    }
    buf.layer(turned, (x, y, w, h))
}

/// Draw `src` (the box's own pixels) turned `angle` radians clockwise about its middle.
fn turn(c: &mut Canvas, src: &[u32], (x, y, w, h): Rect, angle: f32) {
    // 16.16 steps through the source, so a pixel costs two adds and a look.
    let (sin, cos) = angle.sin_cos();
    let (sin, cos) = ((sin * 65536.0) as i32, (cos * 65536.0) as i32);
    let (mx, my) = (w << 15, h << 15);
    for row in 0..h {
        let Some((skip, dst)) = c.row_run(y + row, x, w as usize) else {
            continue;
        };
        // Where this row's first pixel comes from: from the middle, at pixel centres.
        let (dx, dy) = (
            (skip as i64 * 2 + 1 - w as i64),
            (row as i64 * 2 + 1 - h as i64),
        );
        let mut u = mx + ((dx * cos as i64 + dy * sin as i64) / 2) as i32;
        let mut v = my + ((dy * cos as i64 - dx * sin as i64) / 2) as i32;
        for d in dst {
            let (sx, sy) = (u >> 16, v >> 16);
            u = u.wrapping_add(cos);
            v = v.wrapping_sub(sin);
            if (sx as u32) >= w as u32 || (sy as u32) >= h as u32 {
                continue;
            }
            let p = src[(sy * w + sx) as usize];
            match p >> 24 {
                0 => {}
                255 => *d = p & 0xff_ffff,
                a => {
                    let mix = |sh: u32| {
                        // ×257 >> 16 is ÷255 without the division.
                        ((((p >> sh) & 255) * a + ((*d >> sh) & 255) * (255 - a) + 128) * 257) >> 16
                    };
                    *d = mix(16) << 16 | mix(8) << 8 | mix(0);
                }
            }
        }
    }
}

/// The pictures, in number order, for the size column `col`.
pub fn render(c: &mut Canvas, t: &Theme, np: &NowPlaying, col: usize) {
    let look = active();
    let scene = &look.sizes.scene[col];
    if scene.pics.iter().all(Option::is_none) {
        return;
    }
    let turned = look.sizes.turned;
    let ms = super::live::clock();
    let built = built(t, col);
    for item in &built.items {
        let pic = |i: usize| scene.pics[i].as_ref().filter(|p| holds(p.when, np));
        match item {
            Item::Still(l, when) => {
                if holds(*when, np) {
                    l.draw(c);
                }
            }
            Item::Turn(i, src, rect) => {
                if let Some(p) = pic(*i) {
                    // From the clock each time, so it cannot drift.
                    let part = (ms % 60_000 * p.turn.unsigned_abs() as u64) % 60_000;
                    let angle = part as f32 / 60_000.0 * std::f32::consts::TAU;
                    turn(c, src, *rect, angle * p.turn.signum() as f32);
                }
            }
            Item::Frames(i, frames) => {
                if let Some(f) = pic(*i).and_then(|p| p.frames) {
                    let n = (ms / f.every.max(1) as u64) % frames.len().max(1) as u64;
                    if let Some(l) = frames.get(n as usize) {
                        l.draw(c);
                    }
                }
            }
            Item::Disc(i) => {
                let Some((p, (a, b))) = pic(*i).and_then(|p| Some((p, p.size?))) else {
                    continue;
                };
                let Src::Disc(ink) = p.src else { continue };
                let wide = a as f32 + (b - a) as f32 * np.progress.clamp(0.0, 1.0);
                let (x, y, w, h) = phys(turned, p.rect);
                let mid = (x as f32 + w as f32 / 2.0, y as f32 + h as f32 / 2.0);
                crate::smooth::disc(c, ink.on(t), mid, wide / 2.0);
            }
            Item::Cover(i) => {
                let Some(p) = pic(*i) else { continue };
                let src = match np.art_full {
                    Some(img) => paint::Cover::Image(img, img.w as i32),
                    None => paint::Cover::Name(np.art),
                };
                let k = (key(t, col), *i, paint::fingerprint(Some(src)));
                kept(&COVERS, 4, k, || cover(t, p, np, turned)).draw(c);
            }
        }
    }
}
