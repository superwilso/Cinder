//! v0.5's Up Next (`docs/PLAN_v0.5.md` P3), from the playable board: the playing song, what comes
//! after it (drag the handle to reorder, the cross takes one out), and under that what has played,
//! oldest first, ABOVE the playing song as in v0.4 and the live player; the list opens scrolled
//! to the song you hear ([`Up::home`]).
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
use crate::widgets::{fill_rect, right, sty};

const SEC_H: i32 = 48;
fn chip_h(size: Size) -> i32 {
    match size {
        Size::Big => 56,
        Size::Huge => 64,
    }
}
/// The handle's and the cross's strips at a row's ends.
const GRIP_W: i32 = 52;
const CROSS_W: i32 = 64;
/// Huge's Undo in the header: a finger's square.
const UNDO_W: i32 = 56;
const UNDO_PX: f32 = 30.0;

/// The playlist editor's hint under its songs (the 12-03 canvas board's words, in v0.5's terms).
const HINT: &str =
    "Tap a song to keep it with the one above. Kept songs play together, in order, even on shuffle.";
/// Three lines at Huge's sub size fit; the space is reserved whether or not they wrap.
const HINT_LINES: usize = 3;
const HINT_LEAD: i32 = 32;
const HINT_H: i32 = 34 + HINT_LINES as i32 * HINT_LEAD;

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
    /// Kept together (`glue5`): the playing song is kept with `next[0]`, and `joined[k]` says
    /// `next[k]` is kept with `next[k + 1]`. Empty: nothing is.
    pub joined: &'a [bool],
    pub now_joined: bool,
    /// The playing song is a played one put back by a tap on its history row.
    pub again: bool,
    /// Settings let a swipe across a Library row add it: the empty queue says so.
    pub swipe: bool,
    /// A change to Up Next can be taken back.
    pub undo: bool,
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
    /// A playlist's Cover chip.
    Cover,
    /// A playlist's Add songs chip.
    AddSongs,
    ClearHistory,
    /// Take back the last change: a chip, at Huge an icon in the header.
    Undo,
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
    chips_top(size) + chip_h(size) + 12 + lib5::geo(size).gap()
}

impl Up<'_> {
    pub fn row_h(&self) -> i32 {
        lib5::geo(self.size).row_h
    }

    fn now_h(&self) -> i32 {
        if self.now.is_some() {
            SEC_H + self.row_h()
        } else {
            0
        }
    }

    /// The history above the playing song: its heading and rows, or nothing.
    fn hist_h(&self) -> i32 {
        if self.hist.is_empty() {
            0
        } else {
            SEC_H + self.hist.len() as i32 * self.row_h()
        }
    }

    /// The scroll that puts the playing song at the top: where Up Next opens.
    pub fn home(&self) -> i32 {
        self.hist_h().min(self.max_scroll())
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
        let top = self.hist_h() + self.now_h() + self.next_head();
        (top, top + self.next.len().max(1) as i32 * self.row_h())
    }

    /// Under a playlist's songs, how to keep one with the one above (a tap on its row): only once
    /// there are two to join.
    fn hint_h(&self) -> i32 {
        if self.list.is_some() && self.next.len() >= 2 {
            HINT_H
        } else {
            0
        }
    }

    /// Long enough that the playing song can reach the top, as the live player pads it.
    fn content_h(&self) -> i32 {
        let body = lib5::ret_top(self.size) - list_top(self.size);
        (self.next_span().1 + self.hint_h()).max(self.hist_h() + body)
    }

    pub fn max_scroll(&self) -> i32 {
        (self.content_h() - (lib5::ret_top(self.size) - list_top(self.size))).max(0)
    }

    /// What is at content y `y`, and that thing's top.
    fn at(&self, y: i32) -> Option<(Slot, i32)> {
        let h = self.row_h();
        let (a, b) = self.next_span();
        if y < 0 || y >= b {
            return None;
        }
        let hh = self.hist_h();
        if y < hh {
            if y < SEC_H {
                return Some((Slot::HistHead, 0));
            }
            let k = (y - SEC_H) / h;
            return Some((Slot::Heard(self.hist.len() - 1 - k as usize), SEC_H + k * h));
        }
        if y < hh + self.now_h() {
            return (y >= hh + SEC_H).then_some((Slot::Now, hh + SEC_H));
        }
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
        unreachable!()
    }

    /// The screen band (y, h) of the Up Next row under `y`, which a swipe moves.
    pub fn next_band(&self, y: i32) -> Option<(i32, i32)> {
        let top = list_top(self.size);
        match self.at(y - top + self.scroll)? {
            (Slot::Next(_), at) if y >= top => Some((top + at - self.scroll, self.row_h())),
            _ => None,
        }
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
        d.to = k.clamp(0, (self.next.len() as i32 - 1).max(0)) as usize;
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
        let del = if u.sure { "Delete?" } else { "Delete" };
        return vec![
            (text("Rename"), UpHit::Mix, true),
            (text("Cover"), UpHit::Cover, true),
            (text("Add songs"), UpHit::AddSongs, true),
            (text(del), UpHit::Clear, true),
        ];
    }
    let clear = match (u.sure, n) {
        (false, _) => text("Clear"),
        (true, 1) => text("Clear 1 song?"),
        (true, n) => crate::ui_format!("Clear {n} songs?", n = n),
    };
    let mut out = vec![
        (text("Mix"), UpHit::Mix, n > 1),
        (text("Save"), UpHit::Save, u.now.is_some()),
        (clear, UpHit::Clear, n > 0),
    ];
    // An icon, no word. Huge's row has no room for it: it is in the header.
    if u.size == Size::Big {
        out.push((String::new(), UpHit::Undo, u.undo));
    }
    out
}

