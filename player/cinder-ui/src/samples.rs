//! Real pictures in place of the sample songs' gradients, for the themes site and its editor
//! (`cinder-host --site`, `cinder-wasm`). The player hands none over, so nothing here runs there.

use crate::art::{self, name_key, Image};
use embedded_graphics::pixelcolor::Rgb888;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

struct Held {
    covers: Vec<Image>,
    playing: usize,
}

static HELD: Mutex<Held> = Mutex::new(Held {
    covers: Vec::new(),
    playing: 0,
});
/// 0 while there are none. It goes up with every change, for the caches that go by a cover's name.
static REV: AtomicU64 = AtomicU64::new(0);

fn change(f: impl FnOnce(&mut Held)) {
    let mut h = HELD.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut h);
    let next = match h.covers.is_empty() {
        true => 0,
        false => REV.load(Ordering::Relaxed) + 1,
    };
    REV.store(next, Ordering::Relaxed);
    drop(h);
    art::forget();
}

/// The covers, in order; only whole squares are kept.
pub fn set(covers: Vec<Image>) {
    let whole = |i: &Image| i.w > 0 && i.w == i.h && i.rgb.len() == i.w * i.h * 3;
    change(|h| h.covers = covers.into_iter().filter(whole).collect());
}

/// One more, after those there are.
pub fn add(cover: Image) {
    let mut all = std::mem::take(&mut HELD.lock().unwrap_or_else(|e| e.into_inner()).covers);
    all.push(cover);
    set(all);
}

/// Which one the playing song has, round and round.
pub fn play(n: usize) {
    if rev() != 0 && HELD.lock().unwrap_or_else(|e| e.into_inner()).playing != n {
        change(|h| h.playing = n);
    }
}

pub(crate) fn rev() -> u64 {
    REV.load(Ordering::Relaxed)
}

/// `f` of the picture for the gradient `name`; none for a song without a cover.
fn with<R>(name: &str, f: impl FnOnce(&Image) -> R) -> Option<R> {
    if rev() == 0 || name == "static" {
        return None;
    }
    let h = HELD.lock().unwrap_or_else(|e| e.into_inner());
    let n = h.covers.len().max(1);
    let i = match name {
        "kind" | "" => h.playing,
        _ => h.playing + 1 + name_key(name) as usize % (n - 1).max(1),
    };
    h.covers.get(i % n).map(f)
}

/// The picture for `name`, the middle of it cut to `w` x `h`.
pub(crate) fn cut(name: &str, w: usize, h: usize) -> Option<Image> {
    let side = w.max(h).max(1);
    let img = with(name, |i| match i.w == side {
        true => i.clone(),
        false => i.scaled_to(side, side),
    })?;
    if (w, h) == (side, side) {
        return Some(img);
    }
    let (sx, sy) = ((side - w) / 2, (side - h) / 2);
    let rows = (sy..sy + h).map(|y| (y * side + sx) * 3);
    let rgb = rows.flat_map(|at| img.rgb[at..at + w * 3].iter().copied());
    Some(Image {
        w,
        h,
        rgb: rgb.collect(),
    })
}

/// The colour a cover tint takes from the playing song's.
pub(crate) fn tint() -> Option<Rgb888> {
    with("kind", Image::tint).flatten()
}
