//! v0.5's FM radio readout and dial (`docs/PLAN_v0.5.md` feature map: FM), from the PlayIt
//! board's `fm` page: the big frequency with STEREO / MONO / OFF, BT out and On at the top, the
//! signal in segments, and the dial from 88 to 108 with the stations marked. Drawn by
//! [`crate::set5`] as [`crate::set5::Kind::Tuner`], in the theme's colours.

use crate::canvas::{Canvas, W};
use crate::fm::{MAX_KHZ, MIN_KHZ, SIGNAL_FLOOR, SIGNAL_FULL, STEP_KHZ};
use crate::i18n::text as tr;
use crate::lib5::SIDE;
use crate::np5::Size;
use crate::parts5::{chip, Chip};
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center_in, fill_rect, sty};

/// What the readout shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tuner {
    pub khz: u32,
    pub on: bool,
    pub bt_out: bool,
    pub stereo: bool,
    /// The chip's RSSI; negative = no meter.
    pub signal: i32,
    /// The saved stations, in kHz.
    pub stations: Vec<u32>,
}

/// Where a tap in the readout landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunerHit {
    /// The dial: the frequency under the finger.
    Dial(u32),
    BtOut,
    Power,
}

const SEGS: i32 = 20;
const BTN_W: i32 = 84;
const BT_W: i32 = 124;
const GAP: i32 = 8;

/// Where things sit, from the block's top.
struct Geo {
    btn_h: i32,
    font: f32,
    freq: i32,
    status: i32,
    meter: i32,
    /// The dial's line, and the needle's top.
    line: i32,
    h: i32,
}

fn geo(size: Size) -> Geo {
    let (btn_h, font) = match size {
        Size::Big => (44, 124.0),
        Size::Huge => (52, 124.0),
    };
    let freq = 8 + btn_h + 8 + (font * 0.72) as i32;
    let status = freq + 28;
    let meter = status + 16;
    let line = meter + 44;
    Geo {
        btn_h,
        font,
        freq,
        status,
        meter,
        line,
        h: line + 52,
    }
}

/// The block's height at this size.
pub fn height(size: Size) -> i32 {
    geo(size).h
}

fn dial_w() -> i32 {
    W as i32 - 2 * SIDE
}

fn dial_x(khz: u32) -> i32 {
    let f = (khz as i32).clamp(MIN_KHZ, MAX_KHZ) - MIN_KHZ;
    SIDE + f * dial_w() / (MAX_KHZ - MIN_KHZ)
}

/// The frequency under `x`, on the 0.1 MHz raster (a drag along the dial).
pub fn dial_khz(x: i32) -> u32 {
    let raw = MIN_KHZ + (x - SIDE).clamp(0, dial_w()) * (MAX_KHZ - MIN_KHZ) / dial_w();
    ((raw + STEP_KHZ / 2) / STEP_KHZ * STEP_KHZ).clamp(MIN_KHZ, MAX_KHZ) as u32
}

/// The two buttons' boxes (x, w), On at the right edge.
fn buttons() -> [(i32, i32); 2] {
    let on_x = W as i32 - SIDE - BTN_W;
    [(on_x - GAP - BT_W, BT_W), (on_x, BTN_W)]
}

fn mono(size: f32, col: embedded_graphics::pixelcolor::Rgb888) -> text::TextStyle {
    sty(Family::Mono, Weight::Regular, size, col, 0.1)
}

/// How many of the 20 segments are lit; none with no meter.
fn lit(signal: i32) -> i32 {
    if signal < 0 {
        return 0;
    }
    (signal.min(SIGNAL_FULL) * SEGS + SIGNAL_FULL / 2) / SIGNAL_FULL
}

