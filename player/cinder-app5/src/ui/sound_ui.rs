//! The Sound pages' taps, and the list pages' sliders under the finger.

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
    /// Where the finger went down on a sideways one, until it is clear that it means the slider
    /// and not a scroll of the page under it.
    pub(super) unsure: Option<(i32, i32)>,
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

    /// The finger that went down on a sideways slider is at (x, y): false when it turned out to be
    /// scrolling the page, which then has the contact. Nothing has changed until it moves sideways
    /// or lifts: a page dragged by its volume slider must not make the next song loud.
    pub(super) fn slide_is_meant(&mut self, x: i32, y: i32) -> bool {
        let Some((x0, y0)) = self.slide.unsure else {
            return true;
        };
        let (dx, dy) = ((x - x0).abs(), (y - y0).abs());
        // The shell's own test of a scroll (`touch_drag_motion`), so it goes straight into one.
        if dy > 12 && dy > dx {
            self.slide = Slide::default();
            return false;
        }
        if dx >= 8 {
            self.slide.unsure = None;
        }
        true
    }

    /// A finger down on a slider's track takes the contact.
    pub(super) fn slide_begin(&mut self, x: i32, y: i32) -> bool {
        if self.screen == Screen::Fm {
            return self.dial_begin(x, y);
        }
        if self.sheet.is_some() || self.locked {
            return false;
        }
        let Some(p) = self.set_page(&self.snap) else {
            return false;
        };
        let l = self.set_laid(&p.rows, p.settings);
        self.slide.held = set5::slider_at(self.size, &p.rows, &l, self.page_scroll, (x, y));
        let Some(i) = self.slide.held else {
            return false;
        };
        // An equaliser band goes up and down itself.
        if l.is_band(i) {
            self.slide_to(x, y);
        } else {
            self.slide.unsure = Some((x, y));
        }
        true
    }

    pub(super) fn slide_to(&mut self, x: i32, y: i32) {
        if self.slide.unsure.is_some() {
            return;
        }
        if self.screen == Screen::Fm {
            return self.dial_to(x);
        }
        let Some(i) = self.slide.held else {
            return;
        };
        let (rows, acts, i) = match self.screen {
            Screen::Sound(p) => {
                let (rows, acts) = sound::rows(p);
                (rows, Some(acts), i)
            }
            // A speaker found meanwhile moves the row, and one that stops takes it away.
            Screen::Wifi(crate::wifi::Page::Speakers) => {
                let rows = self.wifi_rows(crate::wifi::Page::Speakers).0;
                let Some(i) = rows.iter().position(|r| matches!(r.kind, Row5::Slider(..))) else {
                    return;
                };
                (rows, None, i)
            }
            // The alarm's volume: a setting, not the level playing now.
            _ => {
                let Some(p) = self.set_page(&self.snap) else {
                    return;
                };
                (p.rows, None, i)
            }
        };
        if let Some(Row5::Slider(lo, hi, ..)) = rows.get(i).map(|r| &r.kind) {
            let (z, at) = (self.size, self.page_scroll);
            let l = self.set_laid(&rows, false);
            let v = set5::slider_value(z, &l, at, i, (*lo, *hi), (x, y));
            match acts {
                // The file is written once, when the finger lifts.
                Some(acts) => {
                    let (saves, act) = sound::choose(acts[i], v);
                    // The first move of a band also writes which equaliser the jack has.
                    crate::settings::Save::gather(&mut self.slide.saves, saves);
                    self.slide.act = act;
                    if !crate::sound_pages::on_lift(acts[i]) {
                        SLID.store(act, Ordering::SeqCst);
                    }
                }
                None if matches!(self.screen, Screen::Wifi(_)) => crate::speakers::drag_volume(v),
                None => {
                    let save = crate::settings::set(crate::alarm::VOL_KEY, &v.to_string());
                    self.slide.saves = save.into_iter().collect();
                }
            }
            self.dirty = true;
        }
    }

    pub(super) fn slide_end(&mut self) {
        // It never moved: a tap, which puts the slider there.
        if let Some((x, y)) = self.slide.unsure.take() {
            self.slide_to(x, y);
        }
        if self.slide.held.take().is_some() {
            self.slide_done();
        }
    }

    /// A slider was let go: its writes, and its last move again.
    pub(super) fn slide_done(&mut self) {
        let saves = std::mem::take(&mut self.slide.saves);
        self.cmds.extend(saves.into_iter().map(Cmd::Save));
        // Once more: the shell drops moves that come too fast, and the last may be one.
        SLID.store(std::mem::take(&mut self.slide.act), Ordering::SeqCst);
        crate::speakers::drop_volume();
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

    /// A first curve keeps the jack on the codec's equaliser after a restart, however many moves
    /// the drag took.
    #[test]
    fn a_dragged_band_leaves_the_jacks_equalizer_as_it_was_after_a_restart() {
        let _turn = crate::settings::fresh();
        let dir = std::env::temp_dir().join(format!("app5-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("cinder_settings.conf");
        std::fs::write(&file, "eq=0,0,0,0,0,0,0,0,0,0\n").unwrap();
        let path = std::ffi::CString::new(file.to_str().unwrap()).unwrap();
        unsafe { crate::settings::cinder_settings_load(path.as_ptr()) };
        assert!(crate::sound_pages::on_codec());
        let s = Arc::new(Snapshot::default());
        let mut u = test_ui();
        u.go(Screen::Sound(Page::Eq));
        draw(&mut u, &s);
        let (rows, _) = sound::rows(Page::Eq);
        let l = u.set_laid(&rows, false);
        let at = |y| set5::slider_at(u.size, &rows, &l, 0, (30, y));
        let y = (44..700).find(|&y| at(y) == Some(1)).unwrap() + 200;
        assert!(u.scrub_hit(30, y));
        u.scrub_to(30, 100);
        u.scrub_end();
        for c in u.cmds.drain(..) {
            if let Cmd::Save(w) = c {
                w.write();
            }
        }
        unsafe { crate::settings::cinder_settings_load(path.as_ptr()) };
        let _ = std::fs::remove_dir_all(dir);
        assert!(
            crate::sound_pages::on_codec(),
            "the jack left the codec's equaliser"
        );
    }

    #[test]
    fn a_finger_takes_the_speakers_volume_and_the_row_follows_it() {
        // A cast mutes the reports the shell-call tests send.
        let _shell = crate::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _one = cinder_core::cast::test_support::E2E
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _turn = crate::settings::fresh();
        crate::wifi::cinder_set_wifi_installed(1);
        let status = c"state=connected\nssid=6162\n";
        unsafe { crate::wifi::cinder_set_wifi_status(status.as_ptr(), c"".as_ptr()) };
        crate::speakers::playing_for_test(Some(34));
        let s = Arc::new(Snapshot::default());
        let mut u = test_ui();
        u.go(Screen::Wifi(crate::wifi::Page::Speakers));
        draw(&mut u, &s);
        let level = || {
            let rows = crate::speakers::rows();
            rows.iter().find_map(|r| match r.0.kind {
                Row5::Slider(.., v, _) => Some(v),
                _ => None,
            })
        };
        let y = (0..800).find(|&y| u.scrub_hit(240, y)).expect("a slider");
        // Still under the finger, which left the track's end and its row.
        assert_eq!(u.scrub_to(479, y + 200), -1);
        assert_eq!(level(), Some(100));
        u.scrub_to(0, y);
        assert_eq!(level(), Some(0));
        u.scrub_end();
        assert_eq!(level(), Some(0), "the speaker's now");
        // It goes away under the finger.
        assert!(u.scrub_hit(240, y));
        crate::speakers::playing_for_test(None);
        assert_eq!(u.scrub_to(100, y), -1);
        assert_eq!(u.scrub_end(), -1);
        assert_eq!(level(), None);
    }

    /// A page dragged by one of its sliders scrolls and leaves the slider alone: the alarm's volume
    /// must not end up loud because a thumb landed on it.
    #[test]
    fn a_scroll_that_starts_on_a_slider_leaves_it_alone() {
        let _turn = crate::settings::fresh();
        let s = Arc::new(Snapshot::default());
        let mut u = test_ui();
        let key = crate::alarm::VOL_KEY;
        crate::settings::keep(key, "40");
        u.go(Screen::Settings(crate::prefs::Group::Clock));
        draw(&mut u, &s);
        u.drag(5000);
        draw(&mut u, &s);
        let y = (0..800).find(|&y| u.scrub_hit(240, y)).expect("a slider") + 4;
        u.scrub_end();
        crate::settings::keep(key, "40");
        let now = || crate::settings::get(key).unwrap();

        assert!(u.scrub_hit(400, y));
        assert_eq!(u.scrub_to(400, y), -1);
        assert_eq!(u.scrub_to(403, y - 10), -1, "it could be either yet");
        assert_eq!(now(), "40");
        assert_eq!(u.scrub_to(406, y - 14), SCRUB_LET_GO);
        assert_eq!((u.scrub_end(), now().as_str()), (-1, "40"));

        // Sideways it is the slider's, wherever the finger goes after that.
        assert!(u.scrub_hit(400, y));
        assert_eq!(u.scrub_to(479, y - 6), -1);
        assert_eq!(u.scrub_to(479, y + 200), -1);
        assert_eq!((u.scrub_end(), now().as_str()), (-1, "120"));

        // A tap puts it there, when the finger lifts.
        assert!(u.scrub_hit(24, y));
        assert_eq!(now(), "120");
        u.scrub_end();
        assert_eq!(now(), "0");
    }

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
