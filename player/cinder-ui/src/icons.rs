//! Icon set ported from finalists-shared.jsx (24x24 viewBox SVG strokes).
//! Drawn as scaled polylines / filled polygons on the Canvas. Each fn takes a
//! centre (cx, cy), display size `s` (px box), and colour.

use crate::canvas::Canvas;
use embedded_graphics::pixelcolor::Rgb888;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle, Triangle};

/// Map a 24-unit viewBox coord into a canvas point for an icon centred at (cx,cy), box `s`.
fn p(cx: f32, cy: f32, s: f32, x: f32, y: f32) -> Point {
    Point::new(
        (cx + (x - 12.0) / 24.0 * s).round() as i32,
        (cy + (y - 12.0) / 24.0 * s).round() as i32,
    )
}

/// [`p`] before it is rounded to a whole pixel.
fn pf(cx: f32, cy: f32, s: f32, (x, y): (f32, f32)) -> (f32, f32) {
    (cx + (x - 12.0) / 24.0 * s, cy + (y - 12.0) / 24.0 * s)
}

fn stroke_w(s: f32) -> u32 {
    // v0.5 draws every icon at the live player's 2 units of 24; v0.4 keeps 1.7.
    let units = if crate::chrome::is_v5() { 2.0 } else { 1.7 };
    ((s * units / 24.0).round() as u32).max(1)
}

fn polyline(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888, w: u32, pts: &[(f32, f32)]) {
    if crate::chrome::is_v5() {
        let pts: Vec<_> = pts.iter().map(|&q| pf(cx, cy, s, q)).collect();
        return crate::smooth::stroke(c, col, w as i32, &pts);
    }
    for win in pts.windows(2) {
        Line::new(
            p(cx, cy, s, win[0].0, win[0].1),
            p(cx, cy, s, win[1].0, win[1].1),
        )
        .into_styled(PrimitiveStyle::with_stroke(col, w))
        .draw(c)
        .ok();
    }
}

fn polygon(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888, pts: &[(f32, f32)]) {
    if crate::chrome::is_v5() {
        let pts: Vec<_> = pts.iter().map(|&q| pf(cx, cy, s, q)).collect();
        return crate::smooth::fill(c, col, &pts);
    }
    for i in 1..pts.len().saturating_sub(1) {
        Triangle::new(
            p(cx, cy, s, pts[0].0, pts[0].1),
            p(cx, cy, s, pts[i].0, pts[i].1),
            p(cx, cy, s, pts[i + 1].0, pts[i + 1].1),
        )
        .into_styled(PrimitiveStyle::with_fill(col))
        .draw(c)
        .ok();
    }
}

fn vbox(
    c: &mut Canvas,
    cx: f32,
    cy: f32,
    s: f32,
    col: Rgb888,
    w: u32,
    x: f32,
    y: f32,
    bw: f32,
    bh: f32,
    fill: bool,
) {
    let tl = p(cx, cy, s, x, y);
    let br = p(cx, cy, s, x + bw, y + bh);
    let style = if fill {
        PrimitiveStyle::with_fill(col)
    } else {
        PrimitiveStyle::with_stroke(col, w)
    };
    Rectangle::with_corners(tl, br)
        .into_styled(style)
        .draw(c)
        .ok();
}

pub(crate) fn disc(c: &mut Canvas, cx: i32, cy: i32, d: i32, col: Rgb888) {
    if crate::chrome::is_v5() {
        return crate::smooth::disc(c, col, (cx as f32, cy as f32), d as f32 / 2.0);
    }
    embedded_graphics::primitives::Circle::new(Point::new(cx - d / 2, cy - d / 2), d as u32)
        .into_styled(PrimitiveStyle::with_fill(col))
        .draw(c)
        .ok();
}

pub fn play(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    polygon(c, cx, cy, s, col, &[(8.0, 5.2), (18.5, 12.0), (8.0, 18.8)]);
}

pub fn pause(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    vbox(c, cx, cy, s, col, 0, 6.5, 5.0, 3.4, 14.0, true);
    vbox(c, cx, cy, s, col, 0, 14.1, 5.0, 3.4, 14.0, true);
}

pub fn stop(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    vbox(c, cx, cy, s, col, 0, 6.5, 6.5, 11.0, 11.0, true);
}

pub fn prev(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(c, cx, cy, s, col, w, &[(7.0, 5.0), (7.0, 19.0)]);
    polygon(c, cx, cy, s, col, &[(18.0, 6.2), (9.8, 12.0), (18.0, 17.8)]);
}

pub fn next(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(c, cx, cy, s, col, w, &[(17.0, 5.0), (17.0, 19.0)]);
    polygon(c, cx, cy, s, col, &[(6.0, 6.2), (14.2, 12.0), (6.0, 17.8)]);
}

