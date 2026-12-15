//! The playing row's bars move while a song plays and a frame has drawn them: 12 frames a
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
        let t0 = *T0.get_or_init(Instant::now);
        let step = (self.snap.playing && !self.locked && bars::seen())
            .then(|| step_at(t0.elapsed().as_millis()));
        if step == self.bars {
            return;
        }
        // A frame is due. Forget that the bars were drawn: the frame it asks for says again.
        (self.bars, self.dirty) = (step, true);
        bars::set(step);
        bars::clear_seen();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twelve_frames_a_second() {
        assert_eq!(step_at(0), 0);
        assert_eq!(step_at(82), 0);
        assert_eq!(step_at(84), 1);
        assert_eq!(step_at(1000), 12);
    }
}
