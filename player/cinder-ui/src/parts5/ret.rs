//! The return bar's layout slots (T4 step 2, canvas board "Slots · Return bar", owner 12-06):
//!
//! ```text
//! layout.big.return          = h60 at bottom    # 56 to 160; bottom | top (under the header)
//! layout.big.return.cover    = none             # left | right | none
//! layout.big.return.play     = left             # left | right | none
//! layout.big.return.up       = none             # the chevron: left | right | none
//! layout.big.return.lines    = title, time      # title | artist | time, 1 to 3, in order
//! layout.big.return.progress = top              # a 3 px accent line: top | bottom | none
//! ```
//!
//! The height and edge are the library table's `ret_h` and `ret_edge`, so `set` writes them there
//! through the table's limits; the words that table has no number for live in [`RetSlots`]. The
//! parts on one side stack outward from that side's edge in the order up, cover, play; the first of
//! up or cover keeps 16 px from the edge, Play fills a bar-high cell at it. The lines take what is
//! left between. [`lay`] places everything once; drawing and taps both read it. A bar left alone
//! is Cinder's own: up and cover on the left, Play on the right, title and artist.

use crate::canvas::W;
use crate::icons;
use crate::lib5::{cover, geo, Geo, Playing, Thumbs};
use crate::look::skin::{self, Part};
use crate::np5::Size;
use crate::slots::{put, Rect};
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{fill_rect, fit, sty};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Title,
    Artist,
    Time,
}

/// Where the progress line runs along the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Hidden,
    Top,
    Bottom,
}

/// What a theme's return-bar slots set that the size table has no number for. `Default` is
/// Cinder's own bar.
#[derive(Clone, Debug, PartialEq)]
pub struct RetSlots {
    pub(crate) up: Side,
    pub(crate) cover: Side,
    pub(crate) play: Side,
    pub(crate) lines: [Option<Line>; 3],
    pub(crate) progress: Edge,
}

impl Default for RetSlots {
    fn default() -> Self {
        RetSlots {
            up: Side::Left,
            cover: Side::Left,
            play: Side::Right,
            lines: [Some(Line::Title), Some(Line::Artist), None],
            progress: Edge::Hidden,
        }
    }
}

fn side(v: &str) -> Result<Side, String> {
    match v.trim() {
        "left" => Ok(Side::Left),
        "right" => Ok(Side::Right),
        "none" => Ok(Side::Hidden),
        _ => Err("wants left | right | none".into()),
    }
}

/// Set part `part` (`""` for the bare `return` line) from its line `v`. Nothing is set from a bad one.
pub(crate) fn set(g: &mut Geo, s: &mut RetSlots, part: &str, v: &str) -> Result<(), String> {
    let (mut g2, mut s2) = (*g, s.clone());
    match part {
        "" => {
            const WANT: &str = "wants `h60 at bottom` (56 to 160 high; `at bottom` or `at top`)";
            let mut w = v.split_whitespace().peekable();
            if w.peek().is_none() {
                return Err(WANT.into());
            }
            while let Some(k) = w.next() {
                match (k, k.strip_prefix('h').and_then(|n| n.parse::<i32>().ok())) {
                    (_, Some(h)) => put(&mut g2, "ret_h", h)?,
                    ("at", _) => match w.next() {
                        Some("bottom") => put(&mut g2, "ret_edge", 0)?,
                        Some("top") => put(&mut g2, "ret_edge", 1)?,
                        _ => return Err("`at` wants bottom | top".into()),
                    },
                    _ => return Err(format!("does not know `{k}`; {WANT}")),
                }
            }
        }
        "up" => s2.up = side(v)?,
        "cover" => s2.cover = side(v)?,
        "play" => s2.play = side(v)?,
        "lines" => {
            let mut lines = [None; 3];
            let words: Vec<&str> = v.split(',').map(str::trim).collect();
            if !(1..=3).contains(&words.len()) {
                return Err("wants 1 to 3 of title | artist | time, split by commas".into());
            }
            for (i, word) in words.iter().enumerate() {
                let l = match *word {
                    "title" => Line::Title,
                    "artist" => Line::Artist,
                    "time" => Line::Time,
                    _ => return Err(format!("has no line `{word}`: title | artist | time")),
                };
                if lines.contains(&Some(l)) {
                    return Err(format!("names `{word}` twice"));
                }
                lines[i] = Some(l);
            }
            s2.lines = lines;
        }
        "progress" => {
            s2.progress = match v.trim() {
                "top" => Edge::Top,
                "bottom" => Edge::Bottom,
                "none" => Edge::Hidden,
                _ => return Err("wants top | bottom | none".into()),
            }
        }
        _ => {
            return Err(format!(
                "has no part `{part}`: cover | play | up | lines | progress"
            ))
        }
    }
    (*g, *s) = (g2, s2);
    Ok(())
}