pub fn shuffle(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(3.0, 6.5), (6.6, 6.5), (17.0, 17.5), (21.0, 17.5)],
    );
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(3.0, 17.5), (6.6, 17.5), (9.5, 14.2)],
    );
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(13.8, 9.6), (17.0, 6.5), (21.0, 6.5)],
    );
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(18.6, 4.0), (21.2, 6.5), (18.6, 9.0)],
    );
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(18.6, 15.0), (21.2, 17.5), (18.6, 20.0)],
    );
}

pub fn repeat(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(4.0, 13.0), (4.0, 9.8), (7.3, 6.5), (20.0, 6.5)],
    );
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(17.4, 3.9), (20.0, 6.5), (17.4, 9.1)],
    );
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(20.0, 11.0), (20.0, 14.2), (16.7, 17.5), (4.0, 17.5)],
    );
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(6.6, 14.9), (4.0, 17.5), (6.6, 20.1)],
    );
}

pub fn heart(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    // two humps + lower tip, scaled into the 24-box
    let r = (s * 5.2 / 24.0) as i32;
    let hx = (s * 4.6 / 24.0) as i32;
    let hy = (cy - s * 2.0 / 24.0) as i32;
    disc(c, cx as i32 - hx, hy, r * 2, col);
    disc(c, cx as i32 + hx, hy, r * 2, col);
    polygon(
        c,
        cx,
        cy,
        s,
        col,
        &[(3.6, 10.5), (20.4, 10.5), (12.0, 20.3)],
    );
}

pub fn queue(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(c, cx, cy, s, col, w, &[(4.0, 6.0), (20.0, 6.0)]);
    polyline(c, cx, cy, s, col, w, &[(4.0, 12.0), (14.0, 12.0)]);
    polyline(c, cx, cy, s, col, w, &[(4.0, 18.0), (11.0, 18.0)]);
    queue_arrow(c, cx, cy, s, col, 17.5);
}

/// The queue icons' arrow, its middle at `y`: filled in v0.4, a chevron in v0.5.
fn queue_arrow(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888, y: f32) {
    let tip = [(16.5, y - 2.7), (21.0, y), (16.5, y + 2.7)];
    if crate::chrome::is_v5() {
        let tip = [(17.0, y - 3.5), (20.5, y), (17.0, y + 3.5)];
        polyline(c, cx, cy, s, col, stroke_w(s), &tip);
    } else {
        polygon(c, cx, cy, s, col, &tip);
    }
}

/// The keyboard's shift.
pub fn shift(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let shape = [
        (12.0, 4.0),
        (20.0, 12.0),
        (16.0, 12.0),
        (16.0, 20.0),
        (8.0, 20.0),
        (8.0, 12.0),
        (4.0, 12.0),
        (12.0, 4.0),
    ];
    polyline(c, cx, cy, s, col, stroke_w(s), &shape);
}

/// The keyboard's delete.
pub fn backspace(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let w = stroke_w(s);
    let shape = [
        (8.0, 5.0),
        (21.0, 5.0),
        (21.0, 19.0),
        (8.0, 19.0),
        (2.0, 12.0),
        (8.0, 5.0),
    ];
    polyline(c, cx, cy, s, col, w, &shape);
    polyline(c, cx, cy, s, col, w, &[(11.0, 9.0), (17.0, 15.0)]);
    polyline(c, cx, cy, s, col, w, &[(17.0, 9.0), (11.0, 15.0)]);
}

/// Play next: `queue` with its arrow on the top line, where the song goes in.
pub fn queue_next(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(c, cx, cy, s, col, w, &[(4.0, 6.0), (11.0, 6.0)]);
    polyline(c, cx, cy, s, col, w, &[(4.0, 12.0), (14.0, 12.0)]);
    polyline(c, cx, cy, s, col, w, &[(4.0, 18.0), (20.0, 18.0)]);
    queue_arrow(c, cx, cy, s, col, 6.5);
}

/// Edit.
pub fn pencil(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let shape = [
        (4.0, 20.0),
        (5.0, 15.0),
        (16.0, 4.0),
        (20.0, 8.0),
        (9.0, 19.0),
        (4.0, 20.0),
    ];
    polyline(c, cx, cy, s, col, stroke_w(s), &shape);
}

pub fn eq(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(c, cx, cy, s, col, w, &[(6.0, 4.0), (6.0, 20.0)]);
    polyline(c, cx, cy, s, col, w, &[(12.0, 4.0), (12.0, 20.0)]);
    polyline(c, cx, cy, s, col, w, &[(18.0, 4.0), (18.0, 20.0)]);
    polyline(c, cx, cy, s, col, w, &[(3.6, 14.2), (8.4, 14.2)]);
    polyline(c, cx, cy, s, col, w, &[(9.6, 8.2), (14.4, 8.2)]);
    polyline(c, cx, cy, s, col, w, &[(15.6, 16.2), (20.4, 16.2)]);
}

pub fn bt(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[
            (6.0, 7.2),
            (17.0, 16.8),
            (11.5, 21.5),
            (11.5, 2.5),
            (17.0, 7.2),
            (6.0, 16.8),
        ],
    );
}

