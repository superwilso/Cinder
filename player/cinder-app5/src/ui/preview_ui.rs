//! Preview in the UI (`preview.rs` runs it): Places ▸ Preview asks how long a clip is and starts;
//! the song then plays on Now Playing as any other, with the queue's note card (the one Add to Up
//! Next uses) saying which clip it is: Keep plays the song in full as the queue, a tap on the
//! rest of the card stops the pass, and Play then goes back to the queue you had.

use super::*;
use crate::preview;
use cinder_ui::swipe5::{self, NOTE_H};
use cinder_ui::zappin::{LONG_MS, SHORT_MS};

/// The lengths the sheet offers, with their words.
const LENGTHS: [(u32, &str); 2] = [
    (SHORT_MS, "4 seconds a song"),
    (LONG_MS, "15 seconds a song"),
];
/// The card's foot sits this far above `bot` (`swipe5::note`).
const NOTE_GAP: i32 = 12;

impl Ui {
    pub(super) fn open_preview(&mut self) {
        self.sheet = Some(Sheet::Preview);
    }

    pub(super) fn draw_preview_sheet(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size) {
        let names: Vec<&str> = LENGTHS.iter().map(|l| cinder_ui::i18n::text(l.1)).collect();
        let sel = LENGTHS
            .iter()
            .position(|l| l.0 == preview::with(|e| e.preview_ms))
            .unwrap_or(0);
        let head = ("", cinder_ui::i18n::text("Choose a preview length"));
        sheet5::sort(c, t, f, size, head, &names, sel, false, None);
    }

    pub(super) fn preview_sheet_hit(size: Size, x: i32, y: i32) -> SheetHit {
        sheet5::sort_hit(size, LENGTHS.len(), false, x, y)
    }

    /// A length was chosen: the pass starts over Up Next and Now Playing shows it.
    pub(super) fn start_preview(&mut self, i: usize) -> i32 {
        self.sheet = None;
        self.go(Screen::NowPlaying);
        let act = preview::begin(LENGTHS[i].0, &self.q(), &self.snap);
        self.dirty = true;
        act
    }

    /// The card shows while a pass runs and nothing else is saying something at its place.
    fn preview_card(&self) -> bool {
        preview::with(|e| e.active()) && self.fx.note.is_none() && self.toast.on.is_none()
    }

    /// `free`: no note or toast is at the card's place (the canvas is borrowed, so the caller says).
    pub(super) fn draw_preview_card(c: &mut Canvas, t: &Theme, f: &FontSet, bot: i32, free: bool) {
        if !free || !preview::with(|e| e.active()) {
            return;
        }
        let (n, of) = preview::with(|e| (e.number(), e.progress.total));
        let title = cinder_ui::ui_format!("Preview {n} of {total}", n = n, total = of);
        let sub = cinder_ui::i18n::text("Tap to stop · Keep plays the song");
        swipe5::note(c, t, f, bot, (&title, sub), cinder_ui::i18n::text("Keep"));
    }

    /// A tap on the card: Keep, or the rest of it, which ends the pass.
    pub(super) fn preview_tap(&mut self, x: i32, y: i32) -> Option<i32> {
        if !self.preview_card() {
            return None;
        }
        let bot = self.toast_bot();
        if swipe5::note_hit(bot, x, y) {
            let act = preview::keep(&mut self.q(), &self.snap);
            self.dirty = true;
            return Some(act);
        }
        let band = bot - NOTE_GAP - NOTE_H..bot - NOTE_GAP;
        if band.contains(&y) {
            self.say(cinder_ui::i18n::text("Play goes back to your queue"));
            self.dirty = true;
            return Some(preview::end());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui() -> Ui {
        let mut u = Ui::new(None, Default::default());
        u.size = Size::Big;
        u.prefs_rev = None;
        u
    }

    fn places() -> Vec<Go> {
        places_list().iter().map(|p| p.2).collect()
    }

    #[test]
    fn the_places_row_shows_only_when_installed() {
        let _one = crate::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _turn = crate::settings::fresh();
        preview::set_on(false);
        assert!(!places().contains(&Go::Preview));
        preview::set_on(true);
        assert!(places().contains(&Go::Preview));
        preview::set_on(false);
        assert!(!places().contains(&Go::Preview));
    }

    #[test]
    fn a_length_starts_the_pass_and_the_card_keeps_or_stops_it() {
        let _one = crate::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _turn = crate::settings::fresh();
        preview::reset();
        let files = crate::backend::Files {
            path: (1..=3).map(|i| (i, format!("/m/{i}.flac"))).collect(),
            ..Default::default()
        };
        let mut u = ui();
        u.q().play(&[1, 2, 3], 0, &files);
        u.snap = Arc::new(Snapshot {
            files: Arc::new(files),
            ..Snapshot::default()
        });
        u.open_preview();
        assert_eq!(u.sheet, Some(Sheet::Preview));
        let item =
            |i| (0..800).find(|&y| Ui::preview_sheet_hit(Size::Big, 240, y) == SheetHit::Item(i));
        assert_eq!(u.tap(240, item(1).unwrap()), preview::ACT_START);
        assert_eq!((u.sheet, u.screen.clone()), (None, Screen::NowPlaying));
        assert_eq!(
            preview::with(|e| (e.preview_ms, e.active())),
            (15_000, true)
        );
        // Keep: the card's right edge.
        let bot = u.toast_bot();
        let mut again = || {
            let y = bot - NOTE_GAP - NOTE_H / 2;
            (y, u.tap(450, y))
        };
        let (y, act) = again();
        assert_eq!(act, preview::ACT_FULL, "Keep, at y={y}");
        assert!(
            bot <= np5::toolbar_top(u.np()) - 200,
            "the card is over the cover, clear of play and the skips"
        );
        // Stop: the card's body, on a new pass. Its words say how to get back.
        preview::reset();
        u.toast.on = None;
        u.q().play(&[1, 2, 3], 0, &u.snap.files.clone());
        let snap = u.snap.clone();
        preview::begin(4_000, &u.q(), &snap);
        assert_eq!(u.tap(100, bot - NOTE_GAP - NOTE_H / 2), preview::ACT_END);
        assert!(!preview::with(|e| e.active()) && preview::holding());
        assert!(u.toast.on.is_some());
        preview::reset();
    }
}
