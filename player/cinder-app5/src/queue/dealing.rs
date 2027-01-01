//! The Shuffle button and the shuffle behind every "play these shuffled": the deal, and putting
//! the order back. Joined songs (`glue.rs`) are dealt as one run.

use super::*;

impl Queue {
    /// The Shuffle button: on deals every other song behind the playing one (what has played
    /// last, so nothing is cut and nothing heard comes straight back); off puts the order back.
    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        self.forget_undo();
        self.rev += 1;
        if self.shuffle {
            self.deal();
            self.owed = !self.next().is_empty();
        } else if let Some(order) = self.unshuffled.take() {
            self.undeal(&order);
            self.owed = true;
        }
    }

    pub(super) fn deal(&mut self) {
        if self.list.len() < 3 {
            return;
        }
        if self.unshuffled.is_none() {
            self.unshuffled = Some(self.list.clone());
        }
        let cur = self.idx.min(self.list.len() - 1);
        if self.by != ShuffleBy::Songs || self.has_joins(&self.list) {
            return self.deal_grouped(cur);
        }
        let mut heard = self.list[..cur].to_vec();
        let mut rest = self.list[cur + 1..].to_vec();
        self.fisher(&mut heard);
        self.fisher(&mut rest);
        self.list = std::iter::once(self.list[cur])
            .chain(rest)
            .chain(heard)
            .collect();
        self.idx = 0;
    }

    /// Learn each song's album and artist, so a shuffle by album or artist can group them.
    pub fn sync_keys(&mut self, songs: &[cinder_ui::model::SongRow]) {
        if self.by == ShuffleBy::Songs {
            self.keys.clear();
        } else if self.keys.len() != songs.len() {
            self.keys = songs
                .iter()
                .map(|t| {
                    let row = ShuffleRow {
                        album: shuffle::album_key(t.album_id, t.object_id),
                        artist: shuffle::artist_key(t.group_artist()),
                        disc: t.disc,
                        track: t.track,
                    };
                    (t.object_id, row)
                })
                .collect();
        }
    }

    fn rng(&mut self) -> shuffle::Rng {
        shuffle::Rng::new(self.random(usize::MAX >> 1) as u64)
    }

    /// Mix what is still to come, leaving the playing song where it is. Two songs or more. Kept
    /// songs stay together and in order (a plain mix split them, 12-20), and a song kept with the
    /// playing one stays next.
    pub fn mix(&mut self) -> bool {
        if self.next().len() < 2 {
            return false;
        }
        let was = self.state();
        if self.unshuffled.is_none() {
            self.unshuffled = Some(self.list.clone());
        }
        let pairs = self.joins_in(self.src.as_ref());
        let mut base = self.idx + 1;
        while base < self.list.len() && pairs.get(&self.list[base - 1]) == Some(&self.list[base]) {
            base += 1;
        }
        let mut rest = self.list.split_off(base);
        let by = std::mem::replace(&mut self.by, ShuffleBy::Songs);
        let src = self.src.clone();
        self.deal_ids(&mut rest, src.as_ref());
        self.by = by;
        self.list.extend(rest);
        self.changed();
        self.remember(was);
        true
    }

    /// `ids` dealt by [`Queue::by`], as v0.4's `queue_shuffle`: the playing song (`lead`) first
    /// with its own album or artist behind it, then the rest, then what has played (`heard`
    /// rows, `0..cur`), which a grouped deal still keeps whole.
    fn dealt(&mut self, ids: &[i64], lead: Option<usize>, cur: usize) -> Vec<i64> {
        let rows: Vec<ShuffleRow> = ids
            .iter()
            .map(|id| self.keys.get(id).copied().unwrap_or_default())
            .collect();
        // Joined songs move up behind the one they follow and are dealt as one unit. `at` maps a
        // row of that order back to its place in `ids`.
        let (at, glue) = glue::runs(&self.joins_in(self.src.as_ref()), ids);
        let moved: Vec<ShuffleRow> = at.iter().map(|&i| rows[i]).collect();
        let lead2 = lead.and_then(|l| at.iter().position(|&i| i == l));
        let mut rng = self.rng();
        let (order, by) = shuffle::deal_glued(&moved, &glue, self.by, lead2, &mut rng);
        let order: Vec<usize> = order.into_iter().map(|j| at[j]).collect();
        let own = lead.map(|l| match by {
            ShuffleBy::Albums => rows[l].album,
            _ => rows[l].artist,
        });
        let grouped = matches!(by, ShuffleBy::Albums | ShuffleBy::Artists);
        let same = |i: usize| match (grouped, own, by) {
            (true, Some(k), ShuffleBy::Albums) => rows[i].album == k,
            (true, Some(k), _) => rows[i].artist == k,
            _ => false,
        };
        let (mut head, heard): (Vec<usize>, Vec<usize>) = order
            .into_iter()
            .partition(|&i| Some(i) == lead || i >= cur || same(i));
        head.extend(heard);
        head.into_iter().map(|i| ids[i]).collect()
    }

    /// The joins that hold for a list started from `place`, as `from → to` ids.
    fn joins_in(&self, place: Option<&Place>) -> std::collections::HashMap<i64, i64> {
        glue::holding(&self.links, place)
    }

    /// Whether any join holds between songs of `ids`: only then does a plain shuffle need the
    /// slower dealing, so a library with no joins deals exactly as before.
    fn has_joins(&self, ids: &[i64]) -> bool {
        let pairs = self.joins_in(self.src.as_ref());
        !pairs.is_empty() && {
            let set: std::collections::HashSet<i64> = ids.iter().copied().collect();
            pairs
                .iter()
                .any(|(a, b)| set.contains(a) && set.contains(b))
        }
    }

    /// The joins the screens know of (see `Ui::draw`), as ids; replaces the last set.
    pub fn set_links(&mut self, links: Vec<glue::Link<i64>>) {
        self.links = links;
    }

    fn deal_grouped(&mut self, cur: usize) {
        let ids = std::mem::take(&mut self.list);
        self.list = self.dealt(&ids, Some(cur), cur);
        self.idx = 0;
    }

    /// A list for the Shuffle buttons on pages: every song at random, or by [`Queue::by`]. The
    /// list is about to start from `place`, which decides which scoped joins hold.
    pub fn deal_ids(&mut self, ids: &mut Vec<i64>, place: Option<&Place>) {
        let had = std::mem::replace(&mut self.src, place.cloned());
        let joined = self.has_joins(ids);
        if self.by == ShuffleBy::Songs && !joined {
            self.fisher(ids);
        } else {
            *ids = self.dealt(ids, None, 0);
        }
        self.src = had;
    }

    /// Back to `order`, following the row that is playing. Ranks are per copy of a song; the playing
    /// one is the copy that has the same song after it, when there is one.
    fn undeal(&mut self, order: &[i64]) {
        let mut slots: std::collections::HashMap<i64, std::collections::VecDeque<usize>> =
            Default::default();
        for (i, id) in order.iter().enumerate() {
            slots.entry(*id).or_default().push_back(i);
        }
        let playing = self.idx;
        let pair = self.list.get(playing..playing + 2);
        let mut own = pair.and_then(|p| order.windows(2).position(|w| w == p));
        if let Some(own) = own {
            slots.entry(order[own]).or_default().retain(|s| *s != own);
        }
        let mut rows: Vec<(usize, usize, i64)> = std::mem::take(&mut self.list)
            .into_iter()
            .enumerate()
            .map(|(i, id)| {
                let kept = if i == playing { own.take() } else { None };
                let r = kept.or_else(|| slots.get_mut(&id).and_then(|q| q.pop_front()));
                (r.unwrap_or(order.len() + i), i, id)
            })
            .collect();
        rows.sort_by_key(|r| r.0);
        self.idx = rows.iter().position(|r| r.1 == playing).unwrap_or(0);
        self.list = rows.into_iter().map(|r| r.2).collect();
    }
}