/// "Random": a die showing five. The artist page's Random album button (it used [`library`]'s grid,
/// which reads as "view", not "pick one").
pub fn dice(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    vbox(c, cx, cy, s, col, stroke_w(s), 1.5, 1.5, 21.0, 21.0, false);
    let d = ((s * 4.2 / 24.0).round() as i32).max(3);
    for (x, y) in [
        (6.8, 6.8),
        (17.2, 6.8),
        (12.0, 12.0),
        (6.8, 17.2),
        (17.2, 17.2),
    ] {
        let q = p(cx, cy, s, x, y);
        disc(c, q.x, q.y, d, col);
    }
}

pub fn library(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    vbox(c, cx, cy, s, col, w, 4.0, 4.0, 6.6, 6.6, false);
    vbox(c, cx, cy, s, col, w, 13.4, 4.0, 6.6, 6.6, false);
    vbox(c, cx, cy, s, col, w, 4.0, 13.4, 6.6, 6.6, false);
    vbox(c, cx, cy, s, col, w, 13.4, 13.4, 6.6, 6.6, false);
}

/// "Library" as books on a shelf: two spines and one leaning (v0.5's toolbar, where the 2x2 grid
/// [`library`] means Places).
pub fn books(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(c, cx, cy, s, col, w, &[(4.0, 4.0), (4.0, 20.0)]);
    polyline(c, cx, cy, s, col, w, &[(9.0, 4.0), (9.0, 20.0)]);
    polyline(c, cx, cy, s, col, w, &[(14.0, 5.0), (19.0, 19.0)]);
}

/// "List view": three rows, each a small cover and a line. Drawn beside [`library`]'s 2x2 grid,
/// which is the grid view's icon, on the Library header's view button.
pub fn list_view(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    for y in [4.0, 10.5, 17.0] {
        vbox(c, cx, cy, s, col, w, 3.5, y, 3.5, 3.5, true);
        polyline(c, cx, cy, s, col, w, &[(10.0, y + 1.75), (20.5, y + 1.75)]);
    }
}

/// "Compact view": five close lines and no covers.
pub fn compact_view(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    for y in [4.5, 8.25, 12.0, 15.75, 19.5] {
        polyline(c, cx, cy, s, col, w, &[(3.5, y), (20.5, y)]);
    }
}

pub fn bookmark(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[
            (6.5, 3.5),
            (17.5, 3.5),
            (17.5, 21.0),
            (12.0, 16.8),
            (6.5, 21.0),
            (6.5, 3.5),
        ],
    );
}

pub fn menu(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s).max(2);
    polyline(c, cx, cy, s, col, w, &[(4.0, 7.5), (20.0, 7.5)]);
    polyline(c, cx, cy, s, col, w, &[(4.0, 12.0), (20.0, 12.0)]);
    polyline(c, cx, cy, s, col, w, &[(4.0, 16.5), (20.0, 16.5)]);
}

pub fn lock(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    vbox(c, cx, cy, s, col, w, 5.0, 10.5, 14.0, 9.5, false);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[
            (8.0, 10.5),
            (8.0, 7.5),
            (10.0, 5.6),
            (14.0, 5.6),
            (16.0, 7.5),
            (16.0, 10.5),
        ],
    );
}

/// Lines getting shorter beside a down arrow — "sort", in the arranged Library's headers.
pub fn sort(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(c, cx, cy, s, col, w, &[(7.0, 5.0), (7.0, 19.0)]);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(3.5, 15.5), (7.0, 19.0), (10.5, 15.5)],
    );
    for (y, x) in [(7.0, 21.0), (12.0, 18.5), (17.0, 16.0)] {
        polyline(c, cx, cy, s, col, w, &[(13.0, y), (x, y)]);
    }
}

/// A funnel — "filter".
pub fn filter(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    let pts = [
        (4.0, 5.0),
        (20.0, 5.0),
        (14.0, 12.5),
        (14.0, 19.0),
        (10.0, 17.0),
        (10.0, 12.5),
        (4.0, 5.0),
    ];
    polyline(c, cx, cy, s, col, w, &pts);
}

/// A label with its hole — the Genres list's icon.
pub fn tag(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let pts = [
        (4.0, 4.0),
        (12.0, 4.0),
        (20.5, 12.5),
        (12.5, 20.5),
        (4.0, 12.0),
        (4.0, 4.0),
    ];
    polyline(c, cx, cy, s, col, stroke_w(s), &pts);
    let (x, y) = (cx - s * 0.16, cy - s * 0.16);
    disc(
        c,
        x.round() as i32,
        y.round() as i32,
        (s / 14.0).round() as i32,
        col,
    );
}

/// A record — the Albums list's icon.
pub fn album(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    let ring: Vec<(f32, f32)> = (0..=24)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 24.0;
            (12.0 + 8.5 * a.cos(), 12.0 + 8.5 * a.sin())
        })
        .collect();
    polyline(c, cx, cy, s, col, w, &ring);
    disc(
        c,
        cx.round() as i32,
        cy.round() as i32,
        (s / 5.0).round() as i32,
        col,
    );
}

