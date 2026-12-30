//! The USB-DAC screen's taps.

use super::*;
use crate::usbdac;
use cinder_ui::set5::{self, SetHit};

impl Ui {
    pub(super) fn open_usbdac(&mut self) -> i32 {
        self.go(Screen::UsbDac);
        ACT_NONE
    }

    pub(super) fn tap_usbdac(&mut self, x: i32, y: i32) -> i32 {
        let (rows, acts) = usbdac::rows();
        let l = self.set_laid(&rows, false);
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
            Some(SetHit::Row(i)) => (i, None),
            Some(SetHit::Opt(i, k)) => (i, Some(k)),
            None => return ACT_NONE,
        };
        match usbdac::choose(acts[i.0], i.1) {
            usbdac::Then::Nothing => ACT_NONE,
            usbdac::Then::Act(a) => a,
            usbdac::Then::Say(words) => {
                self.say(words);
                ACT_NONE
            }
            usbdac::Then::OpenBluetooth => self.open_bt(crate::bt::Page::Main),
        }
    }
}

impl Ui {
    /// The other device has the transport (USB-DAC, the Bluetooth receiver): nothing on Now Playing
    /// works but ending it, so that is all it shows.
    pub(super) fn ends(&self) -> bool {
        use cinder_ui::live::{RECEIVER, USB_DAC};
        match self.live.0 {
            USB_DAC => usbdac::cinder_get_usb_dac() != 0,
            RECEIVER => crate::receiver::on(),
            _ => false,
        }
    }

