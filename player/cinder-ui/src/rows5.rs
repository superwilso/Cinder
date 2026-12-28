//! Song rows' layout slots (T4 step 2, canvas board "Slots · List rows", owner 12-06):
//!
//! ```text
//! layout.big.row.cover   = none            # left <px> | right <px> | none   (px 32 to row_h)
//! layout.big.row.second  = artist · album  # artist | album | artist · album | year | none
//! layout.big.row.time    = right           # right | none
//! layout.big.row.more    = right           # right | left | none    (none: hold a row for its actions)
//! layout.big.row.playing = bar             # bars | bar | colour
//! ```
//!
//! One row style for every song list (Songs, an album, a playlist, search, Up Next): [`song_row`]
//! draws it, [`more_hit`] answers the ••• tap. The row's height stays the library table's `row_h`
//! and the cover's size its `cover`. From the edges inward: •••, the cover on the right, the time
//! (or the playing bars), then the words; a left cover and the ••• on the left start the words.
//! A row left alone is Cinder's own.
//!
//! Songs ▸ Compact layout takes `second`, `time`, `more` and `playing` through the same [`lay`]
//! ([`compact`]); it has no cover by design, so `cover` does not apply there (its one line shows the
//! second line's words after a dot).

use crate::canvas::{Canvas, W};
use crate::lib5::{self, Geo, Thumbs, SIDE};
use crate::np5::Size;
use crate::parts5::ret::Side;
use crate::slots::{done, put, within};
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{fill_rect, fit, right, stroke_rect, sty};

/// The ••• cell's width (a touch target).
pub const MORE_W: i32 = 60;
const _: () = assert!(MORE_W >= 44);
/// The width a number takes at an album row's left.
const NUM_W: i32 = 40;

/// What the second line says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Second {
    Artist,
    Album,
    ArtistAlbum,
    Year,
    Hidden,
}

/// How the playing song's row is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Cinder's: the row filled, the title in the accent, bars where the time was.
    Bars,
    /// A 4 px accent bar on the row's left edge, the title in the accent.
    Bar,
    /// The title in the accent.
    Colour,
}

/// What a theme's row slots set. `Default` is Cinder's own row.
#[derive(Clone, Debug, PartialEq)]
pub struct RowSlots {
    pub(crate) cover: Side,
    pub(crate) second: Second,
    pub(crate) time: bool,
    pub(crate) more: Side,
    pub(crate) playing: Mark,
}

impl Default for RowSlots {
    fn default() -> Self {
        RowSlots {
            cover: Side::Left,
            second: Second::Artist,
            time: true,
            more: Side::Right,
            playing: Mark::Bars,
        }
    }
}

/// `library.row = cover time dots`: the parts every row has, any of them or `none`. A
/// `layout.<size>.row.*` line says more and wins.
pub(crate) fn parts(rows: &mut [RowSlots], v: &str) -> Result<(), String> {
    let words: Vec<&str> = v.split_whitespace().collect();
    let known = |w: &&str| matches!(*w, "cover" | "time" | "dots");
    if words != ["none"] && (words.is_empty() || !words.iter().all(known)) {
        return Err("wants any of cover time dots, or none".into());
    }
    for s in rows {
        let has = |w| words.contains(&w);
        if !has("cover") {
            s.cover = Side::Hidden;
        }
        s.time = has("time");
        if !has("dots") {
            s.more = Side::Hidden;
        }
    }
    Ok(())
}