/// An X — "remove this". Used by the queue's swipe-to-delete reveal, where a trash can would be
/// unreadable at 18 px on this panel.
pub fn close(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(c, cx, cy, s, col, w, &[(6.0, 6.0), (18.0, 18.0)]);
    polyline(c, cx, cy, s, col, w, &[(18.0, 6.0), (6.0, 18.0)]);
}

/// A plus — "add to Up Next", the band's third button on the album and artist pages.
pub fn plus(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(c, cx, cy, s, col, w, &[(12.0, 5.0), (12.0, 19.0)]);
    polyline(c, cx, cy, s, col, w, &[(5.0, 12.0), (19.0, 12.0)]);
}

/// Undo: an arrow that comes round and points back to the left.
pub fn undo(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(c, cx, cy, s, col, w, &[(9.0, 4.5), (4.0, 9.5), (9.0, 14.5)]);
    // The shaft, then half a ring down and back.
    let bend = (0..=10).map(|i| {
        let a = (i as f32 / 10.0 - 0.5) * std::f32::consts::PI;
        (14.5 + 5.0 * a.cos(), 14.5 + 5.0 * a.sin())
    });
    let path: Vec<(f32, f32)> = std::iter::once((4.0, 9.5))
        .chain(bend)
        .chain(std::iter::once((11.0, 19.5)))
        .collect();
    polyline(c, cx, cy, s, col, w, &path);
}

/// A pushpin: a kept list.
pub fn pin(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(c, cx, cy, s, col, w, &[(8.0, 3.5), (16.0, 3.5)]);
    let body = [
        (9.5, 3.5),
        (9.5, 10.0),
        (6.5, 14.5),
        (17.5, 14.5),
        (14.5, 10.0),
        (14.5, 3.5),
    ];
    polyline(c, cx, cy, s, col, w, &body);
    polyline(c, cx, cy, s, col, w, &[(12.0, 14.5), (12.0, 21.0)]);
}

/// A magnifier — "search": a ring and a handle, stroked at the same weight as every other icon.
pub fn search(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    let ring: Vec<(f32, f32)> = (0..=20)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 20.0;
            (10.5 + 6.5 * a.cos(), 10.5 + 6.5 * a.sin())
        })
        .collect();
    polyline(c, cx, cy, s, col, w, &ring);
    polyline(c, cx, cy, s, col, w, &[(15.3, 15.3), (20.0, 20.0)]);
}

/// An open book: two pages meeting at the spine. The Library header's Audiobooks button.
pub fn book(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[
            (3.0, 5.5),
            (12.0, 8.0),
            (21.0, 5.5),
            (21.0, 18.5),
            (12.0, 21.0),
            (3.0, 18.5),
            (3.0, 5.5),
        ],
    );
    polyline(c, cx, cy, s, col, w, &[(12.0, 8.0), (12.0, 21.0)]);
}

pub fn chevron(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s).max(2);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)],
    );
}

/// Chevron pointing DOWN — "this opens a choice", beside v0.5's Library view name.
pub fn chevron_down(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s).max(2);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(5.0, 9.0), (12.0, 16.0), (19.0, 9.0)],
    );
}

/// Chevron pointing UP — "this opens upward", used on the Now Playing return bar.
pub fn chevron_up(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s).max(2);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(5.0, 16.0), (12.0, 9.0), (19.0, 16.0)],
    );
}

pub fn back(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s).max(2);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(15.0, 5.0), (8.0, 12.0), (15.0, 19.0)],
    );
}

fn circle_stroke(
    c: &mut Canvas,
    cx: f32,
    cy: f32,
    s: f32,
    x: f32,
    y: f32,
    r: f32,
    col: Rgb888,
    w: u32,
) {
    if crate::chrome::is_v5() {
        let at = pf(cx, cy, s, (x, y));
        return crate::smooth::ring(c, col, w as i32, at, r / 24.0 * s);
    }
    let center = p(cx, cy, s, x, y);
    let d = ((r * 2.0 / 24.0 * s).round() as u32).max(2);
    embedded_graphics::primitives::Circle::with_center(center, d)
        .into_styled(PrimitiveStyle::with_stroke(col, w))
        .draw(c)
        .ok();
}

fn vdisc(c: &mut Canvas, cx: f32, cy: f32, s: f32, x: f32, y: f32, r: f32, col: Rgb888) {
    if crate::chrome::is_v5() {
        let at = pf(cx, cy, s, (x, y));
        return crate::smooth::disc(c, col, at, (r / 24.0 * s).max(1.0));
    }
    let ctr = p(cx, cy, s, x, y);
    let d = ((r * 2.0 / 24.0 * s).round() as i32).max(2);
    disc(c, ctr.x, ctr.y, d, col);
}

pub fn note(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(9.0, 17.5), (9.0, 5.0), (20.0, 2.8), (20.0, 15.0)],
    );
    vdisc(c, cx, cy, s, 6.5, 17.5, 2.6, col);
    vdisc(c, cx, cy, s, 17.5, 15.0, 2.6, col);
}

