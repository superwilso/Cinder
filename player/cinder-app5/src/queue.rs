//! Up Next: one list of songs, the playing one, and what has played. The rules are v0.4's
//! (`cinder-ui/src/nav.rs`, "PLAY SEQUENCE"), on object ids instead of rows.
//!
//! Behind its own lock, held for moments only: the shell's calls and the UI share it, and neither
//! does slow work inside. PlayerService gets a list as file paths in [`Queue::pending`]. An edit is
//! `owed` until the shell takes it ([`Queue::take_flush`]): handed over within a second while the
//! song plays (the shell edits Sony's list in place), or, when that is refused, at the song's end.
//! It is kept across a restart by `persist.rs`. `glue` below is only v0.4's string: v0.5's joins
//! are `links`.

use crate::backend::Files;
use crate::glue;
use crate::shelf::{Parked, Place, CARRY};
use cinder_ui::shuffle::{self, Row as ShuffleRow, ShuffleBy};

/// The most songs PlayerService is handed, as v0.4.
pub const MAX: usize = 512;
const HISTORY_MAX: usize = 200;
/// A refused edit waits for this much of the song to be left.
const LEAD_MS: i32 = 2_500;
/// An unkept list's last song is worth setting aside once this much of it was heard.
const ASIDE_MS: i32 = 30_000;
/// Lists that can be kept, the playing one among them: one place stays for what was played last.
const KEPT_MAX: usize = 2;

/// `NowPlaying::repeat`'s values, in the button's order: off, all, album, one.
pub const REPEAT_ONE: u8 = 1;
pub const REPEAT_ALL: u8 = 2;
pub const REPEAT_ALBUM: u8 = cinder_ui::now_playing::REPEAT_ALBUM;

#[derive(Default)]
pub struct Queue {
    /// Published under this lock along with renumbered ids. A save cannot pair an
    /// old queue with the next library's paths while a snapshot is in flight.
    pub file_keys: crate::resume::paths::Keys,
    pub list: Vec<i64>,
    pub idx: usize,
    /// What has played, oldest first.
    pub hist: Vec<i64>,
    /// Bumped on every change, so the screen's totals are counted once.
    pub rev: u64,
    pub shuffle: bool,
    pub repeat: u8,
    /// v0.4's glued pairs, kept as they came while the list is theirs.
    pub glue: String,
    /// What the list was started from; None: made by hand, or unknown.
    pub src: Option<Place>,
    /// The songs `src` had when the list was started, in any order ([`sum`]); None: not known.
    from: Option<(usize, i64)>,
    /// The lists set aside, the last one first.
    pub parked: Vec<Parked>,
    /// The playing list is a kept one: set aside, it comes back as kept.
    pub keep: bool,
    /// Bumped when `src`, `keep` or `parked` change.
    pub shelf_rev: u64,
    /// The `rev` of a restored list that lost songs: their card is out, or a file is gone. While
    /// it is still the current one the saved list and place stay as they are on disk.
    pub short: Option<u64>,
    /// Settings ▸ Keep Up Next on the Shelf, off.
    pub no_park: bool,
    /// Where in the song the shell starts the list it is about to take.
    seek_ms: i32,
    /// The list came back after a restart: the first ▶ hands it over.
    resume: bool,
    /// The order before the first shuffle.
    unshuffled: Option<Vec<i64>>,
    /// The list started by adding to an empty one: nothing plays it yet.
    armed: bool,
    /// See [`Queue::take_kept`].
    kept: bool,
    /// The changes that can be taken back, the newest last (`queue/undo.rs`).
    undos: std::collections::VecDeque<undo::State>,
    pushes: u64,
    owed: bool,
    flush: bool,
    refused: bool,
    lap: bool,
    /// Absolute row at which the next service window should be prepared.
    refill_at: Option<usize>,
    pub pending: Vec<String>,
    pub start: usize,
    pos_ms: i32,
    dur_ms: i32,
    /// The song PlayerService last named. Its URI and its time callback arrive separately.
    service_uri: String,
    /// The last time sample taken, (position, length) in ms.
    last_sample: Option<(i32, i32)>,
    /// The song changed, and no sample since is surely its own (`current_sample`).
    waiting_for_time: bool,
    playing: bool,
    seed: u64,
    /// What the Shuffle button mixes (`shuffle_by`), and the album/artist of each song it needs.
    pub by: ShuffleBy,
    keys: std::collections::HashMap<i64, ShuffleRow>,
    /// Keep-with-next joins between songs in the library, every scope (`glue.rs`).
    links: Vec<glue::Link<i64>>,
    /// The row a history tap put back in front, and its song: Up Next calls it playing again
    /// while that row plays. Any edit that moves it simply stops matching (`again`).
    again: Option<(usize, i64)>,
}

/// Which songs these are, in any order: a list sorted another way is the same one.
fn sum(ids: &[i64]) -> (usize, i64) {
    (
        ids.len(),
        ids.iter()
            .fold(0, |a: i64, id| a.wrapping_add(id.wrapping_mul(*id))),
    )
}

/// A list with no name of its own: two of them are not the same list.
fn adhoc(p: &Place) -> bool {
    matches!(p, Place::UpNext | Place::Search)
}

impl Queue {
    /// PlayerService moved to `uri`: follow it in the list, and distrust the old song's time.
    pub fn service_track(&mut self, uri: &str, files: &Files) {
        if self.service_uri != uri {
            uri.clone_into(&mut self.service_uri);
            self.waiting_for_time = self.last_sample.is_some();
        }
        if let Some(id) = files.id.get(uri) {
            self.started(*id, files);
        }
    }

    /// Until Play hands the restored list to the service, its paused clock belongs
    /// to the previous list. A pause just before a skip freezes the old song's clock
    /// too, a little past the last sample: the same length and no earlier is still that
    /// one. Once playing, accept the first changed sample, even for equal durations.
    fn current_sample(&mut self, cur: i32, total: i32, playing: bool) -> bool {
        if self.resume && !playing {
            return false;
        }
        let old =
            |(at, length): (i32, i32)| total == length && (cur == at || (!playing && cur > at));
        if self.waiting_for_time && self.last_sample.is_some_and(old) {
            return false;
        }
        self.waiting_for_time = false;
        self.last_sample = Some((cur, total));
        true
    }

