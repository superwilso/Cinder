//! The FM radio screen's taps.

use super::*;
use crate::fm;
use cinder_ui::fm5;
use cinder_ui::set5::{self, Kind, SetHit};

impl Ui {
    pub(super) fn open_fm(&mut self) -> i32 {
        self.go(Screen::Fm);
        ACT_NONE
    }

    pub(super) fn tap_fm(&mut self, x: i32, y: i32) -> i32 {
        let (rows, acts) = fm::rows();
        let l = self.set_laid(&rows, false);
        let (i, k) = match set5::hit(self.size, &rows, &l, self.page_scroll, x, y) {
            Some(SetHit::Back) => {
                self.back();
                return ACT_NONE;
            }
            Some(SetHit::Return) => {
                self.go(Screen::NowPlaying);
                return ACT_NONE;
            }
            Some(SetHit::PlayPause) => return self.play_pause(),
            Some(SetHit::Row(i)) => (i, 0),
            Some(SetHit::Opt(i, k)) => (i, k),
            None => return ACT_NONE,
        };
        // The readout's part: dy px down its block.
        let part = match (&rows[i].kind, l.row_y(i)) {
            (Kind::Tuner(v), Some((ry, _))) => {
                let dy = y - (set5::top(self.size) + ry - self.page_scroll);
                fm5::hit(self.size, v, x, dy)
            }
            _ => None,
        };
        let act = fm::choose(acts[i], k, part);
        // The dial and the stations are kept when a tap moves them; what the shell reports
        // (a seek, a scan) is written on the clock tick (`fm::due`).
        self.cmds.extend(fm::due().into_iter().map(Cmd::Save));
        act.unwrap_or(ACT_NONE)
    }

    /// A finger down on the dial takes the contact (the shell's slider path): the dial follows
    /// it and tunes, as often as the shell takes a slider's action.
    pub(super) fn dial_begin(&mut self, x: i32, y: i32) -> bool {
        if self.sheet.is_some() || self.locked || fm::scanning() {
            return false;
        }
        let (rows, _) = fm::rows();
        let l = self.set_laid(&rows, false);
        let Some(SetHit::Row(i)) = set5::hit(self.size, &rows, &l, self.page_scroll, x, y) else {
            return false;
        };
        let on_dial = match (&rows[i].kind, l.row_y(i)) {
            (Kind::Tuner(v), Some((ry, _))) => {
                let dy = y - (set5::top(self.size) + ry - self.page_scroll);
                matches!(fm5::hit(self.size, v, x, dy), Some(fm5::TunerHit::Dial(_)))
            }
            _ => false,
        };
        if on_dial {
            self.slide.held = Some(i);
            self.slide.unsure = Some((x, y));
        }
        on_dial
    }

    pub(super) fn dial_to(&mut self, x: i32) {
        if self.slide.held.is_none() {
            return;
        }
        let k = fm5::dial_khz(x);
        if let Some(act) = fm::choose(fm::Do::Tuner, 0, Some(fm5::TunerHit::Dial(k))) {
            self.slide.act = act;
            sound_ui::SLID.store(act, std::sync::atomic::Ordering::SeqCst);
            self.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings;

    /// A point that lands on chip `k` of row `i`, or on the row (`k` = None).
    fn find(u: &mut Ui, i: usize, k: Option<usize>) -> (i32, i32) {
        let (rows, _) = fm::rows();
        let l = set5::lay(&u.fonts, &u.theme, u.size, &rows);
        // Scrolled so the row is at the top.
        u.page_scroll = l.row_y(i).unwrap().0.min(l.max_scroll(u.size));
        let (size, at) = (u.size, u.page_scroll);
        let hit = |x, y| set5::hit(size, &rows, &l, at, x, y);
        let want = k.map_or(SetHit::Row(i), |k| SetHit::Opt(i, k));
        (0..480)
            .step_by(4)
            .flat_map(|x| (0..800).step_by(4).map(move |y| (x, y)))
            .find(|&(x, y)| hit(x, y) == Some(want))
            .expect("a point on it")
    }

    fn open() -> Ui {
        let mut u = Ui::new(None, Default::default());
        u.size = cinder_ui::np5::Size::Big;
        u.prefs_rev = None;
        u.open_fm();
        u
    }

    #[test]
    fn the_dial_tunes_to_the_tenth_under_the_finger() {
        let _turn = settings::fresh();
        fm::reset();
        let mut u = open();
        let top = set5::top(u.size);
        let g = set5::lay(&u.fonts, &u.theme, u.size, &fm::rows().0);
        let (ry, rh) = g.row_y(0).unwrap();
        // The dial starts 24 px in (the page margin); the middle is 97.8.
        assert_eq!(u.tap(24, top + ry + rh - 10), fm::ACT_TUNE);
        assert_eq!(fm::khz(), 87_500);
        assert_eq!(u.tap(240, top + ry + rh - 10), fm::ACT_TUNE);
        assert_eq!(fm::khz(), 97_800);
    }

    #[test]
    fn a_drag_along_the_dial_takes_the_contact_and_tunes() {
        let _turn = settings::fresh();
        fm::reset();
        let mut u = open();
        let top = set5::top(u.size);
        let g = set5::lay(&u.fonts, &u.theme, u.size, &fm::rows().0);
        let (ry, rh) = g.row_y(0).unwrap();
        let y = top + ry + rh - 10;
        let was = fm::khz();
        assert!(u.scrub_hit(24, y), "the dial takes the finger");
        assert_eq!(u.scrub_to(26, y + 40), SCRUB_LET_GO, "it scrolls the page");
        assert!(u.scrub_hit(24, y));
        assert_eq!((crate::ui::take_slid(), fm::khz()), (0, was));
        assert_eq!(
            u.scrub_to(240, y + 60),
            -1,
            "the finger may wander off the dial"
        );
        assert_eq!(crate::ui::take_slid(), fm::ACT_TUNE);
        assert_eq!(fm::khz(), 97_800);
        u.scrub_end();
        assert!(
            !u.scrub_hit(240, top + ry + 20),
            "the frequency is not the dial"
        );
    }

    #[test]
    fn the_chips_and_buttons_return_v04s_codes() {
        let _turn = settings::fresh();
        fm::reset();
        cinder_fm_set_rec_available_for_test();
        let mut u = open();
        assert_eq!(u.tap_xy_of(1, Some(0)), fm::ACT_TUNE);
        assert_eq!(fm::khz(), 97_200);
        assert_eq!(u.tap_xy_of(1, Some(1)), fm::ACT_SEEK);
        assert_eq!(crate::fm::cinder_fm_seek_dir(), -1);
        assert_eq!(u.tap_xy_of(3, None), fm::ACT_SCAN);
        // A scan is on: the chips are dead, Scan cancels.
        assert_eq!(u.tap_xy_of(1, Some(3)), ACT_NONE);
        assert_eq!(u.tap_xy_of(3, None), fm::ACT_SCAN);
        assert_eq!(u.tap_xy_of(4, None), fm::ACT_RECORD);
    }

    fn cinder_fm_set_rec_available_for_test() {
        crate::fm::cinder_fm_set_rec_available(1);
    }

    impl Ui {
        fn tap_xy_of(&mut self, i: usize, k: Option<usize>) -> i32 {
            let (x, y) = find(self, i, k);
            self.tap(x, y)
        }
    }
}
