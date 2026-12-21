//! The listener's own artist photos in v0.5 (`cinder_core::artist_photos` finds and decodes them,
//! the same folders v0.4 reads): which artists have one, and which of those the listener chose to
//! hide. A hidden photo is only not shown; its file is never touched, and the artist falls back to
//! the album cover until "Show photo".
//!
//! The pictures themselves travel in the cover machinery (`covers.rs`) under
//! `cinder_ui::lib5::artist_photo_key`; this file holds the names and the hidden list.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// The hidden artists, one name per line, in the player's own data folder (not the music drive:
/// a hidden photo stays hidden when the card is out or another one is in).
pub const HIDDEN_FILE: &str = "/data/cinder/hidden_artist_photos";

#[derive(Default)]
pub struct Photos {
    found: BTreeMap<String, PathBuf>,
    hidden: BTreeSet<String>,
}

impl Photos {
    pub const fn new() -> Self {
        Photos {
            found: BTreeMap::new(),
            hidden: BTreeSet::new(),
        }
    }

    /// The names in a hidden file's text. A blank line is nobody.
    pub fn load_hidden(&mut self, file: &Path) {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        self.hidden = text
            .lines()
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect();
    }

    /// Has a photo on the drives, shown or not.
    pub fn has(&self, name: &str) -> bool {
        self.found.contains_key(name)
    }

    pub fn hidden(&self, name: &str) -> bool {
        self.hidden.contains(name)
    }

    /// The photo to show for `name`: there is one and it is not hidden.
    pub fn shown(&self, name: &str) -> Option<&Path> {
        self.found
            .get(name)
            .filter(|_| !self.hidden(name))
            .map(PathBuf::as_path)
    }

    /// Hide or show `name`'s photo, and save the list before anything else relies on it. A list
    /// that cannot be saved is still honoured until the next start, and the error is returned.
    pub fn set_hidden(&mut self, name: &str, hide: bool, file: &Path) -> std::io::Result<()> {
        let changed = match hide {
            true => self.hidden.insert(name.to_string()),
            false => self.hidden.remove(name),
        };
        if !changed {
            return Ok(());
        }
        let body: String = self.hidden.iter().map(|n| format!("{n}\n")).collect();
        cinder_core::write_atomic(file, body)
    }
}

/// The process's one list: the cover threads read it while the backend changes it.
static PHOTOS: Mutex<Photos> = Mutex::new(Photos::new());
/// Counts every change, so a page built from the list knows to be built again.
static REV: AtomicU64 = AtomicU64::new(0);

fn photos() -> std::sync::MutexGuard<'static, Photos> {
    PHOTOS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn rev() -> u64 {
    REV.load(Ordering::Relaxed)
}

/// The photos found by a scan of the drives, and the hidden list as saved.
pub fn install(found: BTreeMap<String, PathBuf>) {
    let mut p = photos();
    p.found = found;
    p.load_hidden(Path::new(HIDDEN_FILE));
    REV.fetch_add(1, Ordering::Relaxed);
}

pub fn has(name: &str) -> bool {
    photos().has(name)
}

pub fn hidden(name: &str) -> bool {
    photos().hidden(name)
}

/// The photo file to show for `name`, if any.
pub fn shown(name: &str) -> Option<PathBuf> {
    photos().shown(name).map(Path::to_path_buf)
}

/// The shown photo a key from `artist_photo_key` stands for (a big cover asks by key).
pub fn shown_by_key(key: i64) -> Option<PathBuf> {
    let p = photos();
    let name = p
        .found
        .keys()
        .find(|n| cinder_ui::lib5::artist_photo_key(n) == key)?;
    p.shown(name).map(Path::to_path_buf)
}

/// Hide or show `name`'s photo for good.
pub fn set_hidden(name: &str, hide: bool) {
    let res = photos().set_hidden(name, hide, Path::new(HIDDEN_FILE));
    REV.fetch_add(1, Ordering::Relaxed);
    if let Err(e) = res {
        eprintln!("cinder-app5: artist photos: can't save {HIDDEN_FILE}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("cinder-artist-photo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn with(names: &[&str]) -> Photos {
        let mut p = Photos::new();
        p.found = names
            .iter()
            .map(|n| (n.to_string(), PathBuf::from(n)))
            .collect();
        p
    }

    #[test]
    fn hide_then_show_survives_a_reload_and_never_touches_the_photo() {
        let d = dir("hide");
        let (list, photo) = (d.join("hidden"), d.join("Queen.jpg"));
        std::fs::write(&photo, b"pixels").unwrap();
        let mut p = with(&["Queen", "Björk"]);
        p.found.insert("Queen".into(), photo.clone());

        p.set_hidden("Queen", true, &list).unwrap();
        assert!(p.hidden("Queen") && p.shown("Queen").is_none() && p.has("Queen"));
        // A new start reads the list from disk.
        let mut again = with(&["Queen", "Björk"]);
        again.load_hidden(&list);
        assert!(again.hidden("Queen") && !again.hidden("Björk"));
        assert!(again.shown("Björk").is_some() && again.shown("Queen").is_none());

        again.set_hidden("Queen", false, &list).unwrap();
        let mut last = with(&["Queen"]);
        last.load_hidden(&list);
        assert!(!last.hidden("Queen") && last.shown("Queen").is_some());
        assert_eq!(std::fs::read(&photo).unwrap(), b"pixels");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_list_hides_nobody_and_an_artist_without_a_photo_has_none_to_show() {
        let mut p = with(&["Queen"]);
        p.load_hidden(Path::new("/nonexistent/hidden"));
        assert!(!p.hidden("Queen") && p.shown("Queen").is_some());
        assert!(!p.has("Nobody") && p.shown("Nobody").is_none());
    }

    #[test]
    fn a_hidden_artist_falls_back_to_album_art() {
        // The Artists list draws the album's cover unless the photo's key is among the thumbs, and
        // hiding takes it out of them (backend.rs); the rule is `lib5::artist_cover_id`.
        let mut thumbs = cinder_ui::lib5::Thumbs::new();
        let key = cinder_ui::lib5::artist_photo_key("Queen");
        assert!(key < 0, "no album id");
        thumbs.insert(
            key,
            std::sync::Arc::new(cinder_ui::art::Image {
                w: 0,
                h: 0,
                rgb: Vec::new(),
            }),
        );
        let row = cinder_ui::model::ArtistRow {
            name: "Queen".into(),
            albums: 1,
            tracks: 1,
            arts: vec![],
            album_ids: vec![7],
        };
        assert_eq!(cinder_ui::lib5::artist_cover_id(&thumbs, &row), key);
        thumbs.remove(&key);
        assert_eq!(cinder_ui::lib5::artist_cover_id(&thumbs, &row), 7);
    }
}