    pub fn now(&self) -> Option<i64> {
        self.list.get(self.idx).copied()
    }

    pub fn next(&self) -> &[i64] {
        self.list.get(self.idx + 1..).unwrap_or(&[])
    }

    fn changed(&mut self) {
        self.rev += 1;
        self.owed = true;
    }

    fn paths(&self, from: usize, files: &Files) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for id in self.list.iter().skip(from) {
            // The same file twice in a row has no boundary to report: v0.4's rule.
            if let Some(p) = files.path.get(id).filter(|p| out.last() != Some(p)) {
                out.push(p.clone());
                if out.len() == MAX {
                    break;
                }
            }
        }
        out
    }

    /// Keep every playable row in Up Next. Only the service receives a window.
    pub fn play(&mut self, ids: &[i64], start: usize, files: &Files) -> bool {
        let mut list = Vec::with_capacity(ids.len());
        let mut at = 0;
        for (k, id) in ids.iter().enumerate() {
            if k == start {
                at = list.len();
            }
            if files.path.contains_key(id) {
                list.push(*id);
            }
        }
        if list.is_empty() {
            return false;
        }
        // The song asked for has no file to play: the next one does, or the last where none follows.
        at = at.min(list.len() - 1);
        // THE PLAYING SONG, TAPPED in another list (owner 12-07): that list becomes Up Next from
        // it, and the song plays on. Not after a restart or into an unstarted list: nothing plays
        // there to keep.
        self.kept = self.now() == Some(list[at]) && !self.resume && !self.armed;
        if self.kept && self.list == list && self.idx == at {
            return true;
        }
        if !self.kept {
            self.forget_undo();
            self.push_history(list[at]);
        }
        self.list = list;
        self.idx = at;
        self.unshuffled = None;
        self.glue.clear();
        if self.shuffle {
            self.deal();
        }
        if self.kept {
            self.changed();
        } else {
            self.start_list(files);
        }
        true
    }

    /// The last [`Queue::play`] kept the playing song on instead of starting it: once.
    pub fn take_kept(&mut self) -> bool {
        std::mem::take(&mut self.kept)
    }

    /// [`Queue::play`] a list that has a name. Another list than the one playing sets that one
    /// aside; the answer is whether it plays, and what was set aside.
    pub fn play_from(
        &mut self,
        place: Option<Place>,
        ids: &[i64],
        start: usize,
        files: &Files,
    ) -> (bool, Option<Place>) {
        let new = place.clone().unwrap_or(Place::UpNext);
        let same = self.same_list(&new, ids);
        let aside = self.aside(&new, ids);
        let before = self.state();
        // A Play for… list plays in the order its page shows, whatever Shuffle says: the flag is
        // held off for the call (so nothing is dealt or kept to put back) and set as it was.
        let hold = self.shuffle
            && matches!(
                place,
                Some(Place::PlayFor { .. } | Place::Mix(_) | Place::Liked)
            );
        self.shuffle &= !hold;
        let ok = self.play(ids, start, files);
        self.shuffle |= hold;
        if !ok {
            return (false, None);
        }
        let aside = self.set_aside(aside, place, same);
        self.from = Some(sum(ids));
        if self.kept {
            self.remember(before);
        }
        (true, aside)
    }

    /// Row `at` of `place`'s songs is the one playing, and that place is what plays: a tap on it
    /// leaves Up Next as it is, whatever was queued, moved or shuffled since (owner, 12-26). Other
    /// words in Search or another filter on Songs make it another list.
    pub fn plays_here(&self, place: Option<&Place>, ids: &[i64], at: usize) -> bool {
        self.now().is_some_and(|n| ids.get(at) == Some(&n))
            && !self.armed
            && matches!((place, &self.src), (Some(a), Some(b)) if a.same(b))
            && self.from.is_none_or(|f| f == sum(ids))
    }

    /// Start the playing song again from where it is: a live source had the output.
    pub fn restart_here(&mut self, files: &Files) {
        let ms = self.pos_ms;
        self.jump(self.idx, files);
        self.start_at(ms);
    }

    /// `new`, started with `ids`, is the list already playing. A kept list with no name is only
    /// that with the same songs: another would take its place.
    fn same_list(&self, new: &Place, ids: &[i64]) -> bool {
        let old = self.src.as_ref().unwrap_or(&Place::UpNext);
        old.same(new) && !(self.keep && adhoc(old) && self.from != Some(sum(ids)))
    }

    /// `p` is the playing list's own card: `carry` found only part of it, and the whole one waits.
    fn twin(&self, p: &Parked) -> bool {
        self.src.as_ref().is_some_and(|s| s.same(&p.place))
            && (!adhoc(&p.place) || self.list.iter().all(|id| p.saved.list.contains(id)))
    }

    /// A kept list goes back until its last song reaches its known duration, even before
    /// the first time report or with automatic parking off.
    fn aside(&self, new: &Place, ids: &[i64]) -> Option<Parked> {
        let now = self.now()?;
        let skip = if self.keep {
            self.on_last() && self.dur_ms > 0 && self.pos_ms >= self.dur_ms
        } else {
            self.no_park || (self.on_last() && self.pos_ms < ASIDE_MS)
        };
        if skip || self.same_list(new, ids) {
            return None;
        }
        // The whole list stays on the Shelf, not the part that played.
        // ponytail: with its old place; the part's own would need both lists matched.
        if let Some(whole) = self.parked.iter().find(|p| self.twin(p)) {
            return Some(whole.clone());
        }
        Some(Parked {
            place: self.src.clone().unwrap_or(Place::UpNext),
            keep: self.keep,
            original: None,
            saved: crate::resume::Saved {
                list: self.list.clone(),
                idx: self.idx,
                unshuffled: self.unshuffled.clone(),
                hist: Vec::new(),
                glue: self.glue.clone(),
                song: now,
                pos_ms: self.pos_ms,
            },
        })
    }

    /// `place` plays now and `aside` waits on the Shelf: one list a place, [`CARRY`] in all.
    /// `same`: it is the list that was playing, and stays kept or not.
    fn set_aside(
        &mut self,
        aside: Option<Parked>,
        place: Option<Place>,
        same: bool,
    ) -> Option<Place> {
        // The same album or playlist started again is still the kept one.
        let keep = match &place {
            _ if same => self.keep,
            Some(g) => !adhoc(g) && self.parked.iter().any(|p| p.keep && g.same(&p.place)),
            None => false,
        };
        let gone = [aside.as_ref().map(|a| a.place.clone()), place.clone()];
        // A kept list with no name stays beside a newer one.
        self.parked.retain(|p| {
            let named = gone.iter().flatten().any(|g| g.same(&p.place));
            aside.as_ref() != Some(p) && !(named && !(p.keep && adhoc(&p.place)))
        });
        (self.src, self.from, self.keep) = (place, None, keep);
        let name = aside.as_ref().map(|a| a.place.clone());
        self.parked.splice(0..0, aside);
        self.trim();
        self.shelf_rev += 1;
        name
    }

    /// The oldest list that is not kept drops out.
    fn trim(&mut self) {
        while self.parked.len() > CARRY {
            let i = self.parked.iter().rposition(|p| !p.keep);
            self.parked.remove(i.unwrap_or(CARRY));
        }
    }

    /// How many lists are kept, the playing one among them.
    fn kept_lists(&self) -> usize {
        let cards = self.parked.iter().filter(|p| p.keep).count();
        let own = self.keep && !self.parked.iter().any(|p| p.keep && self.twin(p));
        cards + usize::from(own)
    }

    /// Keep card `i`, or stop. False: two are kept already.
    pub fn set_keep(&mut self, i: usize, on: bool) -> bool {
        let Some(p) = self.parked.get(i) else {
            return true;
        };
        let twin = self.twin(p);
        if on && !p.keep && !(twin && self.keep) && self.kept_lists() >= KEPT_MAX {
            return false;
        }
        self.parked[i].keep = on;
        if twin {
            self.keep = on;
        }
        self.shelf_rev += 1;
        true
    }

    /// Carry on with list `i` of the ones set aside, from its song and its place in it. The list
    /// playing takes its place on the Shelf.
    pub fn carry(&mut self, i: usize, files: &Files) -> bool {
        let Some(p) = self.parked.get(i) else {
            return false;
        };
        let (place, held, whole) = (p.place.clone(), p.original.is_some(), p.clone());
        // Set aside with files missing: its lines are read again, the card may be in now.
        let mut s = match p.original.as_deref() {
            Some(b) if b.contains("#files=") => {
                crate::resume::paths::Reader::new(files).read(b, "")
            }
            _ => p.saved.clone(),
        };
        let all = s.list.len();
        s.fit(files);
        let part = s.list.len() < all;
        let Some(&song) = s.list.get(s.idx) else {
            // One held for missing files stays for them; Edit takes it off.
            if !held {
                self.drop_parked(i);
            }
            return false;
        };
        // A cleared list can leave just its own song behind. A kept list that shares
        // that song with another still needs its own card.
        let same = !self.keep && self.on_last() && self.now().is_some_and(|n| s.list.contains(&n));
        let aside = self.aside(&place, &[]).filter(|a| !same && *a != whole);
        self.forget_undo();
        self.push_history(song);
        (self.list, self.idx) = (s.list, s.idx);
        (self.unshuffled, self.glue) = (s.unshuffled, s.glue);
        self.start_list(files);
        self.start_at(s.pos_ms);
        self.parked.remove(i);
        self.set_aside(aside, Some(place), false);
        self.keep = whole.keep;
        if part {
            // Some of it is not here (its card is out): what is here plays, and the Shelf keeps it all.
            self.parked.insert(self.parked.len().min(1), whole);
            self.trim();
        }
        !self.pending.is_empty()
    }

    pub fn drop_parked(&mut self, i: usize) {
        if i < self.parked.len() {
            let p = self.parked.remove(i);
            // Taken off by hand: the playing part of it is not kept either.
            if self.twin(&p) {
                self.keep = false;
            }
            self.shelf_rev += 1;
        }
    }

    /// The list just started begins `ms` into its song.
    pub fn start_at(&mut self, ms: i32) {
        (self.seek_ms, self.pos_ms) = (ms.max(0), ms.max(0));
    }

    /// The shell has the list: where to start it, once.
    pub fn take_seek(&mut self) -> i32 {
        std::mem::take(&mut self.seek_ms)
    }

    /// A song of the list, from the playing one on, has its file here.
    pub fn loaded(&self, files: &Files) -> bool {
        let mut rest = self.list.iter().skip(self.idx);
        rest.any(|id| files.path.contains_key(id))
    }

    /// Play the list from row `i` of it.
    pub fn jump(&mut self, i: usize, files: &Files) -> bool {
        let Some(&id) = self.list.get(i) else {
            return false;
        };
        self.push_history(id);
        self.idx = i;
        self.start_list(files);
        !self.pending.is_empty()
    }

    /// The playing row is a played song put back by a history tap: the list holds it twice, and
    /// Up Next says why (owner, 12-21).
    pub fn again(&self) -> bool {
        self.again
            .is_some_and(|(i, id)| i == self.idx && self.list.get(i) == Some(&id))
    }

    /// Play a song from the history again: it goes in front of the playing one.
    pub fn replay(&mut self, id: i64, files: &Files) -> bool {
        self.put_in_front(id);
        self.again = Some((self.idx.min(self.list.len() - 1), id));
        if self.list.len() > 1 {
            let was = self.list[self.idx + 1];
            self.note_heard(was);
        }
        self.start_list(files);
        !self.pending.is_empty()
    }

    /// `id` in front of the playing row, and of its song in the order Shuffle goes back to.
    fn put_in_front(&mut self, id: i64) {
        let at = self.idx.min(self.list.len());
        if let Some(pre) = &mut self.unshuffled {
            let now = self.list.get(at);
            let j = pre.iter().position(|p| Some(p) == now);
            pre.insert(j.unwrap_or(pre.len()), id);
        }
        self.list.insert(at, id);
    }

    fn start_list(&mut self, files: &Files) {
        self.rev += 1;
        (self.owed, self.flush, self.refused, self.armed) = (false, false, false, false);
        self.resume = false;
        (self.lap, self.seek_ms, self.pos_ms, self.dur_ms) = (false, 0, 0, 0);
        self.start_window(files);
    }

    /// Add songs: straight after the playing one, or at the very end.
    pub fn insert(&mut self, ids: &[i64], next: bool) {
        if ids.is_empty() {
            return;
        }
        let was = self.state();
        if self.list.is_empty() {
            self.list = ids.to_vec();
            self.idx = 0;
            (self.src, self.keep, self.shelf_rev) = (None, false, self.shelf_rev + 1);
            self.armed = true;
            self.rev += 1;
            self.remember(was);
            return;
        }
        let (now, at) = (self.now(), (self.idx + 1).min(self.list.len()));
        if let Some(pre) = &mut self.unshuffled {
            let j = if next {
                now.and_then(|id| pre.iter().position(|p| *p == id))
                    .map_or(pre.len(), |i| i + 1)
            } else {
                pre.len()
            };
            pre.splice(j..j, ids.iter().copied());
        }
        let at = if next { at } else { self.list.len() };
        self.list.splice(at..at, ids.iter().copied());
        self.changed();
        self.remember(was);
    }

    /// ▶ with a list nobody started: play it.
    pub fn take_armed(&mut self) -> bool {
        std::mem::take(&mut self.armed)
    }

    /// Take row `k` of what is still to come out of the list.
    pub fn remove(&mut self, k: usize) -> Option<i64> {
        let i = self.idx + 1 + k;
        if i >= self.list.len() {
            return None;
        }
        let was = self.state();
        let gone = self.list[i];
        // Which copy of its song this is: that copy leaves the un-shuffled order too.
        let copy = self.list[..i].iter().filter(|x| **x == gone).count();
        self.list.remove(i);
        if let Some(pre) = &mut self.unshuffled {
            let at = pre.iter().enumerate().filter(|(_, p)| **p == gone);
            if let Some(j) = at.map(|(j, _)| j).nth(copy) {
                pre.remove(j);
            }
        }
        self.changed();
        self.remember(was);
        Some(gone)
    }

    /// Move row `from` of what is still to come to `to`.
    pub fn shift(&mut self, from: usize, to: usize) {
        let base = self.idx + 1;
        let n = self.next().len();
        if from == to || from >= n || to >= n {
            return;
        }
        let was = self.state();
        let id = self.list.remove(base + from);
        self.list.insert(base + to, id);
        self.changed();
        self.remember(was);
    }

    /// Drop everything still to come; the playing song finishes.
    pub fn clear(&mut self) {
        if !self.next().is_empty() {
            let was = self.state();
            // Clear can be undone: the list waits on the Shelf, and what is left is made by hand.
            let aside = self.aside(&Place::Search, &[]);
            self.set_aside(aside, None, false);
            self.list.truncate(self.idx + 1);
            self.unshuffled = None;
            self.changed();
            self.remember(was);
        }
    }

    pub fn clear_history(&mut self) {
        self.hist.clear();
        self.rev += 1;
    }

    fn random(&mut self, n: usize) -> usize {
        if self.seed == 0 {
            self.seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64)
                | 1;
        }
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % n as u64) as usize
    }

    pub fn fisher(&mut self, ids: &mut [i64]) {
        for i in (1..ids.len()).rev() {
            let j = self.random(i + 1);
            ids.swap(i, j);
        }
    }

    /// The playing song is about to give way to `incoming`.
    fn push_history(&mut self, incoming: i64) {
        // An armed list has not played.
        if let Some(out) = self.now().filter(|o| *o != incoming && !self.armed) {
            self.note_heard(out);
        }
    }

    fn note_heard(&mut self, id: i64) {
        if self.hist.last() != Some(&id) {
            self.hist.push(id);
            let over = self.hist.len().saturating_sub(HISTORY_MAX);
            self.hist.drain(..over);
        }
    }

    /// PlayerService started the file of song `id`. v0.4's `track_started`: the same song again
    /// moves nothing; the next row is a step; while an edit is owed, the service chose from the
    /// list before it, so the list's own next row is put on instead; anything else is a jump.
    pub fn started(&mut self, id: i64, files: &Files) {
        (self.lap, self.dur_ms, self.pos_ms) = (false, 0, 0);
        let was_refused = std::mem::take(&mut self.refused);
        if self.now() == Some(id) {
            return;
        }
        self.rev += 1;
        let next = self.idx + 1;
        let owed = self.owed || self.flush;
        let behind = owed && self.list[..self.idx].contains(&id);
        if owed && next < self.list.len() && self.list[next] != id && !behind {
            let incoming = self.list[next];
            self.push_history(incoming);
            self.idx = next;
            self.stage(next, files);
            return;
        }
        let pos = self.list.iter().skip(next).position(|x| *x == id);
        let pos = pos
            .map(|p| p + next)
            .or_else(|| self.list.iter().position(|x| *x == id));
        self.push_history(id);
        match pos {
            Some(p) => self.idx = p,
            // A song from outside the list (the PC, a service of its own): show it as the list.
            None if self.list.is_empty() => {
                self.list = vec![id];
                self.idx = 0;
                (self.src, self.keep, self.shelf_rev) = (None, false, self.shelf_rev + 1);
            }
            None => {}
        }
        if owed && pos.is_some() {
            let uris = self.paths(self.idx, files);
            let live = !self.flush
                && !was_refused
                && uris.first().is_some_and(|f| {
                    self.pending
                        .iter()
                        .position(|u| u == f)
                        .is_some_and(|i| self.pending[i..] == uris[..])
                });
            if live {
                self.owed = false;
            } else {
                self.stage(self.idx, files);
            }
        }
        // Reuse the live edit path. A skip before the next clock tick is
        // handled by skip(), and refused edits already retry near the end.
        if self.refill_at.is_some_and(|at| self.idx >= at) && !self.next().is_empty() {
            self.owed = true;
        }
    }

    /// Hand the shell the list from row `from`.
    fn stage(&mut self, from: usize, files: &Files) {
        self.set_window(from, self.paths(from, files));
        self.start = 0;
        self.flush = !self.pending.is_empty();
        self.owed = false;
    }

    /// The shell's once-a-second report: the moment an owed edit, or a repeat-album lap, goes out.
    /// A rejected clock must also stay out of Now Playing and audiobook bookmarks.
    pub fn position(
        &mut self,
        cur: i32,
        total: i32,
        playing: bool,
        files: &Files,
        album: &[i64],
    ) -> bool {
        if !self.current_sample(cur, total, playing) {
            return false;
        }
        (self.pos_ms, self.dur_ms, self.playing) = (cur, total, playing);
        let near_end = total > 0 && total - cur <= LEAD_MS;
        if !playing || cur <= 0 {
            return true;
        }
        if self.owed && (!self.refused || near_end) && self.now().is_some() {
            self.stage(self.idx, files);
            return true;
        }
        if self.repeat == REPEAT_ALBUM && !self.lap && near_end {
            let (a, b) = self.album_run(album);
            if self.idx + 1 == b && b - a >= 2 {
                self.lap = true;
                let mut uris = self.paths(self.idx, files);
                uris.truncate(1);
                uris.extend(
                    self.list[a..b]
                        .iter()
                        .filter_map(|id| files.path.get(id).cloned()),
                );
                self.pending = uris;
                self.start = 0;
                self.flush = true;
            }
        }
        true
    }

    /// The rows either side of the playing one whose song is in `album` (the playing song's).
    fn album_run(&self, album: &[i64]) -> (usize, usize) {
        let same = |id: &i64| album.contains(id);
        let a = self.list[..self.idx]
            .iter()
            .rposition(|x| !same(x))
            .map_or(0, |p| p + 1);
        let b = (self.next().iter())
            .position(|x| !same(x))
            .map_or(self.list.len(), |p| self.idx + 1 + p);
        (a, b)
    }

    /// Something else plays the list as it is now (a speaker): Sony's holds no part of it.
    pub fn handed(&mut self) {
        self.refill_at = None;
        (self.owed, self.flush, self.refused) = (false, false, false);
    }

    pub fn take_flush(&mut self) -> bool {
        std::mem::take(&mut self.flush)
    }

    /// The shell could not edit Sony's list: true = hold it to the song's end.
    pub fn edit_refused(&mut self) -> bool {
        if self.refused {
            return false;
        }
        (self.refused, self.owed, self.flush) = (true, true, false);
        true
    }

    /// ▷ with an edit not handed over yet: the list's next row, not the service's.
    pub fn skip(&mut self, files: &Files) -> bool {
        // Past the end the service goes back to the top of what it holds, which after a resume,
        // shuffle or edit is where that began, not the list's first song (12-01).
        let wraps = self.on_last() && self.idx > 0;
        // A list back after a restart waits for the first ▶, so the service holds nothing to skip
        // through: ▷ hands the list over from the next song (12-15: ▷ while paused stayed put).
        if !self.owed && !self.flush && !wraps && !self.resume {
            return false;
        }
        let from = if wraps { 0 } else { self.idx + 1 };
        let uris = self.paths(from, files);
        if wraps && !self.resume && uris == self.pending {
            return false;
        }
        if uris.is_empty() {
            return false;
        }
        self.set_window(from, uris);
        (self.start, self.owed, self.flush) = (0, false, false);
        self.resume = false;
        true
    }

    /// ◁ past its three seconds restarts the song.
    pub fn prev_restarts(&self) -> bool {
        self.pos_ms > 3_000
    }

    /// ◁: the song heard before this one, then this one, then the rest.
    pub fn previous(&mut self, files: &Files) -> bool {
        let Some(id) = self.hist.pop() else {
            return false;
        };
        let back = self.list[..self.idx.min(self.list.len())]
            .iter()
            .rposition(|x| *x == id);
        match back {
            Some(i) => self.idx = i,
            None => self.put_in_front(id),
        }
        self.start_list(files);
        !self.pending.is_empty()
    }

    pub fn on_last(&self) -> bool {
        self.idx + 1 == self.list.len()
    }

    /// Repeat all: the list from its top.
    pub fn lap_all(&mut self, files: &Files) -> bool {
        self.set_window(0, self.paths(0, files));
        (self.start, self.owed) = (0, false);
        !self.pending.is_empty()
    }

    pub fn unshuffled(&self) -> Option<&[i64]> {
        self.unshuffled.as_deref()
    }

    /// What was playing before the restart. Nothing starts: the first ▶ does.
    pub fn restore(&mut self, s: crate::resume::Saved) {
        self.forget_undo();
        (self.refill_at, self.from) = (None, None);
        self.resume = !s.list.is_empty();
        self.dur_ms = 0;
        (self.list, self.idx, self.hist) = (s.list, s.idx, s.hist);
        (self.unshuffled, self.glue, self.pos_ms) = (s.unshuffled, s.glue, s.pos_ms);
        self.rev += 1;
    }

    /// The first ▶: the list from the playing song, to start at `position_ms`.
    pub fn take_resume(&mut self, files: &Files) -> bool {
        if !std::mem::take(&mut self.resume) {
            return false;
        }
        // A file can disappear during USB storage without any id changing.
        // Follow the first playable row just as paths() does, but leave the
        // missing song's clock behind. A wholly absent card keeps its place.
        if let Some(skip) = self
            .list
            .iter()
            .skip(self.idx)
            .position(|id| files.path.contains_key(id))
        {
            if skip != 0 {
                self.idx += skip;
                self.start_at(0);
                self.dur_ms = 0;
                self.rev += 1;
            }
        }
        self.set_window(self.idx, self.paths(self.idx, files));
        (self.start, self.owed, self.flush) = (0, false, false);
        !self.pending.is_empty()
    }

    /// PlayerService lost its list (USB storage, FM, USB-DAC): the next ▶ hands this one back.
    pub fn rearm(&mut self) {
        self.resume |= self.now().is_some();
    }

    pub fn cancel_resume(&mut self) {
        self.resume = false;
    }

    pub fn moved_to(&mut self, ms: i32) {
        self.pos_ms = ms.max(0);
    }

    pub fn position_ms(&self) -> i32 {
        self.pos_ms
    }

    /// A book plays its chapters in order, once (as in v0.4): Shuffle off, and Repeat all and
    /// album off, which would start it again and lose its finished mark. Repeat one stays.
    pub fn play_through(&mut self) {
        self.shuffle = false;
        if matches!(self.repeat, REPEAT_ALL | REPEAT_ALBUM) {
            self.repeat = 0;
        }
        self.lap = false;
        self.rev += 1;
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            0 => REPEAT_ALL,
            REPEAT_ALL => REPEAT_ALBUM,
            REPEAT_ALBUM => REPEAT_ONE,
            _ => 0,
        };
        self.lap = false;
        self.rev += 1;
    }
}

