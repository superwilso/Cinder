//! A database rebuild while Cinder is off can give every song a different number.
//! Keep the numeric lines for v0.4 and add one comment per list. Each entry binds
//! the old id to the same stable 64-bit path key the cover cache uses. Full paths
//! would add hundreds of KB to each save of a shuffled library. A moved file is
//! treated as missing, never matched by title or by a reused id.

use super::Saved;
use crate::backend::Files;
use cinder_core::art_cache::key_of;
use std::collections::HashMap;
use std::fmt::Write;

const PREFIX: &str = "#files=";

/// Built on the backend once per library, outside the queue lock.
#[derive(Default)]
pub struct Keys(HashMap<i64, u64>);

impl Keys {
    pub fn new(files: &Files) -> Self {
        Self(files.path.iter().map(|(&id, p)| (id, key_of(p))).collect())
    }

    /// The song whose file has `key`; None when it is not here, or two have it.
    pub fn song(&self, key: u64) -> Option<i64> {
        let mut had = self.0.iter().filter(|(_, k)| **k == key);
        let id = *had.next()?.0;
        had.next().is_none().then_some(id)
    }

    pub fn append(&self, body: &mut String, list: &[i64], history: &[i64]) {
        if self.0.is_empty() {
            return;
        }
        body.push_str(PREFIX);
        for id in list.iter().chain(history) {
            if let Some(key) = self.0.get(id) {
                let _ = write!(body, "{id}:{key:016x},");
            }
        }
        body.push('\n');
    }
}

/// Build the reverse lookup only while reading the files. A key with two
/// candidates is unusable, even if one candidate has the old id.
pub struct Reader<'a> {
    files: &'a Files,
    ids: HashMap<u64, i64>,
}

impl<'a> Reader<'a> {
    pub fn new(files: &'a Files) -> Self {
        let mut ids = HashMap::with_capacity(files.path.len());
        for (&id, path) in &files.path {
            ids.entry(key_of(path)).and_modify(|n| *n = 0).or_insert(id);
        }
        Self { files, ids }
    }

    pub fn complete(&self, list: &[i64]) -> bool {
        list.iter().all(|id| self.files.path.contains_key(id))
    }

    fn bindings(&self, body: &str) -> Option<HashMap<i64, i64>> {
        let line = body.lines().find_map(|l| l.strip_prefix(PREFIX))?;
        let mut ids = HashMap::new();
        for entry in line.split(',') {
            let Some((old, key)) = entry.split_once(':') else {
                continue;
            };
            let Ok(old) = old.parse::<i64>() else {
                continue;
            };
            let new = u64::from_str_radix(key, 16)
                .ok()
                .filter(|_| key.len() == 16)
                .and_then(|k| self.ids.get(&k).copied())
                .unwrap_or(0);
            ids.entry(old)
                .and_modify(|n| {
                    if *n != new {
                        *n = 0
                    }
                })
                .or_insert(new);
        }
        Some(ids)
    }

