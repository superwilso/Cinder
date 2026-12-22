//! Settings ▸ Controls ▸ a toolbar tile's sheet (what the button does), and a held − or + on the
//! Clock page, which steps on until the finger lifts: twenty minutes are not twenty taps.

use super::*;
use crate::prefs::{self, Group, What};
use cinder_ui::set5::SetHit;

/// A held − or + steps this often.
const STEP_EVERY: Duration = Duration::from_millis(90);
/// It stops by itself after this: twice round the minutes. A lift can go missing (the screen went
/// off under the finger).
const HELD_MOST: Duration = Duration::from_secs(11);

/// The − or + under a finger that stays down.
#[derive(Clone, Copy)]
pub struct Held {
    which: crate::clock::Which,
    k: usize,
    since: Instant,
    last: Instant,
}

impl Ui {
    /// A still hold at (x, y): true when it is on a − or + of the Clock page.
    pub(super) fn step_hold(&mut self, x: i32, y: i32) -> bool {
        if (&self.screen, self.sheet) != (&Screen::Settings(Group::Clock), None) || self.locked {
            return false;
        }
        let Some(SetHit::Opt(i, k)) = self.set_hit(Group::Clock, x, y) else {
            return false;
        };
        let What::Time(which) = self.set_rows(Group::Clock).1[i] else {
            return false;
        };
        let now = Instant::now();
        crate::clock::step(which, k);
        self.stepping = Some(Held {
            which,
            k,
            since: now,
            last: now,
        });
        self.dirty = true;
        true
    }

    /// Once a frame: true when a held − or + took a step.
    pub(super) fn step_tick(&mut self) -> bool {
        let Some(h) = self.stepping.as_mut() else {
            return false;
        };
        if h.last.elapsed() < STEP_EVERY {
            return false;
        }
        h.last = Instant::now();
        let (which, k, over) = (h.which, h.k, h.since.elapsed() > HELD_MOST);
        crate::clock::step(which, k);
        if over {
            self.step_end();
        }
        true
    }

    /// The finger lifted: the alarm's time goes to its file.
    pub(super) fn step_end(&mut self) {
        if let Some(h) = self.stepping.take() {
            self.cmds.extend(crate::clock::keep(h.which).map(Cmd::Save));
            self.dirty = true;
        }
    }

    /// What toolbar button `i` can do: each with its icon, the one in use marked, and where a pick
    /// swaps two buttons, with which.
    pub(super) fn draw_tool(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, i: usize) {
        let Some((all, sel)) = prefs::slot(i) else {
            return;
        };
        let bar = prefs::tools();
        let subs: Vec<String> = all
            .iter()
            .map(|t| match bar.iter().position(|b| b == t) {
                Some(j) if j != i => cinder_ui::ui_format!("Swaps with button {n}", n = j + 1),
                _ => String::new(),
            })
            .collect();
        let rows: Vec<_> = (all.iter().zip(&subs).enumerate())
            .map(|(k, (t, sub))| {
                let row = cinder_ui::kit::Row::new(t.label()).sub(sub);
                row.icon(Some(t.sign())).sel(k == sel)
            })
            .collect();
        let title = cinder_ui::ui_format!("Button {n}", n = i + 1);
        sheet5::song_actions(c, t, f, size, "", &title, &rows);
    }

    pub(super) fn tap_tool(&mut self, i: usize, y: i32) {
        let all = prefs::slot(i).map_or(vec![], |s| s.0);
        match sheet5::song_actions_hit(self.size, all.len(), y) {
            SheetHit::Panel => return,
            SheetHit::Item(k) => self.cmds.extend(prefs::set_tool(i, all[k]).map(Cmd::Save)),
            SheetHit::Close => {}
        }
        self.sheet = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings;

    fn ui(g: Group) -> Ui {
        let mut u = Ui::new(None, Default::default());
        u.size = Size::Big;
        u.prefs_rev = None;
        u.screen = Screen::Settings(g);
        u
    }

    /// Where the page answers `Opt(_, k)` of the first row `what` is on.
    fn at(u: &Ui, g: Group, what: What, k: usize) -> (i32, i32) {
        let i = u.set_rows(g).1.iter().position(|w| *w == what).unwrap();
        (60..800)
            .step_by(4)
            .flat_map(|y| (0..480).step_by(4).map(move |x| (x, y)))
            .find(|&(x, y)| u.set_hit(g, x, y) == Some(SetHit::Opt(i, k)))
            .unwrap()
    }

    #[test]
    fn a_tile_opens_its_choices_and_a_pick_swaps_and_closes() {
        let _turn = settings::fresh();
        let mut u = ui(Group::Controls);
        let (x, y) = at(&u, Group::Controls, What::Slots, 1);
        u.tap(x, y);
        assert_eq!(u.sheet, Some(Sheet::Tool(1)));
        let all = prefs::slot(1).unwrap().0;
        let want = all.iter().position(|t| *t == prefs::tools()[0]).unwrap();
        let y = (0..736)
            .find(|&y| sheet5::song_actions_hit(u.size, all.len(), y) == SheetHit::Item(want))
            .unwrap();
        u.tap(240, y + 8);
        assert_eq!(u.sheet, None);
        assert_eq!(prefs::tools()[..2], [Tool::UpNext, Tool::Library]);
    }

    #[test]
    fn a_held_plus_steps_until_the_finger_lifts() {
        let _turn = settings::fresh();
        let mut u = ui(Group::Clock);
        let _ = settings::set("alarm_at", "07:00");
        let alarm = What::Time(crate::clock::Which::Alarm);
        let (x, y) = at(&u, Group::Clock, alarm, 3);
        assert!(u.reorder_begin(x, y, true));
        assert_eq!(settings::get("alarm_at").as_deref(), Some("07:05"));
        assert!(!u.step_tick(), "not every frame");
        u.stepping.as_mut().unwrap().last -= STEP_EVERY;
        assert!(u.step_tick());
        assert_eq!(settings::get("alarm_at").as_deref(), Some("07:10"));
        u.reorder_release();
        assert!(u.stepping.is_none() && !u.step_tick());
        // A lift that never came: it ends by itself.
        assert!(u.reorder_begin(x, y, true));
        let h = u.stepping.as_mut().unwrap();
        (h.last, h.since) = (h.last - STEP_EVERY, h.since - HELD_MOST);
        u.step_tick();
        assert!(u.stepping.is_none());
        // Elsewhere on the page nothing is held.
        assert!(!u.reorder_begin(240, 780, true));
    }
}