mod dealing;
#[cfg(test)]
mod keep_tests;
mod paused;
pub mod renumber;
mod undo;
mod window;

#[cfg(test)]
mod tests {
    use super::*;

    fn files(n: i64) -> Files {
        Files {
            path: (1..=n).map(|i| (i, format!("/m/{i}"))).collect(),
            ..Default::default()
        }
    }

    fn playing(n: i64, at: usize) -> (Queue, Files) {
        let f = files(n);
        let mut q = Queue::default();
        assert!(q.play(&(1..=n).collect::<Vec<_>>(), at, &f));
        (q, f)
    }

    /// A song with no file to play (only Cinder's index has it) started the first of the list.
    #[test]
    fn a_song_that_cannot_be_played_gives_way_to_the_next() {
        let f = files(4);
        for (start, plays) in [(1, 2), (3, 3), (5, 4)] {
            let mut q = Queue::default();
            assert!(q.play(&[1, 90, 2, 91, 3, 92, 4, 93], start, &f));
            assert_eq!(q.now(), Some(plays), "row {start}");
        }
        let mut q = Queue::default();
        assert!(q.play(&[1, 2, 90], 2, &f));
        assert_eq!(q.now(), Some(2), "nothing follows it");
    }

    /// Play next goes straight after the playing song, Add to Up Next at the end; both reach the
    /// shell on the next position report, led by the playing song.
    #[test]
    fn adding_goes_next_or_last_and_reaches_the_shell() {
        let (mut q, f) = playing(4, 1);
        assert_eq!(q.next(), [3, 4]);
        q.insert(&[1], true);
        q.insert(&[2], false);
        assert_eq!(q.next(), [1, 3, 4, 2]);
        assert!(!q.take_flush(), "not before the song is heard");
        q.position(5_000, 200_000, true, &f, &[]);
        assert!(q.take_flush());
        assert_eq!(q.pending, ["/m/2", "/m/1", "/m/3", "/m/4", "/m/2"]);
        assert!(!q.take_flush(), "once");
    }

