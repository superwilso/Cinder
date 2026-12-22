//! Smooth lines, rings, discs and shapes for v0.5's icons and controls: each pixel takes the share
//! of it the shape covers. embedded-graphics' own are all or nothing, which shows on a 30 px icon
//! (the design audit, 12-22). Upright and level lines land on whole pixels, so they stay sharp.

use crate::canvas::Canvas;
use embedded_graphics::pixelcolor::Rgb888;

/// A shape's coverage, 0..=255 a pixel, painted in one go: where two lines of it cross, a pixel is
/// covered once and not twice.
struct Mask {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    a: Vec<u8>,
}

impl Mask {
    /// Room for the points and `pad` px round them.
    fn new(pts: &[(f32, f32)], pad: f32) -> Mask {
        let (mut a, mut b) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for &(x, y) in pts {
            a = (a.0.min(x), a.1.min(y));
            b = (b.0.max(x), b.1.max(y));
        }
        let (x, y) = ((a.0 - pad).floor() as i32, (a.1 - pad).floor() as i32);
        let w = ((b.0 + pad).ceil() as i32 - x).max(0);
        let h = ((b.1 + pad).ceil() as i32 - y).max(0);
        let a = vec![0; (w * h) as usize];
        Mask { x, y, w, h, a }
    }

    /// Raise each pixel in the box (x0, y0)..(x1, y1) to `cover` of its middle, 0.0..=1.0.
    fn raise(&mut self, (x0, y0, x1, y1): (f32, f32, f32, f32), cover: impl Fn(f32, f32) -> f32) {
        let (x0, x1) = (x0.floor() as i32 - self.x, x1.ceil() as i32 - self.x);
        let (y0, y1) = (y0.floor() as i32 - self.y, y1.ceil() as i32 - self.y);
        for y in y0.max(0)..y1.min(self.h) {
            for x in x0.max(0)..x1.min(self.w) {
                let k = cover((self.x + x) as f32 + 0.5, (self.y + y) as f32 + 0.5);
                let a = &mut self.a[(y * self.w + x) as usize];
                *a = (*a).max((k.clamp(0.0, 1.0) * 255.0) as u8);
            }
        }
    }

    fn paint(&self, c: &mut Canvas, col: Rgb888) {
        for (i, &a) in self.a.iter().enumerate().filter(|(_, a)| **a > 0) {
            let i = i as i32;
            c.blend(self.x + i % self.w, self.y + i / self.w, col, a);
        }
    }
}

/// A line through `pts`, `w` px wide. Level and upright parts have square ends that make sharp
/// corners where they meet; the rest have round ones.
pub fn stroke(c: &mut Canvas, col: Rgb888, w: i32, pts: &[(f32, f32)]) {
    let half = w as f32 / 2.0;
    let mut m = Mask::new(pts, half + 1.0);
    for s in pts.windows(2) {
        let ((ax, ay), (bx, by)) = (s[0], s[1]);
        let (dx, dy) = (bx - ax, by - ay);
        let around = |k: f32| {
            (
                ax.min(bx) - k,
                ay.min(by) - k,
                ax.max(bx) + k,
                ay.max(by) + k,
            )
        };
        if dx.abs() < 0.01 || dy.abs() < 0.01 {
            // Whole pixels, and `w` of them across whatever the rounding does to the two sides.
            let (x0, y0, x1, y1) = around(half);
            let (x0, y0) = (x0.round(), y0.round());
            let x1 = if dx.abs() < 0.01 {
                x0 + w as f32
            } else {
                x1.round()
            };
            let y1 = if dy.abs() < 0.01 {
                y0 + w as f32
            } else {
                y1.round()
            };
            m.raise((x0, y0, x1, y1), |_, _| 1.0);
            continue;
        }
        let len2 = dx * dx + dy * dy;
        m.raise(around(half + 1.0), |x, y| {
            let t = (((x - ax) * dx + (y - ay) * dy) / len2).clamp(0.0, 1.0);
            let (ex, ey) = (x - ax - t * dx, y - ay - t * dy);
            half + 0.5 - (ex * ex + ey * ey).sqrt()
        });
    }
    m.paint(c, col);
}

/// A circle's line, `w` px wide, `r` px from (cx, cy).
pub fn ring(c: &mut Canvas, col: Rgb888, w: i32, (cx, cy): (f32, f32), r: f32) {
    let half = w as f32 / 2.0;
    let k = r + half + 1.0;
    let mut m = Mask::new(&[(cx, cy)], k);
    m.raise((cx - k, cy - k, cx + k, cy + k), |x, y| {
        half + 0.5 - ((x - cx).hypot(y - cy) - r).abs()
    });
    m.paint(c, col);
}

