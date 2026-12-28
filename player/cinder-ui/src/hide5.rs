//! What gets out of the way while a v0.5 list scrolls (owner 12-13, canvas): the Library's chips
//! and the return bar leave as the list goes down and come back as it goes up, and the A–Z rail
//! (or scroll bar) shows only around a scroll.
//!
//! Both bars follow the finger px for px and settle to the nearer side once it stops. Neither can
//! leave more room than the list has rows for: at its top the chips are back, at its foot the
//! return bar is, so nothing here ever opens an empty band or changes how far a list scrolls.

use crate::np5::Size;
use std::time::{Duration, Instant};

/// How long the rail stays after the last scroll.
pub const RAIL: Duration = Duration::from_millis(1500);
/// Its fade, ms: in as the scroll starts, out when it goes.
const FADE_IN_MS: f32 = 120.0;
const FADE_OUT_MS: f32 = 250.0;
/// The most one frame moves the fade on, ms: the first tick after a rest is a long one.
const FADE_STEP: f32 = 34.0;
/// A bar left half way settles once the list has been still this long.
const STILL: Duration = Duration::from_millis(120);
/// A whole bar's slide when it settles, ms.
const SLIDE_MS: f32 = 150.0;

thread_local! {
    static BAR: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

/// How far down the return bar is slid, px. Draw and taps both read it, on the one UI thread.
pub fn bar() -> i32 {
    BAR.with(|b| b.get())
}

pub fn set_bar(px: i32) {
    BAR.with(|b| b.set(px));
}

#[derive(Debug, Default)]
pub struct Hide {
    /// How much of the chips, then of the return bar, is hidden, px.
    px: [i32; 2],
    /// How far the list can still go up, then down, px.
    room: [i32; 2],
    moved: Option<Instant>,
    rail: Option<Instant>,
    /// How much of the rail's fade is in, 0 to 1.
    shade: f32,
    /// What slides away above the rows when it is not the chips (the arranged Library's).
    pub slide: Option<i32>,
}

impl Hide {
    /// The list moved `d` px (positive: to later rows).
    pub fn scrolled(&mut self, d: i32, size: Size) {
        if d == 0 {
            return;
        }
        self.room = [self.room[0] + d, self.room[1] - d];
        self.px = self.px.map(|p| p + d);
        self.clamp(size);
        self.moved = Some(Instant::now());
        self.rail = self.moved;
    }

    /// The rail was used: it stays a while longer.
    pub fn rail_used(&mut self) {
        self.rail = Some(Instant::now());
    }

    /// Before a list at `scroll` of `max` is drawn: what is hidden keeps to the room there is.
    pub fn fit(&mut self, scroll: i32, max: i32, size: Size) {
        self.room = [scroll, max - scroll];
        self.clamp(size);
        set_bar(self.px[1]);
    }

    /// How far each can hide: what is above the rows, then the return bar.
    fn full(&self, size: Size) -> [i32; 2] {
        let mut full = crate::lib5::hides(size);
        if let Some(px) = self.slide {
            full[0] = px;
        }
        full
    }

    fn clamp(&mut self, size: Size) {
        let full = self.full(size);
        for k in 0..2 {
            self.px[k] = self.px[k].clamp(0, full[k].min(self.room[k]).max(0));
        }
    }

    pub fn chips(&self) -> i32 {
        self.px[0]
    }

    /// The rail takes touches: while it shows, fading included.
    pub fn rail(&self) -> bool {
        self.rail.is_some() || self.shade > 0.0
    }

    /// How solid the rail is drawn, 0 (away) to 255.
    pub fn shade(&self) -> u8 {
        (self.shade * 255.0) as u8
    }

    /// Carry a half-hidden bar and the rail's fade on, and put the rail away. True while there is a frame to draw.
    pub fn tick(&mut self, dt: f32, size: Size, rail_held: bool) -> bool {
        if !rail_held && self.rail.is_some_and(|t| t.elapsed() > RAIL) {
            self.rail = None;
        }
        let (was, dt_fade) = (self.shade, dt.min(FADE_STEP));
        self.shade = if self.rail.is_some() {
            (was + dt_fade / FADE_IN_MS).min(1.0)
        } else {
            (was - dt_fade / FADE_OUT_MS).max(0.0)
        };
        let still = self.moved.is_none_or(|t| t.elapsed() > STILL);
        let full = self.full(size);
        let mut half = false;
        for k in 0..2 {
            let (p, f) = (self.px[k], full[k]);
            if p <= 0 || p >= f {
                continue;
            }
            half = true;
            if still {
                let step = ((f as f32 * dt / SLIDE_MS) as i32).max(1);
                let away = self.room[k] >= f && p * 2 >= f;
                self.px[k] = if away {
                    (p + step).min(f)
                } else {
                    (p - step).max(0)
                };
            }
        }
        self.shade != was || half
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const Z: Size = Size::Big;

    fn settle(h: &mut Hide) {
        h.moved = None;
        while h.tick(16.7, Z, true) {}
    }

    /// Down hides both, up brings both back, and each follows the finger on the way.
    #[test]
    fn bars_follow_the_list() {
        let [chips, bar] = crate::lib5::hides(Z);
        let mut h = Hide::default();
        h.fit(0, 5000, Z);
        h.scrolled(20, Z);
        assert_eq!(h.px, [20, 20]);
        h.scrolled(1000, Z);
        assert_eq!(h.px, [chips, bar]);
        h.scrolled(-30, Z);
        assert_eq!(h.px, [chips - 30, bar - 30]);
        h.scrolled(-300, Z);
        assert_eq!(h.px, [0, 0]);
    }

    /// At either end there is no row to fill the room, so that end's bar is there.
    #[test]
    fn no_empty_band_at_the_ends() {
        let mut h = Hide::default();
        h.fit(0, 1000, Z);
        h.scrolled(1000, Z);
        assert_eq!(h.px[1], 0, "the foot");
        h.fit(0, 1000, Z);
        assert_eq!(h.px[0], 0, "the top");
        h.fit(0, 0, Z);
        h.scrolled(0, Z);
        assert_eq!(h.px, [0, 0], "a list that fits hides nothing");
    }

    /// Left half way they settle to the nearer side, or back where the list has no room.
    #[test]
    fn half_way_settles() {
        let full = crate::lib5::hides(Z);
        let mut h = Hide::default();
        h.fit(0, 5000, Z);
        h.scrolled(60, Z);
        settle(&mut h);
        assert_eq!(h.px, [0, full[1]], "60 px down: no room for the chips");
        h.fit(1000, 5000, Z);
        h.px = [10, 10];
        settle(&mut h);
        assert_eq!(h.px, [0, 0]);
        h.px = full.map(|f| f - 10);
        settle(&mut h);
        assert_eq!(h.px, full);
    }

    /// The rail fades in with a scroll, waits, and fades out; held, it stays.
    #[test]
    fn the_rail_goes_away() {
        let mut h = Hide::default();
        assert!(!h.rail());
        h.scrolled(5, Z);
        assert!(h.rail());
        h.px = [0, 0];
        assert!(h.tick(100.0, Z, false));
        assert!(
            (1..128).contains(&h.shade()),
            "a long frame does not skip it"
        );
        while h.tick(16.7, Z, false) {}
        assert_eq!(h.shade(), 255);
        h.rail = Instant::now().checked_sub(RAIL * 2);
        assert!(!h.tick(16.7, Z, true), "held");
        assert_eq!(h.shade(), 255);
        let mut last = 255;
        while h.tick(16.7, Z, false) {
            assert!(h.shade() < last);
            last = h.shade();
            assert!(last == 0 || h.rail(), "a touch still finds it");
        }
        assert!(last == 0 && !h.rail());
    }
}
