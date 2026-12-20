//! Delete music from the player (Settings ▸ Library ▸ Delete music from the player): the files go
//! through `cinder_ui::delete` (v0.4's own code), then the library rescans the way an upload does.
//! The shell polls [`cinder_remote_take_uploaded`] (phone uploads count there too); once it has counted and the writes
//! have been quiet for a moment it rescans the store.

use std::sync::atomic::{AtomicU32, Ordering};

static DELETED: AtomicU32 = AtomicU32::new(0);

/// `n` files went: the library lists them until the shell's next rescan.
pub fn note(n: u32) {
    DELETED.fetch_add(n, Ordering::SeqCst);
}

/// How many files went or arrived (phone uploads) since the last call; the shell rescans when it
/// is above 0, once the writes have been quiet for a moment, so a batch of either is one rescan.
#[no_mangle]
pub extern "C" fn cinder_remote_take_uploaded() -> libc::c_int {
    DELETED
        .swap(0, Ordering::SeqCst)
        .saturating_add(cinder_core::remote::take_uploaded())
        .min(i32::MAX as u32) as libc::c_int
}

/// Delete `paths` under `roots`, tell the rescan, and say what happened in words for a toast.
/// `title` is the song's or the album's.
pub fn run(paths: &[String], title: &str, roots: &[&str]) -> String {
    let (ok, failed) = cinder_ui::delete::delete(paths, roots);
    eprintln!("cinder-app5: delete music — {ok} deleted, {failed} kept");
    if ok > 0 {
        note(ok);
        // A deleted song's "keep with next" goes with it; a song that is merely missing keeps its.
        for p in paths.iter().filter(|p| !std::path::Path::new(p).exists()) {
            crate::glue::forget(p);
        }
    }
    cinder_ui::delete::failed_words(ok, failed).unwrap_or_else(|| {
        cinder_ui::ui_format!("Deleted {title}. The library catches up", title = title)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Files go, the rescan is told once, and the words say which way it went. A temp dir stands
    /// in for the music root; a path outside it is kept.
    #[test]
    fn a_delete_removes_the_files_and_asks_for_a_rescan() {
        let base = std::env::temp_dir().join(format!("app5_delete_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = format!("{}/", base.display());
        let album = base.join("MUSIC/A/B");
        std::fs::create_dir_all(&album).unwrap();
        let (one, two) = (album.join("01.flac"), album.join("02.flac"));
        std::fs::write(&one, b"x").unwrap();
        std::fs::write(&two, b"x").unwrap();
        let s = |p: &std::path::Path| p.to_str().unwrap().to_string();
        take();
        let said = run(&[s(&one), s(&two)], "B", &[&root]);
        assert_eq!(said, "Deleted B. The library catches up");
        assert!(!album.exists(), "its folder was tidied");
        assert_eq!(take(), 2);
        let stray = std::env::temp_dir().join("app5_delete_stray.flac");
        std::fs::write(&stray, b"x").unwrap();
        assert_eq!(run(&[s(&stray)], "x", &[&root]), "Could not delete it");
        assert!(stray.exists());
        assert_eq!(take(), 0, "nothing deleted, no rescan");
        let _ = std::fs::remove_file(&stray);
        let _ = std::fs::remove_dir_all(&base);
    }

    fn take() -> i32 {
        cinder_remote_take_uploaded()
    }
}