    /// The service moved on before an edit reached it: the list's own next row wins.
    #[test]
    fn an_owed_edit_beats_the_song_the_service_chose() {
        let (mut q, f) = playing(4, 0);
        q.insert(&[4], true);
        q.started(2, &f);
        assert_eq!((q.now(), q.next()), (Some(4), &[2, 3, 4][..]));
        assert!(q.take_flush());
        assert_eq!(q.pending[0], "/m/4");
        assert_eq!(q.hist, [1]);
    }

    /// Ordinary progress is one step and costs nothing; a repeated report moves nothing.
    #[test]
    fn a_song_boundary_is_a_step_and_a_skip_with_an_edit_is_not() {
        let (mut q, f) = playing(3, 0);
        q.started(2, &f);
        q.started(2, &f);
        assert_eq!((q.now(), q.hist.as_slice()), (Some(2), &[1][..]));
        assert!(!q.take_flush() && !q.skip(&f));
        q.insert(&[1], true);
        assert!(q.skip(&f));
        assert_eq!(q.pending, ["/m/1", "/m/3"]);
    }

    /// ▷ on the last song goes to the list's first, also when the service holds only its end.
    #[test]
    fn a_skip_past_the_end_starts_the_list_over() {
        let (mut q, f) = playing(3, 0);
        q.started(3, &f);
        assert!(
            !q.skip(&f),
            "the service holds the whole list: its own wrap is right"
        );
        let mut back = Queue::default();
        back.restore(crate::resume::parse(
            "ctx=1,2,3\nidx=1\n",
            "track=2\npos=0\n",
        ));
        assert!(back.take_resume(&f));
        assert_eq!(back.pending, ["/m/2", "/m/3"]);
        assert!(!back.skip(&f));
        back.started(3, &f);
        assert!(back.skip(&f));
        assert_eq!((back.pending.len(), back.pending[0].as_str()), (3, "/m/1"));
        back.started(1, &f);
        assert_eq!(back.idx, 0);
    }

