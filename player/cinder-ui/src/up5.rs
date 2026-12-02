//! v0.5's Up Next (`docs/PLAN_v0.5.md` P3), from the playable board: the playing song, what comes
//! after it (drag the handle to reorder, the cross takes one out), and under that what has played,
//! newest first. v0.4 put the past above the playing song and scrolled past it; here the list
//! opens on the song you hear.
//!
//! Positions are arithmetic, not a list of slots: a shuffle of the whole library has thousands of
//! rows. [`render`] and [`hit`] both read [`Up::span`] and [`Up::at`].

use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::lib5::{self, LibHit, Playing, Thumbs, SIDE};
use crate::model::SongRow;
use crate::np5::Size;
use crate::parts5::Chip;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{fill_rect, fit, right, sty};

const SEC_H: i32 = 48;
const CHIP_H: i32 = 56;
const CHIPS_H: i32 = CHIP_H + 12;
/// The handle's and the cross's strips at a row's ends.
const GRIP_W: i32 = 52;
const CROSS_W: i32 = 64;

/// What the screen shows. Ids; `row` finds a song (None: it left the library).
pub struct Up<'a> {
    pub size: Size,
    pub now: Option<i64>,
    pub next: &'a [i64],
    /// Oldest first; drawn newest first.
    pub hist: &'a [i64],
    /// "24 songs, 1:32:10": counted by the app when the list changes.
    pub left: &'a str,
    pub scroll: i32,
    pub drag: Option<Drag>,
    /// The Clear (or Delete) chip was tapped once: it asks.
    pub sure: bool,
    /// Editing a playlist of this name: its songs alone, and Rename and Delete for chips.
    pub list: Option<&'a str>,
}

/// A row in the finger's hand: where it came from, where it would land, the finger's y and where
/// in the row it holds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Drag {
    pub from: usize,
    pub to: usize,
    pub y: i32,
    pub hold: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UpHit {
    Back,
    /// Mix, or Rename for a playlist.
    Mix,
    Save,
    /// Clear, or Delete for a playlist.
    Clear,
    ClearHistory,
    /// The playing row.
    Now,
    /// Rows of `next`: the song, its cross, its handle.
    Row(usize),
    Remove(usize),
    Grip(usize),
    /// A row of the history, 0 = newest.
    Heard(usize),
    Return,
    PlayPause,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Slot {
    Now,
    NextHead,
    Empty,
    Next(usize),
    HistHead,
    Heard(usize),
}

fn chips_top(size: Size) -> i32 {
    let g = lib5::geo(size);
    g.top + g.head_h
}

pub fn list_top(size: Size) -> i32 {
    chips_top(size) + CHIPS_H
}

impl Up<'_> {
    fn row_h(&self) -> i32 {
        lib5::geo(self.size).row_h
    }

    fn now_h(&self) -> i32 {
        if self.now.is_some() {
            SEC_H + self.row_h()
        } else {
            0
        }
    }

    /// The heading over `next`; a playlist's songs need none.
    fn next_head(&self) -> i32 {
        if self.list.is_some() {
            0
        } else {
            SEC_H
        }
    }

    /// Content y where the rows of `next` start, and where they end.
    fn next_span(&self) -> (i32, i32) {
        let top = self.now_h() + self.next_head();
        (top, top + self.next.len().max(1) as i32 * self.row_h())
    }

    fn content_h(&self) -> i32 {
        let end = self.next_span().1;
        if self.hist.is_empty() {
            end
        } else {
            end + SEC_H + self.hist.len() as i32 * self.row_h()
        }
    }

    pub fn max_scroll(&self) -> i32 {
        (self.content_h() - (lib5::ret_top(self.size) - list_top(self.size))).max(0)
    }

    /// What is at content y `y`, and that thing's top.
    fn at(&self, y: i32) -> Option<(Slot, i32)> {
        let h = self.row_h();
        if y < 0 || y >= self.content_h() {
            return None;
        }
        if y < self.now_h() {
            return (y >= SEC_H).then_some((Slot::Now, SEC_H));
        }
        let (a, b) = self.next_span();
        if y < a {
            return Some((Slot::NextHead, a - self.next_head()));
        }
        if y < b {
            let k = (y - a) / h;
            let slot = if self.next.is_empty() {
                Slot::Empty
            } else {
                Slot::Next(k as usize)
            };
            return Some((slot, a + k * h));
        }
        if y < b + SEC_H {
            return Some((Slot::HistHead, b));
        }
        let k = (y - b - SEC_H) / h;
        Some((Slot::Heard(k as usize), b + SEC_H + k * h))
    }

    /// A row picked up at screen (x, y): on its handle, or anywhere on it after a hold.
    pub fn pick_up(&self, x: i32, y: i32, hold: bool) -> Option<Drag> {
        if y < list_top(self.size) || y >= lib5::ret_top(self.size) || !(hold || x < GRIP_W) {
            return None;
        }
        let cy = y - list_top(self.size) + self.scroll;
        match self.at(cy)? {
            (Slot::Next(k), top) => Some(Drag {
                from: k,
                to: k,
                y,
                hold: cy - top,
            }),
            _ => None,
        }
    }

    /// The drag with the finger at screen y: which row it would land on.
    pub fn drag_to(&self, mut d: Drag, y: i32) -> Drag {
        d.y = y;
        let mid = y - d.hold + self.row_h() / 2 - list_top(self.size) + self.scroll;
        let k = (mid - self.next_span().0).div_euclid(self.row_h());
        d.to = k.clamp(0, self.next.len() as i32 - 1) as usize;
        d
    }

    /// Px to scroll this frame while a row is held at the list's edge.
    pub fn edge_scroll(&self, y: i32) -> i32 {
        let (top, bot) = (list_top(self.size), lib5::ret_top(self.size));
        let band = self.row_h() * 3 / 4;
        if y < top + band {
            -12
        } else if y > bot - band {
            12
        } else {
            0
        }
    }
}