pub fn radio(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    vbox(c, cx, cy, s, col, w, 3.0, 8.5, 18.0, 11.0, false);
    circle_stroke(c, cx, cy, s, 8.2, 14.0, 2.4, col, w);
    polyline(c, cx, cy, s, col, w, &[(14.0, 12.2), (18.0, 12.2)]);
    polyline(c, cx, cy, s, col, w, &[(14.0, 15.8), (18.0, 15.8)]);
    polyline(c, cx, cy, s, col, w, &[(7.0, 8.5), (17.5, 3.4)]);
}

pub fn sound(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polygon(
        c,
        cx,
        cy,
        s,
        col,
        &[
            (4.0, 9.5),
            (7.4, 9.5),
            (13.0, 4.8),
            (13.0, 19.2),
            (7.4, 14.5),
            (4.0, 14.5),
        ],
    );
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(16.0, 9.2), (17.3, 12.0), (16.0, 14.8)],
    );
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(18.6, 6.6), (20.5, 12.0), (18.6, 17.4)],
    );
}

pub fn usb(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(c, cx, cy, s, col, w, &[(12.0, 21.0), (12.0, 4.6)]);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(9.8, 6.8), (12.0, 4.0), (14.2, 6.8)],
    );
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(12.0, 14.5), (7.5, 12.0), (7.5, 9.4)],
    );
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(12.0, 12.0), (16.5, 10.0), (16.5, 7.2)],
    );
    vdisc(c, cx, cy, s, 7.5, 8.0, 1.3, col);
    vbox(c, cx, cy, s, col, w, 15.4, 5.0, 2.4, 2.4, false);
    vdisc(c, cx, cy, s, 12.0, 19.0, 1.6, col);
}

// The live player's ICON paths usb, server and hp, for v0.5's cards and tiles.

/// A computer: its screen on a foot. USB storage and USB-DAC.
pub fn monitor(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    vbox(c, cx, cy, s, col, w, 3.0, 5.0, 18.0, 12.0, false);
    polyline(c, cx, cy, s, col, w, &[(8.0, 21.0), (16.0, 21.0)]);
    polyline(c, cx, cy, s, col, w, &[(12.0, 17.0), (12.0, 21.0)]);
}

/// A media server: two boxes in a rack, each with its light.
pub fn server(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    for y in [4.0, 14.0] {
        vbox(c, cx, cy, s, col, w, 4.0, y, 16.0, 6.0, false);
        vdisc(c, cx, cy, s, 8.0, y + 3.0, 1.0, col);
    }
}

pub fn headphones(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    let mut band = vec![(4.0, 14.0)];
    band.extend(arc_pts(12.0, 12.0, 8.0, 180.0, 360.0));
    band.push((20.0, 14.0));
    polyline(c, cx, cy, s, col, w, &band);
    vbox(c, cx, cy, s, col, w, 4.0, 14.0, 3.0, 6.0, false);
    vbox(c, cx, cy, s, col, w, 17.0, 14.0, 3.0, 6.0, false);
}

/// A closed padlock: a network that wants its password.
pub fn padlock(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    vbox(c, cx, cy, s, col, w, 6.0, 11.0, 12.0, 10.0, false);
    let mut bow = vec![(8.0, 11.0)];
    bow.extend(arc_pts(12.0, 7.0, 4.0, 180.0, 360.0));
    bow.push((16.0, 11.0));
    polyline(c, cx, cy, s, col, w, &bow);
}

pub fn rx(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[
            (9.0, 7.6),
            (18.0, 15.4),
            (13.5, 19.2),
            (13.5, 4.8),
            (18.0, 8.6),
            (9.0, 16.4),
        ],
    );
    polyline(c, cx, cy, s, col, w, &[(3.0, 9.0), (3.0, 15.0)]);
    polyline(c, cx, cy, s, col, w, &[(5.6, 7.0), (5.6, 17.0)]);
}

pub fn settings(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    circle_stroke(c, cx, cy, s, 12.0, 12.0, 3.1, col, w);
    polyline(c, cx, cy, s, col, w, &[(12.0, 2.5), (12.0, 5.5)]);
    polyline(c, cx, cy, s, col, w, &[(12.0, 18.5), (12.0, 21.5)]);
    polyline(c, cx, cy, s, col, w, &[(2.5, 12.0), (5.5, 12.0)]);
    polyline(c, cx, cy, s, col, w, &[(18.5, 12.0), (21.5, 12.0)]);
    polyline(c, cx, cy, s, col, w, &[(5.3, 5.3), (7.4, 7.4)]);
    polyline(c, cx, cy, s, col, w, &[(16.6, 16.6), (18.7, 18.7)]);
    polyline(c, cx, cy, s, col, w, &[(18.7, 5.3), (16.6, 7.4)]);
    polyline(c, cx, cy, s, col, w, &[(7.4, 16.6), (5.3, 18.7)]);
}