    /// Pause and ▷ inside one second: the old song's clock had moved on since the last report,
    /// so the next song took it for its own, showed it and saved it as its place.
    #[test]
    fn a_skip_while_paused_never_takes_the_old_songs_clock() {
        let mut f = files(3);
        f.id = f.path.iter().map(|(id, p)| (p.clone(), *id)).collect();
        let mut q = Queue::default();
        assert!(q.play(&[1, 2, 3], 0, &f));
        q.service_track(&f.path[&1], &f);
        assert!(q.position(7_000, 181_626, true, &f, &[]));
        q.service_track(&f.path[&2], &f);
        for _ in 0..3 {
            assert!(!q.position(7_459, 181_626, false, &f, &[]));
            assert_eq!(q.position_ms(), 0);
        }
        // Its own clock counts: another length, or the same one from the top.
        assert!(q.position(0, 235_226, false, &f, &[]));
        q.service_track(&f.path[&3], &f);
        assert!(!q.position(300, 235_226, false, &f, &[]));
        assert!(q.position(1_000, 235_226, true, &f, &[]));
        assert_eq!(q.position_ms(), 1_000);
    }

    /// ▷ before the first ▶ after a restart: the service holds nothing, so the list goes over
    /// from the next song, and the ▶ after it plays that, not the old resume.
    #[test]
    fn a_skip_before_the_first_play_hands_the_list_over() {
        let (_, f) = playing(3, 0);
        let mut back = Queue::default();
        back.restore(crate::resume::parse(
            "ctx=1,2,3\nidx=0\n",
            "track=1\npos=0\n",
        ));
        assert!(back.skip(&f));
        assert_eq!(back.pending, ["/m/2", "/m/3"]);
        assert!(!back.take_resume(&f));
    }

