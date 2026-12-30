//! The visualiser on Now Playing: a tap on the cover swaps cover and visualiser, a swipe on it
//! changes the style, a hold opens the chooser, and the chooser's taps. What it draws from and the
//! settings are `viz.rs`; the drawing is `cinder-ui`'s.

use super::*;
use crate::viz;
use cinder_ui::np5::viz as at;
use cinder_ui::sheet5::viz as chooser;

/// How long the style's name stays at the box's foot, and how long it takes to come in.
const LABEL: Duration = Duration::from_millis(1500);
const FADE_MS: u128 = 150;
/// The chooser's tiles move at about this many frames a second.
const TILES_MS: u128 = 66;

/// The screen's loop comes round about this often, so a frame due within half of it is due now.
const LOOP_US: i64 = 16_000;

/// Is a frame due, `since` µs after the last one was, at one every `every` µs? Then how far past its
/// time it is: the next is counted from when this one was due, not from when it was drawn, or 30 a
/// second on a 16 ms loop would come out as 20-odd. More than a frame late, the count starts afresh.
pub(super) fn frame_due(since: i64, every: i64) -> Option<i64> {
    let late = since - every;
    (late >= -LOOP_US / 2).then_some(if late < every { late } else { 0 })
}

/// The chooser's tiles move with this.
pub(super) fn seed() -> f32 {
    // A recorded picture cannot move with the clock (`ui/scene_tests.rs`).
    #[cfg(test)]
    if super::scene_tests::STILL.load(std::sync::atomic::Ordering::SeqCst) {
        return 0.0;
    }
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs_f32() * 2.0
}

pub(super) struct VizUi {
    /// The style's name is showing since then (it changed).
    pub(super) label: Option<Instant>,
    /// When the visualiser last drew.
    pub(super) at: Instant,
    /// When the visualiser's last frame was due, on `ear_clock::now_us`.
    pub(super) due_us: i64,
}

impl Default for VizUi {
    fn default() -> Self {
        VizUi {
            label: None,
            at: Instant::now(),
            due_us: 0,
        }
    }
}

impl Ui {
    pub(super) fn viz_available(&self) -> bool {
        use cinder_ui::live::{AIRPLAY, USB_DAC};
        match self.live.0 {
            AIRPLAY => false,
            USB_DAC => !crate::usbdac::low_latency_active(),
            _ => true,
        }
    }

    /// Is the visualiser on the glass? Now Playing, not locked, switched on, and no sheet over it
    /// but the chooser's own.
    pub(super) fn viz_shown(&self) -> bool {
        self.screen == Screen::NowPlaying
            && self.viz_available()
            && !self.locked
            && matches!(self.sheet, None | Some(Sheet::Viz))
            && viz::on()
    }

    /// Once a frame: age the spectrum, tell the shell whether the analyzer is wanted, and feed our
    /// own FFT at the chosen rate. True when the picture changed and wants drawing. Costs a lock
    /// and a comparison while the visualiser is off.
    pub(super) fn viz_tick(&mut self, dt_ms: u32) -> bool {
        let decayed = viz::decay(dt_ms);
        let shown = self.viz_shown();
        // A live source's sound is not in the player's own buffer: the bars rest.
        let playing = shown && self.snap.playing && self.live.0 == 0;
        viz::set_wanted(playing);
        viz::smooth(playing);
        if viz::on() && self.live.0 == 0 {
            viz::keep();
        }
        if self.sheet == Some(Sheet::Viz) {
            // The tiles are drawn moving.
            if self.viz.at.elapsed().as_millis() >= TILES_MS {
                self.viz.at = Instant::now();
                return true;
            }
        }
        if !shown {
            return false;
        }
        let mut moved = decayed || viz::bands_arrived();
        if self.viz.label.is_some_and(|t| t.elapsed() > LABEL) {
            self.viz.label = None;
            moved = true;
        }
        if playing || self.viz.label.is_some() {
            let every = 1_000_000 / viz::hz().max(1) as i64;
            // Signed: a frame drawn a little early leaves `due_us` ahead of the clock.
            let now = cinder_core::ear_clock::now_us();
            if let Some(late) = frame_due(now - self.viz.due_us, every) {
                self.viz.due_us = now - late;
                moved |= viz::from_tap() || self.viz.label.is_some();
            }
        }
        moved
    }

    /// A tap that is the cover's: show the visualiser in its place, or the cover again.
    pub(super) fn tap_cover(&mut self, x: i32, y: i32) -> bool {
        if !self.viz_available()
            || self.screen != Screen::NowPlaying
            || !at::cover_hit(self.np(), viz::on(), x, y)
        {
            return false;
        }
        self.cmds.extend(viz::set_on(!viz::on()).map(Cmd::Save));
        true
    }

