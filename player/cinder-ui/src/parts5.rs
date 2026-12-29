//! The parts a v0.5 theme can swap (`docs/PLAN_v0.5.md` Themes v2, T2): one function per part, and
//! the screens draw every one of them through here, in the variant the active theme
//! (`look::active()`) names. Cinder's own values draw exactly what the code did before T2.
//!
//! The words on a part stay with the screen that owns them (their sizes differ per screen); a part
//! draws the shape and says which ink reads on it. A part stays inside its box, so the taps do not
//! move with the variant.
//!
//! Every variant a theme can name is drawn: `every_choice_shows_somewhere` (tests/theme_choices.rs) fails when one stops
//! changing any screen. The header is `lib5::header`, cover corners are `art::rounded`.

use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::lib5::{geo, Playing, Thumbs};
use crate::look::skin::{self, Part};
use crate::look::{
    active, fill_round, fill_round_top, stroke_round, ChipV, PlayV, RailV, RowV, SelV, SwitchV,
    ToolbarV,
};
use crate::np5::Size;
use crate::sheet5::CLOSE_TOP;
use crate::text::{self, Family, FontSet, TextStyle, Weight};
use crate::theme::Theme;
use crate::widgets::{center, disc, fill_rect, fit, hline, rule, stroke_rect, sty};
use embedded_graphics::pixelcolor::Rgb888;

