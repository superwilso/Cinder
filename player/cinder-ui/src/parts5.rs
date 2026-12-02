//! The parts a v0.5 theme can swap (`docs/PLAN_v0.5.md` Themes v2, T2): one function per part, and
//! the screens draw every one of them through here. Each draws exactly what Cinder's own theme
//! shows; a theme's variant of a part will change it on every screen at once.
//!
//! The words on a part stay with the screen that owns them (their sizes differ per screen); a part
//! draws the shape and says which ink reads on it.
//!
//! Not here yet, each already drawn in one place: the header (`lib5::header`), the toolbar (in
//! `np5::render`), a plain row's line, and the icons (`icons`). They move in when a theme first
//! offers a variant of them.

use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::lib5::{cover, geo, Playing, Thumbs};
use crate::np5::Size;
use crate::sheet5::CLOSE_TOP;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center, disc, fill_rect, fit, hline, stroke_rect, sty};
use embedded_graphics::pixelcolor::Rgb888;

/// What a chip (a pill, a choice, a segment) shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Chip {
    /// Chosen, or the main action: filled.
    On,
    /// Tappable, not chosen: outlined.
    Off,
    /// Nothing to do now: a fainter outline.
    Idle,
    /// Tapped once and asking before it acts (Up Next's Clear).
    Asking,
}

/// A chip's box; the answer is the ink its words go in.
pub fn chip(c: &mut Canvas, t: &Theme, x: i32, y: i32, w: i32, h: i32, s: Chip) -> Rgb888 {
    match s {
        Chip::On => {
            fill_rect(c, x, y, w, h, t.acc);
            t.acc_ink
        }
        Chip::Off => {
            stroke_rect(c, x, y, w, h, t.ctrl(), 1);
            t.ink
        }
        Chip::Idle => {
            stroke_rect(c, x, y, w, h, t.line, 1);
            t.faint
        }
        Chip::Asking => {
            stroke_rect(c, x, y, w, h, t.acc, 1);
            t.acc
        }
    }
}

/// A button (Keep, Go back, Edit): `primary` is the one to press; the answer is its words' ink.
pub fn button(c: &mut Canvas, t: &Theme, x: i32, y: i32, w: i32, h: i32, primary: bool) -> Rgb888 {
    if primary {
        fill_rect(c, x, y, w, h, t.acc);
        t.acc_ink
    } else {
        stroke_rect(c, x, y, w, h, t.ctrl(), 1);
        t.ink
    }
}

/// The marked row: the song playing, the choice made.
pub fn chosen_row(c: &mut Canvas, t: &Theme, x: i32, y: i32, w: i32, h: i32) {
    fill_rect(c, x, y, w, h, t.row_sel);
}

/// A settings switch, its top left at (x, y).
pub fn switch(c: &mut Canvas, t: &Theme, x: i32, y: i32, on: bool) {
    crate::kit::switch(c, t, x, y, on);
}

/// A sheet: dim what is behind, the panel from `top` down, its handle, and the bottom bar with
/// `close` ("Close", or "Done" on sheets that change a setting). Returns the y under the handle.
pub fn sheet(c: &mut Canvas, t: &Theme, f: &FontSet, top: i32, close: &str) -> i32 {
    // The veil: the screen behind at a fifth of its light, so the sheet is plainly in front.
    c.veil(0, top, t.bg, 200);
    fill_rect(c, 0, top, W as i32, H as i32 - top, t.panel);
    hline(c, top, t.ctrl());
    fill_rect(c, W as i32 / 2 - 24, top + 8, 48, 4, t.ctrl());
    sheet_foot(c, t, f, close);
    top + 20
}

/// A sheet's bottom bar with its word, drawn again over a list scrolled under it.
pub fn sheet_foot(c: &mut Canvas, t: &Theme, f: &FontSet, close: &str) {
    fill_rect(c, 0, CLOSE_TOP, W as i32, H as i32 - CLOSE_TOP, t.panel);
    hline(c, CLOSE_TOP, t.line);
    center(
        c,
        f,
        W as f32 / 2.0,
        (CLOSE_TOP + 39) as f32,
        crate::i18n::text(close),
        &sty(Family::Sans, Weight::Bold, crate::scale::ROW, t.ink, 0.0),
    );
}

