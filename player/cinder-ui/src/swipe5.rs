//! A list row that follows the finger (the canvas's `slideOf`): the row slides by the drag and the
//! layer it uncovers says what letting go will do, turning accent once the drag is far enough.
//! The rows themselves are not touched: after the screen is drawn, the row's band is lifted,
//! the layer painted in its place and the band put back shifted (`paint`).

use crate::canvas::{Canvas, W};
use crate::lib5;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{fill_rect, sty};

/// The most a row travels, and the travel at which it arms: the shell acts at the same 60 px.
pub const MAX: i32 = 200;
pub const ARM: i32 = 60;

/// What the two directions do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A song, album or playlist row: right adds it to Up Next, left plays it next.
    Add,
    /// The listener swapped the two Library gestures.
    Swapped,
    /// An Up Next row: right plays it next, left takes it out.
    Up,
}

impl Kind {
    /// Drawing and release agree even if the finger changes direction.
    pub fn plays_next(self, right: bool) -> bool {
        match self {
            Self::Add => !right,
            Self::Swapped | Self::Up => right,
        }
    }
}

/// The finger's travel as the row's offset.
pub fn offset(dx: i32) -> i32 {
    dx.clamp(-MAX, MAX)
}

pub fn armed(dx: i32) -> bool {
    dx.abs() >= ARM
}

/// The layer's words and icon for a drag of `dx`.
fn word(kind: Kind, dx: i32) -> &'static str {
    let t = crate::i18n::text;
    match (kind, kind.plays_next(dx > 0)) {
        (_, true) => t("Play next"),
        (Kind::Up, false) => t("Remove"),
        (_, false) => t("Add to Up Next"),
    }
}

/// The row band (y, h) of Library row under `y`; None in a grid, whose cells do not slide.
pub fn lib_band(
    size: crate::np5::Size,
    st: &lib5::State,
    rows: &lib5::Order,
    y: i32,
) -> Option<(i32, i32)> {
    if st.shown_layout() == lib5::Layout::Grid || y < lib_clip(size, st).0 {
        return None;
    }
    // Where the first row stands, past what a layout puts above it and under its headings.
    let top = lib5::rows_top(size, st) - st.scroll_px;
    let k = rows.row_at(size, st, y - top);
    Some((top + rows.top_of(size, st, k), lib5::line(size, st).h))
}

/// Where the rows show: between what heads the list and what is under it.
pub fn lib_clip(size: crate::np5::Size, st: &lib5::State) -> (i32, i32) {
    lib5::rows_room(size, st)
}

/// Lift the band, paint the layer, put the band back `dx` over. `clip` is where rows show.
pub fn paint(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    (y, h): (i32, i32),
    clip: (i32, i32),
    dx: i32,
    kind: Kind,
) {
    let (a, b) = (
        y.max(clip.0).max(0),
        (y + h).min(clip.1).min(crate::canvas::H as i32),
    );
    if dx == 0 || a >= b {
        return;
    }
    let w = W;
    let saved = c.buf[a as usize * w..b as usize * w].to_vec();
    let (bg, ink) = if armed(dx) {
        (t.acc, t.acc_ink)
    } else {
        (t.panel, t.dim)
    };
    fill_rect(c, 0, a, W as i32, b - a, bg);
    // The layer's words sit at the edge the row left, as the canvas has them.
    let words = word(kind, dx);
    let st = sty(Family::Sans, Weight::Bold, 22.0, ink, 0.0);
    let (icon, gap) = (24.0, 10.0);
    let group = icon + gap + text::measure(f, words, &st);
    let left = if dx > 0 {
        24.0
    } else {
        W as f32 - 24.0 - group
    };
    let cy = y + h / 2;
    c.set_clip_y(a, b);
    let ic = (left + icon / 2.0, cy as f32);
    match (kind, kind.plays_next(dx > 0)) {
        (_, true) => crate::icons::queue_next(c, ic.0, ic.1, icon, ink),
        (Kind::Up, false) => crate::icons::close(c, ic.0, ic.1, icon, ink),
        (_, false) => crate::icons::plus(c, ic.0, ic.1, icon, ink),
    }
    text::draw(c, f, left + icon + gap, (cy + 8) as f32, words, &st);
    c.clear_clip();
    for row in a as usize..b as usize {
        let src = &saved[(row - a as usize) * w..][..w];
        let dst = &mut c.buf[row * w..][..w];
        let (from, to) = if dx > 0 {
            (0, w - dx as usize)
        } else {
            ((-dx) as usize, w)
        };
        if from < to {
            let at = if dx > 0 { dx as usize } else { 0 };
            dst[at..at + (to - from)].copy_from_slice(&src[from..to]);
        }
    }
}

