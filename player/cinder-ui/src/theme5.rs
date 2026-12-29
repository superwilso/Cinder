//! v0.5's theme pickers and the trial bar (`docs/PLAN_v0.5.md` T1), from the board `PlayIt`:
//! Look ▸ Theme is a grid of small Now Playings, one a theme; Look ▸ Colours is a grid of
//! palettes; a theme just tapped is on trial, with Keep and Go back along the bottom.
//!
//! The tiles are drawn by `set5` (its `Kind::Themes` and `Kind::Swatches`); each `*_hit` here reads
//! the numbers its draw does.

use crate::canvas::{Canvas, H, W};
use crate::look::PlayV;
use crate::np5::{self, Size};
use crate::scene::{Do, Pic, Scene, Src};
use crate::slots::Rect;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center, center_in, disc, fill_rect, fit, shrink, stroke_rect, sty};
use embedded_graphics::pixelcolor::Rgb888;

/// One theme's tile: its day colours ([`at_night`] in Night), and the parts the tile shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Mini {
    pub name: String,
    pub look: Theme,
    pub play: PlayV,
    /// Its own numbers and slots: the tile is laid out as the theme's Now Playing is.
    pub sizes: crate::sizes::Sizes,
    /// Its own `np.cover`: crop or whole.
    pub crop: bool,
    /// It did not load: a dashed outline, and a tap says why.
    pub refused: bool,
    /// The variations this tile stands for, the theme counted: said on it when more than one.
    pub count: usize,
}

/// One palette's tile: its name and its day colours (with the accent in force; [`at_night`] in Night).
#[derive(Clone, Debug, PartialEq)]
pub struct Swatch {
    pub name: String,
    pub look: Theme,
}

/// The theme grid: three across, each a phone's shape over its name.
pub const THEME_COLS: i32 = 3;
pub const THEME_SIDE: i32 = 18;
pub const GAP: i32 = 10;
/// Under a tile: its name.
pub const NAME_H: i32 = 34;

pub fn mini_h(size: Size) -> i32 {
    match size {
        Size::Big => 172,
        Size::Huge => 152,
    }
}

/// A theme tile's whole height, name included.
pub fn theme_tile_h(size: Size) -> i32 {
    mini_h(size) + NAME_H
}

pub fn theme_tile_w() -> i32 {
    (W as i32 - 2 * THEME_SIDE - GAP * (THEME_COLS - 1)) / THEME_COLS
}

/// The tallest a theme tile grows to fill its page: the phone's own shape across its width.
pub fn theme_tile_max() -> i32 {
    theme_tile_w() * 800 / 480 + NAME_H
}

/// The colours grid: two across.
pub const SWATCH_COLS: i32 = 2;
pub const SWATCH_H: i32 = 120;
pub const SWATCH_MAX: i32 = 168;