/// The chips: word, what it means, whether it does anything now.
fn chips(u: &Up) -> Vec<(String, UpHit, bool)> {
    let text = |s| crate::i18n::text(s).to_string();
    let n = u.next.len();
    if u.list.is_some() {
        let del = if u.sure {
            "Delete this playlist?"
        } else {
            "Delete"
        };
        return vec![
            (text("Rename"), UpHit::Mix, true),
            (text(del), UpHit::Clear, true),
        ];
    }
    let clear = match (u.sure, n) {
        (false, _) => text("Clear"),
        (true, 1) => text("Clear 1 song?"),
        (true, n) => crate::ui_format!("Clear {n} songs?", n = n),
    };
    vec![
        (text("Mix"), UpHit::Mix, n > 1),
        (text("Save"), UpHit::Save, u.now.is_some()),
        (clear, UpHit::Clear, n > 0),
    ]
}

/// Each chip's (x, w), measured with the fonts.
fn chip_rects(f: &FontSet, t: &Theme, u: &Up) -> Vec<(i32, i32)> {
    let st = chip_style(t, u.size);
    let mut x = SIDE;
    let mut out = Vec::new();
    for (word, ..) in chips(u) {
        let w = 40 + text::measure(f, &word, &st).ceil() as i32;
        out.push((x, w));
        x += w + 8;
    }
    out
}

fn chip_style(t: &Theme, size: Size) -> text::TextStyle {
    sty(
        Family::Sans,
        Weight::SemiBold,
        lib5::geo(size).chip_px,
        t.ink,
        0.0,
    )
}

pub fn hit(f: &FontSet, t: &Theme, u: &Up, x: i32, y: i32) -> Option<UpHit> {
    let g = lib5::geo(u.size);
    if y >= g.ret_top() {
        return Some(match lib5::return_hit(u.size, x) {
            LibHit::PlayPause => UpHit::PlayPause,
            _ => UpHit::Return,
        });
    }
    if y >= list_top(u.size) {
        let (slot, _) = u.at(y - list_top(u.size) + u.scroll)?;
        return match slot {
            Slot::Now => Some(UpHit::Now),
            Slot::Next(k) if x >= W as i32 - CROSS_W => Some(UpHit::Remove(k)),
            Slot::Next(k) if x < GRIP_W => Some(UpHit::Grip(k)),
            Slot::Next(k) => Some(UpHit::Row(k)),
            Slot::HistHead if x >= W as i32 / 2 => Some(UpHit::ClearHistory),
            Slot::Heard(k) => Some(UpHit::Heard(k)),
            _ => None,
        };
    }
    if y >= chips_top(u.size) {
        let rects = chip_rects(f, t, u);
        let i = rects
            .iter()
            .position(|&(cx, w)| (cx..cx + w).contains(&x))?;
        let (_, hit, live) = chips(u).swap_remove(i);
        return live.then_some(hit);
    }
    (y >= g.top && x < lib5::BACK_W * 2).then_some(UpHit::Back)
}