/// A sheet's title, under the handle at `y`.
pub fn sheet_title(c: &mut Canvas, t: &Theme, f: &FontSet, y: i32, title: &str) {
    let st = sty(Family::Sans, Weight::ExtraBold, 28.0, t.ink, 0.0);
    let s = fit(f, title, &st, (W as i32 - 2 * crate::lib5::SIDE) as f32);
    text::draw(c, f, crate::lib5::SIDE as f32, (y + 32) as f32, &s, &st);
}

/// Now Playing's seek bar: the rail `h` tall, filled to `progress`, and its thumb (always shown:
/// it is the thing to grab) `thumb` px across.
#[allow(clippy::too_many_arguments)]
pub fn seek_bar(
    c: &mut Canvas,
    t: &Theme,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    progress: f32,
    thumb: i32,
) {
    fill_rect(c, x, y, w, h, t.line);
    let fw = (w as f32 * progress.clamp(0.0, 1.0)) as i32;
    fill_rect(c, x, y, fw, h, t.acc);
    disc(c, x + fw, y + h / 2, thumb as u32, t.acc);
}

/// Now Playing's Play/Pause: a disc `d` across at (cx, cy), the sign `icon` px.
pub fn play(c: &mut Canvas, t: &Theme, cx: i32, cy: f32, d: i32, icon: f32, playing: bool) {
    disc(c, cx, cy as i32, d as u32, t.acc);
    if playing {
        icons::pause(c, cx as f32, cy, icon, t.acc_ink);
    } else {
        icons::play(c, cx as f32, cy, icon, t.acc_ink);
    }
}

/// The return bar at the foot of every screen but Now Playing: up chevron, the cover, the song and
/// its artist, and Play/Pause.
pub fn return_bar(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    size: Size,
    now: &Playing,
) {
    let g = geo(size);
    let rt = g.ret_top();
    fill_rect(c, 0, rt, W as i32, g.ret_h, t.panel);
    fill_rect(c, 0, rt, W as i32, 1, t.line);
    let rmid = rt + g.ret_h / 2;
    let chev = g.ret_cover as f32 * 0.42;
    icons::chevron_up(c, 16.0 + chev / 2.0, rmid as f32, chev, t.acc);
    let cvx = 16 + chev as i32 + 12;
    let cvy = rmid - g.ret_cover / 2;
    cover(c, t, thumbs, now.album, now.art, cvx, cvy, g.ret_cover);
    let rx = (cvx + g.ret_cover + 12) as f32;
    let rw = (W as i32 - g.ret_h - 12) as f32 - rx;
    let title = if now.title.is_empty() {
        crate::i18n::text("Nothing playing")
    } else {
        now.title
    };
    let rts = sty(Family::Sans, Weight::SemiBold, g.ret_title_px, t.ink, 0.0);
    text::draw(c, f, rx, (rmid - 4) as f32, &fit(f, title, &rts, rw), &rts);
    let rss = sty(Family::Sans, Weight::Regular, g.ret_sub_px, t.dim, 0.0);
    text::draw(
        c,
        f,
        rx,
        (rmid + 20) as f32,
        &fit(f, now.artist, &rss, rw),
        &rss,
    );
    let px = W as i32 - g.ret_h + (g.ret_h - g.play) / 2;
    fill_rect(c, px, rmid - g.play / 2, g.play, g.play, t.acc);
    let (pcx, ic) = ((px + g.play / 2) as f32, g.play as f32 * 0.4);
    if now.playing {
        icons::pause(c, pcx, rmid as f32, ic, t.acc_ink);
    } else {
        icons::play(c, pcx + 2.0, rmid as f32, ic, t.acc_ink);
    }
}
