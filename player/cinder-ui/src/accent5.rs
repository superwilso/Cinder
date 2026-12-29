//! Look ▸ Colours ▸ the last dot: any colour as the accent (owner's pick A, 12-22). The page is one
//! settings row ([`crate::set5::Kind::Accents`]): what an accent colours at the top, then every colour.
//!
//! A colour offered here is made for the palette under it: moved lighter or darker until it stands out
//! from the background as much as its place in the grid asks. So nothing on the page is unreadable, on a
//! dark palette or a light one, and `palette::problems` passes for all of them (tested).

use crate::canvas::{Canvas, W};
use crate::np5::Size;
use crate::palette::{contrast, luminance};
use crate::parts5;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::{rgb, AccentTokens, Theme, Tokens};
use crate::widgets::{center, disc, fill_rect, fit, stroke_rect, sty};
use embedded_graphics::pixelcolor::Rgb888;

/// Across: red, orange, yellow, green, teal, blue, violet, pink. The last row is greys.
const HUES: [u32; 8] = [
    0xff726b, 0xfe781e, 0xce9c09, 0x6cbd2e, 0x00c193, 0x12b2f4, 0x9c95fe, 0xef6dc9,
];
/// Down: how much a row's colours stand out from the background, and how much grey is in them.
const ROWS: [(f32, f32); 6] = [
    (13.0, 0.0),
    (10.0, 0.0),
    (7.5, 0.0),
    (5.6, 0.0),
    (4.0, 0.0),
    (5.6, 0.55),
];
pub const COLS: usize = HUES.len();
/// How many colours the page has.
pub const COUNT: usize = COLS * (ROWS.len() + 1);
/// What every accent keeps from the background, a little over the floor (`palette::DAY`): the wash of a
/// chosen row is lighter than the background, and the accent has to stand out from that too.
const LEAST: f32 = 3.7;
/// The same at night, of the colours before the night dim. Cinder's amber there is 2.3.
const NIGHT: f32 = 2.6;

fn mix(a: u32, b: u32, k: f32) -> u32 {
    let m = |s: u32| {
        let (a, b) = ((a >> s & 255) as f32, (b >> s & 255) as f32);
        (((a + (b - a) * k).round() as u32) & 255) << s
    };
    m(16) | m(8) | m(0)
}

/// `c` lighter or darker, whichever it takes, until it stands out from `bg` by `want`, or by as much as
/// white or black does.
pub(crate) fn at_contrast(c: u32, bg: u32, want: f32) -> u32 {
    let (dark, on) = (luminance(rgb(bg)) < 0.18, rgb(bg));
    // From the background's end of the scale to the far one, through `c`: contrast only grows.
    let (near, far) = if dark {
        (0x000000, 0xffffff)
    } else {
        (0xffffff, 0x000000)
    };
    let at = |k: f32| match k < 0.5 {
        true => mix(near, c, k * 2.0),
        false => mix(c, far, k * 2.0 - 1.0),
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..12 {
        let k = (lo + hi) / 2.0;
        if contrast(rgb(at(k)), on) < want {
            lo = k;
        } else {
            hi = k;
        }
    }
    at(hi)
}

/// The colours of the page on `t`'s background, row by row.
pub fn grid(t: &Tokens) -> Vec<u32> {
    let bg = t.day.bg;
    let most = contrast(rgb(t.day.ink), rgb(bg));
    let hues = ROWS.iter().flat_map(|&(want, grey)| {
        HUES.iter()
            .map(move |&h| at_contrast(mix(h, 0x808080, grey), bg, want.min(most)))
    });
    let greys = (0..COLS).map(|i| {
        let want = most * (LEAST / most).powf(i as f32 / (COLS - 1) as f32);
        at_contrast(mix(t.day.ink, 0x808080, 0.5), bg, want)
    });
    hues.chain(greys).collect()
}

fn accent(c: u32, bg: u32, least: f32) -> AccentTokens {
    let acc = match contrast(rgb(c), rgb(bg)) >= least {
        true => c,
        false => at_contrast(c, bg, least),
    };
    let on = |i: u32| contrast(rgb(i), rgb(acc));
    let dark = mix(acc, 0x000000, 0.9);
    AccentTokens {
        acc,
        acc_ink: if on(dark) >= on(0xffffff) {
            dark
        } else {
            0xffffff
        },
        row_sel: mix(bg, acc, 0.07),
    }
}

/// `t` with `c` as its accent, day and night, as near to `c` as can be read there.
pub fn wear(t: &Tokens, c: u32) -> Tokens {
    Tokens {
        accent: Some((
            accent(c, t.day.bg, LEAST),
            accent(at_contrast(c, t.night.bg, NIGHT), t.night.bg, NIGHT),
        )),
        ..*t
    }
}

// ── The page ────────────────────────────────────────────────────────────────────────────────

/// The sample over the grid, and a colour's box.
const SAMPLE_H: i32 = 208;
const CELL: (i32, i32) = (52, 56);
const GAP: i32 = 2;

pub fn height(n: usize) -> i32 {
    SAMPLE_H + 16 + n.div_ceil(COLS) as i32 * (CELL.1 + GAP) + 12
}

pub const CELL_H: i32 = CELL.1;

/// Each colour's (x, y, w) in the row.
pub fn cells(n: usize) -> Vec<(i32, i32, i32)> {
    let x0 = (W as i32 - COLS as i32 * (CELL.0 + GAP) + GAP) / 2;
    let at = |i: usize| ((i % COLS) as i32, (i / COLS) as i32);
    (0..n)
        .map(at)
        .map(|(c, r)| {
            (
                x0 + c * (CELL.0 + GAP),
                SAMPLE_H + 16 + r * (CELL.1 + GAP),
                CELL.0,
            )
        })
        .collect()
}

/// The page at `y`: a playing row, a seek bar, a button and a switch in the accent, then the colours.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    y: i32,
    (label, sub): (&str, &str),
    cols: &[Rgb888],
    sel: Option<usize>,
) {
    let side = crate::lib5::SIDE;
    let (tp, sp) = if size == Size::Huge {
        (30.0, 24.0)
    } else {
        (27.0, 21.0)
    };
    let row = parts5::row_back(c, t, y, 84, true);
    let room = (W as i32 - 2 * side - 44) as f32;
    let st = sty(parts5::row_family(), Weight::SemiBold, tp, row.acc, 0.0);
    text::draw(
        c,
        f,
        side as f32,
        (y + 38) as f32,
        &fit(f, label, &st, room),
        &st,
    );
    let st = sty(Family::Sans, Weight::Regular, sp, row.dim, 0.0);
    text::draw(
        c,
        f,
        side as f32,
        (y + 68) as f32,
        &fit(f, sub, &st, room),
        &st,
    );
    crate::lib5::playing_bars(c, t, W as i32 - side - 12, y + 42);
    let rail = (side, y + 104, W as i32 - 2 * side, 8);
    parts5::seek_bar(c, t, crate::look::active().rail, rail, 0.4, 26);
    let (bw, bh, by) = ((W as i32 - 2 * side - 8) / 2, 56, y + 140);
    let ink = parts5::button(c, t, side, by, bw, bh, true);
    let st = sty(Family::Sans, Weight::Bold, tp - 4.0, ink, 0.0);
    let mid = side as f32 + bw as f32 / 2.0;
    center(
        c,
        f,
        mid,
        (by + bh / 2) as f32 + st.size * 0.35,
        crate::i18n::text("Play"),
        &st,
    );
    let (sx, sy, _, _) = crate::set5::switch_rect(by, bh);
    parts5::switch(c, t, sx, sy, true);
    for (k, (&(x, oy, w), col)) in cells(cols.len()).iter().zip(cols).enumerate() {
        let (oy, h) = (y + oy, CELL_H);
        fill_rect(c, x, oy, w, h, *col);
        if sel == Some(k) {
            stroke_rect(c, x + 2, oy + 2, w - 4, h - 4, t.bg, 4);
            stroke_rect(c, x - 2, oy - 2, w + 4, h + 4, t.ink, 4);
        }
    }
}

