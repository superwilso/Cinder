//! The parts of a [`Scene`] drawn afresh each frame: the visualiser, the list, sliders, letters, the
//! back arrow and the buttons, and what the player tells them that `NowPlaying` does not hold.

use super::draw::{built, dim, thumb_size};
use super::letters::sample;
use super::sheets::{find, pixels};
use super::*;
use crate::canvas::Canvas;
use crate::decor::Values;
use crate::look::active;
use crate::look::parts::scaled;
use crate::now_playing::NowPlaying;
use crate::text::{self, Family, FontSet, TextStyle, Weight};
use crate::theme::Theme;
use crate::widgets::fill_rect;
use embedded_graphics::pixelcolor::{Rgb888, RgbColor};
use std::cell::RefCell;

/// The Up Next rows the list shows: from queue place `first`, moved `shift` px up, each a title
/// line and a time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rows {
    pub first: usize,
    pub shift: i32,
    pub playing: usize,
    pub rows: Vec<(String, String)>,
}

/// What the scene shows that is not in `NowPlaying`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    /// The motion clock: ms of song played on screen.
    pub clock_ms: u64,
    /// The control under the finger.
    pub press: Option<Control>,
    /// `do time`: the time left stands where the time played does.
    pub time_left: bool,
    /// Volume and balance, 0 to 1.
    pub volume: f32,
    pub balance: f32,
    pub sleep_on: bool,
    pub list: Rows,
}

thread_local! {
    static LIVE: RefCell<Live> = RefCell::default();
    /// The visualiser is drawn here first, so it can take colours of its own and a turned page.
    static SCRATCH: RefCell<Option<Canvas>> = const { RefCell::new(None) };
}

/// Let the scratch canvas go (1.5 MB); the next frame with a visualiser makes it again.
pub(super) fn forget() {
    SCRATCH.with(|s| *s.borrow_mut() = None);
}

/// Set what the next frames show. Held here, not in `NowPlaying`, which is built in many places.
pub fn set_live(l: Live) {
    LIVE.with(|v| *v.borrow_mut() = l);
}

pub fn live<R>(f: impl FnOnce(&Live) -> R) -> R {
    LIVE.with(|v| f(&v.borrow()))
}

pub(super) fn clock() -> u64 {
    live(|l| l.clock_ms)
}

/// Page box `r` filled, clipped to page box `inside`.
fn fill(c: &mut Canvas, turned: bool, r: Rect, inside: Rect, col: Rgb888) {
    let (x, y) = (r.0.max(inside.0), r.1.max(inside.1));
    let w = (r.0 + r.2).min(inside.0 + inside.2) - x;
    let h = (r.1 + r.3).min(inside.1 + inside.3) - y;
    if w > 0 && h > 0 {
        let (x, y, w, h) = phys(turned, (x, y, w, h));
        fill_rect(c, x, y, w, h, col);
    }
}

/// Text at page (`x`, `base`), in a box `room` px wide.
fn words(
    c: &mut Canvas,
    turned: bool,
    f: &FontSet,
    (x, base): (i32, i32),
    s: &str,
    st: &TextStyle,
    room: i32,
) {
    let s = crate::widgets::fit(f, s, st, room as f32);
    match turned {
        true => {
            text::draw_land(c, f, (x as f32, base as f32), &s, st, room as f32);
        }
        false => {
            text::draw(c, f, x as f32, base as f32, &s, st);
        }
    }
}

/// Keep drawing inside page box `r` while `f` runs.
fn within(c: &mut Canvas, turned: bool, r: Rect, f: impl FnOnce(&mut Canvas)) {
    let (x, y, w, h) = phys(turned, r);
    c.set_clip_x(x, x + w);
    c.set_clip_y(y, y + h);
    f(c);
    c.clear_clip();
    c.clear_clip_x();
}

/// The bars a box `w` wide has room for, when `all` would be thinner than 5 px each: the loudest of
/// each few. `None`: they fit as they are.
pub(super) fn fewer(all: &[f32], w: i32) -> Option<Vec<f32>> {
    let n = (w / 7).max(1) as usize;
    (all.len() * 5 > w.max(0) as usize && n < all.len()).then(|| {
        (0..n)
            .map(|i| {
                let (from, to) = (i * all.len() / n, (i + 1) * all.len() / n);
                all[from..to].iter().fold(0.0, |a: f32, &b| a.max(b))
            })
            .collect()
    })
}

