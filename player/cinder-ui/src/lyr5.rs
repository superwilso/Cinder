//! v0.5's Lyrics: the playing song's words, big, the line being sung in the accent. Synced words
//! follow the song until the finger takes the list; plain words just scroll.

use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::lib5::{self, LibHit, Playing, Thumbs, SIDE};
use crate::lyrics::Lyrics;
use crate::np5::Size;
use crate::text::{self, Family, FontSet, TextStyle, Weight};
use crate::theme::Theme;
use crate::widgets::{center, fill_rect, fit, sty};
use embedded_graphics::pixelcolor::Rgb888;

const BACK_W: i32 = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LyrHit {
    Back,
    /// A synced line: play from it.
    Line(usize),
    Return,
    PlayPause,
}

pub fn top(size: Size) -> i32 {
    let g = lib5::geo(size);
    g.top + g.head_h
}

fn px(size: Size) -> f32 {
    match size {
        Size::Big => 29.0,
        Size::Huge => 34.0,
    }
}

fn st(size: Size, ink: Rgb888) -> TextStyle {
    sty(Family::Sans, Weight::SemiBold, px(size), ink, 0.0)
}

/// Each line's top and wrapped words, in content px, and the whole height.
pub struct Laid {
    rows: Vec<(i32, Vec<String>)>,
    h: i32,
}

/// Wrapping a song costs a measure per word, so the app keeps this while the song plays.
pub fn lay(f: &FontSet, t: &Theme, size: Size, l: &Lyrics) -> Laid {
    let st = st(size, t.ink);
    let lh = (px(size) * 1.3) as i32;
    let mut y = 12;
    let mut rows = Vec::new();
    for line in &l.lines {
        let words = match line.text.trim() {
            // A break with no words: room, and the highlight gone for its length.
            "" => Vec::new(),
            s => crate::track_info::wrap(f, s, &st, (W as i32 - 2 * SIDE) as f32),
        };
        let h = words.len().max(1) as i32 * lh + 14;
        rows.push((y, words));
        y += h;
    }
    Laid { rows, h: y + 24 }
}

impl Laid {
    pub fn max_scroll(&self, size: Size) -> i32 {
        (self.h - (lib5::ret_top(size) - top(size))).max(0)
    }

    /// The scroll that puts line `i` a third of the way down.
    pub fn follow(&self, size: Size, i: usize) -> i32 {
        let view = lib5::ret_top(size) - top(size);
        let y = self.rows.get(i).map_or(0, |r| r.0);
        (y - view / 3).clamp(0, self.max_scroll(size))
    }
}

pub fn hit(size: Size, l: Option<&Laid>, scroll: i32, x: i32, y: i32) -> Option<LyrHit> {
    if y >= lib5::ret_top(size) {
        return Some(match lib5::return_hit(size, x) {
            LibHit::PlayPause => LyrHit::PlayPause,
            _ => LyrHit::Return,
        });
    }
    if y < top(size) {
        return (y >= lib5::geo(size).top && x < BACK_W * 2).then_some(LyrHit::Back);
    }
    let cy = y - top(size) + scroll;
    let i = l?.rows.partition_point(|r| r.0 <= cy).checked_sub(1)?;
    (cy < l?.h - 24).then_some(LyrHit::Line(i))
}

#[allow(clippy::too_many_arguments)]
pub fn render(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    size: Size,
    l: Option<&Laid>,
    current: Option<usize>,
    scroll: i32,
    now: &Playing,
) {
    let g = lib5::geo(size);
    fill_rect(c, 0, g.top, W as i32, H as i32 - g.top, t.bg);
    let (tp, rt) = (top(size), g.ret_top());
    let lh = (px(size) * 1.3) as i32;
    match l {
        Some(l) => {
            for (i, (y, words)) in l.rows.iter().enumerate() {
                let y = tp + y - scroll;
                if y >= rt {
                    break;
                }
                // Plain words are all ink: there is no line to point at.
                let ink = match current {
                    Some(n) if n == i => t.acc,
                    Some(_) => t.dim,
                    None => t.ink,
                };
                let st = st(size, ink);
                for (k, s) in words.iter().enumerate() {
                    let base = y + k as i32 * lh + (px(size) * 0.95) as i32;
                    if base > tp - lh {
                        text::draw(c, f, SIDE as f32, base as f32, s.trim_end(), &st);
                    }
                }
            }
        }
        None => {
            let st = sty(Family::Sans, Weight::Regular, g.sub_px + 1.0, t.dim, 0.0);
            let words = crate::i18n::text("No lyrics for this song");
            center(c, f, 240.0, (tp + 120) as f32, words, &st);
            let words = crate::i18n::text("Put them in its tags, or a .lrc file beside it");
            center(c, f, 240.0, (tp + 156) as f32, words, &st);
        }
    }
    fill_rect(c, 0, g.top, W as i32, g.head_h, t.bg);
    let mid = g.top + g.head_h / 2;
    icons::back(c, 36.0, mid as f32, 26.0, t.ink);
    let st = sty(Family::Sans, Weight::ExtraBold, g.head_px, t.ink, 0.0);
    let base = (mid as f32 + g.head_px * 0.36).round();
    let words = crate::i18n::text("Lyrics");
    let words = fit(f, words, &st, (W as i32 - BACK_W - SIDE) as f32);
    text::draw(c, f, BACK_W as f32, base, &words, &st);
    fill_rect(c, 0, tp - 1, W as i32, 1, t.line);
    lib5::return_bar(c, t, f, thumbs, size, now);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::Line;

    #[test]
    fn lines_wrap_follow_and_answer_where_they_are_drawn() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let line = |i: u32| Line {
            at_ms: Some(i * 1000),
            text: if i == 3 {
                String::new()
            } else {
                "A line of words long enough to take two rows here".into()
            },
        };
        let lyr = Lyrics {
            lines: (0..30).map(line).collect(),
        };
        for size in [Size::Big, Size::Huge] {
            let l = lay(&f, &t, size, &lyr);
            assert!(l.rows[0].1.len() > 1);
            assert!(l.rows[3].1.is_empty());
            assert_eq!(l.follow(size, 0), 0);
            assert_eq!(l.follow(size, 29), l.max_scroll(size));
            let at = |scroll, y| hit(size, Some(&l), scroll, 240, y);
            let y = top(size) + l.rows[2].0 + 5;
            assert_eq!(at(0, y), Some(LyrHit::Line(2)));
            let s = l.follow(size, 10);
            let y = top(size) + l.rows[10].0 + 5 - s;
            assert_eq!(at(s, y), Some(LyrHit::Line(10)));
            assert_eq!(hit(size, None, 0, 240, 300), None);
            assert_eq!(hit(size, None, 0, 20, top(size) - 20), Some(LyrHit::Back));
        }
    }
}
