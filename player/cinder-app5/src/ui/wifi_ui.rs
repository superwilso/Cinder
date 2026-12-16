//! The Wi-Fi pages' taps, and the typing of a password.

use super::*;
use crate::wifi::{self, Ask, Page};
use cinder_ui::set5::{self, SetHit};

impl Ui {
    /// Open a Wi-Fi page; the answer is what it asks the shell for (a first look for networks).
    pub(super) fn open_wifi(&mut self, p: Page) -> i32 {
        self.go(Screen::Wifi(p));
        wifi::opened(p)
    }

    pub(super) fn wifi_rows(&self, p: Page) -> (Vec<set5::Row>, Vec<wifi::Do>) {
        wifi::rows(p, self.sure.and(self.asking))
    }

    pub(super) fn tap_wifi(&mut self, p: Page, x: i32, y: i32) -> i32 {
        let (rows, acts) = self.wifi_rows(p);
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
        match acts[i].clone() {
            wifi::Do::Open(to) => self.open_wifi(to),
            wifi::Do::Tile => self.open_wifi(wifi::TILES[k]),
            wifi::Do::Speaker(d) => crate::speakers::choose(d, self),
            wifi::Do::Server(d) => self.server(crate::servers::choose(d)),
            wifi::Do::Radio(d) => {
                let button = set5::on_card_button(&self.fonts, &self.theme, self.size, &rows[i], x);
                self.radio(crate::radio::choose(d, button))
            }
            // Forgetting cannot be taken back, so it asks: the second tap within SURE does it.
            wifi::Do::Forget(n) if self.asking != Some(n) || self.sure.is_none() => {
                (self.asking, self.sure) = (Some(n), Some(Instant::now()));
                ACT_NONE
            }
            d => {
                (self.asking, self.sure) = (None, None);
                let out = wifi::choose(d);
                self.cmds.extend(out.save.map(Cmd::Save));
                match out.ask {
                    Ask::Nothing => {}
                    Ask::Password(ssid) => self.name(Naming::WifiPassword(ssid), ""),
                    Ask::Name => self.name(Naming::WifiName, ""),
                    Ask::Say(words) => self.say(cinder_ui::i18n::text(words)),
                }
                out.act
            }
        }
    }

    fn radio(&mut self, then: crate::radio::Then) -> i32 {
        use crate::radio::Then;
        match then {
            Then::Play(act) => {
                // The shell says the same within a second; until then this is not the song's.
                self.set_live((cinder_ui::live::RADIO, true));
                self.go(Screen::NowPlaying);
                return act;
            }
            Then::Act(act) => return act,
            Then::Say(words) => self.say(words),
            Then::TypeQuery => self.name(Naming::RadioQuery, ""),
            Then::TypeAddress => self.name(Naming::RadioAddress, ""),
        }
        ACT_NONE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{airplay, backend::Snapshot};
    use cinder_ui::live::AIRPLAY;
    use std::{ptr::null, sync::Arc};

    #[test]
    fn airplay_switch_sender_and_return_to_the_library() {
        let _turn = crate::settings::fresh();
        wifi::reset();
        wifi::cinder_set_wifi_installed(1);
        unsafe { wifi::cinder_set_wifi_status(c"state=connected\nssid=6162\n".as_ptr(), null()) };
        let s = Arc::new(Snapshot {
            title: "Local song".into(),
            now_id: Some(9),
            total_ms: 250_000,
            ..Snapshot::default()
        });
        for size in [Size::Big, Size::Huge] {
            let mut u = Ui::new(None, Default::default());
            u.prefs_rev = None;
            u.size = size;
            u.open_wifi(Page::Main);
            u.draw(&s);
            let rows = u.wifi_rows(Page::Main).0;
            let l = set5::lay(&u.fonts, &u.theme, u.size, &rows);
            let y = (0..800)
                .find(|&y| {
                    matches!(set5::hit(size, &rows, &l, 0, 100, y),
                Some(SetHit::Opt(_, k)) if wifi::TILES[k] == Page::AirPlay)
                })
                .expect("visible tile");
            u.tap(100, y + 10);
            assert_eq!(u.screen, Screen::Wifi(Page::AirPlay));
            u.draw(&s);
            assert_eq!(airplay::cinder_wifi_airplay(), 0);
            let toggle = set5::top(size) + 20;
            assert_eq!(u.tap(240, toggle), airplay::SWITCH);
            assert!(crate::settings::flag("wifi_airplay", false));
            unsafe { airplay::cinder_set_airplay_note(c"Shows up as Walkman (Cinder)".as_ptr()) };
            u.draw(&s);
            assert!(u
                .wifi_rows(Page::AirPlay)
                .0
                .iter()
                .any(|r| r.label == "Walkman (Cinder)"));
            assert_ne!(airplay::status(false), airplay::status(true));
            assert_eq!(u.tap(240, toggle), airplay::SWITCH);
            assert_eq!(airplay::cinder_wifi_airplay(), 0);
            unsafe { airplay::cinder_set_airplay_note(null()) };
            u.go(Screen::NowPlaying);
            u.set_live((AIRPLAY, true));
            u.draw(&s);
            assert_eq!(u.snap.title, "AirPlay");
            assert_ne!(u.snap.elapsed, "0:00");
            unsafe {
                airplay::cinder_set_airplay_meta(
                    c"Sender song".as_ptr(),
                    c"The artist".as_ptr(),
                    c"Album".as_ptr(),
                )
            };
            airplay::cinder_set_airplay_progress(30_000, 120_000);
            u.draw(&s);
            assert_eq!(u.snap.title, "Sender song");
            assert_eq!(u.snap.artist, "The artist");
            assert_eq!(u.snap.elapsed, "0:30");
            assert_eq!(u.snap.remaining, "-1:30");
            assert_eq!(u.snap.progress, 0.25);
            assert_eq!(u.snap.total_ms, 0, "sender owns seeking");
            assert_eq!(u.snap.now_id, None);
            assert_eq!(u.play_pause(), ACT_PLAYPAUSE);
            unsafe { airplay::cinder_set_airplay_meta(null(), null(), null()) };
            u.set_live((0, false));
            u.draw(&s);
            assert_eq!(u.snap.title, "Local song");
            assert_eq!(u.snap.now_id, Some(9));
            assert_eq!(u.snap.total_ms, 250_000);
        }
        wifi::reset();
    }
}