fn viz(c: &mut Canvas, t: &Theme, np: &NowPlaying, v: &Viz, turned: bool) {
    let (x, y, w, h) = v.rect;
    // Its colour for each row, top to bottom.
    let rows: Vec<u32> = (0..h)
        .map(|j| match v.colours.len() {
            0 => crate::canvas::to_u32(t.acc),
            n => crate::canvas::to_u32(scaled(v.colours[j as usize * n / h as usize], dim(t))),
        })
        .collect();
    let still: Vec<f32>;
    let levels = match np.viz_levels {
        Some(l) => l,
        None => {
            still = (0..crate::viz::columns_for(None) as i32)
                .map(|i| crate::viz::synth(i, np.viz_seed))
                .collect();
            &still
        }
    };
    let few = fewer(levels, w);
    let few_peaks = np.viz_peaks.and_then(|p| fewer(p, w));
    SCRATCH.with(|s| {
        let mut s = s.borrow_mut();
        let s = s.get_or_insert_with(Canvas::new);
        fill_rect(s, 0, 0, w, h, Rgb888::BLACK);
        s.set_clip_x(0, w);
        s.set_clip_y(0, h);
        crate::viz::draw_any(
            s,
            0,
            0,
            w,
            h,
            np.viz_seed,
            crate::viz::from_index(np.viz_kind),
            Rgb888::WHITE,
            Rgb888::new(80, 80, 80),
            Some(few.as_deref().unwrap_or(levels)),
            few_peaks.as_deref().or(np.viz_peaks),
            np.viz_sig,
            255,
            255,
        );
        s.clear_clip();
        s.clear_clip_x();
        // What it drew in white is how much of each pixel its colour covers.
        for j in 0..h.min(crate::canvas::H as i32) {
            let col = rows[j as usize];
            let from = j as usize * crate::canvas::W;
            let line = &s.buf[from..from + (w as usize).min(crate::canvas::W)];
            for (i, &p) in line.iter().enumerate() {
                let cov = (p >> 8) & 255;
                if cov != 0 {
                    put(c, turned, (x + i as i32, y + j), cov, |d, sh| {
                        ((col >> sh) & 255) * cov + d * (255 - cov)
                    });
                }
            }
        }
    });
}

/// One page pixel: `mix(under, shift)` gives 255 × the channel it becomes.
fn put(c: &mut Canvas, turned: bool, (x, y): (i32, i32), a: u32, mix: impl Fn(u32, u32) -> u32) {
    if a == 0 {
        return;
    }
    let (x, y, ..) = phys(turned, (x, y, 1, 1));
    if let Some((_, d)) = c.row_run(y, x, 1) {
        if let Some(d) = d.first_mut() {
            let ch = |sh: u32| (mix((*d >> sh) & 255, sh) + 127) / 255;
            *d = ch(16) << 16 | ch(8) << 8 | ch(0);
        }
    }
}

fn list(c: &mut Canvas, t: &Theme, f: &FontSet, l: &List, turned: bool, rows: &Rows) {
    let (x, y, w, h) = l.rect;
    let ink = l.colour.map_or(t.ink, |i| i.on(t));
    let now = l.now.map_or(t.acc, |i| i.on(t));
    if let Some(ground) = l.ground {
        fill(c, turned, l.rect, l.rect, ground.on(t));
    }
    within(c, turned, l.rect, |c| {
        for (k, (title, time)) in rows.rows.iter().enumerate() {
            let top = y + k as i32 * l.row - rows.shift;
            if top >= y + h {
                break;
            }
            let playing = rows.first + k == rows.playing;
            if let Some(on) = l.on.filter(|_| playing) {
                fill(c, turned, (x, top, w, l.row), l.rect, on.on(t));
            }
            let col = if playing { now } else { ink };
            let st = crate::widgets::sty(Family::Sans, Weight::Regular, l.size as f32, col, 0.0);
            let base = top + (l.row + l.size * 3 / 4) / 2;
            let tw = text::measure(f, time, &st).ceil() as i32;
            words(c, turned, f, (x + w - 4 - tw, base), time, &st, tw + 1);
            words(
                c,
                turned,
                f,
                (x + 4, base),
                title,
                &st,
                (w - tw - 16).max(0),
            );
        }
    });
}

fn slider(
    c: &mut Canvas,
    t: &Theme,
    sl: &Slider,
    i: usize,
    pieces: &super::draw::Pieces,
    np: &NowPlaying,
    turned: bool,
) {
    let value = match sl.does {
        SEEK => np.progress,
        VOLUME => live(|l| l.volume),
        _ => live(|l| l.balance),
    }
    .clamp(0.0, 1.0);
    let (x, y, w, h) = sl.rect;
    let held = live(|l| l.press) == Some(Control::Slider(i));
    if sl.cut.is_none() {
        let acc = sl.colour.map_or(t.acc, |i| i.on(t));
        let t = Theme { acc, ..*t };
        let rh = h.min(8);
        let bar = (x, y + (h - rh) / 2, w, rh);
        let thumb = h.min(26);
        match turned {
            false => crate::parts5::seek_bar(c, &t, active().rail, bar, value, thumb),
            // ponytail: a turned page has the plain line, whatever `rail` says.
            true => {
                let at = (w as f32 * value) as i32;
                fill(c, turned, bar, sl.rect, t.line);
                fill(c, turned, (bar.0, bar.1, at, bar.3), sl.rect, t.acc);
                let knob = (x + at - thumb / 2, y + (h - thumb) / 2, thumb, thumb);
                let (px, py, pw, ph) = phys(turned, knob);
                let mid = (px as f32 + pw as f32 / 2.0, py as f32 + ph as f32 / 2.0);
                crate::smooth::disc(c, t.acc, mid, thumb as f32 / 2.0);
            }
        }
        return;
    }
    let n = pieces.back.len();
    if let Some(back) = pieces
        .back
        .get((value * n.saturating_sub(1) as f32).round() as usize)
    {
        back.draw(c);
    }
    let piece = pieces
        .down
        .as_ref()
        .filter(|_| held)
        .or(pieces.thumb.as_ref());
    if let Some(p) = piece {
        let (tw, th) = thumb_size(sl);
        let at = x + ((w - tw).max(0) as f32 * value).round() as i32;
        let (px, py, ..) = phys(turned, (at, y + (h - th) / 2, tw, th));
        p.draw_at(c, px, py);
    }
}

