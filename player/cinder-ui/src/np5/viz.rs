//! The visualiser on Now Playing (owner's canvas, 12-08): a tap on the cover swaps the cover for it,
//! in the cover's own box; beside Night's small cover it takes the band under it. The drawing is
//! `viz.rs`'s (`draw_any`), the same 13 styles as v0.4; this file is where it goes and what says
//! which one is showing.

use super::*;
use crate::viz;

/// `NowPlaying::viz_size` in v0.5: nothing, the visualiser where the cover was, or over the cover
/// dimmed.
pub const OFF: u8 = 0;
pub const ON: u8 = 1;
pub const OVER: u8 = 2;

/// How dark the cover is under the visualiser when it stays: 45 % black.
const VEIL_ALPHA: u8 = 115;
/// The style label's band at the box's foot.
const LABEL_H: i32 = 48;

/// Where the visualiser goes: the cover's box; beside the small cover, the band under it (x 24,
/// y 210, 432 wide) down to the title.
pub fn viz_rect(v: Shown) -> (i32, i32, i32, i32) {
    let (g, s) = (geo(v), &slots(v));
    if !v.small {
        return cover_rect_of(g, s, v);
    }
    let (_, cy, _, ch) = cover_rect_of(g, s, v);
    let top = (cy + ch + 10).max(210);
    (
        SIDE,
        top,
        W as i32 - 2 * SIDE,
        (g.title_top - 12 - top).max(80),
    )
}

/// Is `(x, y)` on it?
pub fn viz_hit(v: Shown, x: i32, y: i32) -> bool {
    // A theme's own box is where it shows, in place of over the cover.
    let z = &crate::look::active().sizes;
    let ((bx, by, bw, bh), (x, y)) = match &z.scene[col(v)].viz {
        Some(own) => (own.rect, crate::scene::to_page(z.turned, x, y)),
        None if z.turned => return false,
        None => (viz_rect(v), (x, y)),
    };
    (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y)
}

/// A tap that swaps the cover and the visualiser: on the cover, or, while it shows, on where it is.
pub fn cover_hit(v: Shown, showing: bool, x: i32, y: i32) -> bool {
    let at = |(bx, by, bw, bh): (i32, i32, i32, i32)| {
        (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y)
    };
    // A theme's own visualiser box takes this tap instead (`scene`), and a turned page has no cover.
    let z = &crate::look::active().sizes;
    if z.turned || z.scene[col(v)].viz.is_some() {
        return false;
    }
    // Under the status bar is the bar's, wherever a theme puts the cover.
    let below = y >= crate::chrome::BAR5_H && !slots(v).gone(super::none::PAGE);
    below && (at(cover_rect(v)) || (showing && viz_hit(v, x, y)))
}

/// The drawing's own box: the cover's, less a margin; the band, less a little.
fn inner(v: Shown) -> (i32, i32, i32, i32) {
    let (x, y, w, h) = viz_rect(v);
    let m = if v.small { 8 } else { 24 };
    let mx = if v.small { 0 } else { m };
    (x + mx, y + m, w - 2 * mx, h - 2 * m)
}

/// Dim the cover where it stays under the visualiser.
pub(super) fn veil(c: &mut Canvas, v: Shown) {
    let (x, y, w, h) = cover_rect(v);
    c.veil_rect(
        x,
        y,
        w,
        h,
        embedded_graphics::pixelcolor::Rgb888::new(0, 0, 0),
        VEIL_ALPHA,
    );
}

/// Draw it, or say why there is nothing to draw (the style needs samples FM does not give, or
/// nothing plays).
pub(super) fn draw(c: &mut Canvas, t: &Theme, f: &FontSet, np: &NowPlaying, v: Shown) {
    let (x, y, w, h) = inner(v);
    if crate::viz::viz_live(np) {
        // Over the cover the lines sit on black, so the quiet colour is the panel's own ink.
        let dim = if np.viz_size == OVER { t.dim } else { t.line };
        viz::draw_any(
            c,
            x,
            y,
            w,
            h,
            np.viz_seed,
            viz::from_index(np.viz_kind),
            t.acc,
            dim,
            np.viz_levels,
            np.viz_peaks,
            np.viz_sig,
            255,
            255,
        );
        return;
    }
    let (head, cap) = crate::viz::viz_absent_text(np);
    let hs = sty(Family::Sans, Weight::Regular, 20.0, t.dim, 0.0);
    let cs = sty(Family::Mono, Weight::Regular, 16.0, t.dim, 0.0);
    let lines = crate::widgets::wrap(f, cap, &cs, w as f32);
    let cx = (x + w / 2) as f32;
    // Each line past the first moves the words up by half a line, so they stay in the middle.
    let top = (y + h / 2) as f32 - 6.0 - 10.0 * (lines.len() as f32 - 1.0);
    crate::widgets::center(c, f, cx, top, head, &hs);
    for (i, line) in lines.iter().enumerate() {
        crate::widgets::center(c, f, cx, top + 26.0 + 20.0 * i as f32, line.trim_end(), &cs);
    }
}

/// The style's name and "n / 13" at the box's foot on the background's colour, fading in:
/// `fade` is 0..=255, how far along it is.
pub fn render_label(c: &mut Canvas, t: &Theme, f: &FontSet, v: Shown, kind: u8, fade: u8) {
    // A turned page has only the theme's own parts.
    if crate::look::active().sizes.turned {
        return;
    }
    let (x, y, w, h) = viz_rect(v);
    let (top, band) = (y + h - LABEL_H, LABEL_H);
    c.veil_rect(x, top, w, band, t.bg, fade);
    // The words wait for the backing to be there: text has no fade of its own.
    if fade < 140 {
        return;
    }
    let base = (top + band / 2 + 7) as f32;
    let name = sty(Family::Sans, Weight::SemiBold, 22.0, t.ink, 0.0);
    let count = sty(Family::Mono, Weight::Regular, 16.0, t.dim, 0.06);
    let n = format!("{} / {}", kind % viz::COUNT + 1, viz::COUNT);
    let room = (w - 2 * 16) as f32 - text::measure(f, &n, &count) - 12.0;
    let s = crate::widgets::fit(f, viz::name(kind), &name, room);
    text::draw(c, f, (x + 16) as f32, base, &s, &name);
    right(c, f, (x + w - 16) as f32, base, &n, &count);
}
