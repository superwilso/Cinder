//! The playing row's three bars, as the canvas's `.eqb`: heights 25 % to 100 % over 0.9 s,
//! ease-in-out, back and forth, the bars 0.3 s apart. They move only while the app says so
//! ([`set`]); still, they are the pose the rows always had.
//!
//! The app steps them [`FPS`] times a second and only while a frame has drawn them ([`seen`]),
//! so a paused song, a dark screen or a scrolled-away row costs nothing.

use crate::canvas::Canvas;
use crate::theme::Theme;
use crate::widgets::fill_rect;
use std::cell::Cell;

/// Frames a second the bars move at.
pub const FPS: u32 = 6;
/// One half cycle, and the lead of each bar over the one before.
const HALF_MS: u32 = 900;
const LEAD_MS: u32 = 300;
/// The still pose, as a share of the box (per cent).
const STILL: [i32; 3] = [90, 100, 75];

thread_local! {
    static STEP: Cell<Option<u32>> = const { Cell::new(None) };
    static SEEN: Cell<bool> = const { Cell::new(false) };
}

/// Move the bars to frame `step` (None: still).
pub fn set(step: Option<u32>) {
    STEP.set(step);
}

/// Did a frame draw the bars since [`clear_seen`]?
pub fn seen() -> bool {
    SEEN.get()
}

pub fn clear_seen() {
    SEEN.set(false);
}

/// The bars' heights, per cent of the box, at frame `step`.
fn heights(step: Option<u32>) -> [i32; 3] {
    let Some(step) = step else { return STILL };
    // Keep the phase after days of uptime without overflowing the millisecond conversion.
    let ms = (step as u64 * 1000 / FPS as u64 % (2 * HALF_MS) as u64) as u32;
    let mut out = [0; 3];
    for (i, h) in out.iter_mut().enumerate() {
        // A negative delay: bar `i` is already `i` leads into its cycle.
        let at = (ms + LEAD_MS * i as u32) % (2 * HALF_MS);
        let p = if at < HALF_MS { at } else { 2 * HALF_MS - at } as f32 / HALF_MS as f32;
        let ease = p * p * (3.0 - 2.0 * p);
        *h = (25.0 + 75.0 * ease).round() as i32;
    }
    out
}

/// The bars in the box at (x, y), w by h: bottom-aligned, 3 px apart.
pub fn draw(c: &mut Canvas, t: &Theme, (x, y, w, h): (i32, i32, i32, i32)) {
    SEEN.set(true);
    let bw = (w - 6) / 3;
    // The middle bar takes what the division leaves, as the canvas's flex does.
    let widths = [bw, w - 6 - 2 * bw, bw];
    let mut bx = x;
    for (bw, pct) in widths.into_iter().zip(heights(STEP.get())) {
        let bh = (h * pct / 100).max(1);
        fill_rect(c, bx, y + h - bh, bw, bh, t.acc);
        bx += bw + 3;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn still_is_the_old_pose_and_moving_stays_in_range() {
        assert_eq!(heights(None), STILL);
        for step in 0..60 {
            for h in heights(Some(step)) {
                assert!((25..=100).contains(&h));
            }
        }
    }

    #[test]
    fn the_bars_run_apart_and_repeat_each_cycle() {
        // Frame 0: bar 0 starts at its low end, the others are ahead of it.
        let h = heights(Some(0));
        assert_eq!(h[0], 25);
        assert!(h[1] > h[0] && h[2] > h[1]);
        // Five 1.8 s cycles take nine seconds. The nearest frame to 0.9 s is near the peak.
        assert_eq!(heights(Some(5)), heights(Some(5 + 9 * FPS)));
        assert!(heights(Some((HALF_MS * FPS + 500) / 1000))[0] > 95);
        assert_eq!(heights(Some(u32::MAX)), heights(Some(u32::MAX % (9 * FPS))));
    }

    #[test]
    fn drawing_marks_the_bars_seen() {
        let (t, mut c) = (Theme::day(), Canvas::new());
        clear_seen();
        assert!(!seen());
        draw(&mut c, &t, (0, 0, 22, 20));
        assert!(seen());
        clear_seen();
        assert!(!seen());
    }
}