/// Now Playing at 1/5 scale, in `m`'s colours: cover, title, the rail, the controls and the toolbar
/// where the screen has them. `sel` = the theme in use.
#[allow(clippy::too_many_arguments)]
pub fn mini(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    (x, y, w, tile_h): (i32, i32, i32, i32),
    m: &Mini,
    sel: bool,
    name_px: f32,
) {
    let h = tile_h - NAME_H;
    let p = &m.look;
    let name = sty(
        Family::Sans,
        Weight::SemiBold,
        name_px,
        if sel { t.acc } else { t.ink },
        0.0,
    );
    let label = fit(f, &m.name, &name, w as f32);
    center(
        c,
        f,
        (x + w / 2) as f32,
        (y + h + 7) as f32 + name_px,
        &label,
        &name,
    );
    if m.refused {
        fill_rect(c, x, y, w, h, t.panel);
        dashed(c, x, y, w, h, t.faint);
        let st = sty(Family::Sans, Weight::Bold, 40.0, t.faint, 0.0);
        center(c, f, (x + w / 2) as f32, (y + h / 2 + 14) as f32, "×", &st);
        return;
    }
    fill_rect(c, x, y, w, h, p.bg);
    // The phone, centred: 480 × 800 at this scale.
    let k = h as f32 / 800.0;
    let ox = x + (w - (W as f32 * k) as i32) / 2;
    let at = |bx: i32, by: i32, bw: i32, bh: i32| {
        (
            ox + (bx as f32 * k) as i32,
            y + (by as f32 * k) as i32,
            ((bw as f32 * k) as i32).max(1),
            ((bh as f32 * k) as i32).max(1),
        )
    };
    let v = np5::shown(size, [np5::Cover::Whole, np5::Cover::Crop][m.crop as usize]);
    let col = np5::col(v);
    let (g, sl) = (&m.sizes.now_playing[col], &m.sizes.np_slots[col]);
    pictures(c, p, &m.sizes.scene[col], |r| {
        let (bx, by, bw, bh) = crate::scene::phys(m.sizes.turned, r);
        at(bx, by, bw, bh)
    });
    let tools = matches!(sl.extras, np5::slots::Extras::Toolbar) as i32 * 3 + 4;
    for (part, (bx, by, bw, bh)) in np5::parts(g, sl, v) {
        if bw <= 0 || bh <= 0 {
            continue;
        }
        let (px, py, pw, ph) = at(bx, by, bw, bh);
        match part {
            "cover_h" => {
                // A cover under the status bar starts at the tile's top, as on the screen.
                fill_rect(c, px, py, pw, ph, p.scale_color(dimmed(p.acc, 45)));
                let q = p.scale_color(dimmed(p.acc, 75));
                fill_rect(c, px + pw / 4, py + ph / 4, pw / 2, ph / 2, q);
            }
            "title_top" => {
                // The theme's text size tells Tiny, Small and Medium apart.
                let (pw, ph) = (pw * m.sizes.text / 100, ph * m.sizes.text / 100);
                fill_rect(c, px, py, pw * 3 / 5, (ph / 3).max(2), p.ink);
                fill_rect(c, px, py + ph / 2, pw * 2 / 5, (ph / 5).max(1), p.dim);
            }
            "facts" => {
                for i in 0..3 {
                    let ly = py + ph * i / 3;
                    fill_rect(c, px, ly, pw / 4, 1, p.faint);
                    fill_rect(c, px, ly + 3, pw * 3 / 4, 2, p.ink);
                }
            }
            "clock" | "elapsed" => {
                fill_rect(c, px + pw / 6, py + ph / 6, pw * 2 / 3, ph / 2, p.ink);
                fill_rect(c, px + pw / 3, py + ph * 3 / 4, pw / 3, 1, p.dim);
            }
            "codec" => fill_rect(c, px, py, pw / 2, 1, p.faint),
            "rail_top" => {
                let ry = py + ph / 2;
                fill_rect(c, px, ry, pw, 2, p.line);
                fill_rect(c, px, ry, pw * 2 / 5, 2, p.acc);
            }
            "row_top" => {
                let (mx, my, d) = (px + pw / 2, py + ph / 2, ph.max(3));
                match m.play {
                    PlayV::Disc => disc(c, mx, my, d as u32, p.acc),
                    PlayV::Ring => {
                        disc(c, mx, my, d as u32, p.acc);
                        disc(c, mx, my, (d - 4).max(1) as u32, p.bg);
                    }
                    PlayV::Square => fill_rect(c, mx - d / 2, my - d / 2, d, d, p.acc),
                    PlayV::Text => {
                        fill_rect(c, mx - d * 3 / 4, my - d / 6, d * 3 / 2, d / 3, p.acc)
                    }
                }
                for sx in [px, px + pw - 5] {
                    fill_rect(c, sx, my - 2, 5, 5, p.ink);
                }
            }
            "extras" => {
                for i in 0..3 {
                    fill_rect(
                        c,
                        px + pw * (2 * i + 1) / 6 - 3,
                        py + ph / 2 - 2,
                        6,
                        4,
                        p.dim,
                    );
                }
            }
            "bar_top" => {
                fill_rect(c, px, py, pw, 1, p.line);
                for i in 0..tools {
                    let bx = px + pw * (2 * i + 1) / (2 * tools) - 4;
                    fill_rect(c, bx, py + ph / 2 - 1, 8, 3, p.dim);
                }
            }
            _ => {}
        }
    }
    let edge = if sel { t.acc } else { t.line };
    stroke_rect(c, x, y, w, h, edge, if sel { 2 } else { 1 });
    if m.count > 1 {
        variations(c, t, f, x + w, y, name_px, m.count);
    }
}