/// Set row part `part` from its line `v`. Nothing is set from a bad line.
pub(crate) fn set(g: &mut Geo, s: &mut RowSlots, part: &str, v: &str) -> Result<(), String> {
    let (mut g2, mut s2) = (*g, s.clone());
    match part {
        "cover" => {
            let mut w = v.split_whitespace();
            s2.cover = match w.next() {
                Some("left") => Side::Left,
                Some("right") => Side::Right,
                Some("none") => Side::Hidden,
                _ => return Err("wants left <px> | right <px> | none".into()),
            };
            if s2.cover != Side::Hidden {
                if let Some(n) = w.next() {
                    let px = n.parse().map_err(|_| "wants a size in px, 32 to row_h")?;
                    let px = within(px, 32, g2.row_h, "cover")?;
                    put(&mut g2, "cover", px)?;
                }
            }
            done(&mut w)?;
        }
        "second" => {
            s2.second = match v.trim() {
                "artist" => Second::Artist,
                "album" => Second::Album,
                "artist · album" => Second::ArtistAlbum,
                "year" => Second::Year,
                "none" => Second::Hidden,
                _ => return Err("wants artist | album | artist · album | year | none".into()),
            }
        }
        "time" => {
            s2.time = match v.trim() {
                "right" => true,
                "none" => false,
                _ => return Err("wants right | none".into()),
            }
        }
        "more" => {
            s2.more = match v.trim() {
                "right" => Side::Right,
                "left" => Side::Left,
                "none" => Side::Hidden,
                _ => return Err("wants right | left | none".into()),
            }
        }
        "playing" => {
            s2.playing = match v.trim() {
                "bars" => Mark::Bars,
                "bar" => Mark::Bar,
                "colour" => Mark::Colour,
                _ => return Err("wants bars | bar | colour".into()),
            }
        }
        _ => {
            return Err(format!(
                "has no part `{part}`: cover | second | time | more | playing"
            ))
        }
    }
    (*g, *s) = (g2, s2);
    Ok(())
}

/// The active theme's row slots at `size`.
pub(crate) fn slots(size: Size) -> &'static RowSlots {
    &crate::look::active().sizes.rows[usize::from(size == Size::Huge)]
}

/// A song's second line as the theme wants it; `None` makes the row one line.
pub(crate) fn second(size: Size, artist: &str, album: &str, year: i32) -> Option<String> {
    let year = if year > 0 {
        year.to_string()
    } else {
        String::new()
    };
    Some(match slots(size).second {
        Second::Artist => artist.into(),
        Second::Album => album.into(),
        Second::ArtistAlbum if album.is_empty() => artist.into(),
        Second::ArtistAlbum => format!("{artist} · {album}"),
        Second::Year => year,
        Second::Hidden => return None,
    })
}

/// Where a row's parts sit: the cover's (or number's) left edge, the ••• cell's, where the words
/// start, and the right edge the time or bars end at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Lay {
    pub cover: Option<i32>,
    pub more: Option<i32>,
    pub text: i32,
    pub end: i32,
}

/// `x0` px are kept at the left and `x1` at the right; `more` is whether this row has a •••;
/// `num` puts an album number where the cover goes.
pub(crate) fn lay(g: &Geo, s: &RowSlots, (x0, x1): (i32, i32), more: bool, num: bool) -> Lay {
    let (mut a, mut b) = (x0, W as i32 - x1);
    let mut cell = None;
    if more {
        match s.more {
            Side::Left => (cell, a) = (Some(0), a.max(MORE_W)),
            Side::Right => (b, cell) = (b - MORE_W, Some(b - MORE_W)),
            Side::Hidden => b -= SIDE,
        }
    }
    let mut cover = None;
    if num {
        (cover, a) = (Some(a), a + NUM_W);
    } else {
        match s.cover {
            Side::Left => (cover, a) = (Some(a), a + g.cover + g.gap),
            Side::Right => (cover, b) = (Some(b - g.cover), b - g.cover - g.gap),
            Side::Hidden => {}
        }
    }
    Lay {
        cover,
        more: cell,
        text: a,
        end: b,
    }
}

/// Whether a tap at `x` is a row's ••• (the row's `x1` kept clear at the right).
pub(crate) fn more_hit(size: Size, x1: i32, x: i32) -> bool {
    on_more(
        &lay(lib5::geo(size), slots(size), (SIDE, x1), true, false),
        x,
    )
}

