//! Up Next and the playlist editor: their scroll and held row, drawing, drags and taps.

use super::*;
use cinder_ui::i18n::{self, Language};

pub(super) struct UpNextUi {
    pub(super) scroll: i32,
    pub(super) drag: Option<up5::Drag>,
    /// The drag began with a hold, not on the grip: lifted unmoved it opens the song's actions.
    pub(super) held: bool,
    pub(super) reorder_y: i32,
    /// Where the held row of Up Next is in the whole list: the song may end under it.
    pub(super) at: usize,
    /// The queue change last drawn.
    pub(super) drawn_rev: u64,
    /// The text of the time left, with the queue change and the language it was written for.
    pub(super) left: ((u64, Language), String),
}

impl Default for UpNextUi {
    fn default() -> UpNextUi {
        UpNextUi {
            scroll: 0,
            drag: None,
            held: false,
            reorder_y: 0,
            at: 0,
            drawn_rev: 0,
            // No queue has this revision: the first frame writes the time left.
            left: ((u64::MAX, Language::English), String::new()),
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_up_next(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    s: &Snapshot,
    size: Size,
    q: &Queue,
    up: &UpNextUi,
    sure: bool,
    joins: &glue_ui::Joins,
    now: &lib5::Playing,
) {
    let mut u = up_view(size, q, up.scroll, up.drag, &up.left.1);
    u.sure = sure;
    (u.joined, u.now_joined) = (&joins.up, joins.now);
    let row = |id: i64| s.row(id);
    up5::render(c, t, f, &s.thumbs, &row, &u, now);
}

/// Playlist `id` being edited.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_edit_list(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    s: &Snapshot,
    size: Size,
    id: i64,
    up: &UpNextUi,
    sure: bool,
    joins: &glue_ui::Joins,
    now: &lib5::Playing,
) {
    let ids = list_ids(s, id);
    let name = list_name(s, id);
    let mut u = list_view(size, &ids, &name, up.scroll, up.drag);
    u.sure = sure;
    u.joined = &joins.up;
    let row = |id: i64| s.row(id);
    up5::render(c, t, f, &s.thumbs, &row, &u, now);
}

impl Ui {
    /// Up Next's scroll (or an edited playlist's) within its list, a held row's edge scroll, and
    /// the time left.
    pub(super) fn settle_up_next(&mut self) {
        let (q, snap) = (self.queue.clone(), self.snap.clone());
        let q = q.lock().unwrap();
        let written = (q.rev, i18n::current());
        if self.up.left.0 != written {
            self.up.left = (written, left_text(&snap, q.next()));
        }
        let (ids, name) = (self.list_ids_now(), String::new());
        let mut u = match &ids {
            Some(ids) => list_view(self.size, ids, &name, self.up.scroll, None),
            None => up_view(self.size, &q, self.up.scroll, None, ""),
        };
        if self.up.scroll == UP_HOME {
            u.scroll = u.home();
        }
        if let Some(d) = self.up.drag {
            u.scroll = (u.scroll + u.edge_scroll(d.y)).clamp(0, u.max_scroll());
            self.up.drag = (d.from < u.next.len()).then(|| u.drag_to(d, d.y));
        }
        self.up.scroll = u.scroll.clamp(0, u.max_scroll());
    }

    /// The songs of the playlist being edited; None on Up Next.
    fn list_ids_now(&self) -> Option<Vec<i64>> {
        match self.screen {
            Screen::EditList(id) => Some(list_ids(&self.snap, id)),
            _ => None,
        }
    }

    /// Run `f` on the list screen as drawn: Up Next, or the playlist being edited.
    pub(super) fn with_up<R>(&self, f: impl FnOnce(&up5::Up) -> R) -> R {
        let q = self.q();
        let ids = self.list_ids_now();
        let mut u = match &ids {
            Some(ids) => list_view(self.size, ids, "", self.up.scroll, None),
            None => up_view(self.size, &q, self.up.scroll, None, ""),
        };
        u.sure = self.sure.is_some();
        f(&u)
    }

    pub(super) fn up_hit(&self, x: i32, y: i32) -> Option<UpHit> {
        self.with_up(|u| up5::hit(&self.fonts, &self.theme, u, x, y))
    }

    pub(super) fn on_list(&self) -> bool {
        matches!(self.screen, Screen::UpNext | Screen::EditList(_))
    }

    fn up_max(&self) -> i32 {
        self.with_up(|u| u.max_scroll())
    }

    /// The row under the finger picked up: it owns the contact until it lifts.
    pub fn reorder_begin(&mut self, x: i32, y: i32, hold: bool) -> bool {
        if hold && self.step_hold(x, y) {
            return true;
        }
        if self.screen == Screen::Settings(crate::prefs::Group::LibLists) {
            return self.list_pick(x, y, hold);
        }
        if !self.on_list() || self.sheet.is_some() || self.locked {
            return false;
        }
        let d = self.with_up(|u| u.pick_up(x, y, hold));
        self.up.drag = d;
        if let Some(d) = d {
            let idx = self.q().idx;
            self.up.at = idx + 1 + d.from;
        }
        self.up.held = hold && d.is_some();
        self.up.reorder_y = y;
        self.dirty |= d.is_some();
        d.is_some()
    }

    /// `dy`: the finger's whole travel since the row was picked up.
    pub fn reorder_track(&mut self, dy: i32) {
        self.list_track(dy);
        self.keep_hold();
        if let Some(d) = self.up.drag {
            let y = self.up.reorder_y + dy;
            self.up.drag = Some(self.with_up(|u| u.drag_to(d, y)));
            self.dirty = true;
        }
    }

    /// Up Next moved on under a held row: it is still the song picked up. One now playing is let go.
    fn keep_hold(&mut self) {
        if self.screen != Screen::UpNext || self.up.drag.is_none() {
            return;
        }
        let idx = self.q().idx;
        let from = self.up.at.checked_sub(idx + 1);
        self.up.drag = self.up.drag.and_then(|d| {
            let from = from?;
            // Not moved yet: it still has not.
            let to = if d.to == d.from { from } else { d.to };
            Some(up5::Drag { from, to, ..d })
        });
    }

    pub fn reorder_release(&mut self) {
        self.list_drag = None;
        self.step_end();
        self.keep_hold();
        if let Some(d) = self.up.drag.take() {
            if self.up.held && self.lifted_in_place(d) {
                self.dirty = true;
                return;
            }
            match self.screen {
                Screen::EditList(id) => {
                    let mut ids = list_ids(&self.snap, id);
                    if d.from != d.to && d.from.max(d.to) < ids.len() {
                        let moved = ids.remove(d.from);
                        ids.insert(d.to, moved);
                        self.edit(Edit::Order(id, ids));
                    }
                }
                _ => self.q().shift(d.from, d.to),
            }
            self.dirty = true;
        }
    }

    pub(super) fn drag_up(&mut self, dy: i32) {
        self.up.scroll = (self.up.scroll + dy).clamp(0, self.up_max());
        self.dirty = true;
    }

    pub(super) fn tap_up_next(&mut self, x: i32, y: i32) -> i32 {
        let hit = self.up_hit(x, y);
        if hit != Some(UpHit::Clear) {
            self.sure = None;
        }
        let files = self.snap.files.clone();
        match hit {
            Some(UpHit::Back) => self.back(),
            Some(UpHit::Return | UpHit::Now) => self.go(Screen::NowPlaying),
            Some(UpHit::PlayPause) => return self.play_pause(),
            Some(UpHit::Mix) => {
                self.q().mix();
                self.say(cinder_ui::i18n::text("Mixed"));
            }
            Some(UpHit::Save) => {
                let ids = {
                    let q = self.q();
                    q.list[q.idx..].to_vec()
                };
                self.name(Naming::New(ids), cinder_ui::i18n::text("Up Next"));
            }
            // It empties the list, so it asks: the second tap does it.
            Some(UpHit::Clear) if self.sure.take().is_none() => self.sure = Some(Instant::now()),
            Some(UpHit::Clear) => {
                self.q().clear();
                self.say(cinder_ui::i18n::text("Cleared: it is on the Shelf"));
            }
            Some(UpHit::Undo) => {
                let undone = self.q().undo();
                if undone {
                    self.say(cinder_ui::i18n::text("Undone"));
                }
            }
            Some(UpHit::ClearHistory) => {
                self.q().clear_history();
                self.say(cinder_ui::i18n::text("Cleared what you played"));
            }
            Some(UpHit::Remove(k)) => {
                self.q().remove(k);
                self.say(cinder_ui::i18n::text("Removed"));
            }
            Some(UpHit::Row(k)) => {
                let mut q = self.q();
                let i = q.idx + 1 + k;
                if q.jump(i, &files) {
                    return ACT_PLAY_INDEX;
                }
            }
            Some(UpHit::Heard(k)) => {
                let mut q = self.q();
                let id = q.hist.len().checked_sub(k + 1).map(|i| q.hist[i]);
                if let Some(id) = id.filter(|id| q.replay(*id, &files)) {
                    drop(q);
                    let title = self.snap.row(id).map_or(String::new(), |s| s.title.clone());
                    self.say(&cinder_ui::ui_format!("Playing again — {}", title));
                    return ACT_PLAY_INDEX;
                }
            }
            Some(UpHit::Grip(_) | UpHit::Cover | UpHit::AddSongs) | None => {}
        }
        ACT_NONE
    }

    /// A row of Up Next or of the edited playlist swiped, with row swipes on.
    pub(super) fn swipe_list(&mut self, dir: i32, x: i32, y: i32) {
        match self.screen {
            Screen::EditList(id) => {
                if let Some(UpHit::Row(k) | UpHit::Remove(k) | UpHit::Grip(k)) = self.up_hit(x, y) {
                    self.take_out(id, k);
                }
            }
            Screen::UpNext => {
                // Right plays it next, left takes it out (as the canvas).
                if let Some(UpHit::Row(k) | UpHit::Remove(k) | UpHit::Grip(k)) = self.up_hit(x, y) {
                    self.up_swiped(k, dir > 0);
                }
            }
            _ => {}
        }
    }
}

pub(super) fn list_ids(s: &Snapshot, id: i64) -> Vec<i64> {
    let list = s.playlists.iter().find(|p| p.id == id);
    list.map_or(Vec::new(), |p| {
        p.track_list.iter().map(|t| t.object_id).collect()
    })
}

pub(super) fn list_name(s: &Snapshot, id: i64) -> String {
    let list = s.playlists.iter().find(|p| p.id == id);
    list.map_or(String::new(), |p| p.name.clone())
}

/// A playlist being edited, as `up5` draws it.
fn list_view<'a>(
    size: Size,
    ids: &'a [i64],
    name: &'a str,
    scroll: i32,
    drag: Option<up5::Drag>,
) -> up5::Up<'a> {
    up5::Up {
        size,
        now: None,
        next: ids,
        hist: &[],
        left: "",
        scroll,
        drag,
        sure: false,
        list: Some(name),
        joined: &[],
        now_joined: false,
        again: false,
        swipe: false,
        undo: false,
    }
}

/// Up Next as `up5` draws it, from the queue.
pub(super) fn up_view<'a>(
    size: Size,
    q: &'a Queue,
    scroll: i32,
    drag: Option<up5::Drag>,
    left: &'a str,
) -> up5::Up<'a> {
    up5::Up {
        size,
        now: q.now(),
        next: q.next(),
        hist: &q.hist,
        left,
        scroll,
        drag,
        sure: false,
        list: None,
        joined: &[],
        now_joined: false,
        again: q.again(),
        swipe: crate::prefs::row_swipe().is_some(),
        undo: q.can_undo(),
    }
}

/// "24 songs, 1:32:10": what is still to come after the playing song.
fn left_text(s: &Snapshot, next: &[i64]) -> String {
    if next.is_empty() {
        return String::new();
    }
    let n = lib5::n_songs(next.len());
    let durs = next.iter().map(|id| s.row(*id).map_or("", |r| &r.dur));
    match cinder_ui::song_lists::total_secs(durs) {
        Some(secs) => format!(
            "{n}  {}",
            cinder_core::library::fmt_time(secs as i64 * 1000)
        ),
        None => n,
    }
}

/// `scroll` before the first frame: the list opens on the playing song (`Up::home`).
pub(super) const UP_HOME: i32 = -1;
