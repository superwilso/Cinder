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
        let i = match set5::hit(self.size, &rows, &l, self.page_scroll, x, y) {
            Some(SetHit::Back) => {
                self.back();
                return ACT_NONE;
            }
            Some(SetHit::Return) => {
                self.go(Screen::NowPlaying);
                return ACT_NONE;
            }
            Some(SetHit::PlayPause) => return self.play_pause(),
            Some(SetHit::Row(i) | SetHit::Opt(i, _)) => i,
            None => return ACT_NONE,
        };
        match acts[i] {
            wifi::Do::Open(to) => self.open_wifi(to),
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
}
