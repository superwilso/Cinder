//! The smart playlist's rules page: its taps.

use super::*;
use crate::smart::{self, Do as Rule};
use cinder_ui::set5::{self, SetHit};

impl Ui {
    /// The rules of smart playlist `id`, or of a new one.
    pub(super) fn open_rules(&mut self, id: Option<i64>) {
        self.rules = smart::Draft::open(&self.snap, id);
        self.go(Screen::Rules);
    }

    pub(super) fn tap_rules(&mut self, x: i32, y: i32) -> i32 {
        let (rows, acts) = smart::rows(&self.rules);
        let l = set5::lay(&self.fonts, &self.theme, self.size, &rows);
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
        match acts[i] {
            Rule::Name => {
                let name = self.rules.view.name.clone();
                self.name(Naming::Smart, &name);
            }
            Rule::Play => {
                let now = crate::backend::now_unix();
                let ids = smart::tracks(&self.snap, &self.rules.view, now);
                return self.play(&ids, 0);
            }
            Rule::Save => {
                let d = self.rules.clone();
                self.cmds.push(Cmd::View(d.view, d.old));
                self.back();
            }
            Rule::None => {}
            pick => {
                smart::choose(&mut self.rules, pick, k);
                self.rules.count(&self.snap);
            }
        }
        ACT_NONE
    }
}
