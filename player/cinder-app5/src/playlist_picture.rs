//! A picture worn as a playlist's cover (`cinder_core::playlist_pictures`). The playlist file keeps
//! it as `#EXTIMG:<path>`; here the picture gets a key (`lib5::playlist_picture_key`) that stands
//! in for the album id in the row, the thumbnails and the grid, so no cache of its own.
//!
//! The key → path list is rebuilt whenever the rows are, and read by the cover threads.

use cinder_core::playlists::{Playlist, Store};
use cinder_ui::model::PlaylistRow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

static KEYS: Mutex<Option<HashMap<i64, PathBuf>>> = Mutex::new(None);

fn keys() -> std::sync::MutexGuard<'static, Option<HashMap<i64, PathBuf>>> {
    KEYS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Give each playlist that wears a picture the picture's key as its cover. A picture that is gone
/// (or over the size cap) leaves the row alone, so it falls back to the automatic cover.
/// Call before `auto_playlist_covers`.
pub fn mark(store: &Store, rows: &mut [PlaylistRow]) {
    let found = worn(store, rows);
    *keys() = Some(found);
}

fn worn(store: &Store, rows: &mut [PlaylistRow]) -> HashMap<i64, PathBuf> {
    let mut found = HashMap::new();
    for list in &store.lists {
        let Some(src) = list.cover_source().filter(|s| Playlist::cover_is_image(s)) else {
            continue;
        };
        let path = PathBuf::from(&src);
        if cinder_core::playlist_pictures::cache_key(&path).is_none() {
            continue;
        }
        let key = cinder_ui::lib5::playlist_picture_key(&src);
        if let Some(row) = rows.iter_mut().find(|r| r.id == list.id) {
            row.cover_album_id = key;
            found.insert(key, path);
        }
    }
    found
}

/// Every picture being worn: what the thumbnail thread loads.
pub fn all() -> Vec<(i64, PathBuf)> {
    keys()
        .as_ref()
        .map(|m| m.iter().map(|(k, p)| (*k, p.clone())).collect())
        .unwrap_or_default()
}

/// The picture a key stands for (a big cover asks by key).
pub fn path_by_key(key: i64) -> Option<PathBuf> {
    keys().as_ref()?.get(&key).cloned()
}

/// The grid's key for a picture's id: no song, and the picture's cache key.
pub fn grid_key(id: i64) -> Option<(i64, i64, u64)> {
    let path = path_by_key(id)?;
    Some((id, 0, cinder_core::playlist_pictures::cache_key(&path)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_with(cover: &str) -> (Store, Vec<PlaylistRow>) {
        let dir = std::env::temp_dir().join(format!("app5-pp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut store = Store {
            dir,
            lists: Vec::new(),
        };
        let id = store.create("Late night").unwrap();
        store.set_cover(id, Some(cover)).unwrap();
        let rows = vec![PlaylistRow {
            id,
            cover_custom: true,
            ..Default::default()
        }];
        (store, rows)
    }

    /// Saved with the playlist, read back, marked with the picture's key — and when the file is
    /// gone the row keeps the automatic cover.
    #[test]
    fn a_picture_cover_is_saved_marked_and_falls_back_when_gone() {
        let pic = std::env::temp_dir().join(format!("app5-pp-{}.jpg", std::process::id()));
        std::fs::write(&pic, b"x").unwrap();
        let path = pic.to_str().unwrap();
        let (store, mut rows) = store_with(path);
        // Reloaded from the file: the choice survived.
        let reread = Store::open(store.dir.to_str().unwrap());
        assert_eq!(reread.lists[0].cover.as_deref(), Some(path));

        // `worn`, not `mark`: other tests rebuild the shared list meanwhile.
        let keys = worn(&reread, &mut rows);
        let key = cinder_ui::lib5::playlist_picture_key(path);
        assert_eq!(rows[0].cover_album_id, key);
        assert_eq!(keys.get(&key), Some(&pic));

        std::fs::remove_file(&pic).unwrap();
        rows[0].cover_album_id = 0;
        assert!(worn(&reread, &mut rows).is_empty());
        assert_eq!(rows[0].cover_album_id, 0);
    }

    #[test]
    fn its_key_is_not_an_artists() {
        let k = cinder_ui::lib5::playlist_picture_key("/contents/cinder_covers/Queen.jpg");
        assert!(k < 0);
        assert_ne!(k, cinder_ui::lib5::artist_photo_key("Queen"));
    }
}