/// A compact song row: the slots, less the cover (compact rows have none by design), laid out
/// with `x1` kept clear at the right. The words start at the left edge unless the ••• is there.
pub(crate) fn compact(size: Size, x1: i32) -> (&'static RowSlots, Lay) {
    let s = slots(size);
    let mut bare = s.clone();
    bare.cover = Side::Hidden;
    (s, lay(lib5::geo(size), &bare, (SIDE, x1), true, false))
}

fn on_more(l: &Lay, x: i32) -> bool {
    l.more.is_some_and(|m| (m..m + MORE_W).contains(&x))
}

/// What a row's end shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    Dots,
    /// Nothing; the caller draws its own (Up Next's ×).
    None,
}

/// One song row at `y`, `h` high. The caller keeps `x` = (left, right) px clear for its own parts.
pub(crate) struct Row<'a> {
    pub y: i32,
    pub h: i32,
    pub x: (i32, i32),
    pub title: &'a str,
    /// `None` is a one-line row.
    pub second: Option<&'a str>,
    /// The length at the right end ("" for none).
    pub time: &'a str,
    /// The cover's album id and art key; or the album number that replaces it.
    pub album: i64,
    pub art: &'a str,
    pub num: Option<u32>,
    pub end: End,
    /// The song playing now / one already played (steps back).
    pub on: bool,
    pub past: bool,
    /// Whether the playing bars take the time's place (search has none).
    pub bars: bool,
    /// Room between the time (or bars) and the words.
    pub gap: i32,
    /// A round cover (an artist, or `covers = round`).
    pub round: bool,
}

pub(crate) fn song_row(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    size: Size,
    r: &Row,
) {
    song_row_liked(c, t, f, thumbs, size, r, false)
}

/// The three small dots of a song row's menu (the live player's: 2 px discs, 7 px apart).
fn small_dots(c: &mut Canvas, cx: i32, cy: i32, col: embedded_graphics::pixelcolor::Rgb888) {
    for dx in [-7, 0, 7] {
        crate::icons::disc(c, cx + dx, cy, 4, col);
    }
}

/// [`song_row`], with a boxed heart before the time (or bars) for a liked song.
pub(crate) fn song_row_liked(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    size: Size,
    r: &Row,
    liked: bool,
) {
    song_row_in(c, t, f, thumbs, (lib5::geo(size), slots(size)), r, liked)
}

