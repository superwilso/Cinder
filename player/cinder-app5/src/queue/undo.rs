//! Undo: the last changes to Up Next, newest first. The button on the Up Next page, the queue
//! card and the kept tap's toast all take back from here. Another list, Shuffle, a renumbering
//! and a restart empty it: it is not saved.

use super::*;

/// How many changes can be taken back.
const UNDOS: usize = 10;

/// Up Next as it stood before a change.
pub(super) struct State {
    list: Vec<i64>,
    idx: usize,
    unshuffled: Option<Vec<i64>>,
    glue: String,
    armed: bool,
    src: Option<Place>,
    from: Option<(usize, i64)>,
    keep: bool,
    parked: Vec<Parked>,
    /// What the change put on the Shelf. Only this and what it took off are put right again:
    /// a card that came or went since is left alone.
    added: Vec<Parked>,
}

/// The same card, whatever was done to it since.
fn card(a: &Parked, b: &Parked) -> bool {
    a.place == b.place && a.saved == b.saved
}

impl Queue {
    /// Taken before a change, for [`Queue::remember`].
    pub(super) fn state(&self) -> State {
        State {
            list: self.list.clone(),
            idx: self.idx,
            unshuffled: self.unshuffled.clone(),
            glue: self.glue.clone(),
            armed: self.armed,
            src: self.src.clone(),
            from: self.from,
            keep: self.keep,
            parked: self.parked.clone(),
            added: Vec::new(),
        }
    }

    /// The change since `was` is done: keep it, if it changed anything.
    pub(super) fn remember(&mut self, mut was: State) {
        let now = &self.parked;
        was.added = (now.iter())
            .filter(|p| !was.parked.iter().any(|w| card(w, p)))
            .cloned()
            .collect();
        // Only what the change took off is kept.
        was.parked.retain(|w| !now.iter().any(|p| card(w, p)));
        let same = was.list == self.list
            && was.idx == self.idx
            && was.src == self.src
            && was.added.is_empty()
            && was.parked.is_empty();
        if same {
            return;
        }
        if self.undos.len() == UNDOS {
            self.undos.pop_front();
        }
        self.undos.push_back(was);
        self.pushes += 1;
    }

    pub fn can_undo(&self) -> bool {
        !self.undos.is_empty()
    }

    /// Goes up with every change kept: did that tap make one?
    pub fn undo_pushes(&self) -> u64 {
        self.pushes
    }

    pub(super) fn forget_undo(&mut self) {
        self.undos.clear();
    }

