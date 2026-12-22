//! The queue, position and Shelf survive a restart. The shell updates the latest desired
//! contents. Only a successful atomic replacement can mark that version clean.

use crate::{queue::Queue, resume, shelf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub(super) static KEEP: Mutex<Option<Keep>> = Mutex::new(None);
/// Serialise the backend with the shell's synchronous shutdown flush and reload. Never
/// held by the position callback or the UI. No filesystem work under KEEP or the queue lock.
pub(super) static WRITER: Mutex<()> = Mutex::new(());

struct File {
    path: String,
    body: Arc<str>,
    dirty: bool,
}

impl File {
    fn set(&mut self, body: String) {
        if self.body.as_ref() != body {
            self.body = body.into();
            self.dirty = true;
        }
    }

    fn saved(&mut self, written: &Arc<str>) {
        if Arc::ptr_eq(written, &self.body) {
            self.dirty = false;
        }
    }
}

pub(super) struct Keep {
    files: [File; 3],
    rev: u64,
    shelf_rev: u64,
    at: Instant,
    queued: bool,
}

impl Keep {
    pub fn new(files: [(String, String); 3], rev: u64, shelf_rev: u64) -> Self {
        Self {
            files: files.map(|(path, body)| File {
                path,
                body: body.into(),
                dirty: false,
            }),
            rev,
            shelf_rev,
            at: Instant::now(),
            queued: false,
        }
    }

    pub fn update(&mut self, q: &Queue, paused: bool) {
        let [seq, pos, shelf] = &mut self.files;
        // A start without the card finds only some of the saved songs, or none. What it found is
        // no edit to save over the list; the next song or a change to Up Next is.
        let short = q.short == Some(q.rev);
        if q.rev != self.rev && !short {
            self.rev = q.rev;
            // Clear keeps the playing song, so an empty list is never an edit either.
            if !q.list.is_empty() {
                seq.set(resume::encode(q));
            }
        }
        if q.shelf_rev != self.shelf_rev {
            self.shelf_rev = q.shelf_rev;
            shelf.set(shelf::encode(q));
        }
        // Keep v0.4's five-second interval for flash, saving immediately on pause.
        if paused || self.at.elapsed().as_secs() >= 5 {
            self.at = Instant::now();
            if let Some(song) = q.now().filter(|_| !short) {
                let mut body = resume::encode_pos(song, q.position_ms());
                q.file_keys.append(&mut body, &[song], &[]);
                pos.set(body);
            }
        }
    }

    pub fn schedule(&mut self) -> bool {
        if self.queued || !self.files.iter().any(|f| f.dirty) {
            return false;
        }
        self.queued = true;
        true
    }
}

pub(super) fn write_pending() {
    let _writer = WRITER.lock().unwrap();
    write_files(&KEEP);
}

fn write_files(store: &Mutex<Option<Keep>>) {
    let pending = {
        let mut guard = store.lock().unwrap();
        let Some(k) = guard.as_mut() else { return };
        k.queued = false;
        k.files
            .each_ref()
            .map(|f| f.dirty.then(|| (f.path.clone(), f.body.clone())))
    };
    for (i, item) in pending.into_iter().enumerate() {
        let Some((path, body)) = item else { continue };
        match cinder_core::write_atomic(&path, body.as_bytes()) {
            Ok(()) => {
                if let Some(k) = store.lock().unwrap().as_mut() {
                    k.files[i].saved(&body);
                }
            }
            Err(e) => eprintln!("cinder-app5: {path} not saved, will retry: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_edit_is_still_due_when_an_older_write_finishes() {
        let mut f = File {
            path: String::new(),
            body: "".into(),
            dirty: false,
        };
        f.set("first".into());
        let writing = f.body.clone();
        f.set("second".into());
        f.saved(&writing);
        assert!(f.dirty);
        f.saved(&f.body.clone());
        assert!(!f.dirty);
    }

    #[test]
    fn a_failed_replace_keeps_the_previous_queue_and_retries_without_an_edit() {
        let dir = std::env::temp_dir().join(format!("app5-persist-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let paths = ["queue.conf", "resume.conf", "shelf5.conf"].map(|name| dir.join(name));
        for p in &paths {
            std::fs::write(p, "previous").unwrap();
        }
        let mut k = Keep::new(
            paths
                .each_ref()
                .map(|p| (p.to_str().unwrap().into(), "previous".into())),
            0,
            0,
        );
        let bodies = ["ctx=12,34\nidx=1\n", "track=34\npos=5000\n", "shelf"];
        for (file, body) in k.files.iter_mut().zip(bodies) {
            file.set(body.into());
        }
        assert!(k.schedule());
        assert!(!k.schedule());
        let store = Mutex::new(Some(k));
        let blocker = dir.join("queue.conf.tmp");
        std::fs::create_dir_all(&blocker).unwrap();
        write_files(&store);
        assert_eq!(std::fs::read_to_string(&paths[0]).unwrap(), "previous");
        assert!(store.lock().unwrap().as_mut().unwrap().schedule());
        std::fs::remove_dir(blocker).unwrap();
        write_files(&store);
        assert!(!store.lock().unwrap().as_mut().unwrap().schedule());
        let [seq, pos, shelf] = paths.map(|p| std::fs::read_to_string(p).unwrap());
        let restored = resume::parse(&seq, &pos);
        assert_eq!(restored.list, [12, 34]);
        assert_eq!(
            (restored.idx, restored.song, restored.pos_ms),
            (1, 34, 5000)
        );
        assert_eq!(shelf, bodies[2]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