/// A filled circle. Row by row, its middle filled and only the rim blended: a big Play button is
/// drawn every frame.
pub fn disc(c: &mut Canvas, col: Rgb888, (cx, cy): (f32, f32), r: f32) {
    let (y0, y1) = ((cy - r - 0.5).floor() as i32, (cy + r + 0.5).ceil() as i32);
    for y in y0..y1 {
        let dy = y as f32 + 0.5 - cy;
        let reach = |r: f32| (r * r - dy * dy).max(0.0).sqrt();
        let (outer, inner) = (reach(r + 0.5), reach((r - 0.5).max(0.0)));
        let (x0, x1) = ((cx - outer).floor() as i32, (cx + outer).ceil() as i32);
        // Whole pixels from one inner edge to the other.
        let (i0, i1) = ((cx - inner).ceil() as i32, (cx + inner).floor() as i32);
        let full = if inner > 0.0 && i1 > i0 {
            (i0, i1)
        } else {
            (x1, x1)
        };
        crate::widgets::fill_rect(c, full.0, y, full.1 - full.0, 1, col);
        for x in (x0..full.0).chain(full.1..x1) {
            let k = r + 0.5 - (x as f32 + 0.5 - cx).hypot(dy);
            if k > 0.0 {
                c.blend(x, y, col, (k.min(1.0) * 255.0) as u8);
            }
        }
    }
}

/// The inside of an outline, by the even-odd rule: four lines a row, each covering its exact share
/// of the pixels at its ends.
pub fn fill(c: &mut Canvas, col: Rgb888, pts: &[(f32, f32)]) {
    const SUB: i32 = 4;
    let mut m = Mask::new(pts, 1.0);
    let mut row = vec![0.0f32; m.w as usize];
    let mut cuts: Vec<f32> = Vec::new();
    for y in 0..m.h {
        row.fill(0.0);
        for k in 0..SUB {
            let at = (m.y + y) as f32 + (k as f32 + 0.5) / SUB as f32;
            cuts.clear();
            for (i, &(ax, ay)) in pts.iter().enumerate() {
                let (bx, by) = pts[(i + 1) % pts.len()];
                if (ay <= at) != (by <= at) {
                    cuts.push(ax + (at - ay) / (by - ay) * (bx - ax) - m.x as f32);
                }
            }
            cuts.sort_by(f32::total_cmp);
            for span in cuts.as_chunks::<2>().0 {
                for x in span[0] as usize..(span[1].ceil() as usize).min(row.len()) {
                    let part = span[1].min(x as f32 + 1.0) - span[0].max(x as f32);
                    row[x] += part.max(0.0) / SUB as f32;
                }
            }
        }
        for (x, k) in row.iter().enumerate() {
            m.a[y as usize * m.w as usize + x] = (k.min(1.0) * 255.0) as u8;
        }
    }
    m.paint(c, col);
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_graphics::prelude::*;

    /// What `draw` leaves on a black panel, white on it.
    fn ink(draw: impl Fn(&mut Canvas)) -> Canvas {
        let mut c = Canvas::new();
        c.clear(Rgb888::BLACK).ok();
        draw(&mut c);
        c
    }

    fn at(c: &Canvas, x: i32, y: i32) -> u8 {
        c.buf[(y * crate::canvas::W as i32 + x) as usize] as u8
    }

    #[test]
    fn upright_lines_are_sharp_and_slanted_ones_are_not() {
        let c = ink(|c| stroke(c, Rgb888::WHITE, 2, &[(20.3, 10.0), (20.3, 30.0)]));
        let row: Vec<u8> = (17..25).map(|x| at(&c, x, 20)).collect();
        assert_eq!(row.iter().filter(|&&v| v == 255).count(), 2, "{row:?}");
        assert!(row.iter().all(|&v| v == 0 || v == 255), "{row:?}");
        let c = ink(|c| stroke(c, Rgb888::WHITE, 2, &[(10.0, 10.0), (30.0, 23.0)]));
        let part = (8..32)
            .flat_map(|x| (8..26).map(move |y| (x, y)))
            .filter(|&(x, y)| !matches!(at(&c, x, y), 0 | 255));
        assert!(part.count() > 20, "its edge is shared out");
    }

    #[test]
    fn filled_shapes_have_their_area_and_stay_inside() {
        let sum = |c: &Canvas| -> f32 {
            (0..80)
                .flat_map(|x| (0..80).map(move |y| (x, y)))
                .map(|(x, y)| at(c, x, y) as f32 / 255.0)
                .sum()
        };
        let c = ink(|c| disc(c, Rgb888::WHITE, (40.0, 40.0), 20.0));
        assert!((sum(&c) - 1256.6).abs() < 8.0);
        assert_eq!((at(&c, 40, 40), at(&c, 40, 18)), (255, 0));
        assert!((1..255).contains(&at(&c, 25, 26)), "its rim is shared out");
        let c = ink(|c| {
            fill(
                c,
                Rgb888::WHITE,
                &[(10.0, 10.0), (50.0, 30.0), (10.0, 50.0)],
            )
        });
        assert!((sum(&c) - 800.0).abs() < 8.0);
        assert_eq!((at(&c, 12, 30), at(&c, 52, 30)), (255, 0));
        // Off the panel's edge: nothing to draw, nothing to break.
        ink(|c| {
            disc(c, Rgb888::WHITE, (-3.0, 799.0), 20.0);
            stroke(c, Rgb888::WHITE, 3, &[(470.0, -9.0), (499.0, 12.0)]);
        });
    }
}