    /// Choose style `k`, and say which it is.
    pub(super) fn set_viz_kind(&mut self, k: u8) {
        self.cmds.extend(viz::set_kind(k).map(Cmd::Save));
        self.viz.label = Some(Instant::now());
        self.dirty = true;
    }

    /// A swipe on the visualiser: the next style (leftward) or the one before, round the 13. False
    /// when it is not on it, so the swipe skips the song as ever.
    pub(super) fn viz_swipe(&mut self, dir: i32, x: i32, y: i32) -> bool {
        if !self.viz_shown() || !at::viz_hit(self.np(), x, y) {
            return false;
        }
        let n = cinder_ui::viz::COUNT;
        let k = viz::kind();
        self.set_viz_kind(if dir < 0 {
            (k + 1) % n
        } else {
            (k + n - 1) % n
        });
        true
    }

    /// A hold on the visualiser opens the chooser; not one on a theme's control lying over it.
    pub(super) fn viz_hold(&mut self, x: i32, y: i32) -> bool {
        use cinder_ui::scene::Control;
        let theirs = !matches!(self.scene_on(x, y), None | Some(Control::Viz));
        let opens = !theirs && self.viz_shown() && at::viz_hit(self.np(), x, y);
        if opens {
            self.open_viz_sheet();
            self.dirty = true;
        }
        opens
    }

    pub(super) fn open_viz_sheet(&mut self) {
        (self.sheet, self.pick_scroll) = (Some(Sheet::Viz), 0);
    }

    pub(super) fn tap_viz_sheet(&mut self, x: i32, y: i32) {
        match chooser::hit(self.pick_scroll, x, y) {
            SheetHit::Item(0) => self.cmds.extend(viz::set_on(false).map(Cmd::Save)),
            SheetHit::Item(i) if i < chooser::OVER => {
                self.cmds.extend(viz::set_on(true).map(Cmd::Save));
                self.set_viz_kind(i as u8 - 1);
            }
            SheetHit::Item(chooser::OVER) => {
                let (flipped, _) = crate::prefs::flip("v5_viz_over", false, 0);
                self.cmds.extend(flipped.into_iter().map(Cmd::Save));
            }
            SheetHit::Item(_) => {
                // Back from the page opens this again (`go` keeps the sheet it was opened from).
                self.go(Screen::Settings(Group::Viz));
                self.sheet = None;
            }
            SheetHit::Close => self.sheet = None,
            SheetHit::Panel => {}
        }
    }

