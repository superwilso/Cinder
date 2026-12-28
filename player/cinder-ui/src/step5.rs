//! A value between − and + ([`crate::set5::Kind::Step`]), or two side by side: the clock's and the
//! alarm's hour and minute, the time zone, how many buttons the toolbar has (the canvas boards
//! `ChoiceClock` and `ChoiceToolbar`, owner 12-22: the − and + are square, not as tall as the row).

use crate::canvas::{Canvas, W};
use crate::lib5::SIDE;
use crate::np5::Size;
use crate::parts5::{self, Chip};
use crate::text::{Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center, center_in, sty};

/// One value, and whether − and + have anywhere to go from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub text: String,
    pub less: bool,
    pub more: bool,
}

impl Step {
    /// A value that goes round: − and + always work.
    pub fn round(text: String) -> Step {
        Step {
            text,
            less: true,
            more: true,
        }
    }
}

/// − and + are this wide, and [`height`] tall.
const END_W: i32 = 64;
const GAP: i32 = 8;

pub fn height(size: Size) -> i32 {
    match size {
        Size::Big => 64,
        Size::Huge => 72,
    }
}

/// The targets of `n` values from `oy` down the row, as (x, y, w): each value's − then its +.
pub fn opts(n: usize, oy: i32) -> Vec<(i32, i32, i32)> {
    let n = n.max(1) as i32;
    let w = (W as i32 - 2 * SIDE - GAP * (n - 1)) / n;
    (0..n)
        .map(|i| SIDE + i * (w + GAP))
        .flat_map(|x| [(x, oy, END_W), (x + w - END_W, oy, END_W)])
        .collect()
}

/// The values of a row whose top is at `y`, its targets as [`opts`] put them.
pub fn draw(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    y: i32,
    steps: &[Step],
    at: &[(i32, i32, i32)],
) {
    let h = height(size);
    // Two values are the page's figures; one stands under its label.
    let px = match (steps.len(), size) {
        (1, Size::Big) => 32.0,
        (1, Size::Huge) => 36.0,
        _ => 52.0,
    };
    for (s, ends) in steps.iter().zip(at.as_chunks::<2>().0) {
        let mid = y + ends[0].1 + h / 2;
        for (&(x, oy, w), sign, on) in [(&ends[0], "−", s.less), (&ends[1], "+", s.more)] {
            parts5::chip(c, t, x, y + oy, w, h, Chip::Off);
            let words = crate::look::skin::words(t, crate::look::skin::Part::Chip);
            let ink = if on { words.ink } else { words.faint };
            let st = sty(Family::Sans, Weight::SemiBold, 32.0, ink, 0.0);
            center(c, f, (x + w / 2) as f32, mid as f32 + 11.0, sign, &st);
        }
        let from = ends[0].0 + END_W;
        let st = sty(Family::Mono, Weight::Regular, px, t.ink, 0.0);
        let base = (mid as f32 + px * 0.35).round();
        center_in(c, f, (from, ends[1].0 - from), base, &s.text, &st);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_values_share_the_width_and_never_touch() {
        let o = opts(2, 8);
        assert_eq!(o.len(), 4);
        assert_eq!(o[0].0, SIDE);
        assert_eq!(o[3].0 + o[3].2, W as i32 - SIDE);
        assert_eq!(o[2].0 - (o[1].0 + o[1].2), GAP);
        assert_eq!(opts(1, 0)[1].0, W as i32 - SIDE - END_W);
    }
}
