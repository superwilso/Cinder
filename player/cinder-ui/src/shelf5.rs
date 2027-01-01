//! v0.5's Shelf (`docs/PLAN_v0.5.md`, swipe up): Up Nexts set aside, to carry on with one tap, and
//! six pins of anything. From the prototype; [`lay`] is read by the draw and the hit.

use crate::art::Image;
use crate::canvas::{Canvas, W};
use crate::icons;
use crate::lib5::{self, Thumbs};
use crate::np5::Size;
use crate::sheet5::{head, panel_with, Icon, CLOSE_TOP};
use crate::text::{self, Family, FontSet, TextStyle, Weight};
use crate::theme::Theme;
use crate::widgets::{center_in, fill_rect, fit, hline, shrink, sty};

pub const PINS: usize = 6;
pub const CARRY: usize = 3;

const SIDE: i32 = 24;
const GAP: i32 = 8;
const HEAD: i32 = 64;
const SEC: i32 = 36;
const HINT: i32 = 60;
const COVER: i32 = 64;
/// The button at a set-aside row's end.
const ACT: i32 = 60;
/// The room a kept list's pin takes from its name.
const KEPT_W: i32 = 28;
/// A pin's width.
pub const PIN_W: i32 = (W as i32 - 2 * SIDE - 2 * GAP) / 3;
const EDIT_W: i32 = 92;
const CROSS: i32 = 48;

crate::sizes::size_table! {
    /// One size's numbers: a set-aside row, the most a pin is tall, and the two text sizes.
    pub(crate) struct Geo {
        row: i32 = 56..=200,
        pin_h: i32 = 80..=300,
        name_px: f32 = 14..=48,
        sub_px: f32 = 12..=40,
    }
}

pub(crate) const BIG: Geo = Geo {
    row: 84,
    pin_h: 138,
    name_px: 28.0,
    sub_px: 21.0,
};

pub(crate) const HUGE: Geo = Geo {
    row: 96,
    pin_h: 150,
    name_px: 32.0,
    sub_px: 25.0,
};

/// The active theme's numbers at `size` (Cinder's unless it sets any).
fn geo(size: Size) -> &'static Geo {
    &crate::look::active().sizes.shelf[usize::from(size == Size::Huge)]
}

/// An Up Next set aside: the list's name, where it was, and its cover.
pub struct Carry<'a> {
    pub title: &'a str,
    pub sub: &'a str,
    pub album: i64,
    pub art: &'a str,
    /// Kept: a small pin beside its name.
    pub kept: bool,
}

pub enum Face<'a> {
    /// An album's id and its gradient's name, and the cover at [`PIN_W`] px once decoded.
    Cover(i64, &'a str, Option<&'a Image>),
    Icon(Icon),
}

pub struct Pin<'a> {
    pub title: &'a str,
    pub sub: &'a str,
    pub face: Face<'a>,
}

#[derive(Default)]
pub struct Shelf<'a> {
    pub carry: Vec<Carry<'a>>,
    pub pins: Vec<Pin<'a>>,
    /// What "Pin this" would pin; None when there is nothing to, or it is pinned.
    pub here: Option<&'a str>,
    pub edit: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShelfHit {
    Close,
    /// The panel's own blank space.
    Panel,
    /// Edit, or Done.
    Edit,
    /// A set-aside list; while editing, only its cross.
    Carry(usize),
    Pin(usize),
    New,
}

/// Where everything is.
pub struct Laid {
    top: i32,
    row: i32,
    pin_h: i32,
    carry_y: i32,
    pins_y: i32,
    /// The line shown when there is nothing to carry on.
    hint: bool,
}

fn empty(s: &Shelf) -> bool {
    s.carry.is_empty() && s.pins.is_empty()
}