/// [`song_row_liked`] with the caller's numbers and parts (the Library's arranged pages).
pub(crate) fn song_row_in(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    (g, s): (&Geo, &RowSlots),
    r: &Row,
    liked: bool,
) {
    let l = lay(g, s, r.x, r.end != End::None, r.num.is_some());
    let (y, mid) = (r.y, r.y + r.h / 2);
    let mark = r.on.then_some(s.playing);
    let plain = t;
    let t = &crate::parts5::row_back(c, t, y, r.h, mark == Some(Mark::Bars));
    if mark == Some(Mark::Bar) {
        fill_rect(c, 0, y, 4, r.h, t.acc);
    }
    if let Some(m) = l.more {
        small_dots(c, m + MORE_W / 2, mid, t.faint);
    }
    let mut end = l.end;
    if mark == Some(Mark::Bars) && r.bars {
        // The live player's bars: 22 x 20, bottom-aligned.
        crate::bars::draw(c, t, (end - 22, mid - 10, 22, 20));
        end -= 22 + r.gap;
    } else if s.time && !r.time.is_empty() {
        let st = sty(Family::Mono, Weight::Regular, 16.0, t.faint, 0.06);
        right(c, f, end as f32, (mid + 5) as f32, r.time, &st);
        end -= text::measure(f, r.time, &st).ceil() as i32 + r.gap;
    }
    if liked {
        let (bx, by) = (end - 22, mid - 10);
        stroke_rect(c, bx, by, 22, 20, t.acc, 1);
        crate::icons::heart(c, (bx + 11) as f32, (by + 10) as f32, 12.0, t.acc);
        end -= 22 + r.gap;
    }
    let (ink, sub) = match (r.on, r.past) {
        (true, _) => (t.acc, t.dim),
        (_, true) => (t.dim, t.faint),
        _ => (t.ink, t.dim),
    };
    let ccy = y + (r.h - g.cover) / 2;
    match (l.cover, r.num) {
        (Some(x), Some(n)) => {
            let st = sty(Family::Mono, Weight::Regular, 18.0, t.faint, 0.0);
            text::draw(c, f, x as f32, (mid + 6) as f32, &n.to_string(), &st);
        }
        (Some(x), None) => {
            let at = (x, ccy, g.cover);
            let art = |c: &mut Canvas| {
                let art =
                    |c: &mut Canvas| lib5::cover(c, plain, thumbs, r.album, r.art, x, ccy, g.cover);
                match r.round {
                    true => lib5::round_cover(c, crate::parts5::row_ground(t), at, art),
                    false => art(c),
                }
            };
            // What has played stays readable but steps back.
            match r.past {
                true => lib5::stepped_back(c, t.bg, at, 110, art),
                false => art(c),
            }
        }
        _ => {}
    }
    let (x, w) = (l.text as f32, (end - l.text) as f32);
    let d = (r.h - g.row_h).max(0) / 2;
    let face = crate::parts5::row_family();
    let tst = sty(face, crate::look::row_weight(), g.title_px, ink, 0.0);
    match r.second.filter(|_| r.num.is_none()) {
        Some(second) => {
            let base = (y + d + g.title_base) as f32;
            text::draw(c, f, x, base, &fit(f, r.title, &tst, w), &tst);
            let st = sty(Family::Sans, Weight::Regular, g.sub_px, sub, 0.0);
            let base = (y + d + g.sub_base) as f32;
            text::draw(c, f, x, base, &fit(f, second, &st, w), &st);
        }
        None => {
            let base = mid as f32 + g.title_px * 0.35;
            text::draw(c, f, x, base, &fit(f, r.title, &tst, w), &tst);
        }
    }
    crate::parts5::row_rule(c, t, 0, y + r.h - 1, W as i32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_five_lines_read_and_refuse() {
        let (mut g, mut s) = (lib5::BIG, RowSlots::default());
        let mut set = |p, v| set(&mut g, &mut s, p, v);
        assert_eq!(set("cover", "right 56"), Ok(()));
        assert_eq!(set("second", "artist · album"), Ok(()));
        assert_eq!(set("time", "none"), Ok(()));
        assert_eq!(set("more", "left"), Ok(()));
        assert_eq!(set("playing", "colour"), Ok(()));
        assert!(set("cover", "left 20").unwrap_err().contains("outside"));
        assert!(set("cover", "none 40").unwrap_err().contains("`40`"));
        assert_eq!(set("more", "none"), Ok(()));
        assert_eq!(set("more", "left"), Ok(()));
        assert!(set("second", "genre").is_err() && set("size", "1").is_err());
        assert_eq!(
            (g.cover, s.cover, s.second, s.time, s.more, s.playing),
            (
                56,
                Side::Right,
                Second::ArtistAlbum,
                false,
                Side::Left,
                Mark::Colour
            )
        );
    }

    /// With the ••• on the left the left edge is it and the middle is the row; the cover moves
    /// right of it, and the default row has its ••• at the right.
    #[test]
    fn the_dots_are_hit_where_they_are_drawn() {
        let g = lib5::BIG;
        let mut s = RowSlots::default();
        let l = lay(&g, &s, (SIDE, 0), true, false);
        assert_eq!((l.more, l.cover), (Some(W as i32 - MORE_W), Some(SIDE)));
        assert!(!on_more(&l, 5) && on_more(&l, 470));
        s.more = Side::Left;
        let l = lay(&g, &s, (SIDE, 0), true, false);
        assert_eq!((l.more, l.cover), (Some(0), Some(MORE_W)));
        assert!(l.text > MORE_W && l.end == W as i32);
        assert!(on_more(&l, 5) && !on_more(&l, 240));
        s.more = Side::Hidden;
        let l = lay(&g, &s, (SIDE, 0), true, false);
        assert!(
            l.more.is_none() && !on_more(&l, 470),
            "none: a tap there is the row's"
        );
    }
}