/// The dot that opens the page, 40 px round (`cx`, `cy`): every hue, and the chosen colour in the middle.
pub fn dot(c: &mut Canvas, t: &Theme, cx: i32, cy: i32, mine: Rgb888) {
    for dy in -20..20 {
        for dx in -20..20 {
            let (x, y) = (dx as f32 + 0.5, dy as f32 + 0.5);
            let a = (20.5 - (x * x + y * y).sqrt()).clamp(0.0, 1.0);
            let turn = (y.atan2(x) / std::f32::consts::TAU + 0.5) * COLS as f32;
            let i = turn as usize % COLS;
            let col = mix(HUES[i], HUES[(i + 1) % COLS], turn.fract());
            // The wheel is no palette's: it takes Night's step here.
            c.blend(cx + dx, cy + dy, t.scale_color(rgb(col)), (a * 255.0) as u8);
        }
    }
    disc(c, cx, cy, 26, t.bg);
    disc(c, cx, cy, 20, mine);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Accent;

    /// White words on a deep accent were white at night too, three times as bright as the text
    /// around them.
    #[test]
    fn at_night_the_words_on_a_deep_accent_are_dimmed_and_still_read() {
        let cinder = &crate::palette::builtins()[0].tokens;
        for deep in [0x2040c0, 0x8a1f4f, 0x0b5d3b] {
            let t = wear(cinder, deep);
            let (day, night) = (t.theme(false, Accent::Amber), t.theme(true, Accent::Amber));
            assert_eq!(day.acc_ink, rgb(0xffffff), "{deep:06x} by day");
            let reads = contrast(night.acc_ink, night.acc);
            assert!((4.5..4.8).contains(&reads), "{deep:06x} at night: {reads}");
        }
        // A dark ink stays the dark half of the pair.
        let own = cinder.accent_tokens(true, Accent::Amber).acc_ink;
        let amber = cinder.theme(true, Accent::Amber).acc_ink;
        assert!(luminance(amber) < 0.05 && amber == rgb(own));
    }

    /// Every colour of the page, and each of the six dots, passes the readability check on every palette
    /// that ships, and stays the colour it was offered as.
    #[test]
    fn every_colour_reads_on_every_palette() {
        for p in crate::palette::builtins() {
            let mut all = grid(&p.tokens);
            assert_eq!(all.len(), COUNT);
            for &c in &all {
                assert_eq!(
                    wear(&p.tokens, c).accent.unwrap().0.acc,
                    c,
                    "{} {c:06x}",
                    p.id
                );
            }
            all.extend([0x000000, 0xffffff, 0x7a7a7a, 0x0000ff]);
            all.extend(crate::theme::Accent::ALL.map(|a| a.tokens(false).acc));
            for c in all {
                let bad = crate::palette::problems(&wear(&p.tokens, c));
                assert_eq!(bad, Vec::<String>::new(), "{} {c:06x}", p.id);
            }
        }
    }
}