/// The active theme's return-bar slots at `size`.
pub(crate) fn slots(size: Size) -> &'static RetSlots {
    &crate::look::active().sizes.ret[usize::from(size == Size::Huge)]
}

/// The bar's measures: the size table, the slots, the bar's height, the Play cell's width and the
/// gap after it. `return = slim` is the same bar in its own measures (three quarters high, a
/// smaller cover and Play, title alone); a part line the theme sets wins over those defaults.
pub(crate) struct Frame {
    pub g: Geo,
    pub s: RetSlots,
    pub h: i32,
    pub cell: i32,
    pub gap: i32,
}

impl Frame {
    pub(crate) fn full(g: &Geo, s: &RetSlots) -> Frame {
        Frame {
            g: *g,
            s: s.clone(),
            h: g.ret_h,
            cell: g.ret_h,
            gap: 12,
        }
    }

    pub(crate) fn of(size: Size) -> Frame {
        let (g, s) = (geo(size), slots(size));
        if crate::look::active().ret != crate::look::ReturnV::Slim {
            return Frame::full(g, s);
        }
        let mut f = Frame::full(g, s);
        f.h = g.ret_h - g.ret_h / 4;
        f.g.ret_cover = g.ret_cover * 3 / 4;
        f.g.play = g.play * 3 / 4;
        f.cell = f.g.play + 24;
        f.gap = 0;
        if s.lines == RetSlots::default().lines {
            f.s.lines = [Some(Line::Title), None, None];
        }
        f
    }
}

/// Where each shown part's left edge is, and the span the lines have between them.
pub(crate) struct Lay {
    pub up: Option<i32>,
    pub cover: Option<i32>,
    /// The Play cell's left edge; it is `cell` wide.
    pub play: Option<i32>,
    pub text: (i32, i32),
}

pub(crate) fn lay(f: &Frame) -> Lay {
    let (g, s) = (&f.g, &f.s);
    let chev = (g.ret_cover as f32 * 0.42) as i32;
    let parts = [
        (s.up, chev, 12),
        (s.cover, g.ret_cover, 12),
        (s.play, f.cell, f.gap),
    ];
    let mut at = [None; 3];
    let mut ends = [0, W as i32];
    for (i, (side, w, gap)) in parts.iter().enumerate() {
        let (j, dir) = match side {
            Side::Left => (0, 1),
            Side::Right => (1, -1),
            Side::Hidden => continue,
        };
        let first = ends[j] == 0 || ends[j] == W as i32;
        let lead = if first && i < 2 { 16 } else { 0 };
        let near = ends[j] + dir * lead;
        at[i] = Some(if dir == 1 { near } else { near - w });
        ends[j] = near + dir * (w + gap);
    }
    let text = (ends[0].max(16), ends[1].min(W as i32 - 16));
    Lay {
        up: at[0],
        cover: at[1],
        play: at[2],
        text,
    }
}

/// Where the bar and its parts are on screen, for a screen whose list starts at `list`: what
/// [`draw`] draws, from the same [`Frame`] and [`lay`]. `None` is a part the theme does not show.
pub(crate) struct Boxes {
    pub bar: Rect,
    pub up: Option<Rect>,
    pub cover: Option<Rect>,
    /// The Play cell, which is the tap too.
    pub play: Option<Rect>,
    pub lines: Rect,
    pub progress: Option<Rect>,
}

