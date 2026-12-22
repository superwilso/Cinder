//! v0.5's USB-DAC panel (`docs/PLAN_v0.5.md` feature map: USB-DAC; the canvas board `ChoiceUsbDac`,
//! B, owner 12-22): laid out as Now Playing, with the L and R level bars where the cover sits, then
//! the format with the running time at its right and where the sound goes. Under the page's switches
//! is the one round button. Drawn by [`crate::set5`] as [`crate::set5::Kind::Panel`] and
//! [`crate::set5::Kind::Round`], in the theme's colours.

use crate::canvas::{Canvas, W};
use crate::np5::Size;
use crate::parts5::{self, Sign};
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{draw_fit, fill_rect, right, shrink, sty};

/// What the panel shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel {
    pub on: bool,
    /// The stream's format, or Ready.
    pub title: String,
    /// Where the sound goes, or what this is for.
    pub sub: String,
    /// The running time; empty while it is off.
    pub time: String,
    /// What was lost on the way, where that is known.
    pub drops: String,
}

const SIDE: i32 = 24;
const BAR_H: i32 = 56;

/// The meters' height: at least and at most. The page's spare room goes to them.
pub const METERS: (i32, i32) = (220, 360);

/// The round button, and the air over and under it.
const ROUND: i32 = 92;
pub const ROUND_H: i32 = ROUND + 24;

/// The button's square target: x, y down its row, w.
pub fn round_at() -> (i32, i32, i32) {
    ((W as i32 - ROUND) / 2, 12, ROUND)
}

fn px(size: Size) -> (f32, f32, f32) {
    match size {
        Size::Big => (30.0, 21.0, 20.0),
        Size::Huge => (36.0, 25.0, 24.0),
    }
}

/// The words' height under the meters.
pub fn words_h(size: Size) -> i32 {
    match size {
        Size::Big => 82,
        Size::Huge => 96,
    }
}

/// Draw the panel at `y` on screen, its meters `h` tall.
pub fn draw(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, (y, h): (i32, i32), v: &Panel) {
    let w = W as i32 - 2 * SIDE;
    fill_rect(c, 0, y, W as i32, h, t.panel);
    // ponytail: v0.5 has no live sample source for UAC audio, so the bars always rest flat in the
    // line colour; levels (-60..0 dB) need a device test of a tap on the PCM.
    let gap = (h - 2 * BAR_H) / 3;
    let bars = [("L", y + gap), ("R", y + 2 * gap + BAR_H)];
    let small = sty(Family::Mono, Weight::Regular, 16.0, t.faint, 0.08);
    for (name, by) in bars {
        text::draw(c, f, SIDE as f32, (by + BAR_H / 2 + 6) as f32, name, &small);
        fill_rect(c, SIDE + 30, by, w - 30, BAR_H, t.line);
    }
    if !v.drops.is_empty() {
        let base = (y + h - 14) as f32;
        right(c, f, (SIDE + w) as f32, base, &v.drops, &small);
    }

    let (tp, sp, mp) = px(size);
    let edge = (SIDE + w) as f32;
    let base = (y + h) as f32 + tp * 1.25;
    let mono = sty(Family::Mono, Weight::Regular, mp, t.dim, 0.0);
    right(c, f, edge, base, &v.time, &mono);
    let end = match v.time.is_empty() {
        true => edge,
        false => edge - text::measure(f, &v.time, &mono) - 14.0,
    };
    let st = sty(Family::Sans, Weight::ExtraBold, tp, t.ink, 0.0);
    let st = shrink(f, &v.title, &st, end - SIDE as f32);
    draw_fit(c, f, SIDE as f32, base, &v.title, &st, end);
    let st = sty(Family::Sans, Weight::Regular, sp, t.dim, 0.0);
    let st = shrink(f, &v.sub, &st, w as f32);
    draw_fit(c, f, SIDE as f32, base + sp * 1.55, &v.sub, &st, edge);
}

/// The round button in the row at `y`: Play starts it, Stop ends it.
pub fn round(c: &mut Canvas, t: &Theme, y: i32, on: bool) {
    let (x, oy, d) = round_at();
    let sign = if on { Sign::Stop } else { Sign::Play };
    let mid = (y + oy + d / 2) as f32;
    parts5::play(c, t, x + d / 2, mid, d, d as f32 * 0.42, sign);
}
