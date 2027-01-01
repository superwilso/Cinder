//! A rebuilt Sony database gives the same files new ids, while Up Next, the lists set aside, the
//! history and the pins hold ids. Left alone they would name, and play, other songs. As the new
//! library comes in, each id moves to its file's new one, and a song whose file is gone leaves.
//! Across a restart the old library is gone. See `resume::paths` for saved lists.

use super::Queue;
use crate::backend::Files;
use crate::moods::Mix;
use crate::shelf::Place;
use cinder_ui::model::SongRow;
use std::collections::HashMap;

/// Where each id of the old library went.
pub struct Moves {
    songs: HashMap<i64, i64>,
    albums: HashMap<i64, i64>,
}

impl Moves {
    /// A missing file alone is harmless only while its old id is vacant. A replacement
    /// at that id must never inherit a queue entry, even if all other ids stayed put.
    pub fn between(old: (&Files, &[SongRow]), new: (&Files, &[SongRow])) -> Option<Moves> {
        let to = |p: &String| new.0.id.get(p).copied();
        if old.0.path.iter().all(|(id, p)| match to(p) {
            Some(n) => n == *id,
            None => !new.0.path.contains_key(id),
        }) {
            return None;
        }
        let songs: HashMap<i64, i64> = (old.0.path.iter())
            .filter_map(|(id, p)| Some((*id, to(p)?)))
            .collect();
        let album = |s: &SongRow| {
            let row = new.0.song.get(songs.get(&s.object_id)?)?;
            Some((s.album_id, new.1.get(*row)?.album_id))
        };
        let albums = old.1.iter().filter_map(album).collect();
        Some(Moves { songs, albums })
    }

    /// The same songs in the same order; the place follows the one it was on.
    fn list(&self, list: &mut Vec<i64>, idx: &mut usize) {
        let here = |i: &&i64| self.songs.contains_key(i);
        *idx = list.iter().take(*idx).filter(here).count();
        self.ids(list);
        *idx = (*idx).min(list.len().saturating_sub(1));
    }

    fn ids(&self, list: &mut Vec<i64>) {
        *list = list
            .iter()
            .filter_map(|i| self.songs.get(i).copied())
            .collect();
    }

    /// An id with nothing behind it any more becomes 0, which no song or album has.
    pub fn place(&self, p: &mut Place) {
        let (from, to) = match p {
            Place::Album(id, _) => (id, &self.albums),
            Place::Moment(id, _) | Place::Mix(Mix::Similar(id)) => (id, &self.songs),
            _ => return,
        };
        *from = to.get(from).copied().unwrap_or(0);
    }
}