pub(crate) fn boxes(size: Size, list: i32) -> Boxes {
    let fr = Frame::of(size);
    let (g, l) = (&fr.g, lay(&fr));
    let top = geo(size).bar_y(list) + geo(size).ret_h - fr.h;
    let mid = top + fr.h / 2;
    let chev = (g.ret_cover as f32 * 0.42) as i32;
    let edge = match fr.s.progress {
        Edge::Hidden => None,
        Edge::Top => Some(top),
        Edge::Bottom => Some(top + fr.h - 3),
    };
    Boxes {
        bar: (0, top, W as i32, fr.h),
        up: l.up.map(|x| (x, mid - chev / 2, chev, chev)),
        cover: l
            .cover
            .map(|x| (x, mid - g.ret_cover / 2, g.ret_cover, g.ret_cover)),
        play: l.play.map(|x| (x, top, fr.cell, fr.h)),
        lines: (l.text.0, top, l.text.1 - l.text.0, fr.h),
        progress: edge.map(|y| (0, y, W as i32, 3)),
    }
}

/// A tap at `x` on the bar lands on Play.
pub(crate) fn play_hit(size: Size, x: i32) -> bool {
    let f = Frame::of(size);
    lay(&f).play.is_some_and(|p| (p..p + f.cell).contains(&x))
}