    /// The style's name over the box's foot: how far in it is, 0..=255, while it shows.
    pub(super) fn viz_label_fade(&self) -> Option<u8> {
        let ms = self.viz.label?.elapsed().as_millis();
        (ms <= LABEL.as_millis()).then(|| (ms * 255 / FADE_MS).min(255) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings;

    fn test_ui() -> Ui {
        let mut u = Ui::new(None, Default::default());
        u.size = Size::Big;
        u.prefs_rev = None;
        u
    }

    /// 20, 30 and 45 a second are what they say, on a loop that comes round every 16 ms or so.
    #[test]
    fn the_frame_rate_is_the_one_chosen() {
        for hz in [20, 30, 45] {
            for pass in [14_000, 16_000, 17_300] {
                let (mut last, mut frames) = (0, 0);
                for now in (0..10_000_000).step_by(pass) {
                    if let Some(late) = frame_due(now - last, 1_000_000 / hz) {
                        (last, frames) = (now - late, frames + 1);
                    }
                }
                let off = (frames - hz * 10).abs();
                assert!(off <= 2, "{hz} a second, a pass of {pass} µs: {frames}");
            }
        }
        assert_eq!(
            frame_due(900_000, 33_333),
            Some(0),
            "no burst after a stall"
        );
        assert_eq!(frame_due(10_000, 33_333), None);
    }

    /// The tile or row the chooser answers `want` at, as a listener would find it: scrolled to
    /// where it is in view.
    fn at(u: &mut Ui, want: usize) -> (i32, i32) {
        let find = |u: &Ui| {
            (0..800)
                .step_by(2)
                .flat_map(|y| (0..480).step_by(2).map(move |x| (x, y)))
                .find(|&(x, y)| chooser::hit(u.pick_scroll, x, y) == SheetHit::Item(want))
        };
        find(u)
            .or_else(|| {
                u.drag(2000);
                find(u)
            })
            .unwrap()
    }

    #[test]
    fn a_tap_on_the_cover_swaps_it_with_the_visualiser() {
        let _turn = settings::fresh();
        let mut u = test_ui();
        assert!(!viz::on());
        assert_eq!(u.tap(240, 200), ACT_NONE);
        assert!(viz::on(), "the cover became the visualiser");
        assert_eq!(settings::get("v5_viz_on").as_deref(), Some("1"));
        u.tap(240, 200);
        assert!(!viz::on(), "and back");
        assert_eq!(settings::get("v5_viz_on").as_deref(), Some("0"));
    }

    #[test]
    fn a_swipe_on_it_changes_the_style_and_wraps_at_13() {
        let _turn = settings::fresh();
        let mut u = test_ui();
        // Off: a swipe is a skip.
        assert_eq!(u.swipe(-1, 240, 200), ACT_NEXT);
        let _ = settings::set("v5_viz_on", "1");
        let _ = settings::set("viz_kind", "11");
        assert_eq!(u.swipe(-1, 240, 200), ACT_NONE);
        assert_eq!(viz::kind(), 12);
        assert!(u.viz_label_fade().is_some(), "its name shows");
        u.swipe(-1, 240, 200);
        assert_eq!(viz::kind(), 0, "past the last is the first");
        u.swipe(1, 240, 200);
        assert_eq!(viz::kind(), 12, "and back round");
        assert_eq!(settings::get("viz_kind").as_deref(), Some("12"));
        // Off the visualiser it still skips.
        assert_eq!(u.swipe(-1, 240, 700), ACT_NEXT);
        assert_eq!(u.swipe(1, 240, 700), ACT_PREV);
    }

    #[test]
    fn a_hold_opens_the_chooser_and_the_chooser_chooses() {
        let _turn = settings::fresh();
        let mut u = test_ui();
        assert_eq!(
            u.hold(240, 200),
            None,
            "nothing to choose while the cover shows"
        );
        let _ = settings::set("v5_viz_on", "1");
        assert_eq!(u.hold(240, 200), Some(ACT_NONE));
        assert_eq!(u.sheet, Some(Sheet::Viz));
        // Tile 6 is the fifth style, Segments (tile 0 is the cover).
        let (x, y) = at(&mut u, 6);
        u.tap(x, y);
        assert_eq!(
            (viz::on(), viz::kind()),
            (true, 5),
            "tile 6 is style 5, Dots, counting from 0"
        );
        assert_eq!(u.sheet, Some(Sheet::Viz), "it stays for Done");
        let (x, y) = at(&mut u, chooser::OVER);
        u.tap(x, y);
        assert!(viz::over());
        // "Cover" turns the visualiser off.
        u.drag(-2000);
        let (x, y) = at(&mut u, 0);
        u.tap(x, y);
        assert!(!viz::on());
        // Analyser opens its page; Back brings the chooser again.
        let (x, y) = at(&mut u, chooser::ANALYSER);
        u.tap(x, y);
        assert_eq!(
            (u.screen.clone(), u.sheet),
            (Screen::Settings(Group::Viz), None)
        );
        u.back();
        assert_eq!(
            (u.screen.clone(), u.sheet),
            (Screen::NowPlaying, Some(Sheet::Viz))
        );
        u.tap(240, 790);
        assert_eq!(u.sheet, None, "Done");
    }

    #[test]
    fn the_rows_save_v04s_keys() {
        let _turn = settings::fresh();
        let s = Snapshot::default();
        let (rows, acts) = crate::prefs::rows(Group::Viz, &s, None);
        assert_eq!(rows.len(), 8);
        let labels: Vec<_> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Choose a style",
                "Over the cover",
                "Peak markers",
                "Response",
                "Bands",
                "Level scale",
                "Range",
                "Frame rate"
            ]
        );
        // Each row's LAST option, and what v0.4 reads it as.
        for (i, (key, want)) in [
            (3, ("viz_response", "2")),
            (4, ("viz_bands", "4")),
            (5, ("viz_scale", "1")),
            (6, ("viz_range", "3")),
            (7, ("viz_rate", "2")),
        ] {
            let n = match &rows[i].kind {
                cinder_ui::set5::Kind::Pick(w, _) => w.len(),
                _ => panic!("row {i} picks"),
            };
            let _ = crate::prefs::choose(acts[i], n - 1, &s);
            assert_eq!(settings::get(key).as_deref(), Some(want), "{key}");
        }
        let _ = crate::prefs::choose(acts[2], 0, &s);
        assert!(settings::flag("viz_peaks", false));
        let _ = crate::prefs::choose(acts[1], 0, &s);
        assert!(viz::over());
    }
}