    /// Shuffle keeps every song and the playing one; off puts the order back and follows it.
    #[test]
    fn shuffle_off_puts_the_order_back() {
        let (mut q, f) = playing(9, 4);
        q.toggle_shuffle();
        assert_eq!((q.now(), q.list.len()), (Some(5), 9));
        assert!(
            q.list[5..].iter().all(|i| *i < 5),
            "what has played comes last"
        );
        q.insert(&[3], true);
        q.toggle_shuffle();
        assert_eq!(q.list, [1, 2, 3, 4, 5, 3, 6, 7, 8, 9]);
        assert_eq!(q.now(), Some(5));
        q.position(1, 9, true, &f, &[]);
        assert!(q.take_flush());
    }

    /// A song played again goes in front of the one it interrupts, in the order Shuffle goes back
    /// to as well. It was missing there, so Shuffle off put it last and the music ended after it.
    #[test]
    fn a_song_played_again_leads_back_to_the_one_it_interrupted() {
        let history: fn(&mut Queue, i64, &Files) -> bool = |q, id, f| q.replay(id, f);
        let back: fn(&mut Queue, i64, &Files) -> bool = |q, id, f| {
            q.hist = vec![id];
            q.previous(f)
        };
        for (again, ids) in [(history, vec![1, 2, 4, 5, 9]), (back, vec![9])] {
            for id in ids {
                let (mut q, _) = playing(5, 2);
                let f = files(9);
                q.toggle_shuffle();
                assert!(again(&mut q, id, &f));
                assert_eq!((q.now(), q.next()[0]), (Some(id), 3));
                q.toggle_shuffle();
                assert_eq!(q.now(), Some(id));
                assert_eq!(q.next(), [3, 4, 5], "after {id}");
            }
        }
    }

