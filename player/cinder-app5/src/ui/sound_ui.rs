//! The Sound pages' taps, and their sliders under the finger.

use super::*;
use crate::presets::Act as Kept;
use crate::sound::{self, Page};
use cinder_ui::set5::{self, SetHit};
use std::sync::atomic::{AtomicI32, Ordering};

/// What a slider's last move asks the shell for (`cinder_scrub_action` takes it).
pub static SLID: AtomicI32 = AtomicI32::new(0);

impl Ui {
    pub(super) fn tap_sound(&mut self, p: Page, x: i32, y: i32) -> i32 {
        let (rows, acts) = sound::rows(p);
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
        let l = set5::lay(&self.fonts, &self.theme, self.size, &rows);
        self.sliding = set5::slider_at(self.size, &rows, &l, self.page_scroll, (x, y));
        if self.sliding.is_some() {
            self.slide_to(x, y);
        }
        self.sliding.is_some()
    }

    pub(super) fn slide_to(&mut self, x: i32, y: i32) {
        if self.screen == Screen::Fm {
            return self.dial_to(x);
        }
        let (Screen::Sound(p), Some(i)) = (&self.screen, self.sliding) else {
            return;
        };
        let (rows, acts) = sound::rows(*p);
        if let Some(Row5::Slider(lo, hi, ..)) = rows.get(i).map(|r| &r.kind) {
            // The file is written once, when the finger lifts.
            let (z, at) = (self.size, self.page_scroll);
            let l = set5::lay(&self.fonts, &self.theme, z, &rows);
            let v = set5::slider_value(z, &l, at, i, (*lo, *hi), (x, y));
            let (saves, act) = sound::choose(acts[i], v);
            self.slide_saves = saves;
            self.slide_act = act;
            if !crate::sound_pages::on_lift(acts[i]) {
                SLID.store(act, Ordering::SeqCst);
            }
            self.dirty = true;
        }
    }

    pub(super) fn slide_end(&mut self) {
        if self.sliding.take().is_some() {
            let saves = std::mem::take(&mut self.slide_saves);
            self.cmds.extend(saves.into_iter().map(Cmd::Save));
            // Once more: the shell drops moves that come too fast, and the last may be one.
            SLID.store(std::mem::take(&mut self.slide_act), Ordering::SeqCst);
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