/// A five-pointed star, filled or outlined — the rating glyph. Vector, not a codepoint: neither
/// bundled family has the star, and a character they lack sends the player to Sony's fonts
/// (`docs/DESIGN_GUIDE.md` §7).
pub fn star(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888, filled: bool) {
    let s = crate::scale::icon(s);
    // Ten points around the centre of the 24-box, outer radius 11, inner 4.6, first point up.
    let pts: Vec<(f32, f32)> = (0..10)
        .map(|k| {
            let r = if k % 2 == 0 { 11.0 } else { 4.6 };
            let a = std::f32::consts::PI * (k as f32) / 5.0 - std::f32::consts::FRAC_PI_2;
            (12.0 + r * a.cos(), 12.6 + r * a.sin())
        })
        .collect();
    if filled {
        // A fan from the centre: the star is not convex, but it is star-shaped around its centre,
        // which is all a fan needs.
        let mut fan = vec![(12.0, 12.6)];
        fan.extend(pts.iter().copied());
        fan.push(pts[0]);
        polygon(c, cx, cy, s, col, &fan);
    } else {
        let mut ring = pts.clone();
        ring.push(pts[0]);
        polyline(c, cx, cy, s, col, 1, &ring);
    }
}

/// The smart-playlist mark (the handoff's diamond lead on 5g), as an outlined diamond — vector for
/// the same reason as [`star`].
pub fn diamond(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[
            (12.0, 3.0),
            (21.0, 12.0),
            (12.0, 21.0),
            (3.0, 12.0),
            (12.0, 3.0),
        ],
    );
}

/// The drag handle (the handoff's three-bar lead on 5b): three short bars.
pub fn grip(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    for y in [7.0, 12.0, 17.0] {
        polyline(c, cx, cy, s, col, w, &[(5.0, y), (19.0, y)]);
    }
}

/// Points along a circle's arc in viewBox units: centre (x, y), radius `r`, from `a0` to `a1`
/// degrees (0 = right, 90 = down, as on the screen).
fn arc_pts(x: f32, y: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let n = 10;
    (0..=n)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            (x + r * a.cos(), y + r * a.sin())
        })
        .collect()
}

/// A folder: a tab on the top left, the body under it. The Menu's Folders row.
pub fn folder(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[
            (3.0, 19.0),
            (3.0, 5.5),
            (9.5, 5.5),
            (11.5, 8.0),
            (21.0, 8.0),
            (21.0, 19.0),
            (3.0, 19.0),
        ],
    );
}

/// Wi-Fi: three arcs over a dot, the shape every phone uses, so it needs no reading.
pub fn wifi(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    for r in [4.6, 9.2, 13.8] {
        polyline(c, cx, cy, s, col, w, &arc_pts(12.0, 19.5, r, 225.0, 315.0));
    }
    vdisc(c, cx, cy, s, 12.0, 19.0, 1.8, col);
}

/// Both radios at once: the Wi-Fi sign's two outer arcs over a Bluetooth rune in place of its dot.
pub fn link(c: &mut Canvas, cx: f32, cy: f32, s: f32, bt: Rgb888, wifi: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    for r in [9.4, 14.0] {
        polyline(c, cx, cy, s, wifi, w, &arc_pts(12.0, 16.5, r, 225.0, 315.0));
    }
    let rune = [
        (8.0, 13.2),
        (16.0, 19.6),
        (12.0, 23.0),
        (12.0, 9.8),
        (16.0, 13.2),
        (8.0, 19.6),
    ];
    polyline(c, cx, cy, s, bt, w, &rune);
}

/// A soundscape: two waves, one over the other. The Menu's Soundscapes row.
pub fn waves(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    for y in [9.0, 15.0] {
        let pts: Vec<(f32, f32)> = (0..=12)
            .map(|i| {
                let x = 3.0 + 1.5 * i as f32;
                (x, y + 2.2 * (x * std::f32::consts::PI / 6.0).sin())
            })
            .collect();
        polyline(c, cx, cy, s, col, w, &pts);
    }
}

// The soundscapes' own (the live player's ICON paths rain, wave2, wind, fire and noise; a storm is
// the rain's cloud with a bolt).

fn cloud(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let mut pts = arc_pts(7.0, 10.0, 4.0, 90.0, 270.0);
    pts.extend(arc_pts(12.5, 8.0, 5.0, 210.0, 360.0));
    pts.extend(arc_pts(17.0, 11.0, 3.0, 290.0, 450.0));
    pts.push((7.0, 14.0));
    polyline(c, cx, cy, s, col, stroke_w(s), &pts);
}

pub fn rain(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    cloud(c, cx, cy, s, col);
    for (x, y, to) in [(8.0, 18.0, 21.0), (12.0, 17.0, 21.0), (16.0, 18.0, 21.0)] {
        polyline(c, cx, cy, s, col, stroke_w(s), &[(x, y), (x, to)]);
    }
}

