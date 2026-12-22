//! `cover.filter`: the cover on Now Playing and the lock, printed in greys, in the page's two colours, or in dots.
//! Now Playing works it out once a cover, when its layer (`paint`) is built, never each frame.

use crate::canvas::Canvas;
use crate::look::FilterV;
use crate::slots::Rect;
use crate::theme::Theme;
use embedded_graphics::pixelcolor::{Rgb888, RgbColor};

/// How bright a pixel is, 0 to 255.
fn light(v: u32) -> u32 {
    (((v >> 16) & 255) * 77 + ((v >> 8) & 255) * 150 + (v & 255) * 29) >> 8
}

fn mix(a: Rgb888, b: Rgb888, l: u32) -> u32 {
    let m = |a: u8, b: u8| (a as u32 * (255 - l) + b as u32 * l) / 255;
    (m(a.r(), b.r()) << 16) | (m(a.g(), b.g()) << 8) | m(a.b(), b.b())
}

/// The dots' spacing.
const DOT: i32 = 8;

/// The cover at `rect`, just drawn, printed as `f` says.
pub(crate) fn apply(c: &mut Canvas, t: &Theme, f: FilterV, rect: Rect) {
    let (x0, y0, w, h) = rect;
    // The darker of the page and its ink prints the shadows, whichever it is.
    let tone = |c: Rgb888| light((c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32);
    let (dark, pale) = if tone(t.bg) < tone(t.ink) {
        (t.bg, t.acc)
    } else {
        (t.acc, t.bg)
    };
    let each = |c: &mut Canvas, to: &dyn Fn(u32) -> u32| {
        for y in 0..h {
            if let Some((_, row)) = c.row_run(y0 + y, x0, w as usize) {
                row.iter_mut().for_each(|p| *p = to(light(*p)));
            }
        }
    };
    match f {
        FilterV::None => {}
        FilterV::Mono => each(c, &|l| (l << 16) | (l << 8) | l),
        FilterV::Duotone => each(c, &|l| mix(dark, pale, l)),
        FilterV::Halftone => {
            // A dot a square, as large as its square is light.
            let (dark, pale) = (mix(dark, dark, 0), mix(pale, pale, 0));
            for by in (0..h).step_by(DOT as usize) {
                let mid: Vec<u32> = match c.row_run(y0 + (by + DOT / 2).min(h - 1), x0, w as usize)
                {
                    Some((_, row)) => row.iter().skip(DOT as usize / 2).step_by(DOT as usize),
                    None => continue,
                }
                .map(|p| light(*p))
                .collect();
                for y in by..(by + DOT).min(h) {
                    let Some((_, row)) = c.row_run(y0 + y, x0, w as usize) else {
                        continue;
                    };
                    let fy = (y - by) as f32 + 0.5 - DOT as f32 / 2.0;
                    for (x, p) in row.iter_mut().enumerate() {
                        let fx = (x as i32 % DOT) as f32 + 0.5 - DOT as f32 / 2.0;
                        let l = mid.get(x / DOT as usize).copied().unwrap_or(0) as f32 / 255.0;
                        let r = l.sqrt() * DOT as f32 * 0.68;
                        *p = if fx * fx + fy * fy <= r * r {
                            pale
                        } else {
                            dark
                        };
                    }
                }
            }
        }
    }
}