    /// Shuffle by album keeps each album's songs together and in order, the playing album carrying
    /// on from the playing song (v0.4's `shuffle_by_album_*` rule).
    #[test]
    fn shuffle_by_album_keeps_albums_whole() {
        let (mut q, _) = playing(9, 4);
        q.by = ShuffleBy::Albums;
        q.keys = (1..=9)
            .map(|id| {
                let (album, track) = ((id - 1) / 3 + 1, (id - 1) % 3);
                let row = ShuffleRow {
                    album: shuffle::album_key(album, id),
                    artist: album as u64,
                    disc: 1,
                    track: track as i32,
                };
                (id, row)
            })
            .collect();
        for _ in 0..20 {
            q.shuffle = false;
            q.unshuffled = None;
            q.toggle_shuffle();
            assert_eq!(q.now(), Some(5));
            assert_eq!(q.list[..3], [5, 6, 4], "the playing album carries on");
            let rest: Vec<i64> = q.list[3..].to_vec();
            for album in rest.chunks(3) {
                let first = album[0];
                assert_eq!(first % 3, 1, "an album starts at its first track: {rest:?}");
                assert_eq!(album, [first, first + 1, first + 2]);
            }
            let mut ids: Vec<i64> = (1..=9).collect();
            ids.reverse();
            q.deal_ids(&mut ids, None);
            for album in ids.chunks(3) {
                assert_eq!(album[1], album[0] + 1);
                assert_eq!(album[2], album[0] + 2);
            }
        }
    }

    #[test]
    fn rows_move_leave_and_clear() {
        let (mut q, _) = playing(5, 0);
        q.shift(0, 2);
        assert_eq!(q.next(), [3, 4, 2, 5]);
        assert_eq!(q.remove(1), Some(4));
        assert_eq!(q.remove(9), None);
        assert!(q.mix());
        q.clear();
        assert_eq!((q.now(), q.next().len()), (Some(1), 0));
        assert!(q.on_last());
    }

    /// ◁ walks back through what was heard, and the list says so.
    #[test]
    fn previous_replays_what_was_heard() {
        let (mut q, f) = playing(3, 0);
        q.started(2, &f);
        assert!(q.previous(&f));
        assert_eq!((q.now(), q.start), (Some(1), 0));
        q.started(1, &f);
        assert!(q.hist.is_empty());
        assert!(!q.previous(&f), "nothing before it");
        // A song from a list that is gone goes back in front of the playing one.
        q.play(&[3], 0, &f);
        q.started(3, &f);
        assert!(q.previous(&f));
        assert_eq!((q.list.as_slice(), q.now()), (&[1, 3][..], Some(1)));
    }

    /// A refused in-place edit waits for the song's last seconds.
    #[test]
    fn a_refused_edit_waits_for_the_end() {
        let (mut q, f) = playing(3, 0);
        q.insert(&[3], true);
        q.position(1_000, 60_000, true, &f, &[]);
        assert!(q.take_flush() && q.edit_refused());
        q.position(2_000, 60_000, true, &f, &[]);
        assert!(!q.take_flush());
        q.position(58_000, 60_000, true, &f, &[]);
        assert!(q.take_flush());
        assert!(!q.edit_refused(), "then the shell does it the old way");
    }

    /// Another list sets the one playing aside with its song and place; three are kept, one a
    /// list, and one tap swaps back.
    #[test]
    fn playing_something_else_sets_the_list_aside() {
        let f = files(9);
        let album = |n: i64| Place::Album(n, String::new());
        let mut q = Queue::default();
        assert_eq!(
            q.play_from(Some(album(1)), &[1, 2, 3], 1, &f),
            (true, None),
            "nothing to lose"
        );
        q.position(95_000, 200_000, true, &f, &[]);
        assert_eq!(q.play_from(Some(album(1)), &[1, 2, 3], 2, &f), (true, None));
        assert!(q.parked.is_empty(), "the same list again");
        q.play_from(Some(album(1)), &[1, 2, 3], 1, &f);
        q.position(95_000, 200_000, true, &f, &[]);
        let got = q.play_from(Some(album(2)), &[4, 5], 0, &f);
        assert_eq!(got, (true, Some(album(1))));
        assert_eq!(q.take_seek(), 0);
        assert!(q.carry(0, &f));
        assert_eq!((q.now(), q.start, q.take_seek()), (Some(2), 1, 95_000));
        assert_eq!(q.take_seek(), 0, "once");
        assert_eq!(q.src, Some(album(1)));
        assert_eq!(q.parked.len(), 1);
        assert_eq!(q.parked[0].place, album(2));
        for n in 3..7 {
            q.play_from(Some(album(n)), &[6, 7], 0, &f);
        }
        let names: Vec<Place> = q.parked.iter().map(|p| p.place.clone()).collect();
        assert_eq!(names, [album(5), album(4), album(3)]);
        // A last song barely started is nothing to set aside; half heard it is.
        q.play_from(Some(album(6)), &[6], 0, &f);
        assert_eq!(q.play_from(Some(album(7)), &[8], 0, &f).1, None);
        q.position(31_000, 60_000, true, &f, &[]);
        assert_eq!(q.play_from(Some(album(8)), &[9], 0, &f).1, Some(album(7)));
        q.no_park = true;
        q.position(31_000, 60_000, true, &f, &[]);
        assert_eq!(q.play_from(Some(album(9)), &[1, 2], 0, &f).1, None);
    }

