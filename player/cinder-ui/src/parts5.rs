//! The parts a v0.5 theme can swap (`docs/PLAN_v0.5.md` Themes v2, T2): one function per part, and
//! the screens draw every one of them through here, in the variant the active theme
//! (`look::active()`) names. Cinder's own values draw exactly what the code did before T2.
//!
//! The words on a part stay with the screen that owns them (their sizes differ per screen); a part
//! draws the shape and says which ink reads on it. A part stays inside its box, so the taps do not
//! move with the variant.
//!
//! Variants built for v0.5 (the owner's picks from the parts board, 12-02): row `plain`, chip `fill`
//! (and `underline`), switch (all three, through `style::Look`), rail `thin`, toolbar `icons` and
//! `pill`, return `slim`. A theme naming another variant gets Cinder's here until it is built:
//! chip `bracket`, row `card` and `mono`'s faces, row.sel other than `wash`, play other than `disc`.
//! Not here yet: the header (`lib5::header`) and the icons (`icons`).

use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::lib5::{cover, geo, Playing, Thumbs};
use crate::look::{active, fill_round, stroke_round, ChipV, RailV, ReturnV, RowV, ToolbarV};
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
    let look = active();
    let r = look.radius.min(h / 2);
    match look.chip {
        ChipV::Fill => {
            // Off on the line colour, not the panel's: a sheet is the panel colour itself.
            let (bg, ink) = match s {
                Chip::On => (t.acc, t.acc_ink),
                Chip::Off => (t.line, t.ink),
                Chip::Idle => (t.line, t.faint),
                Chip::Asking => (t.line, t.acc),
            };
            fill_round(c, x, y, w, h, r, bg);
            return ink;
        }
        ChipV::Underline => {
            let (bar, col, ink) = match s {
                Chip::On => (3, t.acc, t.acc),
                Chip::Off => (1, t.line, t.ink),
                Chip::Idle => (1, t.line, t.faint),
                Chip::Asking => (3, t.acc, t.acc),
            };
            fill_rect(c, x, y + h - bar, w, bar, col);
            return ink;
        }
        _ if r > 0 => {
            let (on, edge, ink) = match s {
                Chip::On => (true, t.acc, t.acc_ink),
                Chip::Off => (false, t.ctrl(), t.ink),
                Chip::Idle => (false, t.line, t.faint),
                Chip::Asking => (false, t.acc, t.acc),
            };
            if on {
                fill_round(c, x, y, w, h, r, edge);
            } else {
                stroke_round(c, x, y, w, h, r, edge, 1);
            }
            return ink;
        }
        _ => {}
    }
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

/// A settings switch, its top left at (x, y): the theme's, drawn as v0.4's kit draws it.
pub fn switch(c: &mut Canvas, t: &Theme, x: i32, y: i32, on: bool) {
    crate::style::Look::switch(active(), c, t, x, y, on);
}

/// The hairline under a list row, at `y` (the row's last line); `plain` draws none.
pub fn row_rule(c: &mut Canvas, t: &Theme, x: i32, y: i32, w: i32) {
    if active().row != RowV::Plain {
        fill_rect(c, x, y, w, 1, t.line);
    }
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
    let fw = (w as f32 * progress.clamp(0.0, 1.0)) as i32;
    match active().rail {
        RailV::Line => {
            fill_rect(c, x, y, w, h, t.line);
            fill_rect(c, x, y, fw, h, t.acc);
            disc(c, x + fw, y + h / 2, thumb as u32, t.acc);
        }
        RailV::Thin => {
            // A 3 px rail through the same band, and an upright mark `thumb` tall.
            let ry = y + h / 2 - 1;
            fill_rect(c, x, ry, w, 3, t.line);
            fill_rect(c, x, ry, fw, 3, t.acc);
            fill_rect(c, x + fw - 2, y + h / 2 - thumb / 2, 4, thumb, t.acc);
        }
    }
}

