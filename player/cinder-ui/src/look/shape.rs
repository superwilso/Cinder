//! The shapes `shape.cover` cuts a cover to. Every one is a single run of pixels a row, so a shape is
//! where that run starts and ends at a height; its edge is smoothed over four heights a row.

use super::ShapeV;

/// The smallest side a cover is cut to a shape at; under it, it keeps its corners.
pub(crate) const LEAST: i32 = 160;

/// One row of a `w` × `h` cover: how much of each of its pixels the shape covers.
pub(crate) struct Row([(f32, f32); 4]);

impl Row {
    pub(crate) fn new(s: ShapeV, dy: i32, w: i32, h: i32) -> Row {
        Row([0.125, 0.375, 0.625, 0.875].map(|part| span(s, dy as f32 + part, w as f32, h as f32)))
    }

    /// 0 (outside) to 1.
    pub(crate) fn at(&self, dx: i32) -> f32 {
        let (l, r) = (dx as f32, dx as f32 + 1.0);
        let part = |&(a, b): &(f32, f32)| (r.min(b) - l.max(a)).max(0.0);
        self.0.iter().map(part).sum::<f32>() / 4.0
    }
}

/// Where the shape starts and ends at height `y`.
fn span(s: ShapeV, y: f32, w: f32, h: f32) -> (f32, f32) {
    let mid = |half: f32| (w / 2.0 - half, w / 2.0 + half);
    let round = |r: f32, d: f32| (r * r - d * d).max(0.0).sqrt();
    match s {
        ShapeV::Corners => (0.0, w),
        ShapeV::Circle => mid(round(w.min(h) / 2.0, y - h / 2.0)),
        ShapeV::Arch => {
            // Half a circle on top, square feet. A cover less than half as tall as it is wide gets
            // a lower arch.
            let r = (w / 2.0).min(h);
            mid(if y < r {
                round(r, r - y) * w / 2.0 / r
            } else {
                w / 2.0
            })
        }
        ShapeV::Hexagon => mid(w / 2.0 * (y.min(h - y) / (h / 4.0)).min(1.0)),
        ShapeV::Ticket => {
            // A bite out of each side, where the stub tears off.
            let cut = round(h * 0.07, y - h * 0.72);
            (cut, w - cut)
        }
        ShapeV::Slant => {
            let lean = w * 0.16;
            (lean * (1.0 - y / h), w - lean * y / h)
        }
        ShapeV::Diamond => mid(w / 2.0 * y.min(h - y) / (h / 2.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_keeps_its_middle_and_loses_something() {
        for &s in &ShapeV::ALL[1..] {
            for (w, h) in [(480, 480), (222, 160), (300, 420)] {
                assert_eq!(Row::new(s, h / 2, w, h).at(w / 2), 1.0, "{s:?} {w}x{h}");
                let mut kept = 0.0;
                for y in 0..h {
                    let row = Row::new(s, y, w, h);
                    kept += (0..w).map(|x| row.at(x)).sum::<f32>();
                }
                let share = kept / (w * h) as f32;
                assert!((0.45..0.995).contains(&share), "{s:?} {w}x{h}: {share}");
            }
        }
    }
}
