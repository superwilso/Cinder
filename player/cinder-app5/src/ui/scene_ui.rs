//! A theme's own parts on Now Playing (`cinder_ui::scene`): what a finger does to them, what they
//! are told each frame, and the clock the moving ones go by.

use super::*;
use cinder_ui::scene::{self, Control, Do};
use cinder_ui::scene::{BALANCE, SEEK};
use std::sync::atomic::Ordering;

/// Moving parts are drawn 18 times a second at most.
const FRAME_US: i64 = 1_000_000 / 18;

#[derive(Default)]
pub(super) struct SceneUi {
    /// How long the song has played with the parts on the glass, µs.
    pub(super) clock_us: i64,
    /// When the clock was last run; None while it stands.
    at_us: Option<i64>,
    /// When the last moving frame was due.
    pub(super) due_us: i64,
    /// The moving parts want a frame.
    pub(super) due: bool,
    /// So does the visualiser, in the place the theme gives it.
    pub(super) viz_due: bool,
    /// The control under the finger: drawn pressed, and a drag on the list is its own.
    pub(super) press: Option<Control>,
    /// `do time`: the time left stands where the time played does.
    pub(super) time_left: bool,
    /// The list's scroll, px, and the queue place it was made at: the next song opens it afresh.
    scroll: Option<(usize, i32)>,
    /// How much of a sideways drag the turned list has already scrolled by.
    swiped: i32,
    /// The slider in the finger's hand.
    pub(super) slider: Option<usize>,
}

impl Ui {
    /// The theme's parts here, and the point in their page's pixels.
    fn scene_at(&self, x: i32, y: i32) -> (&'static scene::Scene, i32, i32) {
        let (sc, turned) = scene::here(self.np());
        let (x, y) = scene::to_page(turned, x, y);
        (sc, x, y)
    }

    /// The theme's control a finger at panel (`x`, `y`) means: one it is on, or, on none of the
    /// page's own parts either, the nearest within the slop.
    pub(super) fn scene_on(&self, x: i32, y: i32) -> Option<Control> {
        if self.screen != Screen::NowPlaying || self.locked || self.sheet.is_some() {
            return None;
        }
        if lib5::top_bar() && !scene::bar_hidden() && y < STATUS_H {
            return None;
        }
        let v = self.np();
        let (sc, px, py) = self.scene_at(x, y);
        if let Some(c) = scene::control_at(sc, px, py) {
            return Some(c);
        }
        let lyrics = LYRICS_CHIP && self.snap.lyrics.is_some();
        let own = np5::layout(v, lyrics, self.tools.len());
        if own.hit(x, y).is_some()
            || (self.snap.total_ms > 0 && own.grabs(x, y))
            || np5::viz::cover_hit(v, crate::viz::on(), x, y)
        {
            return None;
        }
        scene::control_near(sc, px, py, scene::slop(v))
    }

    /// A tap on one of the theme's controls.
    pub(super) fn scene_tap(&mut self, c: Control, x: i32, y: i32) -> i32 {
        let (sc, _, py) = self.scene_at(x, y);
        match c {
            Control::Button(i) => match &sc.buttons[i] {
                Some(b) => self.np_do(b.act),
                None => ACT_NONE,
            },
            Control::Viz => self.np_do(Do::Visualiser),
            Control::List => sc.list.map_or(ACT_NONE, |l| self.tap_list(&l, py)),
            // A slider is set where the finger goes down (`scene_grab`).
            Control::Slider(_) => ACT_NONE,
        }
    }

    /// The list's scroll, px: the playing row at the top until a drag, never past the last.
    fn list_scroll(&self, l: &scene::List, count: usize, idx: usize) -> i32 {
        let at = match self.scene.scroll {
            Some((i, px)) if i == idx => px,
            _ => idx as i32 * l.row,
        };
        at.clamp(0, (count as i32 * l.row - l.rect.3).max(0))
    }

    /// Scroll the list `dy` px (down is to later songs).
    pub(super) fn drag_list(&mut self, dy: i32) {
        let Some(l) = scene::here(self.np()).0.list else {
            return;
        };
        let (count, idx) = {
            let q = self.q();
            (q.list.len(), q.idx)
        };
        let at = self.list_scroll(&l, count, idx);
        self.scene.scroll = Some((idx, at + dy));
        let kept = self.list_scroll(&l, count, idx);
        self.scene.scroll = Some((idx, kept));
        self.dirty |= kept != at;
    }

    /// A tap at page row `y` of the list: that song plays, as on Up Next.
    fn tap_list(&mut self, l: &scene::List, y: i32) -> i32 {
        let files = self.snap.files.clone();
        let (count, idx) = {
            let q = self.q();
            (q.list.len(), q.idx)
        };
        let at = self.list_scroll(l, count, idx);
        let k = scene::list_row(l, (at / l.row) as usize, at % l.row, y);
        if k != idx && self.q().jump(k, &files) {
            return ACT_PLAY_INDEX;
        }
        ACT_NONE
    }

