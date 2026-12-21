//! The parts of Play for… that no settings row has (the canvas board `PlayFor`): the length
//! between − and +, the list's own length in large figures, and its three buttons. Drawn by
//! [`crate::set5`] as [`crate::set5::Kind::Stepper`], [`Total`](crate::set5::Kind::Total) and
//! [`Actions`](crate::set5::Kind::Actions), above the songs ([`crate::page5::Page::above`]).

use crate::canvas::{Canvas, W};
use crate::icons;
use crate::lib5::SIDE;
use crate::np5::Size;
use crate::parts5::{self, Chip};
use crate::set5::{Kind, Row};
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center, fit, sty};

/// The stepper's box and each button.
const STEP_H: i32 = 64;
const ACT_H: i32 = 64;
const GAP: i32 = 8;
/// The − and + each take this much of the stepper's ends.
const END_W: i32 = 96;
/// Under the buttons: the one rule, where the songs start.
const ACT_FOOT: i32 = 16;
/// A button's icon, and the air between it and its word.
const ICON: i32 = 26;
const ICON_GAP: i32 = 10;

/// Where a row of these kinds is: its height, and its targets (x, y from its top, w) with theirs.
pub struct Place {
    pub h: i32,
    pub opts: Vec<(i32, i32, i32)>,
    pub opt_h: i32,
}

/// The size of a button's words, and of the − and +.
fn word_px(size: Size) -> f32 {
    if size == Size::Huge {
        28.0
    } else {
        24.0
    }
}

/// None: another kind. `note`: a note follows, which brings its own air, so a total gives up some.
pub fn place(size: Size, k: &Kind, note: bool) -> Option<Place> {
    let wide = W as i32 - 2 * SIDE;
    Some(match k {
        Kind::Stepper(_) => Place {
            h: STEP_H + 5,
            opts: vec![(SIDE, 5, END_W), (W as i32 - SIDE - END_W, 5, END_W)],
            opt_h: STEP_H,
        },
        Kind::Total => Place {
            h: if size == Size::Huge { 76 } else { 69 } - if note { 20 } else { 0 },
            opts: vec![],
            opt_h: 0,
        },
        Kind::Actions(words) => {
            // Shares by word length, so "Mix again" is the widest; each is at least its icon's.
            let weights: Vec<i32> = words.iter().map(|w| w.chars().count() as i32 + 8).collect();
            let room = wide - GAP * (weights.len() as i32 - 1).max(0);
            let sum = weights.iter().sum::<i32>().max(1);
            let mut x = SIDE;
            let opts = weights
                .iter()
                .enumerate()
                .map(|(i, &k)| {
                    // The last takes what rounding left, up to the margin.
                    let last = i + 1 == weights.len();
                    let w = if last {
                        W as i32 - SIDE - x
                    } else {
                        room * k / sum
                    };
                    x += w + GAP;
                    (x - w - GAP, 0, w)
                })
                .collect();
            Place {
                h: ACT_H + ACT_FOOT,
                opts,
                opt_h: ACT_H,
            }
        }
        _ => return None,
    })
}

/// Row `r` at `y` on screen, as [`place`] put it.
pub fn draw(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, y: i32, r: &Row) {
    // The note's presence only changes the height, which the caller has laid out already.
    let Some(p) = place(size, &r.kind, false) else {
        return;
    };
    let px = word_px(size);
    let word = |ink| sty(Family::Sans, Weight::SemiBold, px, ink, 0.0);
    match &r.kind {
        Kind::Stepper(v) => {
            let oy = y + 5;
            parts5::chip(c, t, SIDE, oy, W as i32 - 2 * SIDE, STEP_H, Chip::Off);
            let base = (oy + STEP_H / 2) as f32 + px * 0.35;
            for (s, &(x, _, w)) in ["−", "+"].iter().zip(&p.opts) {
                center(c, f, (x + w / 2) as f32, base, s, &word(t.acc));
            }
            center(c, f, (W / 2) as f32, base, v, &word(t.ink));
        }
        Kind::Total => {
            let big = if size == Size::Huge { 46.0 } else { 40.0 };
            let st = sty(Family::Sans, Weight::ExtraBold, big, t.ink, 0.0);
            let base = (y + if size == Size::Huge { 54 } else { 47 }) as f32;
            text::draw(c, f, SIDE as f32, base, &r.label, &st);
            let x = SIDE as f32 + text::measure(f, &r.label, &st) + 14.0;
            // The dim line shrinks before it is cut: a held list's name can be long.
            let mut sub = sty(Family::Sans, Weight::Regular, px - 3.0, t.dim, 0.0);
            let room = (W as i32 - SIDE) as f32 - x;
            sub.size *= (room / text::measure(f, &r.sub, &sub)).clamp(0.75, 1.0);
            let s = fit(f, &r.sub, &sub, room);
            text::draw(c, f, x, base, &s, &sub);
        }
        Kind::Actions(words) => {
            for (i, (s, &(x, _, w))) in words.iter().zip(&p.opts).enumerate() {
                let state = if i == 0 { Chip::On } else { Chip::Off };
                let ink = parts5::chip(c, t, x, y, w, ACT_H, state);
                let mut st = word(ink);
                let room = (w - 2 * 12 - ICON - ICON_GAP) as f32;
                st.size *= (room / text::measure(f, s, &st)).min(1.0);
                let tw = text::measure(f, s, &st);
                // Icon and word, centred together.
                let left = x as f32 + (w as f32 - (ICON + ICON_GAP) as f32 - tw) / 2.0;
                let (cx, cy) = (left + ICON as f32 / 2.0, (y + ACT_H / 2) as f32);
                let icon = [icons::play, icons::shuffle, icons::plus][i.min(2)];
                icon(c, cx, cy, ICON as f32, if i == 0 { ink } else { t.acc });
                let base = cy + st.size * 0.35;
                text::draw(c, f, left + (ICON + ICON_GAP) as f32, base, s, &st);
            }
            parts5::row_rule(c, t, 0, y + p.h - 1, W as i32);
        }
        _ => {}
    }
}