pub(crate) mod ret;
pub use ret::RetSlots;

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
    let on = s == Chip::On;
    if let Some(d) = skin::draw(c, t, Part::Chip, (x, y, w, h), on) {
        return match s {
            // Nothing to do now: half way into its piece.
            Chip::Idle => skin::mix(d.ink.unwrap_or(t.ink), d.mid.0, 8),
            Chip::Asking => d.ink.unwrap_or(t.acc),
            _ => skin::button_words(&d, t, on),
        };
    }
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
        ChipV::Bracket => {
            // A bracket at each end, as a terminal writes a choice.
            let (col, ink) = match s {
                Chip::On => (t.acc, t.acc),
                Chip::Off => (t.ctrl(), t.ink),
                Chip::Idle => (t.line, t.faint),
                Chip::Asking => (t.acc, t.acc),
            };
            let (th, arm) = ([1, 3][usize::from(s == Chip::On)], 9.min(w / 3));
            for left in [true, false] {
                fill_rect(c, if left { x } else { x + w - th }, y, th, h, col);
                let ax = if left { x } else { x + w - arm };
                fill_rect(c, ax, y, arm, th, col);
                fill_rect(c, ax, y + h - th, arm, th, col);
            }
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

/// A box as round as `shape.radius` asks: a tile, a play button, a notice.
pub fn tile(c: &mut Canvas, (x, y, w, h): (i32, i32, i32, i32), col: Rgb888) {
    fill_round(c, x, y, w, h, active().radius.min(h / 3), col);
}

/// The outline of the same box.
pub fn tile_edge(c: &mut Canvas, (x, y, w, h): (i32, i32, i32, i32), col: Rgb888, px: i32) {
    stroke_round(c, x, y, w, h, active().radius.min(h / 3), col, px);
}

/// A button (Keep, Go back, Edit): `primary` is the one to press; the answer is its words' ink.
pub fn button(c: &mut Canvas, t: &Theme, x: i32, y: i32, w: i32, h: i32, primary: bool) -> Rgb888 {
    if let Some(d) = skin::draw(c, t, Part::Button, (x, y, w, h), primary) {
        return skin::button_words(&d, t, primary);
    }
    if primary {
        tile(c, (x, y, w, h), t.acc);
        t.acc_ink
    } else {
        tile_edge(c, (x, y, w, h), t.ctrl(), 1);
        t.ink
    }
}

/// `skin.button` over a box of another shape (a tile, a card), when the theme has it: the theme its
/// words are written in.
pub(crate) fn dressed_button(
    c: &mut Canvas,
    t: &Theme,
    rect: (i32, i32, i32, i32),
    on: bool,
) -> Option<Theme> {
    let d = skin::draw(c, t, Part::Button, rect, on)?;
    let ink = skin::button_words(&d, t, on);
    Some(Theme {
        // Its icons: in the line's ink where it names one, else the accent.
        acc: if on || d.ink.is_some() { ink } else { t.acc },
        ..d.words_in(t, ink)
    })
}

/// The Library's Shuffle bar and an album page's Play bar: `skin.shuffle`, else the theme's
/// pressed-on button, else a chosen chip. The answer is its words' ink.
pub fn shuffle(c: &mut Canvas, t: &Theme, x: i32, y: i32, w: i32, h: i32) -> Rgb888 {
    if let Some(d) = skin::draw(c, t, Part::Shuffle, (x, y, w, h), false) {
        return d.ink.unwrap_or(t.acc_ink);
    }
    match skin::dressed(Part::Button) {
        true => button(c, t, x, y, w, h, true),
        false => chip(c, t, x, y, w, h, Chip::On),
    }
}

/// The air round a card, and round the ring of a chosen row.
const CARD_IN: (i32, i32) = (6, 3);

/// What a list row stands on, before its words: `skin.row` or a card where the theme's rows are
/// cards, and the mark of the chosen one (the song playing, the choice made) as `row.sel` says.
/// The answer is the theme the row's words are written in: `t`, but for a `skin.row` with an ink.
pub fn row_back(c: &mut Canvas, t: &Theme, y: i32, h: i32, chosen: bool) -> Theme {
    let (look, (ix, iy)) = (active(), CARD_IN);
    let card = look.row == RowV::Card;
    let (x, w) = (ix, W as i32 - 2 * ix);
    let r = look.radius.min(h / 2 - iy).max(0);
    let rect = match card {
        true => (x, y + iy, w, h - 2 * iy),
        false => (0, y, W as i32, h),
    };
    let drawn = skin::draw(c, t, Part::Row, rect, chosen);
    if drawn.is_none() && card {
        fill_round(c, x, y + iy, w, h - 2 * iy, r, t.panel);
    }
    let words = drawn.as_ref().map(|d| d.words(t));
    // A chosen row with a piece of its own needs no mark, and its title is its ink.
    if let Some(d) = drawn.as_ref().filter(|d| d.on_piece) {
        let mut words = d.words(t);
        if d.ink.is_some() {
            words.acc = words.ink;
        }
        return words;
    }
    if !chosen {
        return words.unwrap_or(*t);
    }
    let mid = y + h / 2;
    match look.sel {
        // The wash covers the piece: the words are Cinder's on it.
        SelV::Wash if card => fill_round(c, x, y + iy, w, h - 2 * iy, r, t.row_sel),
        SelV::Wash => fill_rect(c, 0, y, W as i32, h, t.row_sel),
        SelV::Bar => fill_rect(c, 0, y + iy, 5, h - 2 * iy, t.acc),
        SelV::Caret => crate::icons::play(c, 10.0, mid as f32, 26.0, t.acc),
        SelV::Ring => stroke_round(c, x, y + iy, w, h - 2 * iy, r, t.acc, 2),
    }
    match look.sel {
        SelV::Wash => *t,
        _ => words.unwrap_or(*t),
    }
}

/// The colour under a row's cover.
pub fn row_ground(t: &Theme) -> Rgb888 {
    match active().row {
        RowV::Card => t.panel,
        _ => t.bg,
    }
}

/// The letters of a row's title: `row = mono` sets them in the fixed-width face.
pub fn row_family() -> Family {
    match active().row {
        RowV::Mono => Family::Mono,
        _ => Family::Sans,
    }
}

/// How wide [`switch`] is drawn: what a row keeps free for it.
pub const SWITCH_W: i32 = 52;

/// A settings switch, 52 x 30 with a 22 px knob, as `switch` says: square (the live player's), a pill
/// or a box with a tick. Callers
/// still pass the top left of the 40 x 22 `kit` box; the switch keeps that box's right edge and
/// middle.
pub fn switch(c: &mut Canvas, t: &Theme, x: i32, y: i32, on: bool) {
    let (w, h, k) = (SWITCH_W, 30, 22);
    let (x, y) = (
        x + crate::kit::SWITCH_W - w,
        y + (crate::kit::SWITCH_H - h) / 2,
    );
    if skin::draw(c, t, Part::Switch, (x, y, w, h), on).is_some() {
        return;
    }
    let edge = if on { t.acc } else { t.ctrl() };
    let look = active();
    match look.switch {
        SwitchV::Square => {}
        SwitchV::Pill => {
            fill_round(c, x, y, w, h, h / 2, edge);
            if !on {
                fill_round(c, x + 1, y + 1, w - 2, h - 2, h / 2 - 1, t.bg);
            }
            let (kx, knob) = (
                x + if on { 26 } else { 4 },
                if on { t.acc_ink } else { t.dim },
            );
            crate::icons::disc(c, kx + k / 2, y + h / 2, k, knob);
            return;
        }
        SwitchV::Check => {
            // A box at the same right edge, its tick drawn in the ink of the accent.
            let (bx, r) = (x + w - h, look.radius.min(8));
            fill_round(c, bx, y, h, h, r, edge);
            if on {
                let (a, b) = ((bx + 7, y + 15), (bx + 12, y + 20));
                for i in 0..4 {
                    for (p, n) in [((a.0, a.1), 6), ((b.0, b.1), 12)] {
                        for k in 0..n {
                            let up = if n == 12 { -k } else { k };
                            fill_rect(c, p.0 + k, p.1 + up - i, 1, 1, t.acc_ink);
                        }
                    }
                }
            } else {
                fill_round(c, bx + 2, y + 2, h - 4, h - 4, (r - 2).max(0), t.bg);
            }
            return;
        }
    }
    fill_rect(c, x, y, w, h, edge);
    fill_rect(c, x + 1, y + 1, w - 2, h - 2, if on { t.acc } else { t.bg });
    let kx = x + if on { 26 } else { 4 };
    fill_rect(c, kx, y + 4, k, k, if on { t.acc_ink } else { t.dim });
}

/// The hairline under a list row, at `y` (the row's last line); `plain` draws none.
pub fn row_rule(c: &mut Canvas, t: &Theme, x: i32, y: i32, w: i32) {
    if !matches!(active().row, RowV::Plain | RowV::Card) {
        rule(c, x, y + 1 - active().line_w, w, t.line);
    }
}

/// A button's icon and word, centred together in its box; the word shrinks before it is cut.
/// `gap` is the air between them, `pad` what stays free at each end.
#[allow(clippy::too_many_arguments)]
pub fn icon_word(
    c: &mut Canvas,
    f: &FontSet,
    (x, y, w, h): (i32, i32, i32, i32),
    (icon, tint, px): (crate::sheet5::Icon, Rgb888, i32),
    word: &str,
    mut st: crate::text::TextStyle,
    (gap, pad): (i32, i32),
) {
    let room = (w - 2 * pad - px - gap) as f32;
    st.size *= (room / crate::text::measure(f, word, &st)).min(1.0);
    let tw = crate::text::measure(f, word, &st);
    let left = x as f32 + (w as f32 - (px + gap) as f32 - tw) / 2.0;
    let cy = (y + h / 2) as f32;
    icon(c, left + px as f32 / 2.0, cy, px as f32, tint);
    crate::text::draw(
        c,
        f,
        left + (px + gap) as f32,
        cy + st.size * 0.35,
        word,
        &st,
    );
}

/// A sheet: dim what is behind, the panel from `top` down, its handle, and the bottom bar with
/// `close` ("Close", or "Done" on sheets that change a setting). Returns the y under the handle.
pub fn sheet(c: &mut Canvas, t: &Theme, f: &FontSet, top: i32, close: &str) -> i32 {
    // The veil: the screen behind at a fifth of its light, so the sheet is plainly in front.
    // Under a dressed sheet `t` may be the words' theme, its ground the piece's colour.
    let veil = match skin::dressed(Part::Sheet) {
        true => Rgb888::new(0, 0, 0),
        false => t.bg,
    };
    c.veil(0, top, veil, 200);
    let r = active().sheet_radius;
    let panel = (0, top, W as i32, H as i32 - top);
    // The panel lies under a piece too: its see-through pixels must not show the screen behind.
    fill_round_top(c, 0, top, W as i32, H as i32 - top, r, t.panel);
    let dressed = skin::draw(c, t, Part::Sheet, panel, false).is_some();
    if !dressed {
        rule(c, r, top, W as i32 - 2 * r, t.ctrl());
    }
    fill_rect(c, W as i32 / 2 - 24, top + 8, 48, 4, t.ctrl());
    if dressed {
        close_word(c, &skin::words(t, Part::Sheet), f, close);
    } else {
        sheet_foot(c, t, f, top, close);
    }
    top + 20
}

/// Rows `y..y + h` of the sheet from `top`, drawn again: what a list scrolled under them.
pub fn sheet_rows(c: &mut Canvas, t: &Theme, top: i32, y: i32, h: i32) {
    fill_rect(c, 0, y, W as i32, h, t.panel);
    if skin::dressed(Part::Sheet) {
        c.set_clip_y(y, y + h);
        skin::draw(c, t, Part::Sheet, (0, top, W as i32, H as i32 - top), false);
        c.clear_clip();
    }
}

/// The bottom bar of the sheet from `top`, with its word: drawn again over a list scrolled
/// under it.
pub fn sheet_foot(c: &mut Canvas, t: &Theme, f: &FontSet, top: i32, close: &str) {
    sheet_rows(c, t, top, CLOSE_TOP, H as i32 - CLOSE_TOP);
    if !skin::dressed(Part::Sheet) {
        hline(c, CLOSE_TOP, t.line);
    }
    close_word(c, &skin::words(t, Part::Sheet), f, close);
}

fn close_word(c: &mut Canvas, t: &Theme, f: &FontSet, close: &str) {
    center(
        c,
        f,
        W as f32 / 2.0,
        (CLOSE_TOP + 39) as f32,
        crate::i18n::text(close),
        &sty(Family::Sans, Weight::Bold, 22.0, t.ink, 0.0),
    );
}

/// A sheet's title, under the handle at `y`.
pub fn sheet_title(c: &mut Canvas, t: &Theme, f: &FontSet, y: i32, title: &str) {
    let st = sty(Family::Sans, crate::look::title_weight(), 31.0, t.ink, 0.0);
    let title = crate::look::cased(title);
    let s = fit(f, &title, &st, (W as i32 - 2 * crate::lib5::SIDE) as f32);
    text::draw(c, f, crate::lib5::SIDE as f32, (y + 32) as f32, &s, &st);
}

/// A seek bar in `style`: the rail in its box, filled to `progress`, and its thumb (always shown
/// on Now Playing: it is the thing to grab) `thumb` px across.
pub fn seek_bar(
    c: &mut Canvas,
    t: &Theme,
    style: RailV,
    (x, y, w, h): (i32, i32, i32, i32),
    progress: f32,
    thumb: i32,
) {
    let fw = (w as f32 * progress.clamp(0.0, 1.0)) as i32;
    match style {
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
        RailV::Cells => {
            // v0.4 Terminal's rail: 27 cells, the played ones in the accent.
            const CELLS: i32 = 27;
            let (cell, filled) = (
                w / CELLS,
                (progress.clamp(0.0, 1.0) * CELLS as f32).round() as i32,
            );
            for i in 0..CELLS {
                let col = if i < filled { t.acc } else { t.line };
                fill_rect(c, x + i * cell, y, cell - 2, h, col);
            }
        }
        RailV::Wave => {
            // The played part swings about the line; what is left is flat.
            let (mid, swing) = ((y + h / 2) as f32, (thumb as f32 * 0.35).max(3.0));
            fill_rect(c, x + fw, y + h / 2 - 1, w - fw, 3, t.line);
            for dx in 0..fw {
                let dy = swing * (dx as f32 * std::f32::consts::TAU / 26.0).sin();
                fill_rect(c, x + dx, (mid + dy).round() as i32 - 2, 1, 4, t.acc);
            }
            disc(c, x + fw, y + h / 2, thumb as u32, t.acc);
        }
        RailV::Ticks => {
            // A ruler: a mark every 9 px, a taller one every fifth, and where the song is.
            for i in 0..=(w - 2) / 9 {
                let (dx, tall) = (i * 9, if i % 5 == 0 { thumb } else { thumb / 2 }.max(6));
                let col = if dx <= fw { t.acc } else { t.line };
                fill_rect(c, x + dx, y + h / 2 - tall / 2, 2, tall, col);
            }
            let tall = thumb + 8;
            fill_rect(c, x + fw - 2, y + h / 2 - tall / 2, 5, tall, t.acc);
        }
        RailV::Dots => {
            const DOTS: i32 = 24;
            let d = (w / DOTS - 6).clamp(4, thumb.max(4));
            for i in 0..DOTS {
                let cx = x + d / 2 + i * (w - d) / (DOTS - 1);
                let on = cx - x <= fw;
                disc(c, cx, y + h / 2, d as u32, if on { t.acc } else { t.line });
            }
        }
        RailV::Edge => {
            // Flush: the slot's width exactly, square ends, no thumb.
            fill_rect(c, x, y, w, h, t.line);
            fill_rect(c, x, y, fw, h, t.acc);
        }
    }
}

/// Now Playing's toolbar from `top` to the foot of the screen: `tools` in equal slots.
pub fn toolbar(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    tools: &[crate::np5::Tool],
    x0: i32,
    w: i32,
    top: i32,
    icon: f32,
    size: Size,
) {
    let n = tools.len().clamp(2, 5);
    let h = H as i32 - top;
    let mut lst = crate::np5::paint::face(
        crate::look::parts::T_TOOLBAR,
        Family::Sans,
        Weight::SemiBold,
        if size == Size::Huge { 23.0 } else { 20.0 },
        t.ink,
        0.0,
    );
    let style = active().toolbar;
    let slot = |i: usize| {
        (
            x0 + i as i32 * w / n as i32,
            x0 + (i as i32 + 1) * w / n as i32,
        )
    };
    let word = |tool: &crate::np5::Tool| match style {
        ToolbarV::Caps => tool.label().to_uppercase(),
        ToolbarV::Text => tool_word(tool).to_string(),
        _ => tool.label().to_string(),
    };
    // All of the words at the size the widest is read whole at.
    let room = (w / n as i32 - 8) as f32;
    if style != ToolbarV::Icons {
        lst.size = tools
            .iter()
            .take(n)
            .map(|tool| crate::widgets::shrink(f, &word(tool), &lst, room).size)
            .fold(lst.size, f32::min);
    }
    match style {
        ToolbarV::Pill => {
            let (px, ph) = (12, (h - 20).min(64));
            let py = top + (h - ph) / 2;
            fill_round(c, x0 + px, py, w - 2 * px, ph, ph / 2, t.panel);
            for (i, tool) in tools.iter().take(n).enumerate() {
                let (x0, x1) = slot(i);
                let mx = (x0 + x1) as f32 / 2.0;
                let base = (py + ph / 2) as f32 + lst.size * 0.35;
                say(c, f, mx, base, &word(tool), &lst, (x1 - x0 - 8) as f32);
            }
        }
        ToolbarV::Labels | ToolbarV::Icons | ToolbarV::Caps | ToolbarV::Text => {
            // The screen's width: shuffle, like and repeat may share the bar (`extras = toolbar`).
            rule(c, 0, top, W as i32, t.line);
            let words = matches!(style, ToolbarV::Caps | ToolbarV::Text);
            // Alone, an icon has the bar's height to itself; over a word it gives some of it up.
            let (icon, icon_cy) = if style != ToolbarV::Labels {
                (icon, top + h / 2)
            } else {
                let icon = (icon * 0.7).round();
                (icon, top + h / 2 - (icon as i32 / 2) + 2)
            };
            for (i, tool) in tools.iter().take(n).enumerate() {
                let (x0, x1) = slot(i);
                if i > 0 && style != ToolbarV::Icons {
                    fill_rect(c, x0, top + 1, 1, h - 1, t.line);
                }
                let mx = (x0 + x1) as f32 / 2.0;
                let room = (x1 - x0 - 8) as f32;
                if words {
                    let base = icon_cy as f32 + lst.size * 0.35;
                    say(c, f, mx, base, &word(tool), &lst, room);
                    continue;
                }
                tool.icon(c, mx, icon_cy as f32, icon, t.ink);
                if style == ToolbarV::Labels {
                    let base = (icon_cy + icon as i32 / 2 + 6 + lst.size as i32) as f32;
                    say(c, f, mx, base, &word(tool), &lst, room);
                }
            }
        }
    }
}

/// A toolbar word round `mx`, cut to its own slot: [`center`] would cut it to the screen's
/// margin too, and the two end slots are near it.
fn say(c: &mut Canvas, f: &FontSet, mx: f32, base: f32, s: &str, st: &TextStyle, room: f32) {
    let s = fit(f, s, st, room);
    let w = text::measure(f, &s, st);
    text::draw(c, f, mx - w / 2.0, base, &s, st);
}

/// A tool's short bracket word (`toolbar = text`): ASCII, never translated.
fn tool_word(t: &crate::np5::Tool) -> &'static str {
    match t.token() {
        "library" => "[LIB]",
        "upnext" => "[QUEUE]",
        "bluetooth" => "[BT]",
        "places" => "[PLACES]",
        "sound" => "[EQ]",
        "sleep" => "[SLEEP]",
        "lyrics" => "[LYRICS]",
        "settings" => "[SET]",
        "shelf" => "[SHELF]",
        "radio" => "[RADIO]",
        _ => "[?]",
    }
}