/// Draw the block in the band `(y, h)` on screen.
pub fn draw(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, (y, _): (i32, i32), v: &Tuner) {
    let g = geo(size);
    let [bt, on] = buttons();
    let states = [
        (bt, tr("BT out"), v.bt_out),
        (on, if v.on { tr("On") } else { tr("Off") }, v.on),
    ];
    for ((x, w), word, lit_up) in states {
        let s = if lit_up { Chip::On } else { Chip::Off };
        let ink = chip(c, t, x, y + 8, w, g.btn_h, s);
        let st = sty(Family::Sans, Weight::SemiBold, 21.0, ink, 0.0);
        let base = (y + 8 + g.btn_h / 2) as f32 + st.size * 0.35;
        center_in(c, f, (x, w), base, word, &st);
    }

    let col = if v.on { t.ink } else { t.faint };
    let big = sty(Family::Sans, Weight::Light, g.font, col, -0.02);
    let mhz = format!("{}.{}", v.khz / 1000, v.khz % 1000 / 100);
    let unit = sty(Family::Sans, Weight::Regular, 26.0, t.dim, 0.0);
    let (w, uw) = (text::measure(f, &mhz, &big), text::measure(f, "MHz", &unit));
    let x = ((W as f32 - w - 10.0 - uw) / 2.0).max(SIDE as f32);
    let end = text::draw(c, f, x, (y + g.freq) as f32, &mhz, &big);
    text::draw(c, f, end + 10.0, (y + g.freq) as f32, "MHz", &unit);
    let word = match (v.on, v.stereo) {
        (false, _) => tr("OFF"),
        (_, true) => tr("STEREO"),
        _ => tr("MONO"),
    };
    let sc = if v.on { t.dim } else { t.faint };
    text::draw(
        c,
        f,
        SIDE as f32,
        (y + g.status) as f32,
        word,
        &mono(16.0, sc),
    );

    // The meter: segments across the width, lit ones from the left.
    let n = if v.on { lit(v.signal) } else { 0 };
    let seg_w = (dial_w() - 4 * (SEGS - 1)) / SEGS;
    let on_col = if v.signal > SIGNAL_FLOOR {
        t.acc
    } else {
        t.dim
    };
    for k in 0..SEGS {
        let col = if k < n { on_col } else { t.line };
        fill_rect(c, SIDE + k * (seg_w + 4), y + g.meter, seg_w, 12, col);
    }

    // The dial: a tick a megahertz, a number every second one, the stations marked above.
    let line = y + g.line;
    fill_rect(c, SIDE, line, dial_w(), 2, t.line);
    for mhz in 88..=108 {
        let x = dial_x(mhz as u32 * 1000);
        let major = mhz % 2 == 0;
        let len = if major { 20 } else { 10 };
        fill_rect(
            c,
            x - 1,
            line + 2,
            2,
            len,
            if major { t.dim } else { t.faint },
        );
        if major {
            let st = mono(14.0, t.dim);
            let n = mhz.to_string();
            // Not through `center`, which keeps clear of the panel's edge: 108 ends at the margin.
            let w = text::measure(f, &n, &st);
            text::draw(c, f, x as f32 - w / 2.0, (line + 46) as f32, &n, &st);
        }
    }
    for &s in &v.stations {
        fill_rect(c, dial_x(s) - 2, line - 14, 4, 10, t.dim);
    }
    if v.on {
        let x = dial_x(v.khz);
        fill_rect(c, x - 1, line - 22, 3, 52, t.acc);
        crate::widgets::disc(c, x, line - 22, 12, t.acc);
    }
}

/// The part at `(x, dy)`, `dy` px down the block.
pub fn hit(size: Size, _v: &Tuner, x: i32, dy: i32) -> Option<TunerHit> {
    let g = geo(size);
    if dy < g.meter {
        if dy < 8 + g.btn_h + 4 {
            let [bt, on] = buttons();
            let at = |(bx, w): (i32, i32)| (bx - 4..bx + w + 4).contains(&x);
            return if at(bt) {
                Some(TunerHit::BtOut)
            } else if at(on) {
                Some(TunerHit::Power)
            } else {
                None
            };
        }
        return None;
    }
    // Under the signal: the whole dial band is a target, not the line only.
    (dy >= g.line - 34).then(|| TunerHit::Dial(dial_khz(x)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dial_rounds_to_a_tenth_and_stays_in_the_band() {
        assert_eq!(dial_khz(0), MIN_KHZ as u32);
        assert_eq!(dial_khz(479), MAX_KHZ as u32);
        let k = dial_khz(dial_x(97_300));
        assert!((97_200..=97_400).contains(&k) && k.is_multiple_of(100));
    }

    #[test]
    fn the_meter_reads_the_floor_to_full() {
        assert_eq!(lit(-1), 0);
        assert_eq!(lit(SIGNAL_FULL + 9), SEGS);
    }
}
