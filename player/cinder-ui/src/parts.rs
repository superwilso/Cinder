//! Parts: files the app reads only when they are there, so that what nobody ticked in the installer
//! costs them nothing (a language's words, its font). The installer puts them in [`DIR`];
//! `cinder-home/deploy/parts.list` names each file and the boxes that bring it.
//!
//! A [`Part`] knows its file's length and checksum from the copy in the repo, so a file from another
//! version, or a damaged one, is not used. With `bundled-parts` (everything but the v0.5 player
//! build) the bytes are compiled in instead.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Where the installer puts the files. `CINDER_PARTS_DIR` moves it (host, tests).
pub const DIR: &str = "/system/vendor/cinder/parts";

/// One file that may be there.
pub struct Part {
    pub name: &'static str,
    len: usize,
    sum: u64,
    #[cfg(feature = "bundled-parts")]
    bytes: &'static [u8],
    read: OnceLock<Option<&'static [u8]>>,
}

/// FNV-1a, 64 bits: against damage and other versions, not against an attacker.
pub(crate) const fn fnv(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut i = 0;
    while i < bytes.len() {
        h = (h ^ bytes[i] as u64).wrapping_mul(0x100_0000_01b3);
        i += 1;
    }
    h
}

impl Part {
    /// `bytes` is the repo's copy. In a `static`, the length and checksum are worked out by the
    /// compiler, and without `bundled-parts` the bytes themselves stay out of the program.
    pub const fn new(name: &'static str, bytes: &'static [u8]) -> Self {
        Part {
            name,
            len: bytes.len(),
            sum: fnv(bytes),
            #[cfg(feature = "bundled-parts")]
            bytes,
            read: OnceLock::new(),
        }
    }

    /// The file's bytes, read on first use and kept until exit; None when it is not there or is
    /// not this version's.
    pub fn read(&self) -> Option<&'static [u8]> {
        #[cfg(feature = "bundled-parts")]
        let get = || Some(self.bytes);
        #[cfg(not(feature = "bundled-parts"))]
        let get = || self.load(&dir());
        *self.read.get_or_init(get)
    }

    /// The file's bytes for one use: read each time and let go after, for a file too big to keep.
    pub fn once(&self) -> Option<std::borrow::Cow<'static, [u8]>> {
        #[cfg(feature = "bundled-parts")]
        return Some(self.bytes.into());
        #[cfg(not(feature = "bundled-parts"))]
        right_file(&dir().join(self.name), self.len, self.sum).map(Into::into)
    }

    /// `dir`'s copy, if it is the right one. A file that is not there is no error; anything else
    /// that stops it being used is logged, once, since [`Part::read`] keeps the answer.
    #[cfg_attr(all(feature = "bundled-parts", not(test)), allow(dead_code))]
    pub(crate) fn load(&self, dir: &Path) -> Option<&'static [u8]> {
        right_file(&dir.join(self.name), self.len, self.sum).map(|b| &*b.leak())
    }
}

/// Where the parts are.
#[allow(dead_code)] // unused with everything compiled in
pub(crate) fn dir() -> PathBuf {
    std::env::var_os("CINDER_PARTS_DIR").map_or_else(|| DIR.into(), PathBuf::from)
}

/// The file at `path`, if it is `len` bytes with checksum `sum`, and one log line if it is there
/// and is not.
pub(crate) fn right_file(path: &Path, len: usize, sum: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    // Never more than one byte past the right length, whatever the file holds.
    let read =
        std::fs::File::open(path).and_then(|f| f.take(len as u64 + 1).read_to_end(&mut bytes));
    let why = match read {
        Ok(_) if bytes.len() == len && fnv(&bytes) == sum => return Some(bytes),
        Ok(_) => "damaged, or from another version".to_string(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => e.to_string(),
    };
    eprintln!("cinder: {} not used: {why}", path.display());
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    static PART: Part = Part::new("a.words", b"one\ttwo\n");

    #[test]
    fn only_the_right_file_is_read() {
        let dir = std::env::temp_dir().join(format!("cinder-parts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(PART.name);
        let _ = std::fs::remove_file(&file);
        assert_eq!(PART.load(&dir), None, "absent");
        for (what, bytes) in [
            ("cut short", &b"one\ttwo"[..]),
            ("one byte changed", b"one\ttwO\n"),
            ("longer", b"one\ttwo\n\n"),
            ("empty", b""),
        ] {
            std::fs::write(&file, bytes).unwrap();
            assert_eq!(PART.load(&dir), None, "{what}");
        }
        std::fs::write(&file, b"one\ttwo\n").unwrap();
        assert_eq!(PART.load(&dir), Some(&b"one\ttwo\n"[..]));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o0)).unwrap();
            // Root reads it all the same.
            if std::fs::File::open(&file).is_err() {
                assert_eq!(PART.load(&dir), None, "unreadable");
            }
        }
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert_eq!(PART.load(&dir), None, "a folder in its place");
        std::fs::remove_dir(&file).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