/// True when the theme draws the transport as words (`play = text`): the screen calls
/// [`transport_word`] for each control instead of its icon.
pub fn words_transport() -> bool {
    active().play == PlayV::Text
}

/// What Play/Pause shows: what a tap on it does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sign {
    Play,
    Pause,
    /// USB-DAC and the Bluetooth receiver: the other device has the transport, so all a tap here
    /// can do is end it.
    Stop,
}

impl Sign {
    pub fn of(playing: bool, ends: bool) -> Sign {
        match (ends, playing) {
            (true, _) => Sign::Stop,
            (_, true) => Sign::Pause,
            _ => Sign::Play,
        }
    }

    pub fn draw(self, c: &mut Canvas, cx: f32, cy: f32, px: f32, ink: Rgb888) {
        match self {
            Sign::Play => icons::play(c, cx, cy, px, ink),
            Sign::Pause => icons::pause(c, cx, cy, px, ink),
            Sign::Stop => icons::stop(c, cx, cy, px, ink),
        }
    }
}

/// One transport control as its ASCII word, centred on (`cx`, `cy`); `on` is shuffle, repeat or
/// like being on (accent), `sign` is what Play/Pause does. Play/Pause is always ink.
#[allow(clippy::too_many_arguments)]
pub fn transport_word(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    hit: crate::now_playing::Hit,
    cx: i32,
    cy: f32,
    px: f32,
    on: bool,
    sign: Sign,
) {
    use crate::now_playing::Hit;
    let (word, col) = match hit {
        Hit::Shuffle => ("[SHUF]", if on { t.acc } else { t.dim }),
        Hit::Prev => ("[|<<]", t.ink),
        Hit::PlayPause => {
            let word = match sign {
                Sign::Play => "> PLAY",
                Sign::Pause => "|| PAUSE",
                Sign::Stop => "[] STOP",
            };
            (word, t.ink)
        }
        Hit::Next => ("[>>]", t.ink),
        Hit::Repeat => ("[RPT]", if on { t.acc } else { t.dim }),
        Hit::Like => ("[LIKED]", if on { t.acc } else { t.dim }),
        _ => return,
    };
    let st = sty(Family::Sans, Weight::SemiBold, px, col, 0.0);
    // Whole, and moved in from the edge rather than cut: `[SHUF]` sits near it.
    let w = text::measure(f, word, &st);
    let x = (cx as f32 - w / 2.0).clamp(8.0, (W as f32 - 8.0 - w).max(8.0));
    text::draw(c, f, x, cy + px * 0.35, word, &st);
}