fn letters(c: &mut Canvas, t: &Theme, l: &Letters, v: &Values, turned: bool) {
    let look = crate::look::worn();
    let Some(def) = find(&look.sheets, &l.sheet) else {
        return;
    };
    let (Some(cells), Some(sheet)) = (&def.cells, pixels(&look.sheets, &l.sheet)) else {
        return;
    };
    let Some(words) = crate::decor::filled(&l.words, v) else {
        return;
    };
    let (x, y) = l.at;
    let h = l.size;
    let wide = ((h * cells.w + cells.h / 2) / cells.h.max(1)).clamp(1, 1024);
    let n = words.chars().count() as i32;
    let (mut left, mut n_shown) = (x, n);
    let spare = l.w - n * wide;
    if spare >= 0 {
        left += match l.align {
            1 => spare / 2,
            2 => spare,
            _ => 0,
        };
    } else if l.slide {
        left -= crate::widgets::slid(-spare as f32).round() as i32;
    } else {
        // Whole letters only.
        n_shown = l.w / wide;
    }
    let dim = dim(t);
    for (k, ch) in words.chars().take(n_shown.max(0) as usize).enumerate() {
        let gx = left + k as i32 * wide;
        if gx >= x + l.w {
            break;
        }
        if gx + wide <= x {
            continue;
        }
        let Some(cell) = cells.cell(ch, sheet.w as i32) else {
            continue;
        };
        sample(sheet, cell, (wide, h), l.sharp, |i, j, a, rgb| {
            if (x..x + l.w).contains(&(gx + i)) {
                put(c, turned, (gx + i, y + j), a, |d, sh| {
                    let v = rgb[(2 - sh / 8) as usize];
                    v * dim / 100 + d * (255 - a)
                });
            }
        });
    }
}

/// Everything live, over Cinder's own parts, for the size column `col`.
pub(crate) fn render(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    np: &NowPlaying,
    v: &Values,
    col: usize,
) {
    let look = active();
    let scene = &look.sizes.scene[col];
    if scene.is_empty() {
        return;
    }
    let turned = look.sizes.turned;
    let pieces = built(t, col);
    // A frame of the reels or the visualiser alone leaves the other one's work undone.
    let shows = |c: &Canvas, rect| {
        let (_, y, _, h) = phys(turned, rect);
        c.sees(y, h)
    };
    if let Some(z) = scene
        .viz
        .as_ref()
        .filter(|z| np.viz_size != crate::np5::viz::OFF && shows(c, z.rect))
    {
        viz(c, t, np, z, turned);
    }
    if let Some(l) = scene.list.as_ref().filter(|l| shows(c, l.rect)) {
        live(|live| list(c, t, f, l, turned, &live.list));
    }
    for (i, (sl, p)) in scene.sliders.iter().zip(&pieces.sliders).enumerate() {
        if let Some(sl) = sl {
            slider(c, t, sl, i, p, np, turned);
        }
    }
    for l in scene.letters.iter().flatten() {
        if !shows(c, (l.at.0, l.at.1, l.w, l.size)) {
            continue;
        }
        letters(c, t, l, v, turned);
    }
    let (press, time_left, sleep_on) = live(|l| (l.press, l.time_left, l.sleep_on));
    for (i, (b, faces)) in scene.buttons.iter().zip(&pieces.buttons).enumerate() {
        let Some(b) = b else { continue };
        let down = press == Some(Control::Button(i));
        let on = match b.act {
            Do::Play | Do::PlayPause => np.playing,
            Do::Shuffle => np.shuffle,
            Do::Repeat => np.repeat > 0,
            Do::Like => np.liked,
            Do::Visualiser => np.viz_size != crate::np5::viz::OFF,
            Do::Sleep => sleep_on,
            Do::Time => time_left,
            _ => false,
        };
        // Plain, down, on, on-down; a face the theme leaves out is the plain one.
        let face = usize::from(down) + 2 * usize::from(on);
        if let Some(l) = faces[face].as_ref().or(faces[0].as_ref()) {
            l.draw(c);
        }
    }
}