/// How many variations a tile stands for, and that they open: its top right corner at (`right`,
/// `y`), on the page's own colours so it reads on any theme's.
fn variations(c: &mut Canvas, t: &Theme, f: &FontSet, right: i32, y: i32, px: f32, count: usize) {
    let st = sty(Family::Sans, Weight::Bold, px, t.ink, 0.0);
    let n = count.to_string();
    let tw = text::measure(f, &n, &st).ceil() as i32;
    let arrow = px * 0.55;
    let w = 7 + tw + 5 + arrow as i32 + 7;
    let h = px as i32 + 12;
    let x = right - w;
    fill_rect(c, x, y, w, h, t.bg);
    stroke_rect(c, x, y, w, h, t.line, 1);
    let mid = y + h / 2;
    text::draw(c, f, (x + 7) as f32, mid as f32 + px * 0.35, &n, &st);
    let cx = (x + 7 + tw + 5) as f32 + arrow / 2.0;
    crate::icons::chevron_down(c, cx, mid as f32 + 1.0, arrow, t.ink);
}

/// A tile's day colours while the page is in Night: about as dark as the page's own ink, so no
/// tile lights the room. Night's own colours would not do: most themes look alike in them.
pub fn at_night(p: Theme) -> Theme {
    const PCT: u32 = 30;
    Theme {
        bg: dimmed(p.bg, PCT),
        dim_pct: 100,
        ..p.scaled(PCT)
    }
}

/// A theme's own pictures as plain shapes, as the tile has every other part: the files are read only
/// for the theme in use.
fn pictures(c: &mut Canvas, p: &Theme, s: &Scene, at: impl Fn(Rect) -> Rect) {
    let round = |c: &mut Canvas, r: Rect, share: i32, ink| {
        let (x, y, w, h) = at(r);
        disc(
            c,
            x + w / 2,
            y + h / 2,
            (w.min(h) * share / 100).max(3) as u32,
            ink,
        );
    };
    let pics = || s.pics.iter().flatten();
    let turns = |q: &Pic| q.turn != 0;
    // The still pictures first: a shell lies over its reels, and would hide them.
    for q in pics().filter(|q| matches!(q.src, Src::Sheet(_)) && !turns(q)) {
        let (x, y, w, h) = at(q.rect);
        if w.min(h) >= 4 {
            fill_rect(c, x, y, w, h, p.panel);
            stroke_rect(c, x, y, w, h, p.line, 1);
        }
    }
    for q in pics() {
        match (&q.src, q.size) {
            (Src::Disc(_), Some((from, _))) => {
                round(c, q.rect, from * 100 / q.rect.2.max(1), p.line)
            }
            (Src::Disc(_), None) => round(c, q.rect, 100, p.line),
            (Src::Cover, _) => {
                let (x, y, w, h) = at(q.rect);
                fill_rect(c, x, y, w, h, p.scale_color(dimmed(p.acc, 45)));
            }
            (Src::Sheet(_), _) if turns(q) => {
                round(c, q.rect, 100, p.dim);
                round(c, q.rect, 50, p.panel);
            }
            _ => {}
        }
    }
    if let Some(l) = &s.list {
        let (x, y, w, h) = at(l.rect);
        for i in 0..h / 8 {
            let ink = if i == 1 { p.acc } else { p.dim };
            fill_rect(c, x + 3, y + 4 + i * 8, w * (5 + i % 3) / 9, 2, ink);
        }
    }
    if let Some(v) = &s.viz {
        let (x, y, w, h) = at(v.rect);
        for i in 0..w / 4 {
            let tall = h * (2 + (i * 5) % 7) / 8;
            fill_rect(c, x + i * 4, y + h - tall, 3, tall, p.acc);
        }
    }
    for l in s.letters.iter().flatten() {
        let (x, y, w, h) = at((l.at.0, l.at.1, l.w, l.size));
        fill_rect(c, x, y, w * 3 / 4, h.clamp(1, 4), p.ink);
    }
    for b in s.buttons.iter().flatten().filter(|b| b.face.is_some()) {
        let (x, y, w, h) = at(b.rect);
        let plays = matches!(b.act, Do::Play | Do::PlayPause);
        let ink = if plays { p.acc } else { p.dim };
        fill_rect(c, x, y, (w - 1).max(1), h, ink);
    }
    for r in s.sliders.iter().flatten() {
        let (x, y, w, h) = at(r.rect);
        fill_rect(c, x, y + h / 2, w, 2, p.line);
        fill_rect(c, x, y + h / 2, w * 2 / 5, 2, p.acc);
    }
}

fn dimmed(c: Rgb888, pct: u32) -> Rgb888 {
    use embedded_graphics::pixelcolor::RgbColor;
    let s = |v: u8| (v as u32 * pct / 100) as u8;
    Rgb888::new(s(c.r()), s(c.g()), s(c.b()))
}

