//! v0.5's keys: [`crate::keyboard`]'s pages, but as wide as the screen, taller at Huge, and with
//! words and signs big enough to read. The geometry here is the one source for drawing and taps.

use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::keyboard::{key_at, label_of, row_len, Key, ROWS};
use crate::np5::Size;
use crate::slots::Rect;
use crate::text::{Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center_in, fill_rect, stroke_rect, sty};

const SIDE: i32 = 8;
const GAP: i32 = 5;
/// Shift and delete; the page key; Done.
const WIDE: i32 = 62;
const PAGE: i32 = 80;
const DONE: i32 = 108;

fn key_h(size: Size) -> i32 {
    match size {
        Size::Big => 62,
        Size::Huge => 70,
    }
}

/// The first row's top.
pub fn top(size: Size) -> i32 {
    H as i32 - SIDE - ROWS as i32 * (key_h(size) + GAP) + GAP
}

/// Where a key is on screen.
pub fn key_rect(size: Size, page: u8, row: usize, col: usize) -> Option<Rect> {
    if row >= ROWS || col >= row_len(page, row) {
        return None;
    }
    let (n, col) = (row_len(page, row) as i32, col as i32);
    let y = top(size) + row as i32 * (key_h(size) + GAP);
    let right = W as i32 - SIDE;
    // The keys between the two at the ends share what is left; the odd pixels are spread out.
    let (first, last) = match row {
        2 => (WIDE, WIDE),
        3 => (PAGE, DONE),
        _ => (0, 0),
    };
    let (x, w) = match col {
        0 if first > 0 => (SIDE, first),
        k if last > 0 && k == n - 1 => (right - last, last),
        k => {
            let ends = (first > 0) as i32;
            let (from, to) = (SIDE + ends * (first + GAP), right - ends * (last + GAP));
            let (k, n) = (k - ends, n - 2 * ends);
            let at = |k: i32| from + k * (to - from + GAP) / n;
            (at(k), at(k + 1) - GAP - at(k))
        }
    };
    Some((x, y, w, key_h(size)))
}

/// The key a tap lands on: a gap belongs to the keys beside it, and a row's end keys run to the
/// edge of the glass.
pub fn hit(size: Size, page: u8, x: i32, y: i32) -> Option<Key> {
    let row = (y - top(size) + GAP / 2).div_euclid(key_h(size) + GAP);
    let row = usize::try_from(row).ok()?.min(ROWS - 1);
    let past = |c: usize| key_rect(size, page, row, c).is_some_and(|r| x > r.0 + r.2 + GAP / 2);
    let col = (0..row_len(page, row) - 1).find(|&c| !past(c));
    key_at(page, row, col.unwrap_or(row_len(page, row) - 1))
}

pub fn draw(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, page: u8, shift: bool) {
    let px = match size {
        Size::Big => 25.0,
        Size::Huge => 29.0,
    };
    for (row, col) in (0..ROWS).flat_map(|r| (0..row_len(page, r)).map(move |c| (r, c))) {
        let (Some((x, y, w, h)), Some(key)) =
            (key_rect(size, page, row, col), key_at(page, row, col))
        else {
            continue;
        };
        let accent = key == Key::Done || (key == Key::Shift && shift);
        let (bg, mut ink) = match key {
            _ if accent => (t.acc, t.acc_ink),
            Key::Char(_) => (t.panel, t.ink),
            _ => (t.line, t.ink),
        };
        match crate::parts5::dressed_button(c, t, (x, y, w, h), accent) {
            Some(words) => ink = words.ink,
            None => {
                fill_rect(c, x, y, w, h, bg);
                stroke_rect(c, x, y, w, h, if accent { t.acc } else { t.line }, 1);
            }
        }
        let mid = ((x + w / 2) as f32, (y + h / 2) as f32);
        let word = match key {
            Key::Shift => {
                icons::shift(c, mid.0, mid.1, 28.0, ink);
                continue;
            }
            Key::Backspace => {
                icons::backspace(c, mid.0, mid.1, 28.0, ink);
                continue;
            }
            Key::Space => crate::i18n::text("Space").to_string(),
            Key::Done => crate::i18n::text("Done").to_string(),
            _ => label_of(key, page, shift).0,
        };
        let (weight, px) = match key {
            Key::Char(_) => (Weight::Regular, px),
            _ => (Weight::SemiBold, px - 4.0),
        };
        let st = sty(Family::Sans, weight, px, ink, 0.0);
        center_in(c, f, (x, w), mid.1 + px * 0.35, &word, &st);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_fill_the_width_and_answer_where_they_are_drawn() {
        for size in [Size::Big, Size::Huge] {
            for (page, row) in (0..3u8).flat_map(|p| (0..ROWS).map(move |r| (p, r))) {
                let n = row_len(page, row);
                let at = |c| key_rect(size, page, row, c).unwrap();
                assert_eq!(at(0).0, SIDE);
                let e = at(n - 1);
                assert_eq!(e.0 + e.2, W as i32 - SIDE);
                for c in 0..n {
                    let (x, y, w, h) = at(c);
                    assert!(w >= 40 && y + h <= H as i32);
                    let want = key_at(page, row, c);
                    assert_eq!(hit(size, page, x + w / 2, y + h / 2), want);
                    assert_eq!(hit(size, page, x, y + 1), want);
                    assert!(c == 0 || at(c - 1).0 + at(c - 1).2 + GAP == x);
                }
                assert_eq!(hit(size, page, 0, at(0).1), key_at(page, row, 0));
                assert_eq!(hit(size, page, 479, at(0).1), key_at(page, row, n - 1));
            }
            assert_eq!(hit(size, 0, 240, top(size) - 20), None);
        }
    }
}
