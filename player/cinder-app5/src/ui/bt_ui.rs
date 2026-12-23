//! The Bluetooth pages' taps, and the pairing question.

use super::*;
use crate::bt::{self, Page};
use cinder_ui::set5::{self, SetHit};

impl Ui {
    /// Open a Bluetooth page; the answer is what it asks the shell for (its list, a search).
    pub(super) fn open_bt(&mut self, p: Page) -> i32 {
        self.go(Screen::Bt(p));
        self.searching = p == Page::Pair;
        bt::opened(p)
    }

    /// The question comes up wherever the listener is, and goes when the shell takes it back.
    pub(super) fn settle_bt(&mut self) {
        self.bt_rev = bt::rev();
        self.live_rev = self.live_rev();
        if self.prefs_rev.is_none() {
            return; // a test that does without the process's own state
        }
        // The Receiver page asks the question itself while it is on.
        let here = self.screen == Screen::Bt(Page::Receiver) && crate::receiver::on();
        match (bt::prompt().is_some() && !self.locked && !here, self.sheet) {
            (true, sheet) if sheet != Some(Sheet::BtPrompt) => self.sheet = Some(Sheet::BtPrompt),
            (false, Some(Sheet::BtPrompt)) => self.sheet = None,
            _ => {}
        }
    }

    pub(super) fn bt_rows(&self, p: Page) -> (Vec<set5::Row>, Vec<bt::Do>) {
        bt::rows(p, self.sure.and(self.asking))
    }

    pub(super) fn tap_bt(&mut self, p: Page, x: i32, y: i32) -> i32 {
        let (rows, acts) = self.bt_rows(p);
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
        if self.row_moved(&rows, i) {
            return ACT_NONE;
        }
        match acts[i] {
            bt::Do::Tile => self.open_bt(bt::tiles()[k]),
            bt::Do::Rx(d) => self.tap_receiver(i, d, k),
            // Forgetting cannot be taken back, so it asks, about this device wherever its row goes.
            bt::Do::Forget(n) if self.sure.and(self.asking).and_then(bt::asked) != Some(n) => {
                bt::ask_forget(n);
                (self.asking, self.sure) = (Some(n), Some(Instant::now()));
                ACT_NONE
            }
            d => {
                (self.asking, self.sure) = (None, None);
                let (save, act) = bt::choose(d, k);
                self.cmds.extend(save.map(Cmd::Save));
                act
            }
        }
    }

    pub(super) fn tap_prompt(&mut self, x: i32, y: i32) -> i32 {
        let Some(p) = bt::prompt() else {
            self.sheet = None;
            return ACT_NONE;
        };
        let (rows, acts) = bt::prompt_rows(&p);
        let l = set5::lay_tight(&self.fonts, &self.theme, self.size, &rows);
        match sheet5::rows_hit(&rows, &l, x, y) {
            Some(Some(SetHit::Row(i))) => bt::choose(acts[i], 0).1,
            // Closing it is a no: the other device is waiting for an answer.
            None => bt::choose(bt::Do::Answer(false), 0).1,
            _ => ACT_NONE,
        }
    }

    /// The search ends with its page: `act` if the tap had one of its own, else the stop.
    pub(super) fn leave_scan(&mut self, act: i32) -> i32 {
        if self.searching && act == ACT_NONE && self.screen != Screen::Bt(Page::Pair) {
            self.searching = false;
            if bt::scanning() {
                bt::set_scanning(false);
                return bt::ACT_SCAN;
            }
        }
        act
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Snapshot;

    /// The paired list can change order between the two taps, just after a connection.
    #[test]
    fn forget_stays_with_the_device_it_was_first_tapped_on() {
        let _turn = crate::settings::fresh();
        let s = Arc::new(Snapshot::default());
        let mut u = Ui::new(None, Default::default());
        u.prefs_rev = None;
        u.screen = Screen::Bt(Page::Forget);
        let list = |names: &[&std::ffi::CStr]| {
            bt::cinder_bt_paired_clear();
            for n in names {
                unsafe { bt::cinder_bt_paired_add(n.as_ptr(), c"".as_ptr(), 0) };
            }
        };
        let tap = |u: &mut Ui, row: usize| {
            u.draw(&s);
            let (rows, _) = u.bt_rows(Page::Forget);
            let (top, h) = u.set_laid(&rows, false).row_y(row).unwrap();
            u.tap(240, set5::top(u.size) + top + h / 2)
        };
        let asks = |u: &Ui| -> Vec<String> {
            let rows = u.bt_rows(Page::Forget).0.into_iter();
            rows.filter(|r| r.kind == set5::Kind::Act(true))
                .map(|r| r.label)
                .collect()
        };
        list(&[c"Buds", c"Car"]);
        assert_eq!(tap(&mut u, 0), ACT_NONE, "asks");
        list(&[c"Car", c"Buds"]);
        assert_eq!(asks(&u), ["Buds"], "the question went with it");
        assert_eq!(tap(&mut u, 0), ACT_NONE, "Car is another device: asks");
        assert_eq!(asks(&u), ["Car"]);
        list(&[c"Buds", c"Car"]);
        assert_ne!(tap(&mut u, 1), ACT_NONE);
        assert_eq!(bt::cinder_pending_bt_device(), 1, "Car, tapped twice");
        // Gone, and two alike: neither is guessed at.
        assert_eq!(tap(&mut u, 0), ACT_NONE);
        list(&[c"Car"]);
        assert_eq!(asks(&u), [""; 0]);
        list(&[c"Car", c"Buds", c"Buds"]);
        assert_eq!(asks(&u), [""; 0]);
        // Two alike that stay where they are can still be forgotten.
        assert_eq!(tap(&mut u, 2), ACT_NONE);
        assert_ne!(tap(&mut u, 2), ACT_NONE);
        assert_eq!(bt::cinder_pending_bt_device(), 2);
    }
}
