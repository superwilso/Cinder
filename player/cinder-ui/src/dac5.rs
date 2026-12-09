//! v0.5's USB-DAC panel (`docs/PLAN_v0.5.md` feature map: USB-DAC), from the PlayIt board's
//! `usbdac` page: laid out as Now Playing, with the L and R level bars where the cover sits and
//! the format, the path and the running time under them. Drawn by [`crate::set5`] as
//! [`crate::set5::Kind::Panel`], in the theme's colours.

use crate::canvas::Canvas;
use crate::np5::Size;
use crate::text::{Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{draw_fit, fill_rect, sty};

/// What the panel shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel {
    pub on: bool,
    /// The large line: the stream's format, or Ready.
    pub title: String,
    /// Where the sound goes, or what this is for.
    pub sub: String,
    /// The running time and the drops.
    pub line: String,
}

const SIDE: i32 = 24;
const BAR_H: i32 = 16;

/// The block's height at this size.
pub fn height(size: Size) -> i32 {
    match size {
        Size::Big => 290,
        Size::Huge => 330,
    }
}

/// Draw the block in the band `(y, h)` on screen.
pub fn draw(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, band: (i32, i32), v: &Panel) {
    let (y, _) = band;
    let huge = size == Size::Huge;
    let w = crate::W as i32 - 2 * SIDE;
    // ponytail: v0.5 has no live sample source for UAC audio, so the bars always rest flat in the
    // line colour; levels (-60..0 dB) need a device test of a tap on the PCM.
    for (k, name) in ["L", "R"].into_iter().enumerate() {
        let by = y + 30 + k as i32 * 44;
        let st = sty(Family::Mono, Weight::Regular, 14.0, t.faint, 0.08);
        crate::text::draw(c, f, SIDE as f32, (by + BAR_H) as f32, name, &st);
        fill_rect(c, SIDE + 30, by, w - 30, BAR_H, t.line);
    }
    let (tp, sp, lp) = if huge {
        (50.0, 24.0, 20.0)
    } else {
        (44.0, 21.0, 18.0)
    };
    let base = y + if huge { 200 } else { 175 };
    let right = (crate::W as i32 - SIDE) as f32;
    let ink = if v.on { t.ink } else { t.dim };
    let st = sty(Family::Sans, Weight::ExtraBold, tp, ink, 0.0);
    draw_fit(c, f, SIDE as f32, base as f32, &v.title, &st, right);
    let st = sty(Family::Sans, Weight::Regular, sp, t.dim, 0.0);
    // The path wraps to a second line at Huge ("…to the headphone jack").
    let mut sub_y = base + (sp * 1.7) as i32;
    let lines = crate::track_info::wrap(f, &v.sub, &st, right - SIDE as f32);
    for (k, l) in lines.iter().take(2).enumerate() {
        if k > 0 {
            sub_y += (sp * 1.3) as i32;
        }
        draw_fit(c, f, SIDE as f32, sub_y as f32, l, &st, right);
    }
    let st = sty(Family::Mono, Weight::Regular, lp, t.faint, 0.04);
    let line_y = sub_y + (lp * 2.2) as i32;
    draw_fit(c, f, SIDE as f32, line_y as f32, &v.line, &st, right);
}