pub fn storm(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    cloud(c, cx, cy, s, col);
    let bolt = [(13.0, 14.5), (10.0, 18.0), (14.0, 18.0), (11.0, 22.0)];
    polyline(c, cx, cy, s, col, stroke_w(s), &bolt);
}

/// Two long waves rolling in, each a curl higher than the last.
pub fn beach(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    swell(c, cx, cy, s, col, &[8.0, 14.0, 20.0]);
}

/// Calm: two of the beach's waves.
pub fn calm(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    swell(c, cx, cy, s, col, &[9.0, 15.0]);
}

fn swell(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888, ys: &[f32]) {
    let s = crate::scale::icon(s);
    for &y in ys {
        let pts: Vec<(f32, f32)> = (0..=20)
            .map(|i| {
                let x = 2.0 + i as f32;
                (x, y - 1.8 * ((x - 2.0) * std::f32::consts::PI / 4.0).sin())
            })
            .collect();
        polyline(c, cx, cy, s, col, stroke_w(s), &pts);
    }
}

pub fn wind(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let mut up = vec![(3.0, 9.0)];
    up.extend(arc_pts(14.0, 6.0, 3.0, 90.0, -180.0));
    let mut down = vec![(3.0, 14.0)];
    down.extend(arc_pts(18.0, 17.0, 3.0, 270.0, 540.0));
    for pts in [up, down] {
        polyline(c, cx, cy, s, col, stroke_w(s), &pts);
    }
}

pub fn fire(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let mut pts = vec![(12.0, 3.0), (13.5, 7.0), (16.0, 10.0), (17.0, 13.5)];
    pts.extend(arc_pts(12.0, 15.0, 5.0, 0.0, 180.0));
    pts.extend([
        (7.5, 12.0),
        (9.0, 10.0),
        (11.0, 13.0),
        (11.0, 8.0),
        (12.0, 3.0),
    ]);
    polyline(c, cx, cy, s, col, stroke_w(s), &pts);
}

pub fn noise(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    for (x, a, b) in [
        (4.0, 8.0, 16.0),
        (8.0, 5.0, 19.0),
        (12.0, 9.0, 15.0),
        (16.0, 4.0, 20.0),
        (20.0, 8.0, 16.0),
    ] {
        polyline(c, cx, cy, s, col, stroke_w(s), &[(x, a), (x, b)]);
    }
}

/// Help: a question mark in a ring. The Menu's Help & controls row.
pub fn help(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    circle_stroke(c, cx, cy, s, 12.0, 12.0, 9.5, col, w);
    let mut hook = arc_pts(12.0, 9.6, 3.0, 180.0, 405.0);
    hook.push((12.0, 14.0));
    polyline(c, cx, cy, s, col, w, &hook);
    vdisc(c, cx, cy, s, 12.0, 17.2, 1.3, col);
}

/// Keep with next: two chain links, one through the other. The song sheet's Keep with next row.
pub fn chain(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    // Each link is a stadium on the up-right diagonal: two half circles (radius 3.4) whose
    // centres sit 3 either side of the link's middle; the pair spans about 4 to 20, as the
    // other row icons do.
    let (h, r) = (3.0 * std::f32::consts::FRAC_1_SQRT_2, 3.4);
    for (mx, my) in [(8.8, 15.2), (15.2, 8.8)] {
        let mut pts = arc_pts(mx + h, my - h, r, -135.0, 45.0);
        pts.extend(arc_pts(mx - h, my + h, r, 45.0, 225.0));
        pts.push(pts[0]);
        polyline(c, cx, cy, s, col, w, &pts);
    }
}

/// Go to artist: a head and shoulders.
pub fn person(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    circle_stroke(c, cx, cy, s, 12.0, 8.0, 3.6, col, w);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &arc_pts(12.0, 20.5, 6.8, 180.0, 360.0),
    );
}

/// Night: a crescent moon, its inner edge a second arc. The pull-down's Night row.
pub fn moon(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    // The outer circle's arc between the two points where the circles cross (14.1° and 263.6°
    // on it), then the inner circle's back between them (225° to 52.7° on that one).
    let mut pts = arc_pts(12.0, 12.0, 8.5, 14.1, 263.6);
    pts.extend(arc_pts(16.0, 8.5, 7.0, 225.0, 52.7));
    polyline(c, cx, cy, s, col, w, &pts);
}

// The live player's outline icons (its ICON paths, 2 units of 24), for v0.5's Settings and Shelf.

/// Look: a circle with a line down it.
pub fn half_circle(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    circle_stroke(c, cx, cy, s, 12.0, 12.0, 8.0, col, w);
    polyline(c, cx, cy, s, col, w, &[(12.0, 4.0), (12.0, 20.0)]);
}

/// Gestures: a phone.
pub fn phone(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    vbox(c, cx, cy, s, col, w, 7.0, 2.0, 10.0, 20.0, false);
    polyline(c, cx, cy, s, col, w, &[(11.0, 18.0), (13.0, 18.0)]);
}

