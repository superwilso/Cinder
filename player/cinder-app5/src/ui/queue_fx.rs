//! Adding to Up Next, as the canvas shows it: the row follows the finger, a card says what went
//! where (with Undo), and the return bar counts what Up Next gained since it was opened.

use super::*;
use cinder_ui::swipe5::{self, Kind};

/// How long the card stays: long enough to reach Undo.
const NOTE_LIFE: Duration = Duration::from_millis(4000);

/// A row under the finger, or easing home after it.
struct Live {
    /// Where the finger started: the same contact keeps the same row.
    y: i32,
    band: (i32, i32),
    clip: (i32, i32),
    dx: i32,
    kind: Kind,
    home: bool,
    /// A Search result's songs, taken as the finger landed: the results can change under it.
    ids: Vec<i64>,
}

pub(super) struct Note {
    title: String,
    sub: String,
    at: Instant,
    /// This change can be taken back: Undo takes the queue's newest.
    undo: bool,
    /// The count before this change, which Undo puts back.
    badge: u32,
}

#[derive(Default)]
pub struct Fx {
    slide: Option<Live>,
    pub(super) note: Option<Note>,
    /// Songs added since Up Next was last opened.
    pub badge: u32,
}

impl Fx {
    /// The row's layer and the row on it, over what the screen drew.
    pub fn paint(&self, c: &mut Canvas, t: &Theme, f: &FontSet) {
        if let Some(s) = &self.slide {
            swipe5::paint(c, t, f, s.band, s.clip, s.dx, s.kind);
        }
    }

    /// The card, if there is one: true when drawn.
    pub fn draw_note(&self, c: &mut Canvas, t: &Theme, f: &FontSet, bot: i32) -> bool {
        let Some(n) = &self.note else { return false };
        let undo = cinder_ui::i18n::text("Undo");
        swipe5::note(c, t, f, bot, (&n.title, &n.sub), undo);
        true
    }
}

fn ordinal(k: usize) -> String {
    match (k % 10, k % 100) {
        (1, r) if r != 11 => cinder_ui::ui_format!("{n}st in Up Next", n = k),
        (2, r) if r != 12 => cinder_ui::ui_format!("{n}nd in Up Next", n = k),
        (3, r) if r != 13 => cinder_ui::ui_format!("{n}rd in Up Next", n = k),
        _ => cinder_ui::ui_format!("{n}th in Up Next", n = k),
    }
}

/// Where `n` added songs went: `k` is the place of the first in Up Next (1 = the next to play).
pub(super) fn where_text(next: bool, n: usize, k: usize) -> String {
    let count = lib5::n_songs(n);
    match (next, n) {
        (true, 1) => cinder_ui::i18n::text("Playing next").to_string(),
        (true, _) => cinder_ui::ui_format!("{count}, playing next", count = count),
        (false, 1) => ordinal(k),
        (false, _) => {
            cinder_ui::ui_format!("{count}, from {place}", count = count, place = ordinal(k))
        }
    }
}

impl Ui {
    /// Queue index and vertical band of the visible night row. As in draw, missing songs
    /// have no row, but still count towards the index passed to the queue.
    pub(super) fn night_row(&self, y: i32) -> Option<(usize, i32, i32)> {
        if !self.np().small || self.viz_shown() || !on(Key::NightNext) {
            return None;
        }
        let q = self.q();
        let songs = q
            .next()
            .iter()
            .enumerate()
            .filter(|(_, id)| self.snap.song(**id).is_some());
        np5::next_rows(self.np(), sung(&self.snap).is_some())
            .zip(songs)
            .find(|((_, top, _, h), _)| (*top..top + h).contains(&y))
            .map(|((_, top, _, h), (k, _))| (k, top, h))
    }

    /// The songs a swipe on Library row `k` queues; none for a subfolder.
    pub(super) fn lib_swipe_ids(&self, k: usize) -> Vec<i64> {
        match self.lib.view {
            View::Folders => self.lib_song(k).into_iter().collect(),
            _ if self.lib.song_rows() => self.lib_song(k).into_iter().collect(),
            _ => self.row_songs(k).0,
        }
    }