pub fn lay(size: Size, s: &Shelf) -> Laid {
    let g = geo(size);
    let row = g.row;
    // Pin this stays while editing: a row less would move Done from under the finger.
    let tiles = s.pins.len() + usize::from(s.here.is_some());
    let lines = tiles.min(PINS).div_ceil(3) as i32;
    let hint = s.carry.is_empty();
    let carry = match s.carry.len() {
        0 => HINT,
        n => SEC + n as i32 * row,
    };
    let rest = 20 + HEAD + carry + 16 + if lines > 0 { SEC } else { 0 };
    let room = CLOSE_TOP - 8 - rest - (lines - 1).max(0) * GAP;
    let pin_h = g.pin_h.min(room / lines.max(1));
    let h = rest + lines * pin_h + (lines - 1).max(0) * GAP;
    let top = CLOSE_TOP - h;
    let carry_y = top + 20 + HEAD + if hint { 0 } else { SEC };
    Laid {
        top,
        row,
        pin_h,
        carry_y,
        pins_y: carry_y + carry - if hint { 0 } else { SEC } + SEC,
        hint,
    }
}

impl Laid {
    fn pin(&self, i: usize) -> (i32, i32) {
        let (col, row) = ((i % 3) as i32, (i / 3) as i32);
        (
            SIDE + col * (PIN_W + GAP),
            self.pins_y + row * (self.pin_h + GAP),
        )
    }
}

pub fn hit(size: Size, s: &Shelf, x: i32, y: i32) -> ShelfHit {
    let l = lay(size, s);
    if y < l.top || y >= CLOSE_TOP {
        return ShelfHit::Close;
    }
    if y < l.top + 20 + HEAD {
        let edit = !empty(s) && x >= W as i32 - SIDE - EDIT_W - GAP;
        return if edit {
            ShelfHit::Edit
        } else {
            ShelfHit::Panel
        };
    }
    let k = (y - l.carry_y).div_euclid(l.row);
    if y >= l.carry_y && (k as usize) < s.carry.len() {
        // While editing only the cross does something, so a slip starts nothing.
        let on = !s.edit || x >= W as i32 - ACT - 28;
        return if on {
            ShelfHit::Carry(k as usize)
        } else {
            ShelfHit::Panel
        };
    }
    let more = usize::from(s.here.is_some());
    for i in 0..(s.pins.len() + more).min(PINS) {
        let (px, py) = l.pin(i);
        // Half the gap belongs to each neighbour.
        if (px - GAP / 2..px + PIN_W + GAP / 2).contains(&x)
            && (py - GAP / 2..py + l.pin_h + GAP / 2).contains(&y)
        {
            return if i < s.pins.len() {
                ShelfHit::Pin(i)
            } else {
                ShelfHit::New
            };
        }
    }
    ShelfHit::Panel
}

