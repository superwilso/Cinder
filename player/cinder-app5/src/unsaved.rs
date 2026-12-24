//! What the listener made that the drive would not take: bookmarks, songs kept together, likes,
//! ratings and plays. It is kept here and tried again every ten seconds, as the settings are
//! (`settings.rs`). The backend's thread does all the writing.

use cinder_core::stats::Store;
use std::collections::BTreeMap;
use std::io;
use std::sync::Mutex;
use std::time::Instant;

/// Whole files, the newest text of each.
static FILES: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
/// When a write last failed, while something is still waiting.
static TRIED: Mutex<Option<Instant>> = Mutex::new(None);

/// Something is waiting and it is time to try. Never waits.
pub fn again_due() -> bool {
    TRIED.try_lock().is_ok_and(|t| due(*t))
}

fn due(tried: Option<Instant>) -> bool {
    !cinder_core::remote::usb_held() && tried.is_some_and(|t| t.elapsed() >= crate::settings::AGAIN)
}

/// `path`'s newest text is still to be written, so the file is not to be read over it. A write
/// going on now counts.
pub fn waiting(path: &str) -> bool {
    FILES.try_lock().map_or(true, |f| f.contains_key(path))
}

/// Write a whole file, or keep it for later.
pub fn write(path: String, body: String) -> io::Result<()> {
    let mut files = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let done = cinder_core::write_atomic(&path, &body);
    match &done {
        Ok(()) => drop(files.remove(&path)),
        Err(e) => {
            if files.insert(path.clone(), body).is_none() {
                eprintln!("cinder-app5: {path} not written, will retry: {e}");
            }
        }
    }
    done
}

/// The backend's own: what is not a file's text.
#[derive(Default)]
pub struct Unsaved {
    /// The liked list is newer than its files.
    pub likes: bool,
    /// The store a rating or a play could not be written from. Its next flush merges the file's.
    stats: Option<Store>,
}

impl Unsaved {
    /// The store to change: the one still waiting, or the file's.
    pub fn stats(&mut self, path: &str) -> Store {
        self.stats.take().unwrap_or_else(|| Store::open(path))
    }

    /// Write it, or keep it.
    pub fn keep_stats(&mut self, mut store: Store) -> io::Result<()> {
        let done = store.flush();
        if let Err(e) = &done {
            eprintln!("cinder-app5: ratings and plays not written, will retry: {e}");
            self.stats = Some(store);
        }
        done
    }

    pub fn stats_wait(&self) -> bool {
        self.stats.is_some()
    }

    /// Try the files and the store again, without a word in the log: the first failure had one.
    /// The likes are the caller's, who has the songs.
    pub fn again(&mut self) {
        let mut files = FILES.lock().unwrap_or_else(|e| e.into_inner());
        files.retain(|path, body| cinder_core::write_atomic(path, body).is_err());
        if self.stats.as_mut().is_some_and(|s| s.flush().is_ok()) {
            self.stats = None;
        }
    }

    /// After any write: the next try is ten seconds from now, or there is nothing to try.
    pub fn settle(&self) {
        let files = FILES.lock().unwrap_or_else(|e| e.into_inner());
        let any = self.likes || self.stats.is_some() || !files.is_empty();
        *TRIED.lock().unwrap_or_else(|e| e.into_inner()) = any.then(Instant::now);
    }
}

/// Nothing waiting: tests share the process.
#[cfg(test)]
pub fn reset() {
    FILES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    *TRIED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("app5-unsaved-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The drive is full (a folder where the temporary file goes stands in): the newest text waits,
    /// and lands once it can.
    #[test]
    fn a_file_that_could_not_be_written_lands_later() {
        let _turn = crate::settings::fresh();
        let d = dir("file");
        let path = d.join("marks.tsv").to_str().unwrap().to_string();
        std::fs::write(&path, "old").unwrap();
        let block = format!("{path}.tmp");
        std::fs::create_dir(&block).unwrap();
        let mut u = Unsaved::default();
        assert!(write(path.clone(), "one".into()).is_err());
        assert!(write(path.clone(), "two".into()).is_err());
        u.settle();
        assert!(waiting(&path));
        assert!(TRIED.lock().unwrap().is_some());
        assert!(!due(Some(Instant::now())), "not at once");
        let before = Instant::now().checked_sub(crate::settings::AGAIN);
        assert!(due(before));
        crate::usb::hold(true);
        assert!(!due(before), "a computer has the drive");
        crate::usb::hold(false);
        u.again();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        std::fs::remove_dir(&block).unwrap();
        u.again();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        assert!(!waiting(&path));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_rating_that_could_not_be_written_is_not_lost_to_the_next() {
        let _turn = crate::settings::fresh();
        let d = dir("stars");
        let path = d.join("cinder_stats.tsv").to_str().unwrap().to_string();
        let block = format!("{path}.tmp");
        std::fs::create_dir(&block).unwrap();
        let mut u = Unsaved::default();
        for (song, stars) in [("/a", 5), ("/b", 3)] {
            let mut store = u.stats(&path);
            store.rate(song, stars);
            assert!(u.keep_stats(store).is_err());
        }
        std::fs::remove_dir(&block).unwrap();
        // A play counted meanwhile on the drive's own copy stays.
        std::fs::write(&path, "/a\t0\t7\t100\n").unwrap();
        u.again();
        assert!(!u.stats_wait());
        let s = Store::open(&path);
        assert_eq!((s.get("/a").rating, s.get("/a").plays), (5, 7));
        assert_eq!(s.get("/b").rating, 3);
        std::fs::remove_dir_all(d).unwrap();
    }
}
