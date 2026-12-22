//! USB storage's screen and the question a plugged-in computer raises.

use super::*;
use crate::usb;
use cinder_ui::set5::{self, SetHit};

impl Ui {
    /// The screen while the computer has the drives (the shell hands them over itself).
    pub fn show_usb_storage(&mut self) {
        usb::hold(true);
        self.sheet = None;
        if self.screen != Screen::Usb {
            self.go(Screen::Usb);
        }
        self.dirty = true;
    }

    /// Storage entered by hand or from the question: the screen, then the shell's act. One path.
    pub(super) fn enter_usb_storage(&mut self) -> i32 {
        self.show_usb_storage();
        usb::ACT_ENTER
    }

    /// A computer was plugged in under Ask. Not over the storage screen, a pairing question or
    /// Hold (the player is in a pocket: the Storage page still has the button).
    pub fn ask_usb_storage(&mut self) {
        if self.screen != Screen::Usb && self.sheet != Some(Sheet::BtPrompt) && !self.locked {
            self.sheet = Some(Sheet::UsbAsk);
            self.dirty = true;
        }
    }

    pub(super) fn tap_usb_ask(&mut self, x: i32, y: i32) -> i32 {
        let rows = usb::ask_rows();
        let l = set5::lay_tight(&self.fonts, &self.theme, self.size, &rows);
        match sheet5::rows_hit(&rows, &l, x, y) {
            Some(Some(SetHit::Row(0))) => self.enter_usb_storage(),
            Some(Some(SetHit::Row(_))) | None => {
                self.sheet = None;
                ACT_NONE
            }
            _ => ACT_NONE,
        }
    }

    /// Modal: Disconnect and Back leave, as v0.4's TURN OFF does.
    pub(super) fn tap_usb(&mut self, x: i32, y: i32) -> i32 {
        let rows = usb::rows();
        let l = set5::lay(&self.fonts, &self.theme, self.size, &rows);
        match set5::hit(self.size, &rows, &l, 0, x, y) {
            Some(SetHit::Back | SetHit::Row(1)) => self.leave_usb_storage(),
            _ => ACT_NONE,
        }
    }

    pub(super) fn leave_usb_storage(&mut self) -> i32 {
        usb::hold(false);
        self.back();
        // The shell draws this frame, then takes the drives back: 1.8 s with nothing moving (12-22).
        self.say(cinder_ui::i18n::text("Getting your music ready…"));
        usb::ACT_EXIT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::{self, Group};

    fn ui() -> Ui {
        let mut u = Ui::new(None, Default::default());
        u.size = cinder_ui::np5::Size::Big;
        u.prefs_rev = None;
        u
    }

    /// A point where `want` is hit on the page `rows` (the first one found).
    fn find(u: &Ui, rows: &[set5::Row], want: SetHit) -> (i32, i32) {
        let l = set5::lay(&u.fonts, &u.theme, u.size, rows);
        (44..710)
            .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
            .find(|&(x, y)| set5::hit(u.size, rows, &l, 0, x, y) == Some(want))
            .unwrap_or_else(|| panic!("{want:?} is nowhere"))
    }

    #[test]
    fn the_storage_page_has_the_button_and_the_pick() {
        let _turn = crate::settings::fresh();
        let s = crate::backend::Snapshot::default();
        let (rows, acts) = prefs::rows(Group::Storage, &s, None);
        let n = rows.len();
        assert_eq!(rows[n - 2].label, "Use as USB storage");
        assert_eq!(acts[n - 2], prefs::What::Do(usb::ACT_ENTER, false));
        assert_eq!(rows[n - 1].label, "When a cable is in");
        assert!(matches!(&rows[n - 1].kind, cinder_ui::set5::Kind::Pick(w, 0) if w.len() == 3));
        // Choosing saves the key, and the shell's answer follows it.
        for (k, key, mode) in [(1, "storage", 0), (2, "charge", 2), (0, "ask", 1)] {
            prefs::choose(acts[n - 1], k, &s);
            assert_eq!(crate::settings::get("v5_usb_cable").as_deref(), Some(key));
            assert_eq!(usb::cinder_usb_cable_mode(), mode);
        }
    }

    #[test]
    fn the_storage_button_enters_by_the_same_act_as_the_sheet() {
        let _turn = crate::settings::fresh();
        let mut u = ui();
        u.go(Screen::Settings(Group::Storage));
        let (rows, _) = u.set_rows(Group::Storage);
        let (x, y) = find(&u, &rows, SetHit::Row(rows.len() - 2));
        assert_eq!(u.tap(x, y), usb::ACT_ENTER);
        assert_eq!(u.screen, Screen::Usb);
        assert!(cinder_core::remote::usb_held(), "phone uploads are refused");
        // Disconnect leaves as Back does: v0.4's act, and back on the Storage page.
        let (x, y) = find(&u, &usb::rows(), SetHit::Row(1));
        assert_eq!(u.tap(x, y), usb::ACT_EXIT);
        assert!(!cinder_core::remote::usb_held(), "and allowed again");
        assert_eq!(u.screen, Screen::Settings(Group::Storage));
        u.show_usb_storage();
        assert_eq!(u.input(BTN_BACK), usb::ACT_EXIT);
        assert_eq!(u.screen, Screen::Settings(Group::Storage));
    }

    #[test]
    fn nothing_opens_over_the_storage_screen() {
        let _turn = crate::settings::fresh();
        let mut u = ui();
        u.show_usb_storage();
        assert!(!u.pull_begin(0), "no pull-down panel");
        assert!(!u.open_shelf(), "no Shelf");
        assert_eq!(u.sheet, None);
        assert_eq!(u.screen, Screen::Usb);
    }

    #[test]
    fn the_ask_sheet_enters_or_closes() {
        let _turn = crate::settings::fresh();
        let mut u = ui();
        u.ask_usb_storage();
        assert_eq!(u.sheet, Some(Sheet::UsbAsk));
        let rows = usb::ask_rows();
        let l = set5::lay_tight(&u.fonts, &u.theme, u.size, &rows);
        let at = |want: Option<Option<SetHit>>| {
            (0..800)
                .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
                .find(|&(x, y)| sheet5::rows_hit(&rows, &l, x, y) == want)
                .unwrap()
        };
        let (x, y) = at(Some(Some(SetHit::Row(1))));
        assert_eq!(u.tap(x, y), ACT_NONE);
        assert_eq!((u.sheet, u.screen.clone()), (None, Screen::NowPlaying));
        u.ask_usb_storage();
        let (x, y) = at(None);
        assert_eq!(u.tap(x, y), ACT_NONE, "Close");
        assert_eq!(u.sheet, None);
        u.ask_usb_storage();
        let (x, y) = at(Some(Some(SetHit::Row(0))));
        assert_eq!(u.tap(x, y), usb::ACT_ENTER);
        assert_eq!((u.sheet, u.screen.clone()), (None, Screen::Usb));
        // Over the storage screen it does not ask again.
        u.ask_usb_storage();
        assert_eq!(u.sheet, None);
    }

    #[test]
    fn show_usb_storage_raises_the_screen_once() {
        let _turn = crate::settings::fresh();
        let mut u = ui();
        u.show_usb_storage();
        u.show_usb_storage();
        assert_eq!(u.screen, Screen::Usb);
        assert_eq!(u.input(BTN_BACK), usb::ACT_EXIT);
        assert_eq!(u.screen, Screen::NowPlaying);
        assert!(
            u.toast.is_some(),
            "the wait after Disconnect says what it is"
        );
    }
}