/// A palette as a tile: its background, its name in its ink, its accent.
pub fn swatch(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    (x, y, w, h): (i32, i32, i32, i32),
    s: &Swatch,
    sel: bool,
    name_px: f32,
) {
    let p = &s.look;
    crate::parts5::tile(c, (x, y, w, h), t.panel);
    // Its background, words and accent, side by side.
    let part = (w - 32) / 3;
    for (k, col) in [p.bg, p.ink, p.acc].into_iter().enumerate() {
        fill_rect(c, x + 16 + k as i32 * part, y + 14, part, h - 68, col);
    }
    stroke_rect(c, x + 16, y + 14, part * 3, h - 68, t.line, 1);
    let st = sty(Family::Sans, Weight::SemiBold, name_px + 3.0, t.ink, 0.0);
    let name = fit(f, &s.name, &st, (w - 32) as f32);
    text::draw(c, f, (x + 16) as f32, (y + h - 20) as f32, &name, &st);
    if sel {
        crate::parts5::tile_edge(c, (x, y, w, h), t.acc, 3);
    } else {
        crate::parts5::tile_edge(c, (x, y, w, h), t.line, 1);
    }
}

fn dashed(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, col: Rgb888) {
    for d in (0..w).step_by(12) {
        let n = 6.min(w - d);
        fill_rect(c, x + d, y, n, 2, col);
        fill_rect(c, x + d, y + h - 2, n, 2, col);
    }
    for d in (0..h).step_by(12) {
        let n = 6.min(h - d);
        fill_rect(c, x, y + d, 2, n, col);
        fill_rect(c, x + w - 2, y + d, 2, n, col);
    }
}

// ── The trial ──────────────────────────────────────────────────────────────────────────────

/// The trial bar's top: Now Playing's toolbar, which it covers and nothing more.
pub fn trial_top(size: Size) -> i32 {
    np5::bar_top(size)
}
const BUTTON_H: i32 = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrialHit {
    Keep,
    Back,
    /// The bar itself: nothing.
    Bar,
}

fn trial_px(size: Size) -> (f32, f32, f32) {
    match size {
        Size::Big => (25.0, 21.0, 23.0),
        Size::Huge => (29.0, 24.0, 27.0),
    }
}

/// Go back's and Keep's boxes: (x, w) each.
fn trial_buttons(f: &FontSet, size: Size) -> ((i32, i32), (i32, i32)) {
    let st = sty(
        Family::Sans,
        Weight::Bold,
        trial_px(size).2,
        Rgb888::new(0, 0, 0),
        0.0,
    );
    let back = crate::i18n::text("Go back");
    let keep = crate::i18n::text("Keep");
    let wb = text::measure(f, back, &st).ceil() as i32 + 32;
    let wk = text::measure(f, keep, &st).ceil() as i32 + 44;
    let kx = W as i32 - 16 - wk;
    ((kx - 8 - wb, wb), (kx, wk))
}

/// The bar: what is on trial, a line about it (the seconds before it goes back), and the two choices.
pub fn trial(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, name: &str, words: &str) {
    let (tp, sp, bp) = trial_px(size);
    let top = trial_top(size);
    fill_rect(c, 0, top, W as i32, H as i32 - top, t.panel);
    fill_rect(c, 0, top, W as i32, 2, t.acc);
    let bar = (0, top, W as i32, H as i32 - top);
    crate::look::skin::draw(c, t, crate::look::skin::Part::Sheet, bar, false);
    let t = &crate::look::skin::words(t, crate::look::skin::Part::Sheet);
    let ((bx, bw), (kx, kw)) = trial_buttons(f, size);
    let room = (bx - 24 - 8) as f32;
    let st = sty(Family::Sans, Weight::Bold, tp, t.ink, 0.0);
    let mid = (top + H as i32) / 2;
    text::draw(c, f, 24.0, (mid - 4) as f32, &fit(f, name, &st, room), &st);
    let st = sty(Family::Sans, Weight::Regular, sp, t.dim, 0.0);
    let st = shrink(f, words, &st, room);
    text::draw(
        c,
        f,
        24.0,
        mid as f32 + sp + 2.0,
        &fit(f, words, &st, room),
        &st,
    );
    let by = mid - BUTTON_H / 2;
    let ink = crate::parts5::button(c, t, bx, by, bw, BUTTON_H, false);
    let st = sty(Family::Sans, Weight::SemiBold, bp, ink, 0.0);
    let base = (by + BUTTON_H / 2) as f32 + bp * 0.35;
    center_in(c, f, (bx, bw), base, crate::i18n::text("Go back"), &st);
    let ink = crate::parts5::button(c, t, kx, by, kw, BUTTON_H, true);
    let st = sty(Family::Sans, Weight::Bold, bp, ink, 0.0);
    center_in(c, f, (kx, kw), base, crate::i18n::text("Keep"), &st);
}