    /// Clear is on the Shelf; a list whose songs are all gone leaves it.
    #[test]
    fn clear_can_be_carried_on() {
        let f = files(5);
        let mut q = Queue::default();
        let here = Place::Artist("A".into());
        q.play_from(Some(here.clone()), &[1, 2, 3], 0, &f);
        q.position(40_000, 60_000, true, &f, &[]);
        q.clear();
        assert_eq!((q.src.clone(), q.parked.len()), (None, 1));
        assert!(q.carry(0, &f));
        assert_eq!((q.list.clone(), q.take_seek()), (vec![1, 2, 3], 40_000));
        assert_eq!((q.src.clone(), q.parked.len()), (Some(here), 0));
        q.play_from(None, &[4, 5], 0, &f);
        assert_eq!(q.parked.len(), 1);
        let none = Files::default();
        assert!(!q.carry(0, &none));
        assert!(q.parked.is_empty() && q.now() == Some(4));
        assert!(!q.carry(0, &f));
    }

    /// With the card out, a list plays what is here and stays whole on the Shelf, however often it
    /// is taken up and set aside, over a restart too, until all of it plays.
    #[test]
    fn a_list_with_songs_missing_is_never_cut_down() {
        let all = files(9);
        let mut half = files(9);
        for id in [2, 4] {
            let path = half.path.remove(&id).unwrap();
            half.id.remove(&path);
        }
        let list = Place::Playlist(7, "Mixed".into());
        let other = Place::Album(1, String::new());
        let mut q = Queue::default();
        q.play_from(Some(list.clone()), &[1, 2, 3, 4], 0, &all);
        q.play_from(Some(other.clone()), &[8, 9], 0, &all);
        for _ in 0..3 {
            let i = q.parked.iter().position(|p| p.place == list).unwrap();
            assert!(q.carry(i, &half));
            assert_eq!(q.list, [1, 3], "what is here plays");
            q.position(31_000, 60_000, true, &half, &[]);
            let was = q.play_from(Some(other.clone()), &[8, 9], 0, &half).1;
            assert_eq!(was.as_ref(), Some(&list), "one place, once");
            let on: Vec<&Parked> = q.parked.iter().filter(|p| p.place == list).collect();
            assert_eq!(on.len(), 1);
            assert_eq!(on[0].saved.list, [1, 2, 3, 4], "all of it waits");
        }
        assert!(q.carry(0, &all));
        assert_eq!(q.list, [1, 2, 3, 4]);
        assert!(q.parked.iter().all(|p| p.place != list), "it all plays");
    }

    /// Repeat album laps the album's run of the list; songs added to nothing wait for ▶.
    #[test]
    fn repeat_album_laps_and_an_empty_list_arms() {
        let (mut q, f) = playing(4, 1);
        q.cycle_repeat();
        q.cycle_repeat();
        assert_eq!(q.repeat, REPEAT_ALBUM);
        q.position(59_000, 60_000, true, &f, &[1, 2]);
        assert!(q.take_flush());
        assert_eq!(q.pending, ["/m/2", "/m/1", "/m/2"]);
        let mut q = Queue::default();
        q.insert(&[2, 3], false);
        assert!(q.take_armed() && q.jump(0, &f));
        assert_eq!(q.pending, ["/m/2", "/m/3"]);
        assert!(q.hist.is_empty());
        // The shell can name a playing time while the list is still empty.
        let mut q = Queue {
            repeat: REPEAT_ALBUM,
            ..Default::default()
        };
        q.position(59_000, 60_000, true, &f, &[1, 2]);
        assert!(!q.take_flush());
    }

    /// The playing song, tapped in another list: that list becomes Up Next from it, the song plays
    /// on (no restart, no seek), the edit goes out on the next report, the old list is set aside.
    #[test]
    fn the_playing_song_tapped_elsewhere_plays_on() {
        let f = files(9);
        let album = |n: i64| Place::Album(n, String::new());
        let mut q = Queue::default();
        q.play_from(Some(album(1)), &[1, 2, 3], 1, &f);
        assert!(!q.take_kept(), "a new song starts");
        q.position(40_000, 200_000, true, &f, &[]);
        let (hist, pending) = (q.hist.clone(), q.pending.clone());
        let got = q.play_from(Some(album(2)), &[7, 2, 8, 9], 1, &f);
        assert_eq!(got, (true, Some(album(1))));
        assert!(q.take_kept());
        assert_eq!((q.list.as_slice(), q.idx), (&[7, 2, 8, 9][..], 1));
        assert_eq!(q.take_seek(), 0);
        assert_eq!(q.pos_ms, 40_000, "still 40 s in");
        assert_eq!((&q.hist, &q.pending), (&hist, &pending), "nothing restaged");
        q.position(41_000, 200_000, true, &f, &[]);
        assert!(q.take_flush());
        assert_eq!(q.pending, ["/m/2", "/m/8", "/m/9"]);
        // The same list and row again changes nothing; another song still starts.
        let rev = q.rev;
        q.play_from(Some(album(2)), &[7, 2, 8, 9], 1, &f);
        assert!(q.take_kept() && q.rev == rev);
        q.play_from(Some(album(2)), &[7, 2, 8, 9], 2, &f);
        assert!(!q.take_kept());
        assert_eq!(q.take_seek(), 0);
        assert_eq!(q.pending[q.start], "/m/8");
        // Shuffle on: the song stays the playing row, the rest is dealt behind it.
        q.toggle_shuffle();
        q.play_from(Some(album(3)), &[1, 8, 3, 4, 5], 1, &f);
        assert!(q.take_kept());
        assert_eq!(q.now(), Some(8));
        let mut all = q.list.clone();
        all.sort();
        assert_eq!(all, [1, 3, 4, 5, 8]);
    }
}
