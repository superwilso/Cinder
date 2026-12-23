//! The Receiver page's taps (`receiver.rs`; the page is `bt::Page::Receiver`), and the way to a
//! media server's folder from Now Playing.

use super::*;
use crate::receiver::{self, Do};

impl Ui {
    pub(super) fn tap_receiver(&mut self, i: usize, d: Do, k: usize) -> i32 {
        // Restarting into Sony's player asks twice.
        if d == Do::Sony && (self.asking != Some(i) || self.sure.is_none()) {
            (self.asking, self.sure) = (Some(i), Some(Instant::now()));
            return ACT_NONE;
        }
        (self.asking, self.sure) = (None, None);
        let then = receiver::choose(d, k, self.live.0);
        self.cmds.extend(then.save.map(Cmd::Save));
        if let Some(words) = then.say {
            self.say(words);
        }
        then.act
    }

    /// The folder a media server's song plays from: the deepest one open, or the servers.
    pub(super) fn open_server_folder(&mut self) -> i32 {
        use crate::wifi::Page;
        self.open_wifi(match crate::servers::depth() {
            0 => Page::Servers,
            d => Page::Folder(d),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bt::{self, Page};
    use crate::receiver::*;
    use cinder_ui::set5::{self, Kind};

    fn ui() -> Ui {
        let mut u = Ui::new(None, Default::default());
        u.size = cinder_ui::np5::Size::Big;
        u.prefs_rev = Some(0);
        u.screen = Screen::Bt(Page::Receiver);
        u
    }

    /// Tap the middle of the row `d` is on.
    fn tap(u: &mut Ui, d: Do, k: Option<usize>) -> i32 {
        let (rows, acts) = u.bt_rows(Page::Receiver);
        let i = acts.iter().position(|a| *a == bt::Do::Rx(d)).unwrap();
        let l = set5::lay(&u.fonts, &u.theme, u.size, &rows);
        let (y, h) = l.row_y(i).unwrap();
        let y = set5::top(u.size) + y + h / 2;
        // Two buttons share a line: the row's own part of it.
        let mine = |x: &i32| set5::hit(u.size, &rows, &l, 0, *x, y) == Some(set5::SetHit::Row(i));
        let own = (240..480).chain(0..240).step_by(8).find(mine);
        u.tap(k.map_or(own.unwrap_or(240), |k| 60 + 120 * k as i32), y)
    }

    fn hero(u: &Ui) -> String {
        let r = &u.bt_rows(Page::Receiver).0[1];
        assert!(matches!(r.kind, Kind::Hero(_)));
        format!("{}|{}", r.label, r.sub)
    }

    fn status(phase: i32, peer: &std::ffi::CStr, codec: u32) {
        unsafe { cinder_set_rx_status(phase, peer.as_ptr(), codec, 44100, 1) };
    }

    #[test]
    fn the_switch_needs_bluetooth_and_the_card_follows_the_phone() {
        let _turn = crate::settings::fresh();
        bt::reset();
        reset();
        let mut u = ui();
        cinder_set_bt_on_off(false);
        assert_eq!(tap(&mut u, Do::Switch, None), ACT_NONE);
        assert!(
            u.toast.on.is_some() && cinder_get_rx_on() == 0,
            "Bluetooth is off"
        );
        cinder_set_bt_on_off(true);
        assert_eq!(tap(&mut u, Do::Switch, None), ACT_CHANGED);
        assert_eq!(cinder_get_rx_on(), 1);
        assert_eq!(
            hero(&u),
            "Waiting for a phone|Choose “Walkman” in its Bluetooth list"
        );
        status(2, c"", 0);
        assert_eq!(hero(&u), "Phone connected|Press play on the phone");
        status(3, c"Pixel", 3);
        assert_eq!(hero(&u), "Playing from Pixel|AAC, through the jack");
        status(3, c"Pixel", 0);
        assert_eq!(hero(&u), "Playing from Pixel|Through the jack");
        let v = crate::live::view(&Default::default(), (cinder_ui::live::RECEIVER, true));
        assert_eq!(
            [&v.title, &v.artist, &v.badge].map(|w| w.as_str()),
            [
                "From Pixel",
                "Bluetooth receiver, plays through the jack",
                ""
            ]
        );
        status(3, c"", 4);
        let v = crate::live::view(&Default::default(), (cinder_ui::live::RECEIVER, true));
        assert_eq!((v.title.as_str(), v.badge.as_str()), ("From Phone", "LDAC"));
        assert!(bt::tiles().contains(&Page::Receiver));
        // It stays on when the page is left, and a second a tap turns it off.
        u.back();
        assert_eq!(cinder_get_rx_on(), 1);
        u.screen = Screen::Bt(Page::Receiver);
        assert_eq!(tap(&mut u, Do::Switch, None), ACT_CHANGED);
        assert_eq!(cinder_get_rx_on(), 0);
        assert_eq!(rows(None).0.len(), 3, "no card while off");
    }

    #[test]
    fn codec_is_saved_under_v04s_key_and_sony_asks_twice() {
        let _turn = crate::settings::fresh();
        reset();
        let mut u = ui();
        assert_eq!(tap(&mut u, Do::Codec, Some(2)), ACT_CODEC);
        assert_eq!(cinder_get_rx_codec_pref(), 2);
        assert_eq!(crate::settings::num("rx_codec", 0), 2);
        assert!(u.toast.on.as_ref().unwrap().0.starts_with("Saved"));
        assert_eq!(
            tap(&mut u, Do::Codec, Some(2)),
            ACT_NONE,
            "no change, no ask"
        );
        assert_eq!(tap(&mut u, Do::Sony, None), ACT_NONE);
        assert!(u.bt_rows(Page::Receiver).0.last().unwrap().kind == Kind::Act(true));
        assert_eq!(tap(&mut u, Do::Sony, None), ACT_SONY);
    }

    #[test]
    fn the_page_answers_a_pairing_question_and_the_sheet_stays_away() {
        let _turn = crate::settings::fresh();
        bt::reset();
        reset();
        let s = std::sync::Arc::new(crate::backend::Snapshot::default());
        let mut u = ui();
        cinder_set_bt_on_off(true);
        tap(&mut u, Do::Switch, None);
        unsafe { bt::cinder_bt_prompt_set(1, c"Pixel".as_ptr(), 42) };
        u.draw(&s);
        assert_eq!(u.sheet, None, "the page asks");
        assert_eq!(
            hero(&u),
            "Pixel wants to pair|Check the phone shows the same number"
        );
        let rows = u.bt_rows(Page::Receiver).0;
        assert_eq!(rows[2].kind, Kind::Info("000042".into()));
        assert_eq!(tap(&mut u, Do::Answer(true), None), 33);
        assert_eq!(tap(&mut u, Do::Answer(false), None), 34);
        // Anywhere else the sheet comes up.
        u.screen = Screen::Library;
        u.draw(&s);
        assert_eq!(u.sheet, Some(Sheet::BtPrompt));
        bt::cinder_bt_prompt_clear();
        bt::reset();
        reset();
    }

    #[test]
    fn what_takes_the_sound_ends_it_and_the_phone_has_the_transport() {
        use crate::ui::{ACT_NEXT, ACT_NONE, ACT_PLAYPAUSE, ACT_PLAY_INDEX};
        let _turn = crate::settings::fresh();
        bt::reset();
        reset();
        assert_eq!(carry(ACT_PLAYPAUSE), ACT_PLAYPAUSE, "off: nothing is held");
        let turn_on = || {
            let mut u = ui();
            tap(&mut u, Do::Switch, None);
            assert_eq!(cinder_get_rx_on(), 1);
        };
        turn_on();
        assert_eq!(carry(ACT_PLAYPAUSE), ACT_NONE);
        assert_eq!(carry(ACT_NEXT), ACT_NONE);
        assert_eq!(cinder_get_rx_on(), 1);
        assert_eq!(carry(ACT_PLAY_INDEX), ACT_PLAY_INDEX);
        assert_eq!(cinder_get_rx_on(), 0);
        turn_on();
        assert_eq!(carry(crate::fm::ACT_POWER), crate::fm::ACT_POWER);
        assert_eq!(
            cinder_get_rx_on(),
            1,
            "FM going off is not FM taking the sound"
        );
        end();
        turn_on();
        // Turning Bluetooth off: only when it is off now.
        assert_eq!(carry(bt::ACT_TOGGLE), bt::ACT_TOGGLE);
        assert_eq!(cinder_get_rx_on(), 1);
        cinder_set_bt_on_off(false);
        assert_eq!(carry(bt::ACT_TOGGLE), bt::ACT_TOGGLE);
        assert_eq!(cinder_get_rx_on(), 0);
        // Turning it on ends a server's song (the shell stops the stream on the radio's stop); a
        // song started from a server ends the receiver.
        let song = cinder_core::media::Entry::Song(cinder_core::media::Song {
            url: "http://s/1".into(),
            ..Default::default()
        });
        cinder_set_bt_on_off(true);
        assert!(cinder_core::media::play_from(&[song], 0));
        let mut u = ui();
        assert_eq!(tap(&mut u, Do::Switch, None), crate::radio::ACT_STOP);
        assert!(!crate::servers::on() && cinder_get_rx_on() == 1);
        end();
    }

    /// Bluetooth's own switch, as the shell reports the radio.
    fn cinder_set_bt_on_off(up: bool) {
        bt::cinder_set_bt_on(up as libc::c_int);
    }
}
