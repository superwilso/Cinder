//! The sleep timer: minutes from now, or the end of the song playing. The shell polls it and does
//! the pausing.

use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sleep {
    #[default]
    Off,
    /// Pause then.
    At(Instant),
    SongEnd,
}

/// The row's choices, in the order a tap steps through them.
const STEPS: [u64; 4] = [15, 30, 45, 60];

static NOW: Mutex<Sleep> = Mutex::new(Sleep::Off);

/// The timer is one per process: tests that use it take turns.
#[cfg(test)]
pub static TURN: Mutex<()> = Mutex::new(());

impl Sleep {
    pub fn get() -> Sleep {
        *NOW.lock().unwrap()
    }

    /// Minutes left, rounded up; 0 when none run.
    pub fn minutes(self) -> u64 {
        match self {
            Sleep::At(t) => t
                .saturating_duration_since(Instant::now())
                .as_secs()
                .div_ceil(60),
            _ => 0,
        }
    }

    /// Off, 15, 30, 45, 60 min, the end of the song, Off: the first step above what is left.
    pub fn step(self) -> Sleep {
        let left = match self {
            Sleep::SongEnd => return Sleep::Off,
            Sleep::Off => 0,
            // A minute of slack, so the step just chosen is the one it moves on from.
            Sleep::At(_) => self.minutes() + 1,
        };
        match STEPS.iter().find(|m| **m > left) {
            Some(m) => Sleep::At(Instant::now() + Duration::from_secs(m * 60)),
            None => Sleep::SongEnd,
        }
    }

    /// The choice as the panel numbers it: 0 off, 1..=4 the minutes, 5 the song's end. A timer
    /// part way through shows the step it was set to, the first that holds what is left.
    pub fn index(self) -> usize {
        match self {
            Sleep::Off => 0,
            Sleep::SongEnd => STEPS.len() + 1,
            Sleep::At(_) => {
                let left = self.minutes();
                1 + STEPS
                    .iter()
                    .position(|m| left <= *m)
                    .unwrap_or(STEPS.len() - 1)
            }
        }
    }

    pub fn of(i: usize) -> Sleep {
        match i.checked_sub(1).map(|k| STEPS.get(k)) {
            None => Sleep::Off,
            Some(Some(m)) => Sleep::At(Instant::now() + Duration::from_secs(m * 60)),
            Some(None) => Sleep::SongEnd,
        }
    }

    pub fn set(self) {
        *NOW.lock().unwrap() = self;
    }
}

/// True once, when the minutes are over.
pub fn due() -> bool {
    let mut s = NOW.lock().unwrap();
    let over = matches!(*s, Sleep::At(t) if Instant::now() >= t);
    if over {
        *s = Sleep::Off;
    }
    over
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_steps_through_the_choices_and_the_timer_fires_once() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = Sleep::Off;
        for want in [15, 30, 45, 60] {
            s = s.step();
            assert_eq!(s.minutes(), want);
        }
        s = s.step();
        assert_eq!(s, Sleep::SongEnd);
        assert_eq!(s.step(), Sleep::Off);
        // 20 minutes left of 30: the next step is 30 again, not 45.
        let s = Sleep::At(Instant::now() + Duration::from_secs(20 * 60));
        assert_eq!(s.step().minutes(), 30);
        Sleep::At(Instant::now()).set();
        assert!(due());
        assert!(!due());
    }
}
