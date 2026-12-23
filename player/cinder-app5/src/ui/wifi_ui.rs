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
            wifi::Do::ForgetPhones if self.asking != Some(usize::MAX) || self.sure.is_none() => {
                (self.asking, self.sure) = (Some(usize::MAX), Some(Instant::now()));
                ACT_NONE
            }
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

    /// A scan ends between the frame and the tap: the tap is not for what took the row's place.
    #[test]
    fn a_tap_on_a_network_that_has_just_moved_does_nothing() {
        let _turn = crate::settings::fresh();
        wifi::cinder_set_wifi_installed(1);
        let s = Arc::new(Snapshot::default());
        let mut u = Ui::new(None, Default::default());
        u.prefs_rev = None;
        unsafe { wifi::cinder_set_wifi_status(c"state=idle\n".as_ptr(), null()) }
        let scan = |t: &std::ffi::CStr| unsafe { wifi::cinder_set_wifi_scan(t.as_ptr()) };
        scan(c"-50\topen\t6162\n-60\topen\t6364\n");
        u.go(Screen::Wifi(Page::Networks));
        u.draw(&s);
        let (rows, _) = u.wifi_rows(Page::Networks);
        let i = rows.iter().position(|r| r.label == "cd").unwrap();
        let (top, h) = u.set_laid(&rows, false).row_y(i).unwrap();
        let y = set5::top(u.size) + top + h / 2;
        scan(c"-50\topen\t6162\n-55\topen\t6566\n-60\topen\t6364\n");
        assert_eq!(u.tap(240, y), ACT_NONE, "`ef` is there now");
        u.draw(&s);
        assert_ne!(u.tap(240, y), ACT_NONE, "drawn, `ef` can be tapped");
    }

    #[test]
    fn send_plays_uses_the_same_switch_offline_and_after_joining() {
        let _turn = crate::settings::fresh();
        wifi::reset();
        wifi::cinder_set_wifi_installed(1);
        for size in [Size::Big, Size::Huge] {
            let mut u = Ui::new(None, Default::default());
            u.prefs_rev = None;
            u.size = size;
            unsafe { wifi::cinder_set_wifi_status(c"state=off\n".as_ptr(), null()) }
            u.open_wifi(Page::Main);
            let song = Arc::new(Snapshot::default());
            u.draw(&song);
            let (menu, actions) = u.wifi_rows(Page::Main);
            let layout = set5::lay(&u.fonts, &u.theme, size, &menu);
            let options = (0..800).find(|&y| {
                matches!(set5::hit(size,&menu,&layout,0,240,y),Some(SetHit::Row(i)) if actions[i]==wifi::Do::Open(Page::Options))
            }).expect("Options available before joining");
            assert_eq!(u.tap(240, options + 10), ACT_NONE);
            assert_eq!(u.screen, Screen::Wifi(Page::Options));
            assert!(!wifi::on());
            u.draw(&song);
            let (rows, acts) = u.wifi_rows(Page::Options);
            let row = acts.iter().position(|d| *d == wifi::Do::SendPlays).unwrap();
            assert_eq!(rows[row].kind, set5::Kind::Toggle(false));
            let layout = set5::lay(&u.fonts, &u.theme, size, &rows);
            let y = (0..800).find(|&y| {
                matches!(set5::hit(size,&rows,&layout,0,240,y),Some(SetHit::Row(index)) if index==row)
            }).expect("Send plays visible") + 10;
            assert_eq!(u.tap(240, y), ACT_NONE);
            assert_eq!(wifi::cinder_wifi_lb(), 1);
            unsafe {
                wifi::cinder_set_wifi_status(c"state=connected\nssid=6162\n".as_ptr(), null())
            }
            assert_eq!(u.tap(240, y), ACT_NONE);
            assert_eq!(crate::settings::get("wifi_lb").as_deref(), Some("0"));
            assert_eq!(u.tap(240, y), 68, "send after enabling while connected");
            unsafe {
                wifi::cinder_set_wifi_notes(c"Sent 2 songs".as_ptr(), null());
                wifi::cinder_set_wifi_notes(null(), c"Update available".as_ptr());
            }
            u.draw(&song);
            let status = u.wifi_rows(Page::Options).0;
            assert_eq!(status[row].kind, set5::Kind::Toggle(true));
            assert_eq!(status[row].sub, "Sent 2 songs");
            assert_eq!(u.tap(240, y), ACT_NONE);
            unsafe { wifi::cinder_set_wifi_notes(c"late".as_ptr(), null()) }
            assert_eq!(u.wifi_rows(Page::Options).0[row].sub, rows[row].sub);
            assert_eq!(wifi::cinder_wifi_lb(), 0);
        }
        wifi::reset();
    }

    #[test]
    fn airplay_leaves_library_controls_and_cover_preference_alone() {
        let _turn = crate::settings::fresh();
        let song = Arc::new(Snapshot {
            now_id: Some(9),
            total_ms: 250_000,
            ..Snapshot::default()
        });
        for size in [Size::Big, Size::Huge] {
            let mut u = Ui::new(None, Default::default());
            u.prefs_rev = None;
            u.size = size;
            u.go(Screen::NowPlaying);
            crate::viz::set_on(true);
            u.q().insert(&[9, 3, 7, 6], false);
            u.set_live((AIRPLAY, true));
            u.draw(&song);
            let layout = np5::layout(u.np(), false, u.tools.len());
            let rail = &layout.rail;
            assert!(!u.scrub_hit(rail.x0 + rail.w / 2, rail.y));
            let original = {
                let q = u.q();
                (q.shuffle, q.repeat)
            };
            for hit in [Hit::Shuffle, Hit::Repeat, Hit::Like] {
                let (x, y) = layout.at(hit).unwrap().centre();
                assert_eq!(u.tap(x, y), ACT_NONE);
                let q = u.q();
                assert_eq!((q.shuffle, q.repeat), original, "{hit:?}");
            }
            assert!(!u.viz_shown(), "show the sender's cover");
            assert!(!u.tap_cover(240, 240));
            u.set_live((0, false));
            u.draw(&song);
            assert_eq!(u.q().now(), Some(9));
            assert_eq!(u.q().next(), &[3, 7, 6]);
            assert!(u.viz_shown(), "restore the local visualiser");
            let (x, y) = layout.at(Hit::Repeat).unwrap().centre();
            assert_eq!(u.tap(x, y), ACT_REPEAT);
        }
    }

    #[test]
    fn phone_tile_and_offline_switch_at_both_sizes() {
        let _turn = crate::settings::fresh();
        wifi::reset();
        wifi::cinder_set_wifi_installed(1);
        unsafe { wifi::cinder_set_wifi_status(c"state=on\n".as_ptr(), null()) }
        for size in [Size::Big, Size::Huge] {
            let mut u = Ui::new(None, Default::default());
            u.prefs_rev = None;
            u.size = size;
            u.open_wifi(Page::Main);
            let s = Arc::new(Snapshot::default());
            u.draw(&s);
            let rows = u.wifi_rows(Page::Main).0;
            let l = set5::lay(&u.fonts, &u.theme, size, &rows);
            let y=(0..800).find(|&y|matches!(set5::hit(size,&rows,&l,0,100,y),Some(SetHit::Opt(_,k)) if wifi::TILES[k]==Page::Phone)).expect("phone tile");
            u.tap(100, y + 10);
            assert_eq!(u.screen, Screen::Wifi(Page::Phone));
            u.draw(&s);
            let y = set5::top(size) + 20;
            assert_eq!(u.tap(240, y), ACT_NONE);
            assert!(crate::phone::enabled());
            u.draw(&s);
            assert!(u
                .wifi_rows(Page::Phone)
                .0
                .iter()
                .any(|r| r.label == "Join a Wi-Fi network first"));
            u.tap(240, y);
            assert!(!crate::phone::enabled());
        }
        wifi::reset();
    }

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
                    matches!(
                        set5::hit(size, &rows, &l, 0, 100, y),
                        Some(SetHit::Opt(_, k)) if wifi::TILES[k] == Page::AirPlay
                    )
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
            assert_eq!(u.snap.elapsed, "LIVE");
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
