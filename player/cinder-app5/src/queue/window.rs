//! A large queue lives in Cinder as song IDs. PlayerService gets at most MAX
//! paths per handoff, including the playing song when its list is edited.
use super::*;

// Leave enough songs for rapid skips and a refused mid-song edit to retry.
const LOOKAHEAD: usize = 16;

impl Queue {
    pub(super) fn set_window(&mut self, from: usize, paths: Vec<String>) {
        self.refill_at =
            (paths.len() == MAX && from + MAX < self.list.len()).then_some(from + MAX - LOOKAHEAD);
        self.pending = paths;
    }

    /// Keep the old amount of back history around a direct tap. The index
    /// given to the service counts paths in this window, not global rows.
    pub(super) fn start_window(&mut self, files: &Files) {
        let from = self
            .idx
            .saturating_sub(MAX / 4)
            .min(self.list.len().saturating_sub(MAX));
        let paths = self.paths(from, files);
        let mut last = None;
        let mut count: usize = 0;
        for id in &self.list[from..=self.idx] {
            if let Some(path) = files.path.get(id) {
                if last != Some(path) {
                    count += 1;
                    last = Some(path);
                }
            }
        }
        self.start = count.saturating_sub(1);
        self.set_window(from, paths);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(n: i64) -> (Vec<i64>, Files) {
        let ids: Vec<_> = (1..=n).collect();
        let files = Files {
            path: ids.iter().map(|&id| (id, format!("/music/{id}"))).collect(),
            id: ids.iter().map(|&id| (format!("/music/{id}"), id)).collect(),
            ..Default::default()
        };
        (ids, files)
    }

    // Drive track changes from the service's own copy. Feeding the expected
    // list directly would miss a queue that silently ends after 512 songs.
    fn listen(q: &mut Queue, files: &Files, expected: &[i64]) {
        let mut service = q.pending.clone();
        let mut i = q.start;
        for &id in expected {
            assert!(service.len() <= MAX);
            assert_eq!(service.get(i), files.path.get(&id));
            q.service_track(&service[i], files);
            assert_eq!(q.now(), Some(id));
            q.position(1_000, 180_000, true, files, &[]);
            if q.take_flush() {
                assert_eq!(q.pending[q.start], service[i]);
                service.clone_from(&q.pending);
                i = q.start;
            }
            i += 1;
        }
        assert_eq!(i, service.len());
        assert!(q.on_last());
    }

    #[test]
    fn full_library_song_and_album_shuffles_reach_the_last_song() {
        let (all, f) = library(5_000);
        for by in [ShuffleBy::Songs, ShuffleBy::Albums] {
            let mut q = Queue {
                by,
                seed: 42,
                ..Default::default()
            };
            q.keys = all
                .iter()
                .map(|&id| {
                    let album = (id - 1) / 10 + 1;
                    (
                        id,
                        ShuffleRow {
                            album: shuffle::album_key(album, id),
                            artist: album as u64,
                            disc: 1,
                            track: ((id - 1) % 10 + 1) as i32,
                        },
                    )
                })
                .collect();
            let mut ids = all.clone();
            q.deal_ids(&mut ids, None);
            assert_ne!(ids, all);
            if by == ShuffleBy::Albums {
                for album in ids.as_chunks::<10>().0 {
                    assert_eq!(album[0] % 10, 1);
                    assert!(album.windows(2).all(|p| p[1] == p[0] + 1));
                }
            }
            assert!(q.play(&ids, 0, &f));
            let mut ordered = q.list.clone();
            ordered.sort_unstable();
            assert_eq!(ordered, all);
            listen(&mut q, &f, &ids);
            assert!(q.lap_all(&f));
            assert_eq!(q.pending[0], f.path[&ids[0]]);
        }
    }

    #[test]
    fn late_jump_resume_and_pending_edits_keep_the_tail() {
        let (ids, f) = library(2050);
        let mut q = Queue::default();
        assert!(q.play(&ids, 0, &f));
        assert!(q.jump(1099, &f));
        assert_eq!(q.pending[q.start], f.path[&1100]);
        let saved = crate::resume::parse(
            &crate::resume::encode(&q),
            &crate::resume::encode_pos(1100, 1000),
        );
        let mut back = Queue::default();
        back.restore(saved);
        assert!(back.take_resume(&f));
        back.insert(&[9], true);
        assert!(back.skip(&f));
        let mut rest = vec![9];
        rest.extend_from_slice(&ids[1100..]);
        listen(&mut back, &f, &rest);
    }

    #[test]
    fn a_refused_refill_retries_without_skipping_a_track() {
        let (ids, f) = library(MAX as i64 + 1);
        let mut q = Queue::default();
        q.play(&ids, 0, &f);
        for (i, &id) in ids[..MAX].iter().enumerate() {
            q.started(id, &f);
            q.position(1000, 60000, true, &f, &[]);
            if q.take_flush() {
                assert!(q.edit_refused());
                q.position(2000, 60000, true, &f, &[]);
                assert!(!q.take_flush());
                q.position(59000, 60000, true, &f, &[]);
                assert!(q.take_flush());
                assert_eq!(q.pending[0], f.path[&id]);
                listen(&mut q, &f, &ids[i..]);
                return;
            }
        }
        panic!("missing refill");
    }
}