/// One song: its cover, name and artist, with `x0` px kept at the left and `x1` at the right.
fn song(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    u: &Up,
    s: Option<&SongRow>,
    (y, x0, x1): (i32, i32, i32),
    (on, past): (bool, bool),
) {
    let g = lib5::geo(u.size);
    let (name, artist, album, art) =
        s.map_or((crate::i18n::text("Not in the library"), "", 0, ""), |s| {
            (
                &s.title as &str,
                &s.artist as &str,
                s.album_id,
                &s.art as &str,
            )
        });
    lib5::cover(
        c,
        t,
        thumbs,
        album,
        art,
        x0,
        y + (g.row_h - g.cover) / 2,
        g.cover,
    );
    if past {
        // What has played stays readable but steps back.
        for py in 0..g.cover {
            for px in 0..g.cover {
                c.blend(x0 + px, y + (g.row_h - g.cover) / 2 + py, t.bg, 110);
            }
        }
    }
    let tx = x0 + g.cover + g.gap;
    let w = (W as i32 - x1 - tx) as f32;
    let (ink, sub) = match (on, past) {
        (true, _) => (t.acc, t.dim),
        (_, true) => (t.dim, t.faint),
        _ => (t.ink, t.dim),
    };
    let st = sty(Family::Sans, Weight::SemiBold, g.title_px, ink, 0.0);
    let base = (y + g.title_base) as f32;
    text::draw(c, f, tx as f32, base, &fit(f, name, &st, w), &st);
    let st = sty(Family::Sans, Weight::Regular, g.sub_px, sub, 0.0);
    let base = (y + g.sub_base) as f32;
    text::draw(c, f, tx as f32, base, &fit(f, artist, &st, w), &st);
}

fn head(c: &mut Canvas, t: &Theme, f: &FontSet, y: i32, words: &str, action: &str) {
    let st = sty(Family::Mono, Weight::Regular, 14.0, t.faint, 0.12);
    text::draw(c, f, SIDE as f32, (y + 33) as f32, words, &st);
    if !action.is_empty() {
        let st = sty(Family::Mono, Weight::Regular, 14.0, t.dim, 0.12);
        right(c, f, (W as i32 - SIDE) as f32, (y + 33) as f32, action, &st);
    }
}

