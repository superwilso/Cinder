//! What moves by itself: the fling, a sliding title, the busy ring, the charging pulse, and the
//! screen loop's tick.

use super::*;

pub(super) struct Motion {
    /// When a sliding title next looks different (ms on its own clock).
    pub(super) slides_at: Option<u32>,
    /// The bolt's last drawn state: None with no pulse, else whether it was the dim half.
    pub(super) pulse: Option<bool>,
    /// The playing bars' frame, None while they stand still.
    pub(super) bars: Option<u32>,
    pub(super) moving_bars: bool,
    /// The busy ring as drawn (`ring`).
    pub(super) ring: Option<u64>,
    /// Momentum after a drag, px/s; [`Ui::tick`] spends it.
    pub(super) fling_v: f32,
    pub(super) last_tick: Option<Instant>,
}

impl Default for Motion {
    fn default() -> Self {
        Motion {
            slides_at: None,
            pulse: None,
            bars: None,
            moving_bars: true,
            ring: None,
            fling_v: 0.0,
            last_tick: None,
        }
    }
}

/// The busy ring's step, eight a second, while something takes seconds and can fail: seen from
/// every screen, not only the one that started it (v0.4's `Nav::busy`).
pub(super) fn ring(loading: bool) -> Option<u64> {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let busy = loading
        || crate::bt::busy()
        || crate::wifi::busy()
        || crate::fm::scanning()
        || crate::radio::busy()
        || crate::speakers::busy()
        || crate::servers::busy();
    busy.then(|| {
        (T0.get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis()
            / 125) as u64
            % 8
    })
}

/// The dim half of the charging pulse: odd seconds of a monotonic clock.
pub(super) fn pulse_dim() -> bool {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_secs() % 2 == 1
}

impl Ui {
    /// Something other than the snapshot moved: the queue, a message, a held row.
    pub fn moved(&self) -> bool {
        self.q().rev != self.up.drawn_rev
            || crate::bt::rev() != self.bt_rev
            || crate::wifi::rev() != self.wifi_rev
            || self.live_rev() != self.live_rev
    }

    /// The release velocity of a drag; [`Ui::tick`] carries the list on.
    pub fn fling(&mut self, v: i32) {
        if self.screen != Screen::NowPlaying && self.sheet.is_none() {
            self.motion.fling_v = (v as f32).clamp(-8000.0, 8000.0);
            self.motion.last_tick = None;
        }
    }

    /// A new finger is down: nothing of the last one goes on.
    pub fn stop_fling(&mut self) {
        self.step_end();
        self.motion.fling_v = 0.0;
        self.dirty |= self.scene.press.take().is_some();
    }

    /// A title too long for its line slides: whether it is due a frame. What overflowed was said
    /// by the last frame drawn (`widgets::marquee_wait_ms`).
    pub fn title_slides(&mut self) -> bool {
        static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let ms = T0
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis() as u32;
        cinder_ui::widgets::set_marquee_ms(ms);
        if let Some(wait) = cinder_ui::widgets::marquee_wait_ms() {
            // The earlier of the two: a frame of a few rows speaks only for the lines it drew.
            let at = ms.wrapping_add(wait);
            self.motion.slides_at = Some(self.motion.slides_at.map_or(at, |was| was.min(at)));
        }
        let due = self.motion.slides_at.is_some_and(|at| ms >= at);
        if due {
            self.motion.slides_at = None;
        }
        due
    }

    /// Spend the fling: v0.4's rule (0.92 a 60 fps frame, over real time; stops under 30 px/s or
    /// at either end). True while it moves, so the frame draws.
    pub fn tick(&mut self) -> bool {
        let now = std::time::Instant::now();
        let dt = self
            .motion
            .last_tick
            .replace(now)
            .map_or(16.7, |t| (now - t).as_secs_f32() * 1000.0)
            .min(100.0);
        self.trial_tick();
        // The bolt pulses once a second while charging: one repaint per half, none otherwise.
        let pulse =
            (crate::device::charge() == cinder_ui::chrome::Charge::Charging).then(pulse_dim);
        if pulse != self.motion.pulse {
            self.motion.pulse = pulse;
            self.dirty = true;
        }
        // Likewise the ring: a repaint a step, and one to take it down.
        self.dirty |= ring(self.snap.lib == LoadState::Loading) != self.motion.ring;
        let mut viz_moved = self.viz_tick(dt as u32);
        let now = cinder_core::ear_clock::now_us();
        // In a place of its own, with nothing over the page, only its rows change.
        let own = cinder_ui::scene::here(self.np()).0.viz.is_some();
        if viz_moved && own && self.sheet.is_none() {
            (self.scene.viz_due, viz_moved) = (true, false);
        } else if viz_moved {
            // The frame it wants shows the reels as well.
            self.scene.due_us = now;
        }
        self.scene.due |= self.scene_tick(now);
        self.dirty |= self.step_tick();
        self.bars_tick();
        if self.vol_at.is_some_and(|t| t.elapsed() > VOLUME) {
            self.vol_at = None;
            self.dirty = true;
        }
        let timed = self.toast.on.is_some()
            || self.sure.is_some()
            || self.del.is_some()
            || self.up.drag.is_some();
        self.toast.expire();
        if self.sure.is_some_and(|t| t.elapsed() > SURE) {
            self.sure = None;
        }
        if self.del.is_some_and(|t| t.elapsed() > SURE) {
            self.del = None;
        }
        // The frame after the last change still draws, without the message.
        if self.toast.on.is_none() && self.sure.is_none() && self.del.is_none() && timed {
            self.dirty = true;
        }
        // The line being sung moved on: on Lyrics, and on Now Playing's Lyrics line.
        let sung = self.screen == Screen::NowPlaying && crate::adjust::sung(&self.snap).is_some();
        if self.screen == Screen::Lyrics || sung {
            let l = self.snap.lyrics.as_ref();
            let line = l.and_then(|l| l.current(self.snap.now_ms()));
            self.dirty |= line != self.lyr.line;
            self.lyr.line = line;
        }
        let fx = self.fx_tick(dt);
        let sliding = self.hide.tick(dt, self.size, self.lists.sbar.is_some()) | fx;
        if self.motion.fling_v == 0.0 {
            // A row held at the list's edge scrolls it on, so every frame draws.
            return self.up.drag.is_some() || viz_moved || sliding;
        }
        let at = |s: &Ui| (s.lib.scroll_px, s.up.scroll, s.page_scroll, s.typing.scroll);
        let before = at(self);
        let step = (self.motion.fling_v * dt / 1000.0) as i32;
        self.drag(step);
        self.motion.fling_v *= 0.92f32.powf(dt / 16.7);
        if self.motion.fling_v.abs() < 30.0 || (step != 0 && at(self) == before) {
            self.motion.fling_v = 0.0;
        }
        true
    }
}
