//! Artist photos for the Artists tab: `cinder_artists/<Artist>.jpg` (or `.png`) on the player's
//! drive or its card, named exactly as the artist shows in the Artists tab. A name a PC can't put
//! in a file name is percent-escaped: `AC%2FDC.jpg` is "AC/DC", `%25` is a literal `%`.
//!
//! The folder Patchman uses on Walkman One, `ARTIST-PHOTOS`, is read too, so a collection made
//! for it works here unchanged; `cinder_artists` wins when both have the same artist.
//!
//! Each photo is cropped to its centred square and kept in the art cache at the row's 48 px, so
//! a photo is decoded once, not every start. The key carries the file's size and time, so a
//! replaced photo is decoded again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// In priority order: the first folder that has an artist wins.
pub const DIRS: [&str; 3] = [
    "/contents/cinder_artists",
    "/contents_ext/cinder_artists",
    "/contents/ARTIST-PHOTOS",
];
/// A bigger file is ignored rather than decoded: a photo for a 48 px square needs nothing near it.
const MAX_BYTES: u64 = 8 << 20;

/// "AC%2FDC" -> "AC/DC". An escape that isn't two hex digits stays as written.
pub fn unescape(stem: &str) -> String {
    let b = stem.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// One file per artist from `(folder rank, path)`: the earlier folder wins, then JPEG over PNG
/// (as Patchman does), and anything else is not a photo.
pub fn pick(files: impl IntoIterator<Item = (usize, PathBuf)>) -> BTreeMap<String, PathBuf> {
    let mut best: BTreeMap<String, ((usize, u8), PathBuf)> = BTreeMap::new();
    for (dir, p) in files {
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        let ext_rank = match ext.as_deref() {
            Some("jpg" | "jpeg") => 0,
            Some("png") => 1,
            _ => continue,
        };
        let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let name = unescape(stem);
        let rank = (dir, ext_rank);
        if best.get(&name).is_none_or(|(r, _)| rank < *r) {
            best.insert(name, (rank, p));
        }
    }
    best.into_iter().map(|(n, (_, p))| (n, p)).collect()
}

/// The photos on the drive, or `None` while the drive itself can't be read yet (at boot it is
/// mounted some seconds after the library opens), so the caller knows to try again.
pub fn scan() -> Option<BTreeMap<String, PathBuf>> {
    std::fs::read_dir("/contents").ok()?;
    Some(scan_in(&DIRS))
}

/// `scan` over any folders, in priority order (the host tests use their own).
pub fn scan_in(dirs: &[&str]) -> BTreeMap<String, PathBuf> {
    let files = dirs.iter().enumerate().flat_map(|(i, d)| {
        std::fs::read_dir(d)
            .into_iter()
            .flat_map(|rd| rd.flatten())
            .map(move |e| (i, e.path()))
    });
    pick(files)
}

/// What names this file's pixels in the art cache: the path, and the size and time that change
/// when the photo is replaced. `None` for a file that is empty, too big, or gone.
pub fn cache_key(path: &Path) -> Option<u64> {
    cache_key_tagged(path, "artist")
}

/// `cache_key` for another kind of picture sharing the art cache (`tag` keeps two kinds that
/// name the same file apart), with the same size cap.
pub fn cache_key_tagged(path: &Path, tag: &str) -> Option<u64> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_BYTES {
        return None;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Some(crate::art_cache::key_of(&format!(
        "{}#{tag}:{mtime}:{}",
        path.display(),
        meta.len()
    )))
}

/// The photo decoded and cropped to its centred square, at its own size (for a page or a big grid
/// cell; ~0.4 s, so never on the render thread).
pub fn decode(path: &Path) -> Option<cinder_ui::art::Image> {
    cache_key(path)?;
    Some(crate::art_load::decode(&std::fs::read(path).ok()?)?.center_square())
}

/// One photo at 48 px: from the art cache, or decoded, cropped and cached (the 96 px too).
pub fn load(path: &Path) -> Option<cinder_ui::art::Image> {
    let key = cache_key(path)?;
    crate::art_cache::load(key, crate::art_cache::T48)
        .or_else(|| crate::art_cache::store_image(key, &decode(path)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_pc_cannot_store_are_unescaped() {
        assert_eq!(unescape("AC%2FDC"), "AC/DC");
        assert_eq!(unescape("100%25"), "100%");
        assert_eq!(unescape("Sigur R%C3%B3s"), "Sigur Rós");
        // Not an escape: left alone.
        assert_eq!(unescape("50%"), "50%");
        assert_eq!(unescape("a%zzb"), "a%zzb");
        assert_eq!(unescape("Pink Floyd"), "Pink Floyd");
    }

    #[test]
    fn the_first_folder_then_jpeg_wins_and_other_files_are_skipped() {
        let f = |d: usize, p: &str| (d, PathBuf::from(p));
        let got = pick([
            f(2, "/x/Queen.jpg"),
            f(0, "/a/Queen.png"),
            f(0, "/a/Björk.png"),
            f(0, "/a/Björk.JPG"),
            f(0, "/a/notes.txt"),
            f(1, "/b/AC%2FDC.jpeg"),
        ]);
        assert_eq!(got["Queen"], PathBuf::from("/a/Queen.png"));
        assert_eq!(got["Björk"], PathBuf::from("/a/Björk.JPG"));
        assert_eq!(got["AC/DC"], PathBuf::from("/b/AC%2FDC.jpeg"));
        assert_eq!(got.len(), 3);
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("cinder-photos-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_card_and_the_drive_are_both_read_and_the_drive_wins() {
        let (internal, card) = (folder("int"), folder("card"));
        for (d, f) in [
            (&internal, "Queen.jpg"),
            (&card, "Queen.png"),
            (&card, "AC%2FDC.png"),
        ] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let dirs = [internal.to_str().unwrap(), card.to_str().unwrap()];
        let got = scan_in(&dirs);
        assert_eq!(got["Queen"], internal.join("Queen.jpg"));
        assert_eq!(got["AC/DC"], card.join("AC%2FDC.png"));
        // Folders that are not there are no photos, not an error.
        assert!(scan_in(&["/nonexistent/cinder_artists"]).is_empty());
    }

    #[test]
    fn a_file_too_big_or_empty_is_not_a_photo() {
        let d = folder("size");
        let (big, none) = (d.join("Big.jpg"), d.join("None.jpg"));
        std::fs::File::create(&big)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        std::fs::write(&none, b"").unwrap();
        for p in [&big, &none, &d.join("Gone.jpg")] {
            assert!(cache_key(p).is_none() && load(p).is_none() && decode(p).is_none());
        }
        std::fs::write(d.join("Ok.jpg"), b"x").unwrap();
        assert!(cache_key(&d.join("Ok.jpg")).is_some());
    }
}