pub fn render(c: &mut Canvas, t: &Theme, f: &FontSet, thumbs: &Thumbs, size: Size, s: &Shelf) {
    let l = lay(size, s);
    let &Geo {
        name_px, sub_px, ..
    } = geo(size);
    let y0 = panel_with(c, t, f, l.top, "Close");
    let text = crate::i18n::text;
    head(c, t, f, y0 + 4, text("Shelf"));
    if !empty(s) {
        let (bx, by) = (W as i32 - SIDE - EDIT_W, y0 + 2);
        let ink = crate::parts5::button(c, t, bx, by, EDIT_W, 52, false);
        let st = sty(Family::Sans, Weight::SemiBold, sub_px, ink, 0.0);
        let word = text(if s.edit { "Done" } else { "Edit" });
        center_in(c, f, (bx + 6, EDIT_W - 12), (by + 33) as f32, word, &st);
    }
    let sec = sty(Family::Mono, Weight::Regular, 15.0, t.faint, 0.14);
    let name_st = sty(Family::Sans, Weight::SemiBold, name_px, t.ink, 0.0);
    let sub_st = sty(Family::Sans, Weight::Regular, sub_px, t.dim, 0.0);
    if l.hint {
        let words = text("Play something else and your Up Next waits here");
        let w = (W as i32 - 2 * SIDE) as f32;
        for (i, line) in crate::widgets::wrap(f, words, &sub_st, w)
            .iter()
            .take(2)
            .enumerate()
        {
            let base = l.carry_y as f32 + 20.0 + i as f32 * sub_px * 1.35;
            text::draw(c, f, SIDE as f32, base, line, &sub_st);
        }
    } else {
        let base = (l.carry_y - 14) as f32;
        text::draw(c, f, SIDE as f32, base, text("CARRY ON"), &sec);
    }
    for (i, r) in s.carry.iter().enumerate() {
        let y = l.carry_y + i as i32 * l.row;
        let mid = y + l.row / 2;
        lib5::cover(c, t, thumbs, r.album, r.art, SIDE, mid - COVER / 2, COVER);
        let tx = SIDE + COVER + 14;
        let ax = W as i32 - 16 - ACT;
        let w = (ax - 12 - tx) as f32;
        let room = if r.kept { w - KEPT_W as f32 } else { w };
        let name = fit(f, r.title, &name_st, room);
        if r.kept {
            let cy = mid as f32 - 5.0 - name_px * 0.35;
            icons::pin(c, (ax - 12 - KEPT_W / 2) as f32, cy, 22.0, t.acc);
        }
        text::draw(c, f, tx as f32, (mid - 5) as f32, &name, &name_st);
        let sub = fit(f, r.sub, &sub_st, w);
        let base = mid as f32 + sub_px + 5.0;
        text::draw(c, f, tx as f32, base, &sub, &sub_st);
        let (cx, cy) = ((ax + ACT / 2) as f32, mid as f32);
        if s.edit {
            icons::close(c, cx, cy, 26.0, t.acc);
        } else {
            crate::parts5::tile(c, (ax, mid - ACT / 2, ACT, ACT), t.acc);
            icons::play(c, cx, cy, 34.0, t.acc_ink);
        }
        if i + 1 < s.carry.len() {
            hline(c, y + l.row - 1, t.line);
        }
    }
    if !s.pins.is_empty() || s.here.is_some() {
        let base = (l.pins_y - 14) as f32;
        text::draw(c, f, SIDE as f32, base, text("PINS"), &sec);
    }
    for (i, p) in s.pins.iter().take(PINS).enumerate() {
        pin(c, t, f, thumbs, &l, i, p, sub_px, s.edit);
    }
    if let (Some(what), true) = (s.here, s.pins.len() < PINS) {
        let (x, y) = l.pin(s.pins.len());
        dashed(c, x, y, PIN_W, l.pin_h, t.ctrl());
        let mid = (x + PIN_W / 2) as f32;
        icons::plus(c, mid, (y + l.pin_h / 2 - 30) as f32, 36.0, t.acc);
        label(
            c,
            f,
            (x, y, l.pin_h),
            (text("Pin this"), what),
            &sty(Family::Sans, Weight::Bold, sub_px, t.acc, 0.0),
            t,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn pin(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    l: &Laid,
    i: usize,
    p: &Pin,
    px: f32,
    edit: bool,
) {
    let (x, y) = l.pin(i);
    let st = pin_style(f, t, p.title, px);
    let words = (p.title, p.sub);
    let lh = label_h(f, words, &st);
    // The pin is one picture: its cover and its foot share the box's corners.
    let r = crate::look::active().radius;
    crate::art::rounded_by(c, (x, y, PIN_W, l.pin_h), r, |c| {
        fill_rect(c, x, y, PIN_W, l.pin_h, t.bg);
        // As wide as the pin where its height allows; the name covers its foot.
        let e = PIN_W.min(l.pin_h);
        let cx = x + (PIN_W - e) / 2;
        let room = l.pin_h - lh;
        match &p.face {
            Face::Cover(_, _, Some(img)) if img.w == PIN_W as usize => {
                let rows = 0..img.h.min(l.pin_h as usize);
                crate::art::draw_image_rows(c, t, x, y, img, t.art_op(), rows)
            }
            Face::Cover(album, art, _) => lib5::cover(c, t, thumbs, *album, art, cx, y, e),
            Face::Icon(icon) => {
                let (cx, cy) = ((x + PIN_W / 2) as f32, (y + room / 2 + 4) as f32);
                icon(c, cx, cy, 40.0, t.acc);
            }
        }
        fill_rect(c, x, y + room, PIN_W, lh, t.bg);
    });
    label(c, f, (x, y, l.pin_h), words, &st, t);
    crate::parts5::tile_edge(c, (x, y, PIN_W, l.pin_h), t.line, 1);
    if edit {
        fill_rect(c, x + PIN_W - CROSS, y, CROSS, CROSS, t.bg);
        let (cx, cy) = (x + PIN_W - CROSS / 2, y + CROSS / 2);
        icons::close(c, cx as f32, cy as f32, 24.0, t.acc);
    }
}

const LABEL_PAD: i32 = 10;
const KIND_PX: f32 = 17.0;

/// A pin's name at `px`, or smaller where its longest word is wider than the pin. Chinese and
/// Japanese have no spaces and may break anywhere, so they keep their size.
fn pin_style(f: &FontSet, t: &Theme, name: &str, px: f32) -> TextStyle {
    let st = sty(Family::Sans, Weight::Bold, px, t.ink, 0.0);
    let w = (PIN_W - 2 * LABEL_PAD) as f32;
    name.split_whitespace()
        .filter(|word| word.chars().all(|c| c < '\u{2E80}'))
        .map(|word| shrink(f, word, &st, w))
        .min_by(|a, b| a.size.total_cmp(&b.size))
        .unwrap_or(st)
}

fn name_lines(f: &FontSet, name: &str, st: &TextStyle) -> Vec<String> {
    let w = (PIN_W - 2 * LABEL_PAD) as f32;
    let lines = crate::page5::lines(f, name, st, w, 2);
    lines.iter().map(|l| fit(f, l.trim_end(), st, w)).collect()
}

fn label_h(f: &FontSet, (name, sub): (&str, &str), st: &TextStyle) -> i32 {
    let n = name_lines(f, name, st).len() as i32;
    let sub = if sub.is_empty() { 0 } else { 20 };
    7 + n * (st.size * 1.15) as i32 + sub + 7
}

/// A pin's name (two lines at most) and what it is, at its foot.
fn label(
    c: &mut Canvas,
    f: &FontSet,
    (x, y, h): (i32, i32, i32),
    (name, sub): (&str, &str),
    st: &TextStyle,
    t: &Theme,
) {
    let mut base = (y + h - label_h(f, (name, sub), st) + 7) as f32 + st.size * 0.92;
    let tx = (x + LABEL_PAD) as f32;
    for line in name_lines(f, name, st) {
        text::draw(c, f, tx, base, &line, st);
        base += (st.size * 1.15).floor();
    }
    let kind = sty(Family::Sans, Weight::Regular, KIND_PX, t.dim, 0.0);
    let kind = shrink(f, sub, &kind, (PIN_W - 2 * LABEL_PAD) as f32);
    let sub = fit(f, sub, &kind, (PIN_W - 2 * LABEL_PAD) as f32);
    text::draw(c, f, tx, (y + h - 12) as f32, &sub, &kind);
}

fn dashed(
    c: &mut Canvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    col: embedded_graphics::pixelcolor::Rgb888,
) {
    for d in (0..w).step_by(12) {
        let n = 6.min(w - d);
        fill_rect(c, x + d, y, n, 1, col);
        fill_rect(c, x + d, y + h - 1, n, 1, col);
    }
    for d in (0..h).step_by(12) {
        let n = 6.min(h - d);
        fill_rect(c, x, y + d, 1, n, col);
        fill_rect(c, x + w - 1, y + d, 1, n, col);
    }
}

/// A full Shelf, for previews and tests.
pub fn sample() -> Shelf<'static> {
    let carry = |title, sub, art| Carry {
        title,
        sub,
        album: 0,
        art,
        kept: false,
    };
    let pin = |title, sub, face| Pin { title, sub, face };
    Shelf {
        carry: vec![
            carry(
                "Last Smoke Before the Snowstorm",
                "3 of 11 at 1:35, Atlas Hands",
                "kind",
            ),
            carry("Late favourites", "12 of 48 at 0:20, Halcyon", "late"),
            carry(
                "All songs",
                "204 of 512 at 2:41, A title that goes on and on",
                "all",
            ),
        ],
        pins: vec![
            pin(
                "Just Coolin’",
                "Art Blakey & The Jazz Messengers",
                Face::Cover(0, "cool", None),
            ),
            pin("Late favourites", "Playlist", Face::Icon(icons::list_view)),
            pin("Equalizer", "Place", Face::Icon(icons::eq)),
            pin(
                "Big Swing Face (Live at the Chez Club)",
                "Buddy Rich",
                Face::Cover(0, "swing", None),
            ),
            pin("Atlas Hands", "From 1:47", Face::Cover(0, "kind", None)),
        ],
        here: Some("Now Playing, 2:10"),
        edit: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [Size; 2] = [Size::Big, Size::Huge];

    /// "Alexandra Palace" was "Alexandr" over "a Palac…" at Huge (12-24).
    #[test]
    fn a_pin_s_name_is_not_broken_inside_a_word() {
        let _scale = crate::text::scale_guard();
        let (t, f) = (Theme::day(), FontSet::load());
        for size in SIZES {
            let name = "Kaleidoscope Live";
            let st = pin_style(&f, &t, name, geo(size).sub_px);
            let lines = name_lines(&f, name, &st);
            assert_eq!(lines, ["Kaleidoscope", "Live"], "{size:?}");
            // A second line that is cut: no space before it and none doubled.
            let cut = &name_lines(&f, "Kaleidoscope at the big hall", &st)[1];
            assert!(cut.starts_with("at the ") && cut.ends_with('…'), "{cut:?}");
        }
    }

    /// Every state fits under the top of the screen, writes nothing outside it, and no text runs
    /// into any other.
    #[test]
    fn every_state_fits() {
        let _scale = crate::text::scale_guard();
        let (t, f) = (Theme::day(), FontSet::load());
        for size in SIZES {
            for carry in 0..=CARRY {
                for pins in 0..=PINS {
                    for edit in [false, true] {
                        let mut s = sample();
                        s.carry.truncate(carry);
                        s.carry.iter_mut().take(2).for_each(|c| c.kept = true);
                        if pins == PINS {
                            s.pins.push(Pin {
                                title: "Sound",
                                sub: "Place",
                                face: Face::Icon(icons::sound),
                            });
                        }
                        s.pins.truncate(pins);
                        s.edit = edit;
                        let l = lay(size, &s);
                        assert!(l.top >= 8, "{size:?} {carry} {pins}: top {}", l.top);
                        let mut c = Canvas::new();
                        c.track_text();
                        render(&mut c, &t, &f, &Default::default(), size, &s);
                        assert_eq!(c.oob_x(), 0);
                        let hits = c.text_collisions();
                        assert!(hits.is_empty(), "{size:?} {carry} {pins} {edit}: {hits:?}");
                    }
                }
            }
        }
    }

    /// What is drawn is what answers, and every target is a finger wide.
    #[test]
    fn taps_land_on_what_is_drawn() {
        for size in SIZES {
            let mut s = sample();
            let l = lay(size, &s);
            for i in 0..CARRY {
                let y = l.carry_y + i as i32 * l.row + l.row / 2;
                assert_eq!(hit(size, &s, 100, y), ShelfHit::Carry(i));
                assert_eq!(hit(size, &s, 440, y), ShelfHit::Carry(i));
            }
            for i in 0..5 {
                let (x, y) = l.pin(i);
                assert_eq!(hit(size, &s, x + 5, y + 5), ShelfHit::Pin(i));
            }
            let (x, y) = l.pin(5);
            assert_eq!(hit(size, &s, x + 60, y + 60), ShelfHit::New);
            assert_eq!(hit(size, &s, 400, l.top + 50), ShelfHit::Edit);
            assert_eq!(hit(size, &s, 60, l.top + 50), ShelfHit::Panel);
            assert_eq!(hit(size, &s, 60, l.top - 1), ShelfHit::Close);
            assert_eq!(hit(size, &s, 60, 790), ShelfHit::Close);
            assert!(l.pin_h >= 100 && l.row >= 64);
            s.edit = true;
            let l = lay(size, &s);
            assert_eq!(hit(size, &s, 100, l.carry_y + 10), ShelfHit::Panel);
            assert_eq!(hit(size, &s, 440, l.carry_y + 10), ShelfHit::Carry(0));
            let (x, y) = l.pin(5);
            assert_eq!(hit(size, &s, x + 60, y + 60), ShelfHit::New);
            assert_eq!(hit(size, &s, 400, l.top + 50), ShelfHit::Edit, "Done stays");
        }
    }
}