    /// Zero is no song. Saved::fit drops those entries and counts surviving
    /// occurrences before the cursor, including repeated copies of the same song.
    pub fn read(&self, seq: &str, pos: &str) -> Saved {
        let mut s = super::parse(seq, pos);
        let list = self.bindings(seq);
        // The two files are replaced separately. A position can come from a
        // different generation of the database than the sequence.
        if let Some(ids) = self.bindings(pos).as_ref().or(list.as_ref()) {
            s.song = ids.get(&s.song).copied().unwrap_or(0);
        }
        if let Some(ids) = list {
            let lookup = |id: &i64| ids.get(id).copied().unwrap_or(0);
            for id in s.list.iter_mut().chain(&mut s.hist) {
                let new = lookup(id);
                if new != *id {
                    s.glue.clear();
                }
                *id = new;
            }
            if let Some(pre) = &mut s.unshuffled {
                *pre = pre.iter().map(lookup).filter(|id| *id != 0).collect();
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        queue::Queue,
        resume,
        shelf::{self, Place},
    };

    fn files(paths: &[(i64, &str)]) -> Files {
        Files {
            path: paths.iter().map(|&(id, p)| (id, p.to_owned())).collect(),
            ..Default::default()
        }
    }

    fn before() -> (Files, Queue) {
        let old = files(&[(1, "/a/one"), (2, "/b/two"), (3, "/c/三")]);
        let mut q = Queue::default();
        q.file_keys = Keys::new(&old);
        // Pause on the second occurrence. The unshuffle order and history
        // must follow the files too, including a repeated song.
        q.restore(resume::parse(
            "ctx=2,1,2,3\nidx=2\npre=1,2,3,2\nhist=3,1\n",
            "track=2\npos=61000\n",
        ));
        (old, q)
    }

    #[test]
    fn the_second_copy_and_its_time_survive_a_rebuild_while_off() {
        let (_, q) = before();
        let seq = resume::encode(&q);
        let mut pos = resume::encode_pos(2, 61_000);
        q.file_keys.append(&mut pos, &[2], &[]);
        let new = files(&[(1, "/b/two"), (2, "/a/one"), (7, "/c/三")]);
        let mut saved = Reader::new(&new).read(&seq, &pos);
        saved.fit(&new);
        assert_eq!(saved.list, [1, 2, 1, 7]);
        assert_eq!(saved.hist, [7, 2]);
        assert_eq!(saved.unshuffled, Some(vec![2, 1, 7, 1]));
        let mut back = Queue::default();
        back.restore(saved);
        assert!(back.take_resume(&new));
        assert_eq!(back.pending, ["/b/two", "/c/三"]);
        assert_eq!(back.position_ms(), 61_000);

        // The old reader ignores comments and still sees the original numbers.
        let legacy = resume::parse(&seq, &pos);
        assert_eq!(legacy.list, [2, 1, 2, 3]);
        assert_eq!((legacy.song, legacy.pos_ms), (2, 61_000));
    }

    #[test]
    fn the_shelf_carries_on_with_the_same_file_after_a_restart() {
        let (old, mut q) = before();
        assert!(q.play_from(Some(Place::Search), &[3], 0, &old).0);
        let body = shelf::encode(&q);
        let new = files(&[(1, "/b/two"), (2, "/a/one"), (7, "/c/三")]);
        let mut back = Queue::default();
        (back.src, back.parked) = shelf::decode(&body, &Reader::new(&new));
        assert!(back.carry(0, &new));
        assert_eq!(back.pending[back.start], "/b/two");
        assert_eq!((back.idx, back.take_seek()), (2, 61_000));
    }

    #[test]
    fn a_new_internal_list_leaves_the_absent_cards_shelf_list_alone() {
        let (old, mut q) = before();
        assert!(q.play_from(Some(Place::Search), &[3], 0, &old).0);
        let internal = files(&[(4, "/internal/four")]);
        for keys in [Keys::default(), Keys::new(&old)] {
            q.file_keys = keys;
            let body = shelf::encode(&q);
            let mut away = Queue::default();
            away.file_keys = Keys::new(&internal);
            (_, away.parked) = shelf::decode(&body, &Reader::new(&internal));
            assert!(away.play_from(Some(Place::Lyrics), &[4], 0, &internal).0);

            let mut back = Queue::default();
            (_, back.parked) = shelf::decode(&shelf::encode(&away), &Reader::new(&old));
            assert!(back.carry(0, &old));
            assert_eq!(back.list, [2, 1, 2, 3]);
            assert_eq!((back.idx, back.take_seek()), (2, 61_000));
        }
    }

    /// The card's list set aside, read at a start without the card.
    fn away() -> (Files, Files, Queue) {
        let (old, mut q) = before();
        assert!(q.play_from(Some(Place::Search), &[3], 0, &old).0);
        let internal = files(&[(4, "/internal/four")]);
        let mut away = Queue::default();
        (_, away.parked) = shelf::decode(&shelf::encode(&q), &Reader::new(&internal));
        (old, internal, away)
    }

    #[test]
    fn carrying_on_with_the_card_out_keeps_the_list() {
        let (_, internal, mut q) = away();
        assert!(!q.carry(0, &internal));
        assert_eq!(q.parked.len(), 1, "gone from the Shelf");
    }

    #[test]
    fn a_card_that_came_late_carries_on() {
        let (old, _, mut q) = away();
        assert!(q.carry(0, &old), "the card is there now");
        assert_eq!(q.pending[q.start], "/b/two");
        assert_eq!((q.idx, q.take_seek()), (2, 61_000));
    }

    #[test]
    fn a_moved_or_ambiguous_path_never_falls_back_to_a_reused_id() {
        let (_, q) = before();
        let seq = resume::encode(&q);
        for other in ["/different/two", "/b/two"] {
            let new = files(&[
                (1, "/a/one"),
                (2, "/someone/else"),
                (3, "/c/三"),
                (4, other),
                (5, other),
            ]);
            let mut saved = Reader::new(&new).read(&seq, "track=2\npos=61000\n");
            saved.fit(&new);
            assert_eq!(saved.list, [1, 3]);
            assert_eq!(saved.unshuffled, Some(vec![1, 3]));
            assert_eq!((saved.idx, saved.pos_ms), (1, 0));
        }
    }

    #[test]
    fn separate_position_writes_follow_their_own_file() {
        let (_, q) = before();
        let seq = resume::encode(&q);
        let new = files(&[(2, "/a/one"), (1, "/b/two"), (3, "/c/三")]);
        let mut pos = resume::encode_pos(2, 7_000);
        Keys::new(&new).append(&mut pos, &[2], &[]);
        let paths = Reader::new(&new);
        let mut saved = paths.read(&seq, &pos);
        saved.fit(&new);
        assert_eq!((saved.idx, saved.song, saved.pos_ms), (1, 2, 7_000));
        let mut damaged = paths.read("ctx=2,1\n#files=2:broken,1:0,\n", &pos);
        damaged.fit(&new);
        assert!(damaged.list.is_empty());
        let mut old = paths.read("ctx=2,1\n", "track=1\npos=4000\n");
        old.fit(&new);
        assert_eq!((old.idx, old.pos_ms), (1, 4_000));
    }
}
