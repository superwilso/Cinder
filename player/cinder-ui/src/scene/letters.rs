//! Letters cut from a sheet: which cell holds which, and how a piece of a sheet is sampled at
//! another size (the other prepared pieces use it too).

use crate::look::import::Sheet;
use crate::slots::Rect;

/// The most cells a `.cells` line can list.
const MOST_CHARS: usize = 128;

#[derive(Clone, Debug, PartialEq)]
pub enum Glyphs {
    /// 0 to 9, `-`, space, in one row.
    Digits,
    /// The three rows of a Winamp `text.bmp`.
    Classic,
    /// These, in reading order.
    Chars(String),
}

/// A sheet of letters: each cell's size and what is in them.
#[derive(Clone, Debug, PartialEq)]
pub struct Cells {
    pub w: i32,
    pub h: i32,
    pub glyphs: Glyphs,
}

const DIGITS: &str = "0123456789- ";
/// `text.bmp`'s second row, which v0.4's `skin::text_cell` reads the same way.
const ROW1: &str = "0123456789\u{2026}.:()-'!_+\\/[]^&%,=$#";
const CLASSIC_COLS: i32 = 31;

impl Cells {
    pub fn parse(v: &str) -> Result<Cells, String> {
        const WANT: &str = "wants a cell's size and what is in the cells: `9x13 digits`, `5x6 classic` or `9x13 ABC0123`";
        let (size, rest) = v.split_once(' ').ok_or(WANT)?;
        let (w, h) = size.split_once('x').ok_or(WANT)?;
        let side = |s: &str| s.parse().ok().filter(|n| (1..=256).contains(n));
        let (w, h) = (side(w).ok_or(WANT)?, side(h).ok_or(WANT)?);
        let glyphs = match rest.trim() {
            "digits" => Glyphs::Digits,
            "classic" => Glyphs::Classic,
            s if (1..=MOST_CHARS).contains(&s.chars().count()) => Glyphs::Chars(s.to_string()),
            _ => return Err(WANT.into()),
        };
        Ok(Cells { w, h, glyphs })
    }

    /// The pixels a sheet `wide` across must have to hold every cell.
    pub fn needs(&self, wide: i32) -> (i32, i32) {
        match &self.glyphs {
            Glyphs::Digits => (DIGITS.len() as i32 * self.w, self.h),
            Glyphs::Classic => (CLASSIC_COLS * self.w, 3 * self.h),
            Glyphs::Chars(s) => {
                let cols = (wide / self.w).max(1);
                let rows = (s.chars().count() as i32 + cols - 1) / cols;
                (self.w, rows * self.h)
            }
        }
    }

    /// Where `ch` sits on a sheet `wide` across; `None` is a space.
    pub fn cell(&self, ch: char, wide: i32) -> Option<Rect> {
        let (col, row) = match &self.glyphs {
            Glyphs::Digits => (DIGITS.chars().position(|c| c == ch)? as i32, 0),
            Glyphs::Classic => classic(ch)?,
            Glyphs::Chars(s) => {
                // As written first, then the other case.
                let at = |ch: char| s.chars().position(|c| c == ch);
                let i = at(ch)
                    .or_else(|| at(ch.to_ascii_uppercase()))
                    .or_else(|| at(ch.to_ascii_lowercase()))? as i32;
                let cols = (wide / self.w).max(1);
                (i % cols, i / cols)
            }
        };
        Some((col * self.w, row * self.h, self.w, self.h))
    }
}

fn classic(ch: char) -> Option<(i32, i32)> {
    let c = ch.to_ascii_uppercase();
    Some(match c {
        'A'..='Z' => (c as i32 - 'A' as i32, 0),
        '"' => (26, 0),
        '@' => (27, 0),
        'Å' | 'å' => (0, 2),
        'Ö' | 'ö' => (1, 2),
        'Ä' | 'ä' => (2, 2),
        '?' => (3, 2),
        '*' => (4, 2),
        _ => (ROW1.chars().position(|r| r == c)? as i32, 1),
    })
}

/// The piece `(x, y, w, h)` of `s` at `dw` × `dh`, a pixel at a time, as **premultiplied**
/// (alpha, red × alpha, green × alpha, blue × alpha). `sharp` takes the nearest pixel, else the four
/// round it are mixed. A piece off the sheet reads its edge, so nothing here can run outside it.
pub(crate) fn sample(
    s: &Sheet,
    (x, y, w, h): Rect,
    (dw, dh): (i32, i32),
    sharp: bool,
    mut put: impl FnMut(i32, i32, u32, [u32; 3]),
) {
    if dw <= 0 || dh <= 0 || w <= 0 || h <= 0 || s.w == 0 || s.h == 0 || s.px.len() < s.w * s.h {
        return;
    }
    // In 8.8 fixed point, at pixel centres: where in the piece the pixel `i` of `d` falls.
    let at = |i: i32, src: i32, d: i32| {
        let v = ((2 * i as i64 + 1) * src as i64 * 128) / d as i64;
        (if sharp { v & !255 } else { v - 128 }).clamp(0, (src as i64 - 1) * 256) as u32
    };
    let cols: Vec<(u32, u32)> = (0..dw)
        .map(|i| {
            let v = at(i, w, dw);
            (v >> 8, v & 255)
        })
        .collect();
    let get = |px: i32, py: i32| {
        let px = (x.saturating_add(px)).clamp(0, s.w as i32 - 1) as usize;
        let py = (y.saturating_add(py)).clamp(0, s.h as i32 - 1) as usize;
        s.px[py * s.w + px]
    };
    for j in 0..dh {
        let v = at(j, h, dh);
        let (sy, fy) = ((v >> 8) as i32, v & 255);
        for (i, &(sx, fx)) in cols.iter().enumerate() {
            let sx = sx as i32;
            let (mut a, mut rgb) = (0u32, [0u32; 3]);
            let mut add = |p: u32, weight: u32| {
                if weight == 0 {
                    return;
                }
                let pa = p >> 24;
                a += pa * weight;
                for (c, sh) in rgb.iter_mut().zip([16, 8, 0]) {
                    *c += (((p >> sh) & 255) * pa * weight) >> 8;
                }
            };
            if fx == 0 && fy == 0 {
                add(get(sx, sy), 65536);
            } else {
                add(get(sx, sy), (256 - fx) * (256 - fy));
                add(get(sx + 1, sy), fx * (256 - fy));
                add(get(sx, sy + 1), (256 - fx) * fy);
                add(get(sx + 1, sy + 1), fx * fy);
            }
            put(i as i32, j, a >> 16, rgb.map(|c| c >> 8));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_cells_finds_its_letters() {
        let c = |v| Cells::parse(v).unwrap();
        assert_eq!(c("9x13 digits").cell('-', 99), Some((90, 0, 9, 13)));
        assert_eq!(c("5x6 classic").cell('a', 155), Some((0, 0, 5, 6)));
        assert_eq!(c("5x6 classic").cell(':', 155), Some((60, 6, 5, 6)));
        assert_eq!(c("9x13 AB12").cell('b', 18), Some((9, 0, 9, 13)));
        assert_eq!(c("9x13 AB12").cell('2', 18), Some((9, 13, 9, 13)));
        assert_eq!(c("9x13 AB12").cell('z', 18), None);
        assert!(Cells::parse("9x0 digits").is_err() && Cells::parse("digits").is_err());
    }
}
