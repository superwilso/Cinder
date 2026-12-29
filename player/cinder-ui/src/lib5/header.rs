//! A page's header: the way back, its title, and the clock, battery and radios at its right end.

use super::*;
use crate::look::skin::Part;

/// The room the link icon, clock and battery keep at the header's right end (none under the top bar).
pub fn clock_w(size: Size) -> i32 {
    if top_bar() {
        return 16;
    }
    let link = crate::chrome::link_w();
    match size {
        Size::Big => 140 + link,
        Size::Huge => 156 + link,
    }
}

/// Clear space between a header's title and the clock.
const TITLE_GAP: i32 = 12;

/// A header's title from `x`, `room` px kept after it. Returns where it ends. A long one steps down
/// in size before it loses its end.
pub fn title(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    words: &str,
    x: i32,
    room: i32,
) -> f32 {
    let g = geo(size);
    let w = (W as i32 - clock_w(size) - TITLE_GAP - x - room) as f32;
    let look = crate::look::active();
    let upper =
        look.title_case == crate::look::CaseV::Upper || look.header == crate::look::HeaderV::Caps;
    let words = &*if upper {
        words.to_uppercase()
    } else {
        words.to_string()
    };
    let mut st = sty(
        Family::Sans,
        crate::look::title_weight(),
        g.head_px,
        t.ink,
        0.0,
    );
    while st.size > g.head_px * 0.7 && text::measure(f, words, &st) > w {
        st.size -= 1.0;
    }
    let base = ((g.top + g.head_h / 2) as f32 + st.size * 0.36).round();
    let words = fit(f, words, &st, w);
    // `header = center` is for a page's header; the caret header keeps its place.
    let x = match look.header == crate::look::HeaderV::Center && x == BACK_W {
        true => centred(text::measure(f, &words, &st), x as f32, w),
        false => x as f32,
    };
    text::draw(c, f, x, base, &words, &st)
}

/// Where words `wide` px long start: about the screen's middle, or as near to it as they get
/// inside the `room` px from `left`.
fn centred(wide: f32, left: f32, room: f32) -> f32 {
    ((W as f32 - wide) / 2.0).min(left + room - wide).max(left)
}

/// A header's ground: the page, then `skin.header`. The answer is the theme its words are written
/// in.
pub fn band(c: &mut Canvas, t: &Theme, y: i32, h: i32) -> Theme {
    crate::look::clear_page(c, t, y, h);
    let strip = (0, y, W as i32, h);
    let Some(d) = crate::look::skin::draw(c, t, Part::Header, strip, false) else {
        return *t;
    };
    let mut words = d.words(t);
    // Its marks in the line's ink, where it names one.
    if d.ink.is_some() {
        words.acc = words.ink;
    }
    words
}

/// A page's header: the way back, and its name.
pub fn header(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, words: &str) {
    let g = geo(size);
    let t = &band(c, t, g.top, g.head_h);
    icons::back(c, 32.0, (g.top + g.head_h / 2) as f32, 26.0, t.ink);
    title(c, t, f, size, words, BACK_W, 0);
}

/// Where a page's content starts.
pub fn page_top(size: Size) -> i32 {
    geo(size).top + geo(size).head_h
}

/// The way back, at the header's left.
pub const BACK_W: i32 = 60;

/// What the status bar says, at the right end of a header.
pub struct Status<'a> {
    pub clock: &'a str,
    pub battery: u8,
    /// The busy ring's phase.
    pub busy: Option<f32>,
}

/// The "audio stopped" banner's type, and the width its words have.
pub(crate) fn ipc_dead_st(t: &Theme) -> crate::text::TextStyle {
    sty(Family::Sans, Weight::Bold, 16.0, t.acc_ink, 0.0)
}
pub(crate) fn ipc_dead_room(size: Size) -> f32 {
    (W as i32 - clock_w(size) - BACK_W - 16) as f32
}

pub fn status(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, s: &Status) {
    let g = geo(size);
    let mid = g.top + g.head_h / 2;
    // The sound service is gone: that outranks a title (`chrome::status_bar` says the same).
    if crate::chrome::ipc_dead() {
        let st = ipc_dead_st(t);
        let x = BACK_W;
        let w = W as i32 - clock_w(size) - x;
        fill_rect(c, x, mid - 18, w, 36, t.acc);
        let words = fit(f, crate::chrome::ipc_dead_text(), &st, ipc_dead_room(size));
        text::draw(c, f, (x + 8) as f32, (mid + 6) as f32, &words, &st);
    }
    // The banner above is its own ground; the rest stands on the header.
    let t = &crate::look::skin::words(t, Part::Header);
    // The clock and the battery stand on Now Playing's line, not the title's: going from one screen
    // to the other must not move them (owner, 12-22).
    let mid = g.top + crate::chrome::BAR5_H / 2;
    let px = crate::chrome::bar_px(size == Size::Huge);
    let base = crate::chrome::bar_base(mid, px);
    // The number alone, dim like the clock, at the right margin (no battery icon).
    let st = sty(Family::Mono, Weight::Regular, px, t.dim, 0.0);
    let xr = (W as i32 - 16) as f32;
    right(c, f, xr, base, &s.battery.to_string(), &st);
    let num = text::measure(f, &s.battery.to_string(), &st);
    crate::chrome::bolt(c, t, xr - num, base, px);
    let x = xr - text::measure(f, "100", &st) - 14.0 - crate::chrome::bolt_w(px);
    right(c, f, x, base, s.clock, &st);
    let x = x as i32 - text::measure(f, s.clock, &st) as i32 - 14;
    crate::chrome::link(c, t, x, mid, s.busy);
}

/// The clock, where a tap goes to Now Playing.
pub fn clock_hit(size: Size, x: i32, y: i32) -> bool {
    !top_bar() && y < page_top(size) && x >= W as i32 - clock_w(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Similar songs" at Huge was centred over the clock.
    #[test]
    fn a_centred_title_stops_before_the_clock() {
        let (left, room) = (60.0, 250.0); // up to 310
        assert_eq!(centred(100.0, left, room), 190.0, "short: the middle");
        assert_eq!(centred(230.0, left, room), 80.0, "long: ends at 310");
        assert_eq!(centred(250.0, left, room), 60.0, "full: starts after Back");
    }

    /// The busy ring stood on the "k" of "Audiobook" while the library was read (12-24).
    #[test]
    fn the_busy_ring_never_stands_on_the_title() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let busy = Some(0.0);
        crate::chrome::set_ring(busy.is_some());
        for size in [Size::Big, Size::Huge] {
            let drawn = |busy| {
                let mut c = Canvas::new();
                let (clock, battery) = ("00:00", 100);
                status(
                    &mut c,
                    &t,
                    &f,
                    size,
                    &Status {
                        clock,
                        battery,
                        busy,
                    },
                );
                c.buf
            };
            let (with, without) = (drawn(busy), drawn(None));
            let differs = |x: usize| (0..60).any(|y| with[y * W + x] != without[y * W + x]);
            let left = (0..W).find(|&x| differs(x)).expect("the ring is drawn") as i32;
            // As far right as a title may reach.
            let end = W as i32 - clock_w(size) - TITLE_GAP;
            assert!(
                end < left,
                "{size:?}: a title to {end}, the ring from {left}"
            );
        }
        crate::chrome::set_ring(false);
    }
}