/// Now Playing's Play/Pause: a disc `d` across at (cx, cy), the sign `icon` px.
pub fn play(c: &mut Canvas, t: &Theme, cx: i32, cy: f32, d: i32, icon: f32, sign: Sign) {
    // The theme's `play`: a disc, a ring (the icon in the accent), or a square.
    let ink = match active().play {
        PlayV::Ring => {
            disc(c, cx, cy as i32, d as u32, t.acc);
            disc(c, cx, cy as i32, (d - 6).max(1) as u32, t.bg);
            t.acc
        }
        PlayV::Square => {
            let s = d * 7 / 8;
            fill_rect(c, cx - s / 2, cy as i32 - s / 2, s, s, t.acc);
            t.acc_ink
        }
        PlayV::Disc | PlayV::Text => {
            disc(c, cx, cy as i32, d as u32, t.acc);
            t.acc_ink
        }
    };
    sign.draw(c, cx as f32, cy, icon, ink);
}

/// The return bar, at the foot of every screen but Now Playing or under the header when a theme
/// says so (`ret::lay` places its parts): `list` is where the screen's list starts.
pub fn return_bar(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    size: Size,
    list: i32,
    now: &Playing,
) {
    ret::draw(c, t, f, thumbs, size, geo(size).bar_y(list), now);
}

