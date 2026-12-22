//! `page.pattern`: a faint pattern on the page's ground, mixed into it so small text on it stays
//! readable. It stands still on the panel, so a page cleared in bands (a list
//! that scrolls) joins up.

use super::PatternV;
use crate::canvas::{Canvas, H, W};
use crate::theme::Theme;
use embedded_graphics::pixelcolor::RgbColor;

const STARS: u32 = 90;

/// `p` on rows `y..y + h`, just cleared.
pub(super) fn draw(c: &mut Canvas, t: &Theme, p: PatternV, y: i32, h: i32) {
    // A star is a point, and the lines' colour alone would lose it on a dark page.
    let ink = if p == PatternV::Stars {
        t.faint
    } else {
        t.line
    };
    let line = [ink.r(), ink.g(), ink.b()].map(u32::from);
    // How much of the line's colour goes in, of 256: a square is wide and hides more than a rule.
    let part = match p {
        PatternV::None => return,
        PatternV::Checks => 40,
        PatternV::Grid | PatternV::Lines => 110,
        PatternV::Dots | PatternV::Stars => 220,
    };
    let stars = if p == PatternV::Stars {
        sky()
    } else {
        Vec::new()
    };
    for y in y.max(0)..(y + h).min(H as i32) {
        let mut runs = |from: i32, step: usize, len: i32| {
            for x in (from..W as i32).step_by(step) {
                blend(c, x, y, len, line, part);
            }
        };
        match p {
            PatternV::Dots if (y + 11) % 20 < 2 => runs(9, 20, 2),
            PatternV::Grid if y % 32 == 0 => runs(0, W, W as i32),
            PatternV::Grid => runs(0, 32, 1),
            PatternV::Lines if y % 24 == 0 => runs(0, W, W as i32),
            PatternV::Checks => runs(y / 40 % 2 * 40, 80, 40),
            PatternV::Stars => (stars.iter())
                .filter(|(_, sy, size)| (*sy..sy + size).contains(&y))
                .for_each(|&(x, _, size)| blend(c, x, y, size, line, part)),
            _ => {}
        }
    }
}

/// `len` pixels from `x`, `part` of 256 of the way to `line`. The ground is one colour along a row, so
/// the first pixel's stands for the run's.
fn blend(c: &mut Canvas, x: i32, y: i32, len: i32, line: [u32; 3], part: u32) {
    if let Some((_, px)) = c.row_run(y, x, len.min(W as i32 - x).max(0) as usize) {
        let at = |i: usize| (px[0] >> (16 - 8 * i)) & 255;
        let [r, g, b] = [0, 1, 2].map(|i| (at(i) * (256 - part) + line[i] * part) >> 8);
        px.fill((r << 16) | (g << 8) | b);
    }
}

/// Where the stars are and how large, the same every time: a small generator with a fixed seed.
fn sky() -> Vec<(i32, i32, i32)> {
    let mut n = 7u32;
    let mut next = |most: u32| {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((n >> 8) % most) as i32
    };
    (0..STARS)
        .map(|_| (next(W as u32), next(H as u32), 1 + next(3)))
        .collect()
}