pub fn render<'a>(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    row: &dyn Fn(i64) -> Option<&'a SongRow>,
    u: &Up,
    now: &Playing,
) {
    let g = lib5::geo(u.size);
    fill_rect(c, 0, g.top, W as i32, H as i32 - g.top, t.bg);
    let (lt, rt, h) = (list_top(u.size), g.ret_top(), g.row_h);
    let sy = |content: i32| lt + content - u.scroll;

    if u.now.is_some() {
        head(c, t, f, sy(0), crate::i18n::text("NOW PLAYING"), "");
        let y = sy(SEC_H);
        crate::parts5::chosen_row(c, t, 0, y, W as i32, h);
        let s = u.now.and_then(row);
        song(c, t, f, thumbs, u, s, (y, SIDE, SIDE + 36), (true, false));
        lib5::playing_bars(c, t, W as i32 - SIDE - 9, y + h / 2);
        crate::parts5::row_rule(c, t, 0, y + h - 1, W as i32);
    }
    let (a, b) = u.next_span();
    if u.list.is_none() {
        let words = crate::i18n::text("NEXT UP");
        head(c, t, f, sy(a - SEC_H), words, "");
    }
    if u.next.is_empty() {
        let st = sty(Family::Sans, Weight::Regular, g.sub_px, t.dim, 0.0);
        for (i, l) in [
            crate::i18n::text(if u.list.is_some() {
                "No songs yet."
            } else {
                "Nothing after this song."
            }),
            crate::i18n::text(if u.list.is_some() {
                "Add them from a song's … menu."
            } else {
                "Swipe a Library row to add it."
            }),
        ]
        .iter()
        .enumerate()
        {
            let y = sy(a) + 34 + i as i32 * 30;
            text::draw(c, f, SIDE as f32, y as f32, l, &st);
        }
    }
    // Rows part around the one in the finger's hand.
    let order = |k: usize| match u.drag {
        Some(d) if k == d.to => None,
        Some(d) => {
            let k = if k > d.to { k - 1 } else { k };
            Some(if k >= d.from { k + 1 } else { k })
        }
        None => Some(k),
    };
    let first = ((u.scroll - a) / h).max(0) as usize;
    for k in first..u.next.len() {
        let y = sy(a + k as i32 * h);
        if y >= rt {
            break;
        }
        let Some(k) = order(k) else { continue };
        next_row(c, t, f, thumbs, u, row(u.next[k]), y);
    }
    if !u.hist.is_empty() {
        let words = crate::i18n::text("PREVIOUSLY PLAYED");
        head(c, t, f, sy(b), words, crate::i18n::text("CLEAR"));
        let top = b + SEC_H;
        let first = ((u.scroll - top) / h).max(0) as usize;
        for k in first..u.hist.len() {
            let y = sy(top + k as i32 * h);
            if y >= rt {
                break;
            }
            let s = row(u.hist[u.hist.len() - 1 - k]);
            song(c, t, f, thumbs, u, s, (y, SIDE, SIDE), (false, true));
            crate::parts5::row_rule(c, t, 0, y + h - 1, W as i32);
        }
    }
    if let Some(d) = u.drag {
        let y = (d.y - d.hold).clamp(lt - h / 2, rt - h / 2);
        fill_rect(c, 0, y, W as i32, h, t.panel);
        if let Some(id) = u.next.get(d.from) {
            next_row(c, t, f, thumbs, u, row(*id), y);
        }
        fill_rect(c, 0, y, W as i32, 2, t.acc);
        fill_rect(c, 0, y + h - 2, W as i32, 2, t.acc);
    }

    // The header and the chips cover what scrolled under them.
    fill_rect(c, 0, g.top, W as i32, lt - g.top, t.bg);
    let words = u.list.unwrap_or(crate::i18n::text("Up Next"));
    lib5::header(c, t, f, u.size, words);
    let cy = chips_top(u.size);
    // How much there is, where the chips leave room.
    let st = sty(Family::Mono, Weight::Regular, 15.0, t.dim, 0.0);
    let end = chip_rects(f, t, u).last().map_or(SIDE, |r| r.0 + r.1);
    for (i, s) in u.left.split("  ").enumerate() {
        if ((W as i32 - SIDE - end - 8) as f32) > text::measure(f, s, &st) {
            let y = (cy + 24 + i as i32 * 22) as f32;
            right(c, f, (W as i32 - SIDE) as f32, y, s, &st);
        }
    }
    for ((x, w), (word, hit, live)) in chip_rects(f, t, u).into_iter().zip(chips(u)) {
        let state = match (hit == UpHit::Clear && u.sure, live) {
            (true, _) => Chip::Asking,
            (_, true) => Chip::Off,
            _ => Chip::Idle,
        };
        let ink = crate::parts5::chip(c, t, x, cy, w, CHIP_H, state);
        let st = sty(Family::Sans, Weight::SemiBold, g.chip_px, ink, 0.0);
        let base = (cy + CHIP_H / 2) as f32 + g.chip_px * 0.35;
        crate::widgets::center(c, f, (x + w / 2) as f32, base, &word, &st);
    }
    fill_rect(c, 0, lt - 1, W as i32, 1, t.line);
    crate::parts5::return_bar(c, t, f, thumbs, u.size, now);
}

