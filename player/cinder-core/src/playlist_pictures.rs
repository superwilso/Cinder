//! Pictures a playlist can wear as its cover: `cinder_covers/*.jpg|jpeg|png` on the player's
//! drive or its card (a PC drops them there over USB). The choice itself is the playlist's
//! `#EXTIMG:` line (`playlists::Playlist::cover`), which v0.4 already reads as a picture cover.
//!
//! Sized like artist photos: a picture over `artist_photos`' byte cap is ignored, the rest are
//! cropped to their centred square and kept in the art cache at 48 px, keyed by path, size and
//! time so a replaced picture is decoded again.

use std::path::{Path, PathBuf};

pub const DIRS: [&str; 2] = ["/contents/cinder_covers", "/contents_ext/cinder_covers"];
/// How many are offered: the picker is one list and each is a file read, so a folder of
/// hundreds is cut rather than made to scroll for ever.
pub const MAX_LISTED: usize = 64;
/// Keeps a cover's cache entry apart from an artist photo of the same file.
const CACHE_TAG: &str = "cover";

fn is_picture(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("jpg" | "jpeg" | "png")
    )
}

/// The usable pictures in `dirs`, by file name then folder, at most [`MAX_LISTED`].
pub fn list_in(dirs: &[&str]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = dirs
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|rd| rd.flatten().map(|e| e.path()))
        .filter(|p| is_picture(p) && cache_key(p).is_some())
        .collect();
    found.sort_by(|a, b| a.file_name().cmp(&b.file_name()).then_with(|| a.cmp(b)));
    found.truncate(MAX_LISTED);
    found
}

pub fn list() -> Vec<PathBuf> {
    list_in(&DIRS)
}

/// The art-cache key of a picture; `None` when it is empty, too big or gone.
pub fn cache_key(path: &Path) -> Option<u64> {
    crate::artist_photos::cache_key_tagged(path, CACHE_TAG)
}

/// The picture cropped to its centred square at its own size (~0.4 s: never on the render thread).
pub fn decode(path: &Path) -> Option<cinder_ui::art::Image> {
    cache_key(path)?;
    Some(crate::art_load::decode(&std::fs::read(path).ok()?)?.center_square())
}

/// The picture at 48 px: from the art cache, or decoded, cropped and cached (the 96 px too).
pub fn load(path: &Path) -> Option<cinder_ui::art::Image> {
    let key = cache_key(path)?;
    crate::art_cache::load(key, crate::art_cache::T48)
        .or_else(|| crate::art_cache::store_image(key, &decode(path)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cinder_pp_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn lists_pictures_from_both_drives_and_skips_the_rest() {
        let (a, b) = (dir("a"), dir("b"));
        for f in ["z.jpg", "m.PNG", "k.jpeg", "notes.txt", "x.gif"] {
            std::fs::write(a.join(f), b"x").unwrap();
        }
        std::fs::write(b.join("a.png"), b"x").unwrap();
        std::fs::write(a.join("empty.jpg"), b"").unwrap();
        let got = list_in(&[a.to_str().unwrap(), b.to_str().unwrap(), "/nowhere"]);
        let names: Vec<_> = got
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(names, ["a.png", "k.jpeg", "m.PNG", "z.jpg"]);
    }

    #[test]
    fn a_folder_is_cut_at_the_cap() {
        let d = dir("cap");
        for i in 0..MAX_LISTED + 5 {
            std::fs::write(d.join(format!("{i:03}.jpg")), b"x").unwrap();
        }
        assert_eq!(list_in(&[d.to_str().unwrap()]).len(), MAX_LISTED);
    }

    #[test]
    fn an_oversize_picture_is_not_offered() {
        let d = dir("big");
        let f = std::fs::File::create(d.join("huge.jpg")).unwrap();
        f.set_len((8 << 20) + 1).unwrap();
        assert!(list_in(&[d.to_str().unwrap()]).is_empty());
    }

    #[test]
    fn its_cache_key_differs_from_an_artist_photo_of_the_same_file() {
        let d = dir("key");
        let p = d.join("a.jpg");
        std::fs::write(&p, b"x").unwrap();
        assert_ne!(cache_key(&p), crate::artist_photos::cache_key(&p));
        std::fs::remove_file(&p).unwrap();
        assert_eq!(cache_key(&p), None);
    }
}