    /// The Stop button of such a source: what its own page's button does.
    pub(super) fn end_source(&mut self) -> i32 {
        let kind = std::mem::take(&mut self.live).0;
        if kind == cinder_ui::live::RECEIVER {
            return crate::receiver::choose(crate::receiver::Do::Switch, 0, kind).act;
        }
        match usbdac::choose(usbdac::Do::Start, None) {
            usbdac::Then::Act(a) => a,
            _ => ACT_NONE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usbdac::*;

    fn ui() -> Ui {
        let mut u = Ui::new(None, Default::default());
        u.size = cinder_ui::np5::Size::Big;
        u.prefs_rev = None;
        u.screen = Screen::UsbDac;
        u
    }

    /// Tap the middle of row `i`, or of option `k` of it.
    fn tap_row(u: &mut Ui, i: usize, k: Option<usize>) -> i32 {
        let (rows, _) = rows();
        let l = set5::lay(&u.fonts, &u.theme, u.size, &rows);
        let (y, h) = l.row_y(i).unwrap();
        let x = k.map_or(240, |k| if k == 0 { 130 } else { 350 });
        u.tap(x, set5::top(u.size) + y + h / 2)
    }

    fn text_of(i: usize) -> String {
        match &rows().0[i].kind {
            Kind::Panel(p) => format!("{}|{}|{}|{}", p.title, p.sub, p.time, p.drops),
            _ => String::new(),
        }
    }
    use cinder_ui::set5::Kind;

    #[test]
    fn start_and_stop_toggle_the_getter_and_ask_the_shell() {
        let _turn = crate::settings::fresh();
        crate::bt::reset();
        reset();
        let mut u = ui();
        assert!(text_of(0).starts_with("Ready|"));
        cinder_set_usb_dac_format(96000, 24, 2);
        assert_eq!(cinder_get_usb_dac(), 0);
        let last = rows().0.len() - 1;
        assert_eq!(tap_row(&mut u, last, None), ACT_TOGGLE);
        assert_eq!(cinder_get_usb_dac(), 1);
        cinder_set_usb_dac_format(96000, 24, 2);
        assert!(text_of(0)
            .starts_with("96 kHz, 24 bit|From the computer to the headphone jack|0:00:00"));
        assert_eq!(tap_row(&mut u, last, None), ACT_TOGGLE);
        assert_eq!(cinder_get_usb_dac(), 0);
        // The shell's reconcile raises nothing and clears the format.
        cinder_set_usb_dac(1);
        cinder_set_usb_dac_format(48000, 16, 2);
        assert!(text_of(0).starts_with("48 kHz, 16 bit|"));
        cinder_set_usb_dac(0);
        assert!(text_of(0).starts_with("Ready|"));
    }

    #[test]
    fn low_latency_changes_only_while_off_and_drops_show() {
        let _turn = crate::settings::fresh();
        crate::bt::reset();
        reset();
        let mut u = ui();
        assert_eq!(rows().0.len(), 3, "no low latency row without llusbdac");
        cinder_set_usb_dac_low_latency(1, 0);
        assert_eq!(rows().0.len(), 4);
        assert_eq!(tap_row(&mut u, 2, None), ACT_NONE);
        assert_eq!(cinder_get_usb_dac_low_latency(), 1);
        cinder_set_usb_dac(1);
        assert_eq!(tap_row(&mut u, 2, None), ACT_NONE);
        assert_eq!(cinder_get_usb_dac_low_latency(), 1, "refused while on");
        assert!(u.toast.on.is_some());
        unsafe {
            cinder_set_usb_dac_ll_stats(c"state=streaming rate=48000 overrun=1 underrun=2".as_ptr())
        };
        assert!(text_of(0).ends_with("3 drops"));
    }

    #[test]
    fn low_latency_uses_the_module_stream_until_stop() {
        let _turn = crate::settings::fresh();
        reset();
        let mut u = ui();
        u.screen = Screen::NowPlaying;
        crate::viz::set_on(true);
        cinder_set_usb_dac_low_latency(1, 1);
        cinder_set_usb_dac(1);
        u.set_live((cinder_ui::live::USB_DAC, true));
        unsafe {
            cinder_set_usb_dac_ll_stats(c"state=streaming rate=44100 bits=24".as_ptr());
        }
        cinder_set_usb_dac_format(0, 0, 0);
        assert!(text_of(0).starts_with("44.1 kHz, 24 bit|"));
        assert_eq!(format_now(), "44.1 kHz, 24 bit");
        assert!(!u.viz_shown());
        assert!(!u.tap_cover(240, 240));
        unsafe {
            cinder_set_usb_dac_ll_stats(c"state=idle rate=44100 bits=24".as_ptr());
        }
        assert!(format_now().is_empty());
        cinder_set_usb_dac(0);
        u.set_live((0, false));
        assert!(u.viz_shown());
        cinder_set_usb_dac_low_latency(1, 0);
        choose(usbdac::Do::LowLatency, None);
        cinder_set_usb_dac(1);
        cinder_set_usb_dac_format(48000, 16, 2);
        assert_eq!(format_now(), "48 kHz, 16 bit");
        assert!(!text_of(0).contains("drops"));
        reset();
    }

    #[test]
    fn bluetooth_opens_its_page_when_nothing_is_connected() {
        let _turn = crate::settings::fresh();
        crate::bt::reset();
        reset();
        let mut u = ui();
        assert_eq!(tap_row(&mut u, 1, Some(0)), ACT_NONE);
        assert_eq!(u.screen, Screen::UsbDac);
        tap_row(&mut u, 1, Some(1));
        assert_eq!(u.screen, Screen::Bt(crate::bt::Page::Main));
    }

    /// While the computer (or a phone) has the transport, Now Playing keeps the title, the toolbar
    /// and one button, which ends it. The player's own Play key does not.
    #[test]
    fn now_playing_shows_only_what_works_and_stop_ends_it() {
        use cinder_ui::live::{RECEIVER, USB_DAC};
        let _turn = crate::settings::fresh();
        crate::bt::reset();
        reset();
        let mut u = ui();
        u.screen = Screen::NowPlaying;
        let shows = |u: &Ui, h| np5::layout(u.np(), false, 4).at(h).is_some();
        let dead = [Hit::Shuffle, Hit::Prev, Hit::Next, Hit::Repeat, Hit::Like];
        assert!(dead.iter().all(|h| shows(&u, *h)));

        cinder_set_usb_dac(1);
        u.set_live((USB_DAC, true));
        assert!(!dead.iter().any(|h| shows(&u, *h)));
        assert!(shows(&u, Hit::Info) && shows(&u, Hit::Toolbar(0)));
        assert_eq!(u.input(BTN_PLAY), ACT_NONE);
        assert_eq!(cinder_get_usb_dac(), 1, "a key in a pocket ends nothing");
        let (x, y) = np5::layout(u.np(), false, 4)
            .at(Hit::PlayPause)
            .unwrap()
            .centre();
        assert_eq!((x - 240).abs(), 0, "alone, it is in the middle");
        assert_eq!(u.tap(x, y), ACT_TOGGLE);
        assert_eq!(cinder_get_usb_dac(), 0);
        assert!(dead.iter().all(|h| shows(&u, *h)), "the song's own again");

        crate::bt::cinder_set_bt_on(1);
        crate::receiver::choose(crate::receiver::Do::Switch, 0, 0);
        assert!(crate::receiver::on());
        u.set_live((RECEIVER, true));
        assert!(!dead.iter().any(|h| shows(&u, *h)));
        assert_eq!(u.tap(x, y), crate::receiver::ACT_CHANGED);
        assert!(!crate::receiver::on());
        crate::bt::reset();
    }
}
