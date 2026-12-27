//! What a finger is on among a [`Scene`]'s controls, in page pixels.

use super::*;
use crate::np5::{Shown, Size};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Button(usize),
    Slider(usize),
    List,
    Viz,
}

/// How near a miss still counts (v0.4's rule for skin and tape buttons).
pub fn slop(v: Shown) -> i32 {
    match v.size {
        Size::Big => 3,
        Size::Huge => 18,
    }
}

/// Every control, the one on top first.
fn controls(s: &Scene) -> impl Iterator<Item = (Control, Rect)> + '_ {
    let buttons = (s.buttons.iter().enumerate().rev())
        .filter_map(|(i, b)| Some((Control::Button(i), b.as_ref()?.rect)));
    let sliders = (s.sliders.iter().enumerate())
        .filter_map(|(i, sl)| Some((Control::Slider(i), sl.as_ref()?.rect)));
    let list = s.list.map(|l| (Control::List, l.rect));
    let viz = s.viz.as_ref().map(|v| (Control::Viz, v.rect));
    buttons.chain(sliders).chain(list).chain(viz)
}

/// The control whose box holds the point.
pub fn control_at(s: &Scene, x: i32, y: i32) -> Option<Control> {
    controls(s)
        .find(|&(_, (bx, by, w, h))| (bx..bx + w).contains(&x) && (by..by + h).contains(&y))
        .map(|c| c.0)
}

/// The nearest control within `slop` px; of two as near, the one on top. Callers try every real hit
/// first.
pub fn control_near(s: &Scene, x: i32, y: i32, slop: i32) -> Option<Control> {
    let far = |(bx, by, w, h): Rect| {
        let out = |v: i32, lo: i32, len: i32| (lo - v).max(v - (lo + len - 1)).max(0) as i64;
        let (dx, dy) = (out(x, bx, w), out(y, by, h));
        dx * dx + dy * dy
    };
    controls(s)
        .map(|(c, r)| (c, far(r)))
        .filter(|c| c.1 <= slop as i64 * slop as i64)
        .min_by_key(|c| c.1)
        .map(|c| c.0)
}

/// The value 0 to 1 a finger at page column `x` sets on slider `s`: the thumb's middle follows it.
pub fn slide_value(s: &Slider, x: i32) -> f32 {
    let (left, _, w, _) = s.rect;
    let thumb = super::draw::thumb_size(s).0;
    let run = (w - thumb).max(1);
    ((x - left - thumb / 2) as f32 / run as f32).clamp(0.0, 1.0)
}

/// The row of the list under page row `y`, counted from the list's first.
pub fn list_row(l: &List, first: usize, shift: i32, y: i32) -> usize {
    first + ((y - l.rect.1 + shift).max(0) / l.row.max(1)) as usize
}