impl Queue {
    pub fn renumber(&mut self, m: &Moves) {
        if self.now().is_some_and(|id| !m.songs.contains_key(&id)) {
            // The cursor falls on a neighbour. Neither the old clock nor a queued
            // seek belongs to that file, including after USB hands the list back.
            self.start_at(0);
            self.dur_ms = 0;
        }
        m.list(&mut self.list, &mut self.idx);
        m.ids(&mut self.hist);
        if let Some(pre) = &mut self.unshuffled {
            m.ids(pre);
        }
        if let Some(p) = &mut self.src {
            m.place(p);
        }
        self.from = None; // the old numbers'
        for p in &mut self.parked {
            m.place(&mut p.place);
            if p.original.is_some() {
                // Held for its missing files: they stay as 0, so it keeps its length and place.
                let to = |i: &mut i64| *i = m.songs.get(i).copied().unwrap_or(0);
                p.saved.list.iter_mut().for_each(to);
            } else {
                m.list(&mut p.saved.list, &mut p.saved.idx);
            }
            if let Some(pre) = &mut p.saved.unshuffled {
                m.ids(pre);
            }
            p.saved.song = m.songs.get(&p.saved.song).copied().unwrap_or(0);
            p.saved.glue.clear();
        }
        self.parked.retain(|p| !p.saved.list.is_empty());
        // Worked out from the old ids: made again from the new library, or not worth keeping.
        self.keys.clear();
        self.glue.clear();
        self.again = None;
        self.forget_undo();
        // What a start without the card found is still not the list to save.
        let short = self.short == Some(self.rev);
        self.rev += 1;
        if short {
            self.short = Some(self.rev);
        }
        self.shelf_rev += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resume::Saved;
    use crate::shelf::Parked;

    /// A library whose file `/m/k` has the id `ids[k]`, two songs to an album.
    fn library(ids: &[(i64, i64)]) -> (Files, Vec<SongRow>) {
        let mut f = Files::default();
        let mut rows = Vec::new();
        for (row, (file, id)) in ids.iter().enumerate() {
            f.path.insert(*id, format!("/m/{file}"));
            f.id.insert(format!("/m/{file}"), *id);
            f.song.insert(*id, row);
            rows.push(SongRow {
                object_id: *id,
                album_id: id * 10,
                ..Default::default()
            });
        }
        (f, rows)
    }

    #[test]
    fn a_rebuilt_database_keeps_up_next_on_its_songs() {
        let old = library(&[(1, 1), (2, 2), (3, 3), (4, 4)]);
        // File 1 is gone; the others moved round, so every old id but 1 names another song now.
        let new = library(&[(2, 4), (3, 2), (4, 3)]);
        let m = Moves::between((&old.0, &old.1), (&new.0, &new.1)).unwrap();
        let mut q = Queue::default();
        assert!(q.play(&[1, 2, 3, 4], 2, &old.0));
        q.hist = vec![1, 4];
        q.src = Some(Place::Album(30, "Three".into()));
        q.parked = vec![Parked {
            place: Place::Moment(1, 5),
            keep: false,
            original: None,
            saved: Saved {
                list: vec![4, 1],
                song: 4,
                ..Default::default()
            },
        }];
        let rev = (q.rev, q.shelf_rev);
        q.renumber(&m);
        assert_eq!(
            (&q.list[..], q.idx),
            (&[4, 2, 3][..], 1),
            "files 2, 3, 4; on 3"
        );
        assert_eq!(new.0.path[&q.now().unwrap()], "/m/3");
        assert_eq!(q.hist, [3]);
        assert_eq!(q.src, Some(Place::Album(20, "Three".into())));
        assert_eq!(q.parked[0].place, Place::Moment(0, 5));
        assert_eq!(
            (&q.parked[0].saved.list[..], q.parked[0].saved.song),
            (&[3][..], 3)
        );
        assert!(q.rev > rev.0 && q.shelf_rev > rev.1, "both are saved again");
    }

    /// A list held for an absent card stays through a rebuild of the database.
    #[test]
    fn a_renumbering_keeps_the_absent_cards_shelf_list() {
        let (old, new) = (library(&[(1, 1)]), library(&[(1, 2)]));
        let m = Moves::between((&old.0, &old.1), (&new.0, &new.1)).unwrap();
        let mut q = Queue::default();
        q.parked.push(Parked {
            place: Place::UpNext,
            keep: false,
            original: Some("place=upnext\nctx=7,8\nidx=2\n".into()),
            saved: Saved {
                list: vec![0, 0],
                idx: 1,
                ..Default::default()
            },
        });
        q.renumber(&m);
        assert_eq!(q.parked.len(), 1, "gone from the Shelf");
        assert_eq!(
            (&q.parked[0].saved.list[..], q.parked[0].saved.idx),
            (&[0, 0][..], 1)
        );
    }

    /// Up Next found only in part at a start is still not the list to save after a renumbering.
    #[test]
    fn a_renumbering_does_not_make_a_part_found_up_next_the_saved_one() {
        let (old, new) = (library(&[(1, 1)]), library(&[(1, 2)]));
        let m = Moves::between((&old.0, &old.1), (&new.0, &new.1)).unwrap();
        let mut q = Queue::default();
        assert!(q.play(&[1], 0, &old.0));
        q.short = Some(q.rev);
        q.renumber(&m);
        assert_eq!(q.short, Some(q.rev));
    }

    #[test]
    fn a_library_that_kept_its_ids_moves_nothing() {
        let old = library(&[(1, 1), (2, 2)]);
        // A song came, another left: no id changed hands.
        let new = library(&[(2, 2), (3, 3)]);
        assert!(Moves::between((&old.0, &old.1), (&new.0, &new.1)).is_none());
        let none = (Files::default(), Vec::new());
        assert!(Moves::between((&none.0, &none.1), (&new.0, &new.1)).is_none());
    }

    #[test]
    fn removing_the_current_file_never_gives_its_place_to_another_song() {
        let old = library(&[(1, 1), (2, 2), (3, 3)]);
        for new in [
            library(&[(1, 1), (3, 3)]),         // deleted during USB storage
            library(&[(1, 1), (4, 2), (3, 3)]), // the only change is who owns id 2
            library(&[(1, 3), (3, 1)]),         // a rebuild also moved the neighbours
        ] {
            let mut q = Queue::default();
            assert!(q.play(&[1, 2, 3], 1, &old.0));
            q.start_at(61_000);
            q.rearm();
            if let Some(m) = Moves::between((&old.0, &old.1), (&new.0, &new.1)) {
                q.renumber(&m);
            }
            assert!(q.take_resume(&new.0));
            assert_eq!(q.pending, ["/m/3"]);
            assert_eq!(q.now(), Some(new.0.id["/m/3"]));
            assert_eq!((q.position_ms(), q.take_seek()), (0, 0));
        }
    }
}
