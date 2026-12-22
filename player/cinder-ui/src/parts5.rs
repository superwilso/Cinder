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
use crate::lib5::{geo, Playing, Thumbs};
use crate::look::{
    active, fill_round, fill_round_top, stroke_round, ChipV, PlayV, RailV, RowV, ToolbarV,
};
use crate::np5::Size;
use crate::sheet5::CLOSE_TOP;
use crate::text::{self, Family, FontSet, Weight};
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

/// A settings switch, 52 x 30 with a 22 px knob and square corners (the live player's). Callers
/// still pass the top left of the 40 x 22 `kit` box; the switch keeps that box's right edge and
/// middle.
pub fn switch(c: &mut Canvas, t: &Theme, x: i32, y: i32, on: bool) {
    let (w, h, k) = (52, 30, 22);
    let (x, y) = (
        x + crate::kit::SWITCH_W - w,
        y + (crate::kit::SWITCH_H - h) / 2,
    );
    let edge = if on { t.acc } else { t.ctrl() };
    fill_rect(c, x, y, w, h, edge);
    fill_rect(c, x + 1, y + 1, w - 2, h - 2, if on { t.acc } else { t.bg });
    let kx = x + if on { 26 } else { 4 };
    fill_rect(c, kx, y + 4, k, k, if on { t.acc_ink } else { t.dim });
}

/// The hairline under a list row, at `y` (the row's last line); `plain` draws none.
pub fn row_rule(c: &mut Canvas, t: &Theme, x: i32, y: i32, w: i32) {
    if active().row != RowV::Plain {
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
    c.veil(0, top, t.bg, 200);
    let r = active().sheet_radius;
    fill_round_top(c, 0, top, W as i32, H as i32 - top, r, t.panel);
    rule(c, r, top, W as i32 - 2 * r, t.ctrl());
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
        &sty(Family::Sans, Weight::Bold, 22.0, t.ink, 0.0),
    );
}

/// A sheet's title, under the handle at `y`.
pub fn sheet_title(c: &mut Canvas, t: &Theme, f: &FontSet, y: i32, title: &str) {
    let st = sty(Family::Sans, Weight::ExtraBold, 31.0, t.ink, 0.0);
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
    let lst = crate::np5::paint::face(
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
    match style {
        ToolbarV::Pill => {
            let (px, ph) = (12, (h - 20).min(64));
            let py = top + (h - ph) / 2;
            fill_round(c, x0 + px, py, w - 2 * px, ph, ph / 2, t.panel);
            for (i, tool) in tools.iter().take(n).enumerate() {
                let (x0, x1) = slot(i);
                let mx = (x0 + x1) as f32 / 2.0;
                let label = fit(f, tool.label(), &lst, (x1 - x0 - 8) as f32);
                let base = (py + ph / 2) as f32 + lst.size * 0.35;
                center(c, f, mx, base, &label, &lst);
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
                if words {
                    let word = match style {
                        ToolbarV::Caps => tool.label().to_uppercase(),
                        _ => tool_word(tool).to_string(),
                    };
                    // Fitted to its own slot, not the screen's margin: the last word sits near it.
                    let word = fit(f, &word, &lst, (x1 - x0 - 8) as f32);
                    let ww = text::measure(f, &word, &lst);
                    let base = icon_cy as f32 + lst.size * 0.35;
                    text::draw(c, f, mx - ww / 2.0, base, &word, &lst);
                    continue;
                }
                tool.icon(c, mx, icon_cy as f32, icon, t.ink);
                if style == ToolbarV::Labels {
                    let label = fit(f, tool.label(), &lst, (x1 - x0 - 8) as f32);
                    let base = (icon_cy + icon as i32 / 2 + 6 + lst.size as i32) as f32;
                    center(c, f, mx, base, &label, &lst);
                }
            }
        }
    }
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
