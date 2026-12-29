//! Look ▸ Theme ▸ Adjust's Now Playing extras (owner 12-03, canvas PlayIt): the track number
//! between the times, and the line being sung across the cover's foot. Cover tint is the app's
//! (`Theme::tinted` on Now Playing's theme), so nothing of it is drawn here.

use super::*;

/// The lyric line's band.
const LINE_H: i32 = 52;

/// "3 / 12", centred between the times, or after the time played where Play reaches up between
/// them. `pos` counts from 1.
pub fn render_count(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    v: Shown,
    elapsed: &str,
    (pos, len): (usize, usize),
) {
    // A turned page has only the theme's own parts.
    if crate::look::active().sizes.turned {
        return;
    }
    if pos == 0 || len == 0 {
        return;
    }
    let g = geo(v);
    let px = g.times_px.ceil() as i32;
    if !c.sees(g.times_base - 2 * px, 3 * px) {
        return;
    }
    let st = sty(Family::Mono, Weight::Regular, g.times_px, t.dim, 0.06);
    let (rx, rw) = rail_x(&slots(v));
    if g.row_top + g.row_h / 2 - g.play_w / 2 < g.times_base {
        let x = rx.max(SIDE) as f32 + text::measure(f, elapsed, &st);
        text::draw(
            c,
            f,
            x,
            g.times_base as f32,
            &format!(" \u{b7} {pos}/{len}"),
            &st,
        );
        return;
    }
    let s = format!("{pos} / {len}");
    let mid = (rx + rw / 2) as f32;
    crate::widgets::center(c, f, mid, g.times_base as f32, &s, &st);
}

/// Where the line being sung goes: across the cover's foot, or, beside Night's small cover, the
/// top of the middle band (the next songs start under it).
pub fn line_rect(v: Shown) -> (i32, i32, i32, i32) {
    line_rect_of(geo(v), &slots(v), v)
}

pub(crate) fn line_rect_of(g: &Geo, s: &Slots, v: Shown) -> (i32, i32, i32, i32) {
    if v.small {
        // Under the header's tap area (`Hit::Info`), which ends `small + 32` px below the band's top.
        let top = g.cover().0 + g.small + 32;
        return (SIDE, top, W as i32 - 2 * SIDE, LINE_H);
    }
    let (x, y, w, h) = cover_rect_of(g, s, v);
    (x, y + h - LINE_H, w, LINE_H)
}

/// The line being sung, on the panel colour over the cover. Nothing for a line without a letter or
/// digit: an empty one, or a marker like "♬" (12-03, a real .lrc: the fonts have no ♬). Nothing on
/// a page without a cover (`page = none`, a skin or a tape) either: it lay across the controls.
pub fn render_line(c: &mut Canvas, t: &Theme, f: &FontSet, v: Shown, line: &str) {
    // A turned page has only the theme's own parts.
    if crate::look::active().sizes.turned || slots(v).gone(super::none::PAGE) {
        return;
    }
    let line = line.trim();
    if !line.chars().any(char::is_alphanumeric) {
        return;
    }
    let (x, y, w, h) = line_rect(v);
    for py in y..y + h {
        for px in x..x + w {
            c.blend(px, py, t.panel, 220);
        }
    }
    let px = geo(v).artist_px;
    let st = sty(Family::Sans, Weight::Bold, px, t.ink, 0.0);
    let s = crate::widgets::fit(f, line, &st, (w - 32) as f32);
    let tw = text::measure(f, &s, &st);
    let base = y + h / 2 + (px * 0.35) as i32;
    text::draw(c, f, (x + w / 2) as f32 - tw / 2.0, base as f32, &s, &st);
}
