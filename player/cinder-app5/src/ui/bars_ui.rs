//! The playing row's bars move while a song plays and a frame has drawn them: six frames a
//! second (`cinder_ui::bars::FPS`), each a full repaint (the canvas has no partial one), and
//! none while paused, off the row, or with the screen dark (the shell stops ticking then).

use super::*;
use cinder_ui::bars;
use std::sync::OnceLock;
use std::time::Instant;

/// The bars' frame `ms` after the first one.
fn step_at(ms: u128) -> u32 {
    (ms * bars::FPS as u128 / 1000) as u32
}

impl Ui {
    /// Called every tick: advance the bars one frame when due, or lay them still once.
    pub(super) fn bars_tick(&mut self) {
        static T0: OnceLock<Instant> = OnceLock::new();
        let step = (self.motion.moving_bars && self.snap.playing && !self.locked && bars::seen())
            .then(|| step_at(T0.get_or_init(Instant::now).elapsed().as_millis()));
        if step == self.motion.bars {
            return;
        }
        // A frame is due. Forget that the bars were drawn: the frame it asks for says again.
        (self.motion.bars, self.dirty) = (step, true);
        bars::set(step);
        bars::clear_seen();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_frames_a_second() {
        assert_eq!(step_at(0), 0);
        assert_eq!(step_at(166), 0);
        assert_eq!(step_at(167), 1);
        assert_eq!(step_at(1000), 6);
    }

    #[test]
    fn turning_motion_off_draws_the_still_pose_once_then_stops() {
        let _turn = crate::settings::fresh();
        let mut u = Ui::new(None, Default::default());
        Arc::make_mut(&mut u.snap).playing = true;
        let mut c = Canvas::new();
        bars::draw(&mut c, &u.theme, (0, 0, 24, 24));
        u.bars_tick();
        assert!(u.motion.bars.is_some());
        let _ = crate::settings::set("v5_bars", "0");
        u.apply_prefs();
        u.dirty = false;
        u.bars_tick();
        assert!(u.dirty && u.motion.bars.is_none());
        bars::draw(&mut c, &u.theme, (0, 0, 24, 24));
        u.dirty = false;
        u.bars_tick();
        assert!(!u.dirty && u.motion.bars.is_none());
        bars::clear_seen();
    }
}
