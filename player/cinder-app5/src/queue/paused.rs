//! ▷ while the service is paused: it sends no callback, so the queue names the next song itself.

use super::*;

impl Queue {
    /// ▷ while paused, when the service steps itself: PlayerService sends no callback for a paused
    /// skip, so nothing would name the new song until the next poll caught up (12-20: the first
    /// press showed nothing). The list's next row is where it lands; a wrong guess is put right
    /// by `started` when the service does report. The file to show, or None past the end.
    pub fn step_paused(&mut self, files: &Files) -> Option<String> {
        let id = *self.list.get(self.idx + 1).filter(|_| !self.resume)?;
        self.started(id, files);
        files.path.get(&id).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A paused ▷ gets no callback from the service, so the queue names the next row itself.
    #[test]
    fn a_paused_skip_names_the_next_song_at_once() {
        let f = Files {
            path: (1..=3).map(|i| (i, format!("/m/{i}"))).collect(),
            ..Default::default()
        };
        let mut q = Queue::default();
        assert!(q.play(&[1, 2, 3], 0, &f));
        assert!(!q.skip(&f));
        assert_eq!(q.step_paused(&f).as_deref(), Some("/m/2"));
        assert_eq!(q.now(), Some(2));
        // The service's own report of the same song moves nothing more.
        q.started(2, &f);
        assert_eq!((q.now(), q.hist.as_slice()), (Some(2), &[1][..]));
        q.started(3, &f);
        assert_eq!(q.step_paused(&f), None, "nothing past the last row");
    }
}