/// The card's height, and the Undo button's width.
pub const NOTE_H: i32 = 64;
const UNDO_W: i32 = 112;
const SIDE: i32 = 16;

/// The canvas's queue note: what was added, where it went, and Undo. Its foot is 12 px above `bot`.
pub fn note(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    bot: i32,
    (title, sub): (&str, &str),
    undo: &str,
) {
    let (x, y, w) = (SIDE, bot - 12 - NOTE_H, W as i32 - 2 * SIDE);
    fill_rect(c, x, y, w, NOTE_H, t.ink);
    let room = (w - UNDO_W - 24) as f32;
    let (a, b) = (
        sty(Family::Sans, Weight::Bold, 21.0, t.bg, 0.0),
        sty(Family::Sans, Weight::Regular, 17.0, t.bg, 0.0),
    );
    text::draw(
        c,
        f,
        (x + 16) as f32,
        (y + 28) as f32,
        &crate::widgets::fit(f, title, &a, room),
        &a,
    );
    text::draw(
        c,
        f,
        (x + 16) as f32,
        (y + 52) as f32,
        &crate::widgets::fit(f, sub, &b, room),
        &b,
    );
    let u = sty(Family::Sans, Weight::Bold, 19.0, t.bg, 0.0);
    let ux = x + w - UNDO_W / 2;
    crate::widgets::center(c, f, ux as f32, (y + 38) as f32, undo, &u);
    let half = (text::measure(f, undo, &u) / 2.0) as i32;
    fill_rect(c, ux - half, y + 43, 2 * half, 2, t.bg);
}

/// A tap on [`note`]'s Undo.
pub fn note_hit(bot: i32, x: i32, y: i32) -> bool {
    let (top, right) = (bot - 12 - NOTE_H, W as i32 - SIDE);
    (top..bot - 12).contains(&y) && (right - UNDO_W..right).contains(&x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn travel_clamps_and_arms_at_sixty() {
        assert_eq!((offset(300), offset(-300), offset(40)), (200, -200, 40));
        assert!(!armed(59) && armed(60) && armed(-60));
    }

    #[test]
    fn the_layer_names_each_direction() {
        assert_eq!(word(Kind::Add, 10), "Add to Up Next");
        assert_eq!(word(Kind::Add, -10), "Play next");
        assert_eq!(word(Kind::Swapped, 10), "Play next");
        assert_eq!(word(Kind::Swapped, -10), "Add to Up Next");
        assert_eq!(word(Kind::Up, 10), "Play next");
        assert_eq!(word(Kind::Up, -10), "Remove");
    }

    #[test]
    fn the_band_moves_over_and_the_layer_shows() {
        let (t, f) = (crate::theme::Theme::day(), crate::text::FontSet::load());
        let mut c = Canvas::new();
        let w = W;
        c.buf.fill(0x00ff_0000);
        paint(&mut c, &t, &f, (100, 80), (0, 800), 100, Kind::Add);
        // Under the row's old left edge: the layer; where it landed: the row's pixels; outside: untouched.
        assert_ne!(c.buf[110 * w + 5], 0x00ff_0000);
        assert_eq!(c.buf[110 * w + 300], 0x00ff_0000);
        assert_eq!(c.buf[90 * w + 5], 0x00ff_0000);
        // Clipped out entirely: nothing changes.
        let before = c.buf.clone();
        paint(&mut c, &t, &f, (100, 80), (400, 800), 100, Kind::Add);
        assert_eq!(c.buf, before);
    }
}