/// A loudspeaker in its box.
pub fn speaker(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    vbox(c, cx, cy, s, col, w, 6.0, 2.0, 12.0, 20.0, false);
    circle_stroke(c, cx, cy, s, 12.0, 15.0, 3.2, col, w);
    vdisc(c, cx, cy, s, 12.0, 7.0, 1.3, col);
}

/// Charging: a lightning bolt, filled (two triangles overlapping in the middle).
pub fn bolt(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    polygon(c, cx, cy, s, col, &[(14.0, 2.0), (5.0, 14.0), (14.0, 14.0)]);
    polygon(
        c,
        cx,
        cy,
        s,
        col,
        &[(10.0, 22.0), (19.0, 10.0), (10.0, 10.0)],
    );
}

/// Power: a battery.
pub fn battery(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    vbox(c, cx, cy, s, col, w, 2.0, 7.0, 18.0, 10.0, false);
    polyline(c, cx, cy, s, col, w, &[(22.0, 10.0), (22.0, 14.0)]);
    vbox(c, cx, cy, s, col, w, 5.0, 10.0, 6.0, 4.0, false);
}

/// System: a crosshair.
pub fn crosshair(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    circle_stroke(c, cx, cy, s, 12.0, 12.0, 3.5, col, w);
    for (a, b) in [
        ((12.0, 2.0), (12.0, 6.0)),
        ((12.0, 18.0), (12.0, 22.0)),
        ((2.0, 12.0), (6.0, 12.0)),
        ((18.0, 12.0), (22.0, 12.0)),
    ] {
        polyline(c, cx, cy, s, col, w, &[a, b]);
    }
}

/// A clock face: Settings ▸ Clock and alarm.
pub fn clock(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    circle_stroke(c, cx, cy, s, 12.0, 12.0, 9.5, col, w);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(12.0, 6.5), (12.0, 12.0), (16.0, 14.0)],
    );
}

/// Lyrics: three lines, the last short.
pub fn lyrics(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    for (y, x1) in [(6.0, 20.0), (11.0, 20.0), (16.0, 14.0)] {
        polyline(c, cx, cy, s, col, w, &[(4.0, y), (x1, y)]);
    }
}

/// A tick (the chosen row of a pick sheet).
pub fn check(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    polyline(
        c,
        cx,
        cy,
        s,
        col,
        w,
        &[(4.0, 12.0), (9.0, 17.0), (20.0, 6.0)],
    );
}

// The moods' own (the board `PlayIt-Moods`); Calm is by the beach, the others are the soundscapes'.

/// Focus: a viewfinder's corners round a small cross.
pub fn focus(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    for pts in [
        &[(5.0, 9.0), (5.0, 5.0), (9.0, 5.0)][..],
        &[(15.0, 5.0), (19.0, 5.0), (19.0, 9.0)],
        &[(19.0, 15.0), (19.0, 19.0), (15.0, 19.0)],
        &[(9.0, 19.0), (5.0, 19.0), (5.0, 15.0)],
        &[(10.0, 12.0), (14.0, 12.0)],
        &[(12.0, 10.0), (12.0, 14.0)],
    ] {
        polyline(c, cx, cy, s, col, w, pts);
    }
}

/// `n` strokes from `r0` to `r1` round the box's middle, the first pointing up.
fn rays(c: &mut Canvas, (cx, cy): (f32, f32), s: f32, col: Rgb888, w: u32, n: u32, r: [f32; 2]) {
    for k in 0..n {
        let (y, x) = (std::f32::consts::TAU * k as f32 / n as f32).sin_cos();
        let at = |r: f32| (12.0 + r * y, 12.0 - r * x);
        polyline(c, cx, cy, s, col, w, &[at(r[0]), at(r[1])]);
    }
}

/// Uplifting: a sun, its rays clear of the disc.
pub fn sun(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    circle_stroke(c, cx, cy, s, 12.0, 12.0, 4.0, col, w);
    rays(c, (cx, cy), s, col, w, 8, [7.0, 10.0]);
}

/// Mood settings: a cog. [`settings`] is a circle with rays, which beside [`sun`] is a second sun.
pub fn gear(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    circle_stroke(c, cx, cy, s, 12.0, 12.0, 7.0, col, w);
    circle_stroke(c, cx, cy, s, 12.0, 12.0, 2.5, col, w);
    rays(c, (cx, cy), s, col, w + 2, 8, [7.5, 10.0]);
}

/// Moods and Similar songs: a short burst of sound on its line.
pub fn similar(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let s = crate::scale::icon(s);
    let w = stroke_w(s);
    for (x, a, b) in [(8.0, 7.0, 17.0), (12.0, 3.0, 21.0), (16.0, 7.0, 17.0)] {
        polyline(c, cx, cy, s, col, w, &[(x, a), (x, b)]);
    }
    for x in [3.0, 19.0] {
        polyline(c, cx, cy, s, col, w, &[(x, 12.0), (x + 2.0, 12.0)]);
    }
}