/// The bar at `y`: its parts, then the progress line.
pub(crate) fn draw(
    c: &mut crate::canvas::Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    size: Size,
    y: i32,
    now: &Playing,
) {
    let fr = Frame::of(size);
    let (g, s) = (&fr.g, &fr.s);
    let l = lay(&fr);
    // Slim is the bottom of the box; the quarter above is the screen's own background.
    let top = y + geo(size).ret_h - fr.h;
    if !skin::page(c, t, (0, y, W as i32, top - y)) {
        fill_rect(c, 0, y, W as i32, top - y, t.bg);
    }
    let y = top;
    let dressed = skin::dressed(Part::Return).then(|| {
        // The rows that scrolled under it are cleared first: a piece may have see-through pixels.
        crate::look::clear_page(c, t, y, fr.h);
        skin::draw(c, t, Part::Return, (0, y, W as i32, fr.h), false)
    });
    // The chevron is in the line's ink where it names one, else the accent.
    let mut chevron = t.acc;
    let t = &match dressed.flatten() {
        Some(d) => {
            chevron = d.ink.unwrap_or(chevron);
            d.words(t)
        }
        None => {
            fill_rect(c, 0, y, W as i32, fr.h, t.panel);
            fill_rect(c, 0, y, W as i32, 1, t.line);
            *t
        }
    };
    let mid = y + fr.h / 2;
    let chev = g.ret_cover as f32 * 0.42;
    if let Some(x) = l.up {
        icons::chevron_up(c, x as f32 + chev / 2.0, mid as f32, chev, chevron);
    }
    if let Some(x) = l.cover {
        let cy = mid - g.ret_cover / 2;
        match now.cover {
            Some((id, img)) if img.w == img.h => {
                crate::art::scaled_cached(c, t, x, cy, id, img, g.ret_cover, t.art_op())
            }
            _ => cover(c, t, thumbs, now.album, now.art, x, cy, g.ret_cover),
        }
    }
    let rx = l.text.0 as f32;
    let mut rw = (l.text.1 - l.text.0) as f32;
    if now.up_new > 0 {
        // "+N" at the text's right end: what Up Next has gained since it was opened.
        let st = sty(Family::Mono, Weight::Bold, 17.0, t.acc_ink, 0.0);
        let word = format!("+{}", now.up_new);
        let w = text::measure(f, &word, &st).ceil() as i32 + 16;
        let x = l.text.1 - w;
        fill_rect(c, x, mid - 15, w, 30, t.acc);
        text::draw(c, f, (x + 8) as f32, (mid + 6) as f32, &word, &st);
        rw -= (w + 12) as f32;
    }
    let shown: Vec<Line> = s.lines.iter().flatten().copied().collect();
    let (first, pitch) = match shown.len() {
        1 => (None, 0),
        // Two lines keep the space their own sizes ask for (Huge had them touching).
        2 => {
            let pitch = (g.ret_sub_px * 0.5 + g.ret_title_px * 0.55) as i32 + 4;
            (Some(mid - 4), pitch.max(24))
        }
        _ => (Some(mid - 14), 20),
    };
    for (i, line) in shown.iter().enumerate() {
        let (word, st) = match line {
            Line::Title => {
                let title = if now.title.is_empty() {
                    crate::i18n::text("Nothing playing")
                } else {
                    now.title
                };
                let st = sty(Family::Sans, Weight::SemiBold, g.ret_title_px, t.ink, 0.0);
                (title, st)
            }
            _ => {
                let word = if *line == Line::Artist {
                    now.artist
                } else {
                    now.elapsed
                };
                (
                    word,
                    sty(Family::Sans, Weight::Regular, g.ret_sub_px, t.dim, 0.0),
                )
            }
        };
        let base = match first {
            Some(b) => (b + i as i32 * pitch) as f32,
            None => mid as f32 + st.size * 0.35,
        };
        text::draw(c, f, rx, base, &fit(f, word, &st, rw), &st);
    }
    if let Some(x) = l.play {
        let px = x + (fr.cell - g.play) / 2;
        super::tile(c, (px, mid - g.play / 2, g.play, g.play), t.acc);
        let (pcx, ic) = ((px + g.play / 2) as f32, g.play as f32 * 0.5);
        let sign = super::Sign::of(now.playing, now.ends);
        // The triangle's weight is at its left: 2 px over looks centred.
        let nudge = if sign == super::Sign::Play { 2.0 } else { 0.0 };
        sign.draw(c, pcx + nudge, mid as f32, ic, t.acc_ink);
    }
    let edge = match s.progress {
        Edge::Hidden => return,
        Edge::Top => y,
        Edge::Bottom => y + fr.h - 3,
    };
    let done = (W as f32 * now.progress.clamp(0.0, 1.0)) as i32;
    fill_rect(c, 0, edge, done, 3, t.acc);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lib5;

    #[test]
    fn the_board_s_lines_resolve_and_bad_ones_set_nothing() {
        let mut g = lib5::BIG;
        let mut s = RetSlots::default();
        set(&mut g, &mut s, "", "h60 at top").unwrap();
        assert_eq!((g.ret_h, g.ret_edge), (60, 1));
        set(&mut g, &mut s, "cover", "none").unwrap();
        set(&mut g, &mut s, "play", "left").unwrap();
        set(&mut g, &mut s, "up", "none").unwrap();
        set(&mut g, &mut s, "lines", "title, time").unwrap();
        set(&mut g, &mut s, "progress", "top").unwrap();
        assert_eq!(s.lines, [Some(Line::Title), Some(Line::Time), None]);
        assert_eq!((s.play, s.progress), (Side::Left, Edge::Top));
        let l = lay(&Frame::full(&g, &s));
        assert_eq!((l.play, l.cover, l.text.0), (Some(0), None, 60 + 12));
        let before = (g, s.clone());
        assert!(set(&mut g, &mut s, "", "h50")
            .unwrap_err()
            .contains("ret_h"));
        assert!(set(&mut g, &mut s, "lines", "title, title")
            .unwrap_err()
            .contains("twice"));
        assert!(set(&mut g, &mut s, "lines", "a,b,c,d").is_err());
        assert!(set(&mut g, &mut s, "cover", "middle").is_err());
        assert_eq!((g, s), before);
    }

    #[test]
    fn cinder_s_bar_lays_out_as_it_was_drawn() {
        let (g, s) = (lib5::BIG, RetSlots::default());
        let l = lay(&Frame::full(&g, &s));
        // 16 + chevron 23 + 12, then the cover; Play's cell at the right edge.
        assert_eq!((l.up, l.cover), (Some(16), Some(51)));
        assert_eq!(l.play, Some(W as i32 - 72));
        assert_eq!(l.text, (51 + 56 + 12, W as i32 - 72 - 12));
    }
}