    /// Tell the theme's parts what the next frame shows. Nothing without any.
    pub(super) fn scene_live(&self, s: &Snapshot, q: &Queue, v: np5::Shown) {
        let sc = scene::here(v).0;
        if sc.is_empty() {
            return;
        }
        let list = sc.list.map_or_else(Default::default, |l| {
            let at = self.list_scroll(&l, q.list.len(), q.idx);
            let first = (at / l.row) as usize;
            let rows = (q.list.iter().enumerate().skip(first))
                .take((l.rect.3 / l.row) as usize + 2)
                .map(|(i, id)| match s.row(*id) {
                    Some(r) => (
                        format!("{}. {} - {}", i + 1, r.artist, r.title),
                        r.dur.clone(),
                    ),
                    None => (format!("{}.", i + 1), String::new()),
                })
                .collect();
            scene::Rows {
                first,
                shift: at % l.row,
                playing: q.idx,
                rows,
            }
        });
        let volume = match crate::speakers::level() {
            Some(v) => v as f32 / 100.0,
            None => crate::volume::shown() as f32 / cinder_ui::overlay::VOL_MAX as f32,
        };
        scene::set_live(scene::Live {
            clock_ms: (self.scene.clock_us / 1000) as u64,
            press: self.scene.press,
            time_left: self.scene.time_left,
            volume,
            balance: crate::settings::cinder_get_balance() as f32 / 100.0,
            sleep_on: Sleep::get() != Sleep::Off,
            list,
        });
    }

    /// A sideways drag `dx` px from where it began. It is no tap any more, so a button lets go. On
    /// a turned page it runs down the list: true when the list takes it and scrolls.
    pub(super) fn scene_swiped(&mut self, dx: i32) -> bool {
        let list = self.scene.press == Some(Control::List);
        // The shell's own tap slop.
        if !list && dx.abs() >= 26 {
            self.dirty |= self.scene.press.take().is_some();
        }
        if !(list && scene::here(self.np()).1) {
            return false;
        }
        // Each call carries the whole travel, so scroll by what is new of it.
        self.drag_list(dx - self.scene.swiped);
        self.scene.swiped = dx;
        true
    }

    /// Once a frame: run the motion clock, and say whether the moving parts are due a frame. The
    /// clock runs only while the song plays on a Now Playing that shows.
    pub(super) fn scene_tick(&mut self, now: i64) -> bool {
        let here = self.screen == Screen::NowPlaying && !self.locked && self.sheet.is_none();
        if !here {
            self.dirty |= self.scene.press.take().is_some();
        }
        if !(here && self.snap.playing && scene::here(self.np()).0.animated()) {
            self.scene.at_us = None;
            return false;
        }
        if let Some(at) = self.scene.at_us.replace(now) {
            self.scene.clock_us += (now - at).clamp(0, 200_000);
        }
        match viz_ui::frame_due(now - self.scene.due_us, FRAME_US) {
            Some(late) => {
                self.scene.due_us = now - late;
                true
            }
            None => false,
        }
    }

    /// The rows of the next frame, when only moving parts want one: the reels', or else the
    /// visualiser's. One a frame: they may be far apart, and all between would be drawn as well.
    pub fn take_due(&mut self) -> Option<(i32, i32)> {
        let (sc, turned) = scene::here(self.np());
        if std::mem::take(&mut self.scene.due) {
            return sc.moving_rows(turned);
        }
        std::mem::take(&mut self.scene.viz_due)
            .then(|| sc.viz_rows(turned))
            .flatten()
    }

    /// A whole draw shows them all.
    pub fn drop_due(&mut self) {
        (self.scene.due, self.scene.viz_due) = (false, false);
    }

    /// A finger down at (`x`, `y`): what it is on is drawn pressed. True: a slider takes the whole
    /// contact, as the seek bar does.
    pub(super) fn scene_grab(&mut self, x: i32, y: i32) -> Option<bool> {
        let on = self.scene_on(x, y);
        self.dirty |= self.scene.press != on;
        self.scene.press = on;
        self.scene.swiped = 0;
        let c = on?;
        let Control::Slider(i) = c else {
            return Some(false);
        };
        // The outermost strip is the shell's Back swipe's.
        if x < 16 {
            return Some(false);
        }
        self.scene.slider = Some(i);
        self.scene_slide(x, y);
        Some(true)
    }

    /// The finger on the slider it holds. Seeking waits for the lift (`scrub_end`), as the rail
    /// does; volume and balance follow the finger.
    pub(super) fn scene_slide(&mut self, x: i32, y: i32) {
        // Hold went on under the finger.
        if self.locked {
            return;
        }
        let (sc, px, _) = self.scene_at(x, y);
        let Some(sl) = self.scene.slider.and_then(|i| sc.sliders[i].as_ref()) else {
            return;
        };
        let at = scene::slide_value(sl, px);
        self.dirty = true;
        match sl.does {
            SEEK => self.scrub = (self.snap.total_ms > 0).then_some(at),
            BALANCE => {
                let k = (at * 100.0).round() as i32;
                let (saves, act) = crate::sound::choose(crate::sound::Do::Balance, k);
                crate::settings::Save::gather(&mut self.slide.saves, saves);
                self.slide.act = act;
                sound_ui::SLID.store(act, Ordering::SeqCst);
            }
            _ => self.slide_volume(at),
        }
    }

    /// The volume to `at` of its whole, by the way the buttons move it.
    fn slide_volume(&mut self, at: f32) {
        if crate::speakers::on() {
            crate::speakers::drag_volume((at * 100.0).round() as i32);
            return;
        }
        if crate::volume::held() {
            self.say(cinder_ui::i18n::text("Line out: the volume is fixed"));
            return;
        }
        let to = (at * cinder_ui::overlay::VOL_MAX as f32).round() as u8;
        let now = crate::volume::shown();
        if to == now {
            return;
        }
        let act = if to > now { ACT_VOLUP } else { ACT_VOLDOWN };
        // Bluetooth moves a step at a time, so one a move; the headphones' report corrects the bar.
        let bt = crate::volume::on_bt();
        let moved = match bt {
            true => crate::volume::step(to > now),
            false => crate::volume::set_jack(to),
        };
        if moved {
            sound_ui::SLID.store(act, Ordering::SeqCst);
            // Once more on the lift for the jack, whose level is absolute.
            self.slide.act = if bt { ACT_NONE } else { act };
        }
    }
}