    /// The songs a swipe on page item `i` queues.
    pub(super) fn page_swipe_ids(&self, i: usize) -> Vec<i64> {
        match &self.page.items[i] {
            Item::Song(id, _) => vec![*id],
            Item::Album(id, name, _) => pages::find_album(&self.snap, *id, name)
                .map(|a| a.track_list.iter().map(|t| t.object_id).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// Add songs to Up Next (straight after the playing one, or at the end), and say where.
    pub(super) fn queued(&mut self, ids: &[i64], next: bool, label: Option<String>) {
        if ids.is_empty() {
            return;
        }
        let (was, k) = {
            let q = self.q();
            (q.undo_pushes(), q.list.len().saturating_sub(q.idx).max(1))
        };
        self.q().insert(ids, next);
        let title = label.unwrap_or_else(|| match ids {
            [id] => self
                .snap
                .song(*id)
                .map_or(String::new(), |s| s.title.clone()),
            _ => lib5::n_songs(ids.len()),
        });
        let before = self.fx.badge;
        if self.screen != Screen::UpNext {
            self.fx.badge += ids.len() as u32;
        }
        let undo = self.q().undo_pushes() != was;
        self.note(title, where_text(next, ids.len(), k), undo, before);
    }

    /// An Up Next row's swipe: right plays it next, left takes it out.
    pub(super) fn up_swiped(&mut self, k: usize, right: bool) {
        let Some(id) = self.q().next().get(k).copied() else {
            return;
        };
        self.fx.slide = None;
        let was = self.q().undo_pushes();
        let sub = if right {
            self.q().shift(k, 0);
            cinder_ui::i18n::text("Playing next")
        } else {
            self.q().remove(k);
            cinder_ui::i18n::text("Removed from Up Next")
        };
        let title = self
            .snap
            .song(id)
            .map_or(String::new(), |s| s.title.clone());
        let undo = self.q().undo_pushes() != was;
        self.note(title, sub.to_string(), undo, self.fx.badge);
    }

    fn note(&mut self, title: String, sub: String, undo: bool, badge: u32) {
        self.toast.on = None;
        let at = Instant::now();
        self.fx.note = Some(Note {
            title,
            sub,
            at,
            undo,
            badge,
        });
        self.dirty = true;
    }

    /// The card's two lines, for tests.
    #[cfg(test)]
    pub(super) fn fx_note(&self) -> Option<(&str, &str)> {
        let n = self.fx.note.as_ref()?;
        Some((&n.title, &n.sub))
    }

    /// A tap on the card's Undo: the newest change is taken back.
    pub(super) fn note_undo(&mut self, x: i32, y: i32) -> bool {
        if self.fx.note.is_none() || !swipe5::note_hit(self.toast_bot(), x, y) {
            return false;
        }
        if let Some(n) = self.fx.note.take() {
            // A swipe that moved nothing has nothing of its own to take back.
            if n.undo {
                self.q().undo();
            }
            self.fx.badge = n.badge;
        }
        self.dirty = true;
        true
    }

    /// A horizontal drag on a row: it follows the finger. `dx` is the travel from where it began
    /// at `y`; true when a row took it.
    pub fn swipe_track(&mut self, dx: i32, y: i32) -> bool {
        if self.scene_swiped(dx) {
            return true;
        }
        if self.locked || self.sheet.is_some() {
            return false;
        }
        if let Some(s) = self.fx.slide.as_mut().filter(|s| !s.home && s.y == y) {
            // Reversing across the start on a night row must never promise Play next.
            s.dx = swipe5::offset(if self.screen == Screen::NowPlaying {
                dx.min(0)
            } else {
                dx
            });
            self.dirty = true;
            return true;
        }
        let at = cinder_ui::canvas::W as i32 / 2;
        let size = self.size;
        let Some(kind) = crate::prefs::row_swipe() else {
            return false;
        };
        let mut ids = Vec::new();
        let found = match self.screen {
            Screen::Search => self.found_row(y).map(|(band, clip, songs)| {
                ids = songs;
                (band, clip, kind)
            }),
            Screen::NowPlaying if dx < 0 => self
                .night_row(y)
                .map(|(_, top, h)| ((top, h), (top, top + h), Kind::Up)),
            Screen::Library => {
                let n = self.lists.order.rows.len();
                let hit = lib5::hit(&self.fonts, &self.theme, size, &self.lib, n, at, y);
                match hit {
                    Some(LibHit::Row(k) | LibHit::More(k)) if !self.lib_swipe_ids(k).is_empty() => {
                        swipe5::lib_band(size, &self.lib, &self.lists.order, y)
                            .map(|b| (b, swipe5::lib_clip(size, &self.lib), kind))
                    }
                    _ => None,
                }
            }
            Screen::Page(_) => match self.page_hit(at, y) {
                Some(PageHit::Item(i) | PageHit::More(i)) if !self.page_swipe_ids(i).is_empty() => {
                    let p = page_view(size, &self.page, self.page_scroll);
                    let band = page5::lay(&self.fonts, &self.theme, &p).item_band(
                        size,
                        self.page_scroll,
                        i,
                    );
                    let clip = (page5::top(size), lib5::ret_top(size));
                    band.map(|b| (b, clip, kind))
                }
                _ => None,
            },
            Screen::UpNext => match self.up_hit(at, y) {
                Some(UpHit::Row(_)) => {
                    let band = self.with_up(|u| u.next_band(y));
                    let clip = (up5::list_top(size), lib5::ret_top(size));
                    band.map(|b| (b, clip, Kind::Up))
                }
                _ => None,
            },
            _ => None,
        };
        let Some((band, clip, kind)) = found else {
            return false;
        };
        let dx = swipe5::offset(dx);
        self.fx.slide = Some(Live {
            y,
            band,
            clip,
            dx,
            kind,
            home: false,
            ids,
        });
        self.dirty = true;
        true
    }

    /// A Search result let go: queues what the finger landed on.
    pub(super) fn swipe_found(&mut self, swipe: Option<Kind>, dir: i32, y: i32) {
        let live = self.fx.slide.as_mut().filter(|s| !s.home && s.y == y);
        if let (Some(kind), Some(s)) = (swipe, live) {
            let ids = std::mem::take(&mut s.ids);
            self.queued(&ids, kind.plays_next(dir > 0), None);
        }
    }

    /// The finger came up: the row eases home (`fx_tick`).
    pub fn swipe_release(&mut self) {
        if let Some(s) = self.fx.slide.as_mut() {
            s.home = true;
            self.dirty = true;
        }
    }

    /// The card's time, and the row's way home. True while something moves.
    pub(super) fn fx_tick(&mut self, dt: f32) -> bool {
        let mut moved = false;
        if let Some(s) = self.fx.slide.as_mut().filter(|s| s.home) {
            s.dx = (s.dx as f32 * 0.72f32.powf(dt / 16.7)) as i32;
            if s.dx.abs() < 3 {
                self.fx.slide = None;
            }
            moved = true;
        }
        if self
            .fx
            .note
            .as_ref()
            .is_some_and(|n| n.at.elapsed() > NOTE_LIFE)
        {
            self.fx.note = None;
            moved = true;
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up_next(songs: &[i64]) -> Ui {
        let mut u = Ui::new(None, Default::default());
        u.size = Size::Big;
        u.prefs_rev = None;
        u.q().list = songs.to_vec();
        u
    }

    #[test]
    fn places_read_as_the_canvas_has_them() {
        let w = |n, k| where_text(false, n, k);
        assert_eq!(w(1, 1), "1st in Up Next");
        assert_eq!(w(1, 2), "2nd in Up Next");
        assert_eq!(w(1, 3), "3rd in Up Next");
        assert_eq!(w(1, 4), "4th in Up Next");
        assert_eq!(
            (w(1, 11), w(1, 12), w(1, 13)),
            (
                "11th in Up Next".into(),
                "12th in Up Next".into(),
                "13th in Up Next".into()
            )
        );
        assert_eq!(
            (w(1, 21), w(1, 22), w(1, 103)),
            (
                "21st in Up Next".into(),
                "22nd in Up Next".into(),
                "103rd in Up Next".into()
            )
        );
        assert_eq!(w(3, 3), "3 songs, from 3rd in Up Next");
        assert_eq!(where_text(true, 1, 1), "Playing next");
        assert_eq!(where_text(true, 3, 1), "3 songs, playing next");
    }

    #[test]
    fn adding_says_where_counts_and_undo_puts_it_back() {
        let mut u = up_next(&[1, 2, 3]);
        u.queued(&[7, 8], false, None);
        assert_eq!(u.q().list, [1, 2, 3, 7, 8]);
        let n = u.fx.note.as_ref().unwrap();
        // The playing song is 1: 2 and 3 are Up Next's first two, so these start 3rd.
        assert_eq!(
            (n.title.as_str(), n.sub.as_str()),
            ("2 songs", "2 songs, from 3rd in Up Next")
        );
        assert_eq!(u.fx.badge, 2);
        u.queued(&[9], true, None);
        assert_eq!(
            (u.q().list.clone(), u.fx.badge),
            (vec![1, 9, 2, 3, 7, 8], 3)
        );
        let bot = u.toast_bot();
        assert!(u.note_undo(400, bot - 12 - 20));
        assert_eq!((u.q().list.clone(), u.fx.badge), (vec![1, 2, 3, 7, 8], 2));
        assert!(u.fx.note.is_none());
        assert!(!u.note_undo(400, bot - 32), "once");
        u.go(Screen::UpNext);
        assert_eq!(u.fx.badge, 0, "opening Up Next resets the count");
    }

    #[test]
    fn up_next_rows_right_plays_next_left_removes_and_undo_returns() {
        let mut u = up_next(&[1, 2, 3, 4]);
        u.up_swiped(2, true);
        assert_eq!(u.q().list, [1, 4, 2, 3]);
        u.up_swiped(0, false);
        assert_eq!(u.q().list, [1, 2, 3]);
        let sub = u.fx.note.as_ref().unwrap().sub.clone();
        assert_eq!(sub, "Removed from Up Next");
        let bot = u.toast_bot();
        assert!(u.note_undo(400, bot - 32));
        assert_eq!(u.q().list, [1, 4, 2, 3]);
    }

    #[test]
    fn undo_keeps_the_song_that_came_on_since() {
        let mut u = up_next(&[1, 2, 3]);
        u.queued(&[9], false, None);
        u.q().idx = 1;
        let bot = u.toast_bot();
        assert!(u.note_undo(400, bot - 32));
        let got = {
            let q = u.q();
            (q.list.clone(), q.now())
        };
        assert_eq!(got, (vec![1, 2, 3], Some(2)));
        // A swipe that moved nothing: its Undo takes back no older change.
        u.queued(&[9], false, None);
        u.up_swiped(0, true);
        assert!(u.note_undo(400, bot - 32));
        assert_eq!(u.q().list, [1, 2, 3, 9]);
    }

    /// The page's own Undo, at both sizes: nothing to take back, a tap does nothing.
    #[test]
    fn the_up_next_button_takes_back_and_says_so() {
        let _turn = crate::settings::fresh();
        for size in [Size::Big, Size::Huge] {
            let mut u = up_next(&[1, 2, 3]);
            u.size = size;
            u.screen = Screen::UpNext;
            let button = |u: &Ui| {
                (0..200)
                    .flat_map(|y| (0..480).map(move |x| (x, y)))
                    .find(|&(x, y)| u.up_hit(x, y) == Some(UpHit::Undo))
            };
            assert_eq!(button(&u), None, "greyed");
            u.queued(&[9], false, None);
            let (x, y) = button(&u).expect("lit");
            u.tap(x, y);
            let list = u.q().list.clone();
            assert_eq!(list, [1, 2, 3], "{size:?}");
            assert_eq!(u.toast.on.as_ref().map(|t| t.0.as_str()), Some("Undone"));
            assert!(u.fx.note.is_none());
            u.toast.on = None;
            u.tap(x, y);
            assert!(u.toast.on.is_none(), "nothing left: the tap does nothing");
        }
    }

    #[test]
    fn a_row_follows_the_finger_clamped_then_eases_home() {
        let _turn = crate::settings::fresh();
        let mut u = up_next(&[1, 2, 3]);
        let s = std::sync::Arc::new(Snapshot {
            library: std::sync::Arc::new(cinder_ui::Library::sample()),
            ..Snapshot::default()
        });
        u.tap(60, 780);
        assert_eq!(u.screen, Screen::Library);
        u.draw(&s);
        let n = u.lists.order.rows.len();
        let y = (0..800)
            .find(|&y| {
                matches!(
                    lib5::hit(&u.fonts, &u.theme, u.size, &u.lib, n, 240, y),
                    Some(LibHit::Row(0))
                )
            })
            .unwrap();
        assert!(!u.swipe_track(80, 20), "the header takes none");
        assert!(u.swipe_track(80, y + 4));
        assert_eq!(u.fx.slide.as_ref().unwrap().dx, 80);
        assert!(u.swipe_track(-500, y + 4));
        assert_eq!(u.fx.slide.as_ref().unwrap().dx, -200);
        u.swipe_release();
        let mut frames = 0;
        while u.fx.slide.is_some() && frames < 100 {
            assert!(u.fx_tick(16.7));
            frames += 1;
        }
        assert!(
            u.fx.slide.is_none() && frames > 3,
            "eased over {frames} frames"
        );
    }
}
