//! The Sound pages' taps, and their sliders under the finger.

use super::*;
use crate::presets::Act as Kept;
use crate::sound::{self, Page};
use cinder_ui::set5::{self, SetHit};
use std::sync::atomic::{AtomicI32, Ordering};

/// What a slider's last move asks the shell for (`cinder_scrub_action` takes it).
pub static SLID: AtomicI32 = AtomicI32::new(0);

/// The slider in the finger's hand, and the writes its last move makes.
#[derive(Default)]
pub(super) struct Slide {
    pub(super) held: Option<usize>,
    pub(super) saves: Vec<crate::settings::Save>,
    pub(super) act: i32,
}

impl Ui {
    pub(super) fn tap_sound(&mut self, p: Page, x: i32, y: i32) -> i32 {
        let (rows, acts) = self.sound_rows(p);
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
            Some(SetHit::Opt(i, k)) => (i, k as i32),
            None => return ACT_NONE,
        };
        if let sound::Do::Open(to) = acts[i] {
            self.go(Screen::Sound(to));
            return ACT_NONE;
        }
        let sure = self.asking == Some(i) && self.sure.is_some();
        (self.asking, self.sure) = (None, None);
        match acts[i] {
            sound::Do::Kept(a @ (Kept::Save | Kept::Rename)) => {
                let new = a == Kept::Save;
                let start = crate::presets::naming(new);
                self.name(Naming::Sound(new), &start);
                return ACT_NONE;
            }
            // It cannot be taken back, so it asks: the second tap does it.
            sound::Do::Kept(Kept::Delete) if !sure => {
                (self.asking, self.sure) = (Some(i), Some(Instant::now()));
                return ACT_NONE;
            }
            _ => {}
        }
        let (saves, act) = sound::choose(acts[i], k);
        self.cmds.extend(saves.into_iter().map(Cmd::Save));
        act
    }

    /// A finger down on a slider's track takes the contact.
    pub(super) fn slide_begin(&mut self, x: i32, y: i32) -> bool {
        if self.screen == Screen::Fm {
            return self.dial_begin(x, y);
        }
        let Screen::Sound(p) = self.screen else {
            return false;
        };
        if self.sheet.is_some() || self.locked {
            return false;
        }
        let (rows, _) = sound::rows(p);
        let l = self.set_laid(&rows, false);
        self.slide.held = set5::slider_at(self.size, &rows, &l, self.page_scroll, (x, y));
        if self.slide.held.is_some() {
            self.slide_to(x, y);
        }
        self.slide.held.is_some()
    }

    pub(super) fn slide_to(&mut self, x: i32, y: i32) {
        if self.screen == Screen::Fm {
            return self.dial_to(x);
        }
        let (Screen::Sound(p), Some(i)) = (&self.screen, self.slide.held) else {
            return;
        };
        let (rows, acts) = sound::rows(*p);
        if let Some(Row5::Slider(lo, hi, ..)) = rows.get(i).map(|r| &r.kind) {
            // The file is written once, when the finger lifts.
            let (z, at) = (self.size, self.page_scroll);
            let l = self.set_laid(&rows, false);
            let v = set5::slider_value(z, &l, at, i, (*lo, *hi), (x, y));
            let (saves, act) = sound::choose(acts[i], v);
            self.slide.saves = saves;
            self.slide.act = act;
            if !crate::sound_pages::on_lift(acts[i]) {
                SLID.store(act, Ordering::SeqCst);
            }
            self.dirty = true;
        }
    }

    pub(super) fn slide_end(&mut self) {
        if self.slide.held.take().is_some() {
            let saves = std::mem::take(&mut self.slide.saves);
            self.cmds.extend(saves.into_iter().map(Cmd::Save));
            // Once more: the shell drops moves that come too fast, and the last may be one.
            SLID.store(std::mem::take(&mut self.slide.act), Ordering::SeqCst);
        }
    }

    /// Something a Sound page shows changed on its own.
    pub fn sound_changed(&mut self) {
        self.dirty |= matches!(self.screen, Screen::Sound(_));
    }

    /// Sony's NC earphones came or went: their page goes with them.
    pub fn nc_plug_changed(&mut self) {
        if self.screen == Screen::Sound(Page::Nc) && !crate::sound_pages::nc_in() {
            self.back();
        }
        self.sound_changed();
    }
}

use cinder_ui::set5::Kind as Row5;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{draw, test_ui};

    #[test]
    fn a_back_swipe_over_a_bar_does_not_move_it() {
        let _turn = crate::settings::fresh();
        crate::fm::reset();
        let s = Arc::new(Snapshot {
            total_ms: 200_000,
            ..Default::default()
        });
        let mut u = test_ui();
        for at in [Screen::Sound(Page::Main), Screen::Fm, Screen::NowPlaying] {
            u.go(at.clone());
            draw(&mut u, &s);
            // Balance is near the foot of its page.
            u.drag(5000);
            draw(&mut u, &s);
            let bars: Vec<i32> = (0..800)
                .filter(|&y| {
                    let on = u.scrub_hit(240, y);
                    u.scrub_end();
                    on
                })
                .collect();
            assert!(!bars.is_empty(), "{at:?} has a bar");
            for &y in &bars {
                assert!(!u.scrub_hit(10, y), "{at:?}: the edge at {y}");
                assert!(u.scrub_hit(24, y), "{at:?}: the bar's start at {y}");
                u.scrub_end();
            }
        }
    }
}