/// A tap at (x, y), when the bar is up: None = not on the bar.
pub fn trial_hit(f: &FontSet, size: Size, x: i32, y: i32) -> Option<TrialHit> {
    if y < trial_top(size) {
        return None;
    }
    let ((bx, bw), (kx, kw)) = trial_buttons(f, size);
    // The buttons answer the bar's whole height, half the gap each.
    Some(if (kx - 4..W as i32).contains(&x) && kw > 0 {
        TrialHit::Keep
    } else if (bx - 8..kx - 4).contains(&x) && bw > 0 {
        TrialHit::Back
    } else {
        TrialHit::Bar
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A theme made of its own pictures has a tile to know it by, its files not read: four of the
    /// Cassette and Winamp tiles were empty but for their background.
    #[test]
    fn a_picture_theme_has_a_tile_to_know_it_by() {
        let _scale = crate::text::scale_guard();
        let f = FontSet::load();
        let t = crate::theme::CINDER.theme(false, crate::theme::Accent::Amber);
        let drawn: Vec<(String, usize)> = crate::look::bundle::themes()
            .iter()
            .filter(|d| d.id.starts_with("cassette") || d.id.starts_with("winamp"))
            .map(|d| {
                let m = Mini {
                    name: String::new(),
                    look: t,
                    play: d.play,
                    sizes: d.sizes.clone(),
                    crop: d.np[0],
                    refused: false,
                    count: 1,
                };
                let mut c = Canvas::new();
                mini(&mut c, &t, &f, Size::Big, (0, 0, 141, 250), &m, false, 20.0);
                let colours: std::collections::BTreeSet<u32> = (0..216)
                    .flat_map(|y| c.buf[W * y..W * y + 141].to_vec())
                    .collect();
                (d.id.clone(), colours.len())
            })
            .collect();
        assert_eq!(drawn.len(), 7);
        // Its ground, a picture, a line round it, the controls and the one in the accent.
        assert!(drawn.iter().all(|d| d.1 >= 5), "{drawn:?}");
    }

    /// Themes that differ in their text size alone still have tiles of their own.
    #[test]
    fn a_smaller_text_is_seen_on_its_tile() {
        let _scale = crate::text::scale_guard();
        let f = FontSet::load();
        let t = crate::theme::Theme::day();
        let draw = |pct: i32| {
            let body = format!("name = T\nformat = 2\nsize.text = {pct}\n");
            let (d, _) = crate::look::DataLook::parse_lenient("t", &body);
            let m = Mini {
                name: "T".into(),
                look: t,
                play: PlayV::Disc,
                sizes: d.sizes,
                crop: false,
                refused: false,
                count: 1,
            };
            let mut c = Canvas::new();
            let at = (0, 0, theme_tile_w(), theme_tile_max());
            mini(&mut c, &t, &f, Size::Big, at, &m, false, 20.0);
            c.buf
        };
        let steps = [70, 80, 90, 100].map(draw);
        for (a, b) in steps.iter().zip(&steps[1..]) {
            assert_ne!(a, b);
        }
    }

    #[test]
    fn the_trial_bar_answers_where_it_is_drawn() {
        let _scale = crate::text::scale_guard();
        let f = FontSet::load();
        for size in [Size::Big, Size::Huge] {
            let ((bx, bw), (kx, kw)) = trial_buttons(&f, size);
            assert!(
                bw >= 56 && kw >= 56 && bx > 200,
                "{size:?}: {bx} {bw} {kx} {kw}"
            );
            let y = trial_top(size) + 40;
            assert_eq!(trial_hit(&f, size, kx + kw / 2, y), Some(TrialHit::Keep));
            assert_eq!(trial_hit(&f, size, bx + bw / 2, y), Some(TrialHit::Back));
            assert_eq!(trial_hit(&f, size, 60, y), Some(TrialHit::Bar));
            assert_eq!(trial_hit(&f, size, kx, trial_top(size) - 1), None);
        }
    }
}