fn next_row(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    u: &Up,
    s: Option<&SongRow>,
    y: i32,
) {
    let h = u.row_h();
    let mid = (y + h / 2) as f32;
    icons::grip(c, (GRIP_W / 2) as f32, mid, 24.0, t.faint);
    song(c, t, f, thumbs, u, s, (y, GRIP_W, CROSS_W), (false, false));
    let cx = (W as i32 - CROSS_W / 2) as f32;
    icons::close(c, cx, mid, 20.0, t.dim);
    crate::parts5::row_rule(c, t, 0, y + h - 1, W as i32);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up<'a>(size: Size, next: &'a [i64], hist: &'a [i64]) -> Up<'a> {
        Up {
            size,
            now: Some(1),
            next,
            hist,
            left: "",
            scroll: 0,
            drag: None,
            sure: false,
            list: None,
        }
    }

    /// Every tap lands on what is drawn there, scrolled or not, at both sizes.
    #[test]
    fn taps_land_on_what_is_drawn() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        for size in [Size::Big, Size::Huge] {
            let next = [2, 3, 4, 5, 6, 7, 8, 9];
            let mut u = up(size, &next, &[10, 11]);
            let (h, lt) = (u.row_h(), list_top(size));
            let at = |u: &Up, x, y| hit(&f, &t, u, x, y);
            assert_eq!(at(&u, 30, lib5::geo(size).top + 20), Some(UpHit::Back));
            assert_eq!(at(&u, 240, lt + SEC_H + 5), Some(UpHit::Now));
            let a = lt + u.next_span().0;
            assert_eq!(at(&u, 240, a + 5), Some(UpHit::Row(0)));
            assert_eq!(at(&u, 240, a + h + 5), Some(UpHit::Row(1)));
            assert_eq!(at(&u, 470, a + 5), Some(UpHit::Remove(0)));
            assert_eq!(at(&u, 10, a + 5), Some(UpHit::Grip(0)));
            assert_eq!(at(&u, 240, 795), Some(UpHit::Return));
            assert_eq!(at(&u, 470, 795), Some(UpHit::PlayPause));
            let rects = chip_rects(&f, &t, &u);
            let cy = chips_top(size) + 30;
            assert_eq!(at(&u, rects[0].0 + 5, cy), Some(UpHit::Mix));
            assert_eq!(at(&u, rects[1].0 + 5, cy), Some(UpHit::Save));
            assert_eq!(at(&u, rects[2].0 + 5, cy), Some(UpHit::Clear));
            u.sure = true;
            let r = chip_rects(&f, &t, &u)[2];
            assert!(r.0 + r.1 <= W as i32 - SIDE, "the question fits");
            u.scroll = u.max_scroll();
            let last = lib5::ret_top(size) - h + 5;
            assert_eq!(
                at(&u, 240, last),
                Some(UpHit::Heard(1)),
                "oldest at the end"
            );
            assert_eq!(at(&u, 400, last - h - SEC_H), Some(UpHit::ClearHistory));
            u.next = &[];
            assert_eq!(at(&u, rects[2].0 + 5, cy), None, "nothing to clear");
            // A playlist being edited: its songs start at the list's top, and Delete always works.
            (u.next, u.now, u.hist, u.list, u.scroll) = (&next, None, &[], Some("Running"), 0);
            assert_eq!(at(&u, 240, lt + 5), Some(UpHit::Row(0)));
            let r = chip_rects(&f, &t, &u);
            assert_eq!(at(&u, r[1].0 + 5, cy), Some(UpHit::Clear));
            assert!(r[1].0 + r[1].1 <= W as i32 - SIDE);
        }
    }

    /// A row lifts by its handle, or from anywhere after a hold, and lands under the finger.
    #[test]
    fn a_row_lifts_and_lands() {
        let next = [2, 3, 4, 5];
        let u = up(Size::Big, &next, &[]);
        let a = list_top(Size::Big) + u.next_span().0;
        assert_eq!(u.pick_up(240, a + 10, false), None);
        assert_eq!(u.pick_up(240, a - 60, true), None, "not the playing row");
        let d = u.pick_up(20, a + 10, false).unwrap();
        assert!(u.pick_up(240, a + 10, true).is_some());
        assert_eq!(u.drag_to(d, a + 10 + 88).to, 1);
        assert_eq!(u.drag_to(d, 5000).to, 3);
        assert_eq!(u.drag_to(d, -5000).to, 0);
        assert!(u.edge_scroll(a - 200) < 0 && u.edge_scroll(690) > 0);
    }
}