/// Huge's Undo (x, y, w, h): at the header's right, left of the clock where it has one.
fn undo_box(size: Size) -> (i32, i32, i32, i32) {
    let g = lib5::geo(size);
    let x = W as i32 - lib5::clock_w(size) - UNDO_W;
    let y = (g.top + (g.head_h - UNDO_W) / 2).max(0);
    (x, y, UNDO_W, UNDO_W)
}

/// Each chip's (x, w), measured with the fonts. One with no word is a square, for its icon.
fn chip_rects(f: &FontSet, t: &Theme, u: &Up) -> Vec<(i32, i32)> {
    let st = chip_style(t, u.size);
    let words: Vec<Option<i32>> = chips(u)
        .iter()
        .map(|c| (!c.0.is_empty()).then(|| text::measure(f, &c.0, &st).ceil() as i32))
        .collect();
    let square = chip_h(u.size);
    // 40 px of padding a worded chip, less when the row would not fit; four playlist chips at
    // Huge take 12 px margins and 4 px gaps as well.
    let n = words.len().max(1) as i32;
    let worded = words.iter().flatten().count().max(1) as i32;
    let sum: i32 = words.iter().map(|w| w.unwrap_or(square)).sum();
    let (side, gap) = match (W as i32 - 2 * SIDE - 8 * (n - 1) - sum) / worded {
        p if p >= 12 => (SIDE, 8),
        _ => (12, 4),
    };
    let pad = ((W as i32 - 2 * side - gap * (n - 1) - sum) / worded).clamp(8, 40);
    let mut x = side;
    let mut out = Vec::new();
    for w in words {
        let w = w.map_or(square, |w| pad + w);
        out.push((x, w));
        x += w + gap;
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
    if lib5::on_bar(u.size, list_top(u.size), y) {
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
    if u.list.is_none() && u.size == Size::Huge {
        let (bx, by, w, h) = undo_box(u.size);
        if (bx..bx + w).contains(&x) && (by..by + h).contains(&y) {
            return u.undo.then_some(UpHit::Undo);
        }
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
    join: (bool, bool),
) {
    let sec = s.and_then(|s| crate::rows5::second(u.size, &s.artist, &s.art, s.year));
    let r = crate::rows5::Row {
        y,
        h: u.row_h(),
        x: (x0, x1),
        title: s.map_or(crate::i18n::text("Not in the library"), |s| &s.title),
        second: sec.as_deref().or_else(|| s.is_none().then_some("")),
        time: "",
        album: s.map_or(0, |s| s.album_id),
        art: s.map_or("", |s| &s.art),
        num: None,
        end: crate::rows5::End::None,
        on,
        past,
        bars: false,
        gap: 18,
        round: false,
    };
    crate::rows5::song_row(c, t, f, thumbs, u.size, &r);
    crate::glue5::bracket(c, t, x0 - 12, y, u.row_h(), join.0, join.1);
}

fn head(c: &mut Canvas, t: &Theme, f: &FontSet, y: i32, words: &str, action: &str) {
    let st = sty(Family::Mono, Weight::Regular, 16.0, t.faint, 0.12);
    text::draw(c, f, SIDE as f32, (y + 33) as f32, words, &st);
    if !action.is_empty() {
        let st = sty(Family::Mono, Weight::Regular, 16.0, t.dim, 0.12);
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
    crate::look::clear_page(c, t, g.top, H as i32 - g.top);
    let (lt, rt, h) = (list_top(u.size), g.foot(), g.row_h);
    let sy = |content: i32| lt + content - u.scroll;

    let hh = u.hist_h();
    if !u.hist.is_empty() {
        let words = crate::i18n::text("PREVIOUSLY PLAYED");
        head(c, t, f, sy(0), words, crate::i18n::text("CLEAR"));
        let first = ((u.scroll - SEC_H) / h).max(0) as usize;
        for k in first..u.hist.len() {
            let y = sy(SEC_H + k as i32 * h);
            if y >= rt {
                break;
            }
            let s = row(u.hist[k]);
            song(
                c,
                t,
                f,
                thumbs,
                u,
                s,
                (y, SIDE, SIDE),
                (false, true),
                (false, false),
            );
        }
    }
    if u.now.is_some() {
        let words = if u.again {
            "PLAYING AGAIN"
        } else {
            "NOW PLAYING"
        };
        head(c, t, f, sy(hh), crate::i18n::text(words), "");
        let y = sy(hh + SEC_H);
        let s = u.now.and_then(row);
        song(
            c,
            t,
            f,
            thumbs,
            u,
            s,
            (y, SIDE, SIDE),
            (true, false),
            (false, u.now_joined),
        );
    }
    let a = u.next_span().0;
    if u.list.is_none() {
        let words = crate::i18n::text("NEXT UP");
        head(c, t, f, sy(a - SEC_H), words, "");
    }
    if u.next.is_empty() {
        let st = sty(Family::Sans, Weight::Regular, g.sub_px, t.dim, 0.0);
        for (i, l) in [
            crate::i18n::text(match (u.list, u.now) {
                (Some(_), _) => "No songs yet.",
                (None, Some(_)) => "Nothing after this song.",
                (None, None) => "Up Next is empty.",
            }),
            crate::i18n::text(if u.list.is_none() && u.swipe {
                "Swipe a Library row to add it."
            } else {
                "Add them from a song's … menu."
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
        next_row(c, t, f, thumbs, u, row(u.next[k]), y, k);
    }
    if u.hint_h() > 0 {
        let st = sty(Family::Sans, Weight::Regular, g.sub_px, t.dim, 0.0);
        let width = (W as i32 - 2 * SIDE) as f32;
        let lines = crate::widgets::wrap(f, crate::i18n::text(HINT), &st, width);
        let top = sy(u.next_span().1);
        for (i, l) in lines.iter().take(HINT_LINES).enumerate() {
            let y = top + 34 + i as i32 * HINT_LEAD;
            if y > lt && y < rt {
                text::draw(c, f, SIDE as f32, y as f32, l, &st);
            }
        }
    }
    if let Some(d) = u.drag {
        let y = (d.y - d.hold).clamp(lt - h / 2, rt - h / 2);
        fill_rect(c, 0, y, W as i32, h, t.panel);
        if let Some(id) = u.next.get(d.from) {
            next_row(c, t, f, thumbs, u, row(*id), y, d.from);
        }
        fill_rect(c, 0, y, W as i32, 2, t.acc);
        fill_rect(c, 0, y + h - 2, W as i32, 2, t.acc);
    }

    // The header and the chips cover what scrolled under them.
    crate::look::clear_page(c, t, g.top, lt - g.top);
    let words = u.list.unwrap_or(crate::i18n::text("Up Next"));
    let cy = chips_top(u.size);
    // How much there is: two short lines.
    let st = sty(Family::Mono, Weight::Regular, 17.0, t.dim, 0.0);
    let left = u.left.split("  ").filter(|s| !s.is_empty());
    match (u.list, u.size) {
        // Big's Undo chip took their room: at the header's right, clear of the title.
        (None, Size::Big) => {
            let head = lib5::band(c, t, g.top, g.head_h);
            icons::back(c, 32.0, (g.top + g.head_h / 2) as f32, 26.0, head.ink);
            let end = lib5::title(c, &head, f, u.size, words, lib5::BACK_W, 0);
            let xr = (W as i32 - lib5::clock_w(u.size).max(SIDE)) as f32;
            let st = sty(Family::Mono, Weight::Regular, 17.0, head.dim, 0.0);
            let lines: Vec<&str> = left.collect();
            let first = g.top + g.head_h / 2 + 6 - (lines.len() as i32 - 1) * 11;
            for (i, s) in lines.iter().enumerate() {
                let st = crate::widgets::shrink(f, s, &st, xr - end - 8.0);
                if xr - end - 8.0 >= text::measure(f, s, &st) {
                    right(c, f, xr, (first + i as i32 * 22) as f32, s, &st);
                }
            }
        }
        // Where the chips leave room.
        _ => {
            match u.list {
                Some(_) => {
                    lib5::header(c, t, f, u.size, words);
                }
                None => {
                    let head = lib5::band(c, t, g.top, g.head_h);
                    icons::back(c, 32.0, (g.top + g.head_h / 2) as f32, 26.0, head.ink);
                    lib5::title(c, &head, f, u.size, words, lib5::BACK_W, UNDO_W);
                    let (x, y, w, h) = undo_box(u.size);
                    let ink = if u.undo { head.ink } else { head.faint };
                    icons::undo(c, (x + w / 2) as f32, (y + h / 2) as f32, UNDO_PX, ink);
                }
            }
            let end = chip_rects(f, t, u).last().map_or(SIDE, |r| r.0 + r.1);
            for (i, s) in left.enumerate() {
                if ((W as i32 - SIDE - end - 8) as f32) > text::measure(f, s, &st) {
                    let y = (cy + 24 + i as i32 * 22) as f32;
                    right(c, f, (W as i32 - SIDE) as f32, y, s, &st);
                }
            }
        }
    }
    for ((x, w), (word, hit, live)) in chip_rects(f, t, u).into_iter().zip(chips(u)) {
        let state = match (hit == UpHit::Clear && u.sure, live) {
            (true, _) => Chip::Asking,
            (_, true) => Chip::Off,
            _ => Chip::Idle,
        };
        let ink = crate::parts5::chip(c, t, x, cy, w, chip_h(u.size), state);
        let st = sty(Family::Sans, Weight::SemiBold, g.chip_px, ink, 0.0);
        let base = (cy + chip_h(u.size) / 2) as f32 + g.chip_px * 0.35;
        if hit == UpHit::Undo {
            let (mx, my) = ((x + w / 2) as f32, (cy + chip_h(u.size) / 2) as f32);
            icons::undo(c, mx, my, UNDO_PX, ink);
        } else {
            crate::widgets::center_in(c, f, (x, w), base, &word, &st);
        }
    }
    fill_rect(c, 0, lt - g.gap() - 1, W as i32, 1, t.line);
    crate::parts5::return_bar(c, t, f, thumbs, u.size, lt, now);
}

fn next_row(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    u: &Up,
    s: Option<&SongRow>,
    y: i32,
    k: usize,
) {
    let h = u.row_h();
    let mid = (y + h / 2) as f32;
    let above = if k == 0 {
        u.now_joined
    } else {
        u.joined.get(k - 1) == Some(&true)
    };
    let join = (above, u.joined.get(k) == Some(&true));
    song(
        c,
        t,
        f,
        thumbs,
        u,
        s,
        (y, GRIP_W, CROSS_W),
        (false, false),
        join,
    );
    // Over the row's ground: a card or a theme's piece would cover it. In the ink that reads there.
    let on = crate::look::skin::words(t, crate::look::skin::Part::Row);
    icons::grip(c, (GRIP_W / 2) as f32, mid, 24.0, on.faint);
    let cx = (W as i32 - CROSS_W / 2) as f32;
    icons::close(c, cx, mid, 20.0, on.dim);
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
            joined: &[],
            now_joined: false,
            again: false,
            swipe: true,
            undo: false,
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
            let hh = u.hist_h();
            assert_eq!(at(&u, 240, lt + hh + SEC_H + 5), Some(UpHit::Now));
            assert_eq!(
                at(&u, 240, lt + SEC_H + 5),
                Some(UpHit::Heard(1)),
                "oldest on top"
            );
            assert_eq!(at(&u, 400, lt + 5), Some(UpHit::ClearHistory));
            assert_eq!(u.home(), hh, "opens on the playing song");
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
            assert_eq!(at(&u, 240, last), Some(UpHit::Row(7)), "the last next song");
            u.next = &[];
            assert_eq!(at(&u, rects[2].0 + 5, cy), None, "nothing to clear");
            // A playlist being edited: its songs start at the list's top, and Delete always works.
            (u.next, u.now, u.hist, u.list, u.scroll) = (&next, None, &[], Some("Running"), 0);
            assert_eq!(at(&u, 240, lt + 5), Some(UpHit::Row(0)));
            let r = chip_rects(&f, &t, &u);
            assert_eq!(at(&u, r[0].0 + 5, cy), Some(UpHit::Mix));
            assert_eq!(at(&u, r[1].0 + 5, cy), Some(UpHit::Cover));
            assert_eq!(at(&u, r[2].0 + 5, cy), Some(UpHit::AddSongs));
            assert_eq!(at(&u, r[3].0 + 5, cy), Some(UpHit::Clear));
            assert!(
                r[3].0 + r[3].1 <= W as i32 - 12,
                "four chips fit {size:?} {r:?}"
            );
            u.sure = true;
            let r = chip_rects(&f, &t, &u);
            assert!(r[3].0 + r[3].1 <= W as i32 - 12, "Delete? fits");
        }
    }

    /// The Undo button answers where it is drawn, only with something to take back, and nothing
    /// on the page overlaps with it or runs off the screen, in either language.
    #[test]
    fn undo_is_on_up_next_at_every_size() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let thumbs = Default::default();
        let row = |_| None;
        let now = Playing {
            id: None,
            title: "Song",
            artist: "Artist",
            art: "",
            album: 0,
            cover: None,
            playing: true,
            ends: false,
            elapsed: "1:47",
            progress: 0.4,
            up_new: 0,
        };
        let next: Vec<i64> = (2..40).collect();
        use crate::i18n::Language;
        let sizes = [Size::Big, Size::Huge];
        let chinese = Language::SimplifiedChinese;
        for (size, language) in sizes
            .map(|s| [(s, Language::English), (s, chinese)])
            .concat()
        {
            let _language = crate::i18n::enter(language);
            let mut u = up(size, &next, &[]);
            u.left = "20,000 songs  129:42:19";
            let centre = |u: &Up| match u.size {
                Size::Big => {
                    let (x, w) = chip_rects(&f, &t, u)[3];
                    assert_eq!(w, chip_h(size), "a square");
                    (x + w / 2, chips_top(size) + chip_h(size) / 2)
                }
                Size::Huge => {
                    let (x, y, w, h) = undo_box(size);
                    assert!(w >= 56 && h >= 56 && x + w <= W as i32 - lib5::clock_w(size));
                    (x + w / 2, y + h / 2)
                }
            };
            let (x, y) = centre(&u);
            assert_eq!(hit(&f, &t, &u, x, y), None, "greyed");
            let grey = {
                let mut c = Canvas::new();
                render(&mut c, &t, &f, &thumbs, &row, &u, &now);
                c.buf
            };
            u.undo = true;
            assert_eq!(hit(&f, &t, &u, x, y), Some(UpHit::Undo), "{size:?}");
            for sure in [false, true] {
                u.sure = sure;
                let mut c = Canvas::new();
                c.track_text();
                render(&mut c, &t, &f, &thumbs, &row, &u, &now);
                assert!(sure || c.buf != grey, "it is lit");
                assert_eq!(c.oob_x(), 0);
                let over = c.text_collisions();
                assert!(over.is_empty(), "{size:?} {sure}: {over:?}");
                let last = *chip_rects(&f, &t, &u).last().unwrap();
                assert!(last.0 + last.1 <= W as i32 - 12, "{size:?} fits");
            }
            // The playlist editor has none.
            u.list = Some("Running");
            assert!(chips(&u).iter().all(|c| c.1 != UpHit::Undo));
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