    /// Take back the newest change. The playing song plays on, never restarted and never cut.
    pub fn undo(&mut self) -> bool {
        let Some(mut u) = self.undos.pop_back() else {
            return false;
        };
        // An unstarted list is not playing.
        let playing = self.now().filter(|_| !self.armed);
        if let Some(song) = playing {
            let at = u.idx.min(u.list.len());
            let found = (u.list.iter().skip(at).position(|x| *x == song))
                .map(|i| i + at)
                .or_else(|| u.list.iter().position(|x| *x == song));
            u.idx = found.unwrap_or_else(|| {
                // Not in the old list: straight after where that stood, so what was to come then
                // still comes after it.
                let at = (u.idx + 1).min(u.list.len());
                if let Some(pre) = &mut u.unshuffled {
                    let was = u.list.get(u.idx);
                    let j = pre.iter().position(|p| Some(p) == was);
                    pre.insert(j.map_or(pre.len(), |j| j + 1), song);
                }
                u.list.insert(at, song);
                at
            });
            u.armed = false;
        }
        (self.list, self.idx, self.unshuffled) = (u.list, u.idx, u.unshuffled);
        (self.glue, self.armed) = (u.glue, u.armed);
        (self.src, self.from) = (u.src, u.from);
        // Keep or Stop keeping on the card since goes back with the list.
        let mut keep = u.keep;
        let own = self.src.clone().unwrap_or(Place::UpNext);
        self.parked.retain(|p| {
            let put = u.added.iter().any(|a| card(a, p));
            if put && own.same(&p.place) {
                keep = p.keep;
            }
            !put
        });
        self.keep = keep;
        for mut p in u.parked {
            if !self.parked.iter().any(|q| q.place.same(&p.place)) {
                p.keep &= self.kept_lists() < KEPT_MAX;
                self.parked.push(p);
            }
        }
        self.trim();
        self.shelf_rev += 1;
        if self.armed || self.list.is_empty() {
            self.rev += 1;
        } else {
            self.changed();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(n: i64) -> Files {
        Files {
            path: (1..=n).map(|i| (i, format!("/m/{i}"))).collect(),
            ..Default::default()
        }
    }

    fn album(n: i64) -> Place {
        Place::Album(n, String::new())
    }

    /// Album 1, songs 1 to `n`, playing row `at`.
    fn playing(n: i64, at: usize) -> (Queue, Files) {
        let f = files(40);
        let mut q = Queue::default();
        q.play_from(Some(album(1)), &(1..=n).collect::<Vec<_>>(), at, &f);
        (q, f)
    }

    #[test]
    fn ten_changes_come_back_and_an_eleventh_drops_the_oldest() {
        let (mut q, _) = playing(3, 0);
        let first = q.list.clone();
        for id in 11..21 {
            q.insert(&[id], false);
        }
        for _ in 0..10 {
            assert!(q.undo());
        }
        assert_eq!((q.list.clone(), q.idx, q.can_undo()), (first, 0, false));
        assert!(!q.undo(), "nothing left");
        for id in 11..22 {
            q.insert(&[id], false);
        }
        while q.undo() {}
        assert_eq!(q.list, [1, 2, 3, 11], "the first of eleven stays");
    }

    /// Each kind of change is one step; one that changes nothing is none.
    #[test]
    fn only_a_real_change_is_kept() {
        let (mut q, _) = playing(5, 0);
        q.insert(&[], true);
        q.shift(0, 0);
        q.shift(0, 9);
        assert_eq!(q.remove(9), None);
        assert!(!q.can_undo());
        q.shift(0, 2);
        q.remove(0);
        assert!(q.mix());
        q.clear();
        q.clear();
        let mut n = 0;
        while q.undo() {
            n += 1;
        }
        assert!((3..=4).contains(&n), "a mix can deal the same order: {n}");
        assert_eq!(q.list, [1, 2, 3, 4, 5]);
    }

    #[test]
    fn the_playing_song_plays_on_after_the_list_moved_on() {
        let (mut q, f) = playing(5, 0);
        q.remove(3);
        q.position(1_000, 200_000, true, &f, &[]);
        assert!(q.take_flush());
        q.started(3, &f);
        let pending = q.pending.clone();
        assert!(q.undo());
        assert_eq!((q.list.as_slice(), q.idx), (&[1, 2, 3, 4, 5][..], 2));
        assert_eq!((q.take_seek(), &q.pending), (0, &pending), "not restarted");
        // The edit goes to the service as any other.
        q.position(5_000, 200_000, true, &f, &[]);
        assert!(q.take_flush());
        assert_eq!(q.pending, ["/m/3", "/m/4", "/m/5"]);
        // A song the undone change added: it stays, straight after the old place.
        q.toggle_shuffle();
        q.toggle_shuffle();
        q.insert(&[9], true);
        q.started(9, &f);
        assert!(q.undo());
        assert_eq!(
            (q.list.as_slice(), q.now()),
            (&[1, 2, 3, 9, 4, 5][..], Some(9))
        );
    }

    /// A song twice in the list: the copy at or after the old place.
    #[test]
    fn the_playing_song_is_found_at_or_after_the_old_place() {
        let f = files(9);
        let mut q = Queue::default();
        q.play(&[2, 1, 2, 3], 1, &f);
        q.insert(&[4], false);
        q.started(2, &f);
        assert!(q.undo());
        assert_eq!((q.idx, q.now()), (2, Some(2)));
    }

    #[test]
    fn clear_is_taken_back_with_its_card_and_no_other() {
        let (mut q, f) = playing(3, 0);
        q.play_from(Some(album(2)), &[7, 8, 9], 0, &f);
        q.clear();
        assert_eq!(q.parked.len(), 2);
        assert!(q.undo());
        assert_eq!(
            (q.list.as_slice(), q.src.clone()),
            (&[7, 8, 9][..], Some(album(2)))
        );
        assert_eq!(q.parked.len(), 1);
        assert_eq!(q.parked[0].place, album(1), "the older card stays");
        // A card the listener took off since stays off.
        q.clear();
        q.drop_parked(1);
        assert!(q.undo());
        assert!(q.parked.is_empty());
    }

    #[test]
    fn a_kept_tap_is_taken_back_with_its_shelf_card() {
        let (mut q, f) = playing(3, 1);
        q.position(40_000, 200_000, true, &f, &[]);
        assert!(!q.can_undo());
        q.play_from(Some(album(2)), &[7, 2, 8, 9], 1, &f);
        let pending = q.pending.clone();
        assert!(q.undo());
        assert_eq!((q.list.as_slice(), q.idx), (&[1, 2, 3][..], 1));
        assert_eq!((q.src.clone(), q.parked.len()), (Some(album(1)), 0));
        assert_eq!((q.take_seek(), q.pos_ms, &q.pending), (0, 40_000, &pending));
        // The same list and row again is no change.
        q.play_from(Some(album(1)), &[1, 2, 3], 1, &f);
        assert!(q.take_kept() && !q.can_undo());
    }

    /// Songs added to nothing, then taken back: nothing again.
    #[test]
    fn an_unstarted_list_is_taken_back_whole() {
        let mut q = Queue::default();
        q.insert(&[1, 2], false);
        assert!(q.undo());
        assert!(q.list.is_empty() && !q.take_armed());
    }

    #[test]
    fn another_list_shuffle_and_carry_on_empty_it() {
        let (mut q, f) = playing(3, 0);
        q.insert(&[9], false);
        q.play_from(Some(album(2)), &[7, 8], 0, &f);
        assert!(!q.can_undo(), "a new list");
        q.insert(&[9], false);
        q.toggle_shuffle();
        assert!(!q.can_undo(), "Shuffle");
        q.insert(&[9], false);
        assert!(q.carry(0, &f));
        assert!(!q.can_undo(), "carried on");
        q.insert(&[9], false);
        q.restore(crate::resume::parse("ctx=1,2\nidx=0\n", ""));
        assert!(!q.can_undo(), "a restart");
    }
}