#[cfg(test)]
mod toolbar_tests {
    use super::*;
    use crate::np5::Tool;

    /// "Library" sits in the first slot, 8 px from the panel's side: it is read whole.
    #[test]
    fn the_end_slots_words_are_not_cut_at_the_screens_margin() {
        let _scale = text::scale_guard();
        let f = FontSet::load();
        for style in [ToolbarV::Labels, ToolbarV::Pill, ToolbarV::Caps] {
            let d = crate::look::DataLook {
                toolbar: style,
                ..Default::default()
            };
            crate::look::with_active(&d, || {
                let mut c = Canvas::new();
                c.track_text();
                let t = Theme::day();
                // Five slots are 96 px: the two at the sides are the narrowest to the margin.
                use Tool::{Bluetooth, Library, Places};
                let tools = [Bluetooth, Library, Places, Library, Bluetooth];
                toolbar(&mut c, &t, &f, &tools, 0, W as i32, 700, 38.0, Size::Huge);
                let runs = c.text_runs();
                let cut: Vec<_> = runs.iter().filter(|r| r.contains('…')).collect();
                assert_eq!(runs.len(), 5, "{style:?}");
                // Cut to the slot (88 px), not to what the margin leaves of it (52).
                assert!(
                    cut.iter().all(|r| r.chars().count() > 5),
                    "{style:?}: {runs:?}"
                );
            });
        }
    }
}
