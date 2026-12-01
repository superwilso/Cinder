//! v0.5's settings screens (`docs/PLAN_v0.5.md` P4): one list of rows, drawn the same on every
//! page, from the playable board. The app says what the rows are; nothing here knows a setting.
//!
//! A choice shows every option, so one tap sets it and nothing cycles. [`lay`] places the rows
//! once; [`render`] and [`hit`] read it.

use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::lib5::{self, LibHit, Playing, Thumbs, SIDE};
use crate::np5::Size;
use crate::text::{self, Family, FontSet, TextStyle, Weight};
use crate::theme::Theme;
use crate::widgets::{center, disc, fill_rect, right, stroke_rect, sty};
use embedded_graphics::pixelcolor::Rgb888;

const BACK_W: i32 = 64;
const CHIP_H: i32 = 56;
/// A step or a swatch.
const STEP_H: i32 = 56;
const PAD: i32 = 16;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A heading over the rows that follow.
    Sec,
    /// Opens a page or a sheet; its value, if it has one, before the chevron.
    Nav(String),
    Toggle(bool),
    /// One of these words.
    Pick(Vec<String>, usize),
    /// A level, 1..=n.
    Steps(usize, usize),
    /// One of these colours.
    Colours(Vec<Rgb888>, usize),
    /// From lowest to highest, where it is now, and that in words.
    Slider(i32, i32, i32, String),
    /// Does something at once; `true` = it was tapped and asks.
    Act(bool),
    /// Only says something.
    Info(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub sub: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetHit {
    Back,
    Row(usize),
    /// Option, level or colour `k` of row `i`.
    Opt(usize, usize),
    Return,
    PlayPause,
}

struct Style {
    label: f32,
    sub: f32,
    min: i32,
}

fn style(size: Size) -> Style {
    match size {
        Size::Big => Style {
            label: 24.0,
            sub: 18.0,
            min: 80,
        },
        Size::Huge => Style {
            label: 28.0,
            sub: 21.0,
            min: 96,
        },
    }
}

fn label_st(t: &Theme, s: &Style, ink: Rgb888) -> TextStyle {
    let _ = t;
    sty(Family::Sans, Weight::SemiBold, s.label, ink, 0.0)
}

fn sub_st(t: &Theme, s: &Style) -> TextStyle {
    sty(Family::Sans, Weight::Regular, s.sub, t.dim, 0.0)
}

fn chip_st(t: &Theme, s: &Style, on: bool) -> TextStyle {
    let ink = if on { t.acc_ink } else { t.ink };
    sty(Family::Sans, Weight::SemiBold, s.sub + 1.0, ink, 0.0)
}

/// Where a row is, its wrapped lines, and its options' boxes (x, y from the row's top, w).
struct Laid1 {
    y: i32,
    h: i32,
    label: Vec<String>,
    sub: Vec<String>,
    opts: Vec<(i32, i32, i32)>,
}

pub struct Laid {
    rows: Vec<Laid1>,
    pub h: i32,
}

impl Laid {
    pub fn max_scroll(&self, size: Size) -> i32 {
        (self.h - (lib5::ret_top(size) - top(size))).max(0)
    }
}

pub fn top(size: Size) -> i32 {
    let g = lib5::geo(size);
    g.top + g.head_h
}

/// The room a row's right end keeps for its switch, chevron or value.
fn trail_w(f: &FontSet, t: &Theme, s: &Style, k: &Kind) -> f32 {
    match k {
        Kind::Toggle(_) => crate::kit::SWITCH_W as f32 + 20.0,
        Kind::Nav(v) if v.is_empty() => 36.0,
        Kind::Nav(v) => text::measure(f, v, &value_st(t, s)) + 52.0,
        Kind::Slider(_, _, _, v) => text::measure(f, v, &value_st(t, s)) + 20.0,
        Kind::Info(v) => {
            let w = text::measure(f, v, &sub_st(t, s)) + 20.0;
            // A long fact goes under its name instead.
            if w > 230.0 {
                0.0
            } else {
                w
            }
        }
        _ => 0.0,
    }
}

fn value_st(t: &Theme, s: &Style) -> TextStyle {
    sty(Family::Sans, Weight::SemiBold, s.sub, t.acc, 0.0)
}

pub fn lay(f: &FontSet, t: &Theme, size: Size, rows: &[Row]) -> Laid {
    let s = style(size);
    let wide = (W as i32 - 2 * SIDE) as f32;
    let (lh, sh) = ((s.label * 1.2) as i32, (s.sub * 1.3) as i32);
    let mut y = 0;
    let mut out = Vec::new();
    for r in rows {
        if r.kind == Kind::Sec {
            out.push(Laid1 {
                y,
                h: 52,
                label: vec![r.label.clone()],
                sub: vec![],
                opts: vec![],
            });
            y += 52;
            continue;
        }
        let room = wide - trail_w(f, t, &s, &r.kind);
        let wrap = |v: &str, st: &TextStyle| crate::track_info::wrap(f, v, st, room);
        let label = wrap(&r.label, &label_st(t, &s, t.ink));
        let mut sub = if r.sub.is_empty() {
            vec![]
        } else {
            wrap(&r.sub, &sub_st(t, &s))
        };
        if let Kind::Info(v) = &r.kind {
            if trail_w(f, t, &s, &r.kind) == 0.0 && !v.is_empty() {
                sub.extend(wrap(v, &sub_st(t, &s)));
            }
        }
        let text_h = label.len() as i32 * lh + sub.len() as i32 * sh;
        let mut h = (text_h + 2 * PAD).max(s.min);
        let mut opts = Vec::new();
        let mut ox = SIDE;
        let mut oy = PAD + text_h + 10;
        let n = match &r.kind {
            Kind::Pick(words, _) => {
                for word in words {
                    let w = text::measure(f, word, &chip_st(t, &s, false)).ceil() as i32 + 32;
                    if ox > SIDE && ox + w > W as i32 - SIDE {
                        (ox, oy) = (SIDE, oy + CHIP_H + 8);
                    }
                    opts.push((ox, oy, w));
                    ox += w + 8;
                }
                0
            }
            Kind::Steps(n, _) => *n,
            Kind::Colours(c, _) => c.len(),
            _ => 0,
        };
        for k in 0..n as i32 {
            let w = (W as i32 - 2 * SIDE - 8 * (n as i32 - 1)) / n as i32;
            opts.push((SIDE + k * (w + 8), oy, w));
        }
        if let Kind::Slider(..) = r.kind {
            opts.push((SIDE, PAD + text_h + 2, W as i32 - 2 * SIDE));
        }
        if let Some(last) = opts.last() {
            h = last.1 + CHIP_H + PAD;
        }
        out.push(Laid1 {
            y,
            h,
            label,
            sub,
            opts,
        });
        y += h;
    }
    Laid {
        rows: out,
        h: y + 16,
    }
}

pub fn hit(size: Size, rows: &[Row], l: &Laid, scroll: i32, x: i32, y: i32) -> Option<SetHit> {
    if y >= lib5::ret_top(size) {
        return Some(match lib5::return_hit(size, x) {
            LibHit::PlayPause => SetHit::PlayPause,
            _ => SetHit::Return,
        });
    }
    if y < top(size) {
        return (y >= lib5::geo(size).top && x < BACK_W * 2).then_some(SetHit::Back);
    }
    rows_hit(rows, l, x, y - top(size) + scroll)
}

/// The slider whose track is at screen y, if one is: a finger down there takes it.
pub fn slider_at(size: Size, rows: &[Row], l: &Laid, scroll: i32, y: i32) -> Option<usize> {
    if y < top(size) || y >= lib5::ret_top(size) {
        return None;
    }
    let cy = y - top(size) + scroll;
    rows.iter().zip(&l.rows).position(|(r, at)| {
        let track = at.opts.first().map(|o| at.y + o.1);
        let on = track.is_some_and(|t| (t..t + CHIP_H).contains(&cy));
        on && matches!(r.kind, Kind::Slider(..))
    })
}

/// The value a finger at `x` sets.
pub fn slider_value(lo: i32, hi: i32, x: i32) -> i32 {
    let w = W as i32 - 2 * SIDE;
    let at = (x - SIDE).clamp(0, w) as f32 / w as f32;
    lo + (at * (hi - lo) as f32).round() as i32
}

/// [`hit`] for the rows alone, `cy` px down them: a sheet that holds some.
pub fn rows_hit(rows: &[Row], l: &Laid, x: i32, cy: i32) -> Option<SetHit> {
    let i = l.rows.iter().position(|r| (r.y..r.y + r.h).contains(&cy))?;
    let r = &l.rows[i];
    match rows.get(i)?.kind {
        // A slider is dragged (`slider_at`), not tapped.
        Kind::Sec | Kind::Info(_) | Kind::Slider(..) => None,
        Kind::Pick(..) | Kind::Steps(..) | Kind::Colours(..) => r
            .opts
            .iter()
            .position(|&(ox, oy, w)| {
                // Half the gap belongs to each neighbour.
                (ox - 4..ox + w + 4).contains(&x) && (oy - 4..oy + CHIP_H + 4).contains(&(cy - r.y))
            })
            .map(|k| SetHit::Opt(i, k)),
        _ => Some(SetHit::Row(i)),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    size: Size,
    title: &str,
    rows: &[Row],
    l: &Laid,
    scroll: i32,
    now: &Playing,
) {
    let g = lib5::geo(size);
    fill_rect(c, 0, g.top, W as i32, H as i32 - g.top, t.bg);
    draw_rows(c, t, f, size, rows, l, scroll, (top(size), g.ret_top()));
    fill_rect(c, 0, g.top, W as i32, g.head_h, t.bg);
    let mid = g.top + g.head_h / 2;
    icons::back(c, 36.0, mid as f32, 26.0, t.ink);
    let st = sty(Family::Sans, Weight::ExtraBold, g.head_px, t.ink, 0.0);
    let base = (mid as f32 + g.head_px * 0.36).round();
    let w = (W as i32 - BACK_W - SIDE) as f32;
    let words = crate::widgets::fit(f, title, &st, w);
    text::draw(c, f, BACK_W as f32, base, &words, &st);
    lib5::return_bar(c, t, f, thumbs, size, now);
}

/// The rows in the window `(tp, rt)`.
#[allow(clippy::too_many_arguments)]
pub fn draw_rows(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    rows: &[Row],
    l: &Laid,
    scroll: i32,
    (tp, rt): (i32, i32),
) {
    let s = style(size);
    let (lh, sh) = ((s.label * 1.2) as i32, (s.sub * 1.3) as i32);
    let rx = W as i32 - SIDE;
    for (r, at) in rows.iter().zip(&l.rows) {
        let y = tp + at.y - scroll;
        if y >= rt {
            break;
        }
        if y + at.h <= tp {
            continue;
        }
        if r.kind == Kind::Sec {
            let st = sty(Family::Mono, Weight::Regular, 14.0, t.faint, 0.12);
            text::draw(c, f, SIDE as f32, (y + 36) as f32, &r.label, &st);
            continue;
        }
        let asks = r.kind == Kind::Act(true);
        let st = label_st(t, &s, if asks { t.acc } else { t.ink });
        let text_h = at.label.len() as i32 * lh + at.sub.len() as i32 * sh;
        // Rows without options centre their words; the rest start at the top.
        let mut ty = if at.opts.is_empty() {
            y + (at.h - text_h) / 2
        } else {
            y + PAD
        };
        for line in &at.label {
            let base = ty as f32 + s.label * 0.92;
            text::draw(c, f, SIDE as f32, base, line.trim_end(), &st);
            ty += lh;
        }
        let sst = sub_st(t, &s);
        for line in &at.sub {
            let base = ty as f32 + s.sub;
            text::draw(c, f, SIDE as f32, base, line.trim_end(), &sst);
            ty += sh;
        }
        let mid = y + at.h / 2;
        match &r.kind {
            Kind::Toggle(on) => crate::kit::switch(
                c,
                t,
                rx - crate::kit::SWITCH_W,
                mid - crate::kit::SWITCH_H / 2,
                *on,
            ),
            Kind::Nav(v) => {
                icons::chevron(c, (rx - 8) as f32, mid as f32, 18.0, t.dim);
                let st = value_st(t, &s);
                let base = mid as f32 + s.sub * 0.35;
                right(c, f, (rx - 30) as f32, base, v, &st);
            }
            Kind::Info(v) if trail_w(f, t, &s, &r.kind) > 0.0 => {
                right(c, f, rx as f32, mid as f32 + s.sub * 0.35, v, &sst);
            }
            Kind::Pick(words, sel) => {
                for (k, (word, &(x, oy, w))) in words.iter().zip(&at.opts).enumerate() {
                    let on = k == *sel;
                    if on {
                        fill_rect(c, x, y + oy, w, CHIP_H, t.acc);
                    } else {
                        stroke_rect(c, x, y + oy, w, CHIP_H, t.ctrl(), 1);
                    }
                    let st = chip_st(t, &s, on);
                    let base = (y + oy + CHIP_H / 2) as f32 + st.size * 0.35;
                    center(c, f, (x + w / 2) as f32, base, word, &st);
                }
            }
            Kind::Slider(lo, hi, v, words) => {
                let st = value_st(t, &s);
                let base = (y + PAD) as f32 + s.label * 0.92;
                right(c, f, rx as f32, base, words, &st);
                let (x, oy, w) = at.opts[0];
                let cy = y + oy + CHIP_H / 2;
                fill_rect(c, x, cy - 3, w, 6, t.line);
                let px = |n: i32| x + (n - lo) * w / (hi - lo).max(1);
                // From the middle for a slider that goes both ways, else from its low end.
                let zero = px(if *lo < 0 {
                    0
                } else if *hi == 100 {
                    50
                } else {
                    *lo
                });
                let (a, b) = (zero.min(px(*v)), zero.max(px(*v)));
                fill_rect(c, a, cy - 3, b - a, 6, t.acc);
                if zero > x {
                    fill_rect(c, zero - 1, cy - 10, 2, 20, t.ctrl());
                }
                disc(c, px(*v), cy, 28, t.acc);
            }
            Kind::Steps(_, at_level) => {
                // Bars that grow: the level reads without a number.
                for (k, &(x, oy, w)) in at.opts.iter().enumerate() {
                    let bh = STEP_H * (k as i32 + 2) / (at.opts.len() as i32 + 1);
                    let on = k < *at_level;
                    let col = if on { t.acc } else { t.ctrl() };
                    let by = y + oy + STEP_H - bh;
                    if on {
                        fill_rect(c, x, by, w, bh, col);
                    } else {
                        stroke_rect(c, x, by, w, bh, col, 1);
                    }
                }
            }
            Kind::Colours(cols, sel) => {
                for (k, (col, &(x, oy, w))) in cols.iter().zip(&at.opts).enumerate() {
                    let (cx, cy) = (x + w / 2, y + oy + STEP_H / 2);
                    if k == *sel {
                        disc(c, cx, cy, 54, t.ink);
                        disc(c, cx, cy, 48, t.bg);
                    }
                    disc(c, cx, cy, 40, *col);
                }
            }
            _ => {}
        }
        fill_rect(c, 0, y + at.h - 1, W as i32, 1, t.line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_land_on_what_is_drawn() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let row = |label: &str, kind| Row {
            label: label.into(),
            sub: "A line under it that says what the row is for, long enough to wrap".into(),
            kind,
        };
        let words = [
            "Library",
            "Up Next",
            "Bluetooth",
            "Places",
            "Sound",
            "Lyrics",
        ];
        let pick = Kind::Pick(words.map(String::from).into(), 1);
        let rows = [
            row("Brightness", Kind::Steps(5, 3)),
            row("Switch", Kind::Toggle(true)),
            row("NOW PLAYING", Kind::Sec),
            row("Button 1", pick),
            row("Page", Kind::Nav("Huge".into())),
            row("Fact", Kind::Info("short".into())),
            row("Restart", Kind::Act(false)),
            row("Balance", Kind::Slider(-20, 20, 6, "+3 dB".into())),
        ];
        for size in [Size::Big, Size::Huge] {
            let l = lay(&f, &t, size, &rows);
            let tp = top(size);
            let at = |i: usize| (tp + l.rows[i].y, &l.rows[i]);
            let tap = |x, y| hit(size, &rows, &l, 0, x, y);
            assert_eq!(tap(20, tp - 20), Some(SetHit::Back));
            for i in [0, 3] {
                let (y, r) = at(i);
                let want = [5, 0, 0, 6][i];
                assert_eq!(r.opts.len(), want);
                for (k, &(x, oy, w)) in r.opts.iter().enumerate() {
                    assert!(x >= SIDE && x + w <= W as i32 - SIDE + 4, "option {k} fits");
                    let scroll = (y + oy + 10 - 600).max(0);
                    let h = hit(size, &rows, &l, scroll, x + w / 2, y + oy + 10 - scroll);
                    assert_eq!(h, Some(SetHit::Opt(i, k)));
                }
            }
            let (y, r) = at(1);
            assert_eq!(tap(240, y + 10), Some(SetHit::Row(1)));
            assert!(r.sub.len() > 1, "a long line wraps");
            assert_eq!(tap(240, at(2).0 + 10), None, "a heading is not a target");
            assert_eq!(tap(470, 790), Some(SetHit::PlayPause));
            let (y, r) = at(7);
            let track = y + r.opts[0].1 + 10;
            let s = (track - 500).max(0);
            assert_eq!(slider_at(size, &rows, &l, s, track - s), Some(7));
            assert_eq!(slider_at(size, &rows, &l, s, y + 4 - s), None);
            assert_eq!(hit(size, &rows, &l, s, 240, track - s), None);
            assert_eq!(slider_value(-20, 20, 0), -20);
            assert_eq!(slider_value(-20, 20, 240), 0);
            assert_eq!(slider_value(-20, 20, 479), 20);
        }
    }
}