/// Now Playing's toolbar from `top` to the foot of the screen: `tools` in equal slots.
pub fn toolbar(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    tools: &[crate::np5::Tool],
    top: i32,
    icon: f32,
    size: Size,
) {
    let n = tools.len().clamp(2, 5);
    let h = H as i32 - top;
    let lst = sty(
        Family::Sans,
        Weight::SemiBold,
        if size == Size::Huge { 20.0 } else { 18.0 },
        t.ink,
        0.0,
    );
    let style = active().toolbar;
    let slot = |i: usize| {
        (
            i as i32 * W as i32 / n as i32,
            (i as i32 + 1) * W as i32 / n as i32,
        )
    };
    match style {
        ToolbarV::Pill => {
            let (px, ph) = (12, (h - 20).min(64));
            let py = top + (h - ph) / 2;
            fill_round(c, px, py, W as i32 - 2 * px, ph, ph / 2, t.panel);
            for (i, tool) in tools.iter().take(n).enumerate() {
                let (x0, x1) = slot(i);
                let mx = (x0 + x1) as f32 / 2.0;
                let label = fit(f, tool.label(), &lst, (x1 - x0 - 8) as f32);
                let base = (py + ph / 2) as f32 + lst.size * 0.35;
                center(c, f, mx, base, &label, &lst);
            }
        }
        ToolbarV::Labels | ToolbarV::Icons => {
            hline(c, top, t.line);
            let icon_cy = if style == ToolbarV::Icons {
                top + h / 2
            } else {
                top + h / 2 - (icon as i32 / 2) + 2
            };
            for (i, tool) in tools.iter().take(n).enumerate() {
                let (x0, x1) = slot(i);
                if i > 0 {
                    fill_rect(c, x0, top + 1, 1, h - 1, t.line);
                }
                let mx = (x0 + x1) as f32 / 2.0;
                tool.icon(c, mx, icon_cy as f32, icon, t.dim);
                if style == ToolbarV::Labels {
                    let label = fit(f, tool.label(), &lst, (x1 - x0 - 8) as f32);
                    let base = (icon_cy + icon as i32 / 2 + 6 + lst.size as i32) as f32;
                    center(c, f, mx, base, &label, &lst);
                }
            }
        }
    }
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
    if active().ret == ReturnV::Slim {
        return slim_return(c, t, f, thumbs, size, now);
    }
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

/// `return = slim`: the bottom three quarters of the same box, the title alone, a smaller cover and
/// Play; the quarter above is the screen's own background. The taps are the box's, as for `mini`.
fn slim_return(c: &mut Canvas, t: &Theme, f: &FontSet, thumbs: &Thumbs, size: Size, now: &Playing) {
    let g = geo(size);
    let top = g.ret_top() + g.ret_h / 4;
    let h = H as i32 - top;
    fill_rect(c, 0, g.ret_top(), W as i32, top - g.ret_top(), t.bg);
    fill_rect(c, 0, top, W as i32, h, t.panel);
    fill_rect(c, 0, top, W as i32, 1, t.line);
    let mid = top + h / 2;
    let edge = g.ret_cover * 3 / 4;
    let chev = edge as f32 * 0.42;
    icons::chevron_up(c, 16.0 + chev / 2.0, mid as f32, chev, t.acc);
    let cvx = 16 + chev as i32 + 12;
    cover(c, t, thumbs, now.album, now.art, cvx, mid - edge / 2, edge);
    let play = g.play * 3 / 4;
    let px = W as i32 - 12 - play;
    let rx = (cvx + edge + 12) as f32;
    let rw = (px - 12) as f32 - rx;
    let title = if now.title.is_empty() {
        crate::i18n::text("Nothing playing")
    } else {
        now.title
    };
    let st = sty(Family::Sans, Weight::SemiBold, g.ret_title_px, t.ink, 0.0);
    let base = mid as f32 + g.ret_title_px * 0.35;
    text::draw(c, f, rx, base, &fit(f, title, &st, rw), &st);
    fill_rect(c, px, mid - play / 2, play, play, t.acc);
    let (pcx, ic) = ((px + play / 2) as f32, play as f32 * 0.4);
    if now.playing {
        icons::pause(c, pcx, mid as f32, ic, t.acc_ink);
    } else {
        icons::play(c, pcx + 2.0, mid as f32, ic, t.acc_ink);
    }
}
