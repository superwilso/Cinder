//! Getting `cinder_shape`, the function that joins letters and turns right-to-left text round
//! (`player/cinder-shape`). The player's app opens it from the parts folder, once, and only the
//! library it was built with; elsewhere it is linked in (`shape-linked`).

#[cfg(all(not(feature = "shape-linked"), unix))]
use crate::parts;
#[cfg(not(feature = "shape-linked"))]
#[path = "../../../cinder-shape/src/abi.rs"]
mod abi;
#[cfg(not(feature = "shape-linked"))]
pub(super) use abi::{Face, Glyph, ShapeFn, NO_FONT};
#[cfg(feature = "shape-linked")]
pub(super) use cinder_shape::{Face, Glyph, ShapeFn, NO_FONT};

/// The library's name in the parts folder (`cinder-home/deploy/parts.list`).
#[cfg(all(not(feature = "shape-linked"), unix))]
const NAME: &str = "libcinder_shape.so";

/// `cinder_shape`, or None: draw the old way. The first call opens the library and every later one
/// answers as that one did; a call made meanwhile waits for it.
pub(super) fn library() -> Option<ShapeFn> {
    #[cfg(feature = "shape-linked")]
    return Some(cinder_shape::cinder_shape);
    #[cfg(all(not(feature = "shape-linked"), unix))]
    {
        static LIB: std::sync::OnceLock<Option<ShapeFn>> = std::sync::OnceLock::new();
        *LIB.get_or_init(|| {
            // "<length>:<checksum in hex>" of the library built with this app (tools/part_sum.py).
            let (len, sum) = option_env!("CINDER_SHAPE_SUM")?.split_once(':')?;
            let sum = u64::from_str_radix(sum, 16).ok()?;
            open(&parts::dir().join(NAME), len.parse().ok()?, sum)
        })
    }
    #[cfg(all(not(feature = "shape-linked"), not(unix)))]
    None
}

/// `cinder_shape` from the file at `path`, if it is `len` bytes with checksum `sum` and loads.
#[cfg(unix)]
#[cfg_attr(all(feature = "shape-linked", not(test)), allow(dead_code))]
fn open(path: &std::path::Path, len: usize, sum: u64) -> Option<ShapeFn> {
    use std::ffi::{c_char, c_int, c_void, CString};
    use std::os::unix::ffi::OsStrExt as _;
    extern "C" {
        fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    const RTLD_NOW: c_int = 2; // and RTLD_LOCAL, which is 0 on Linux
                               // Looked at and let go: the loader reads the file itself.
    crate::parts::right_file(path, len, sum)?;
    let file = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: a NUL-ended path to the library that was just checked. It is never closed.
    let lib = unsafe { dlopen(file.as_ptr(), RTLD_NOW) };
    if !lib.is_null() {
        // SAFETY: a handle from dlopen and a NUL-ended name.
        let found = unsafe { dlsym(lib, c"cinder_shape".as_ptr()) };
        if !found.is_null() {
            // SAFETY: the checksum says it is the `cinder_shape` this app was built with.
            return Some(unsafe { std::mem::transmute::<*mut c_void, ShapeFn>(found) });
        }
    }
    eprintln!("cinder: {} not used: it does not load", path.display());
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_library_that_is_absent_another_version_or_not_loadable_is_not_used() {
        let dir = std::env::temp_dir().join(format!("cinder-shape-lib-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("lib.so");
        let _ = std::fs::remove_file(&file);
        let junk = b"not a shared object";
        let (len, sum) = (junk.len(), crate::parts::fnv(junk));
        assert!(open(&file, len, sum).is_none(), "absent");
        std::fs::write(&file, junk).unwrap();
        assert!(open(&file, len, sum ^ 1).is_none(), "another version");
        assert!(open(&file, len, sum).is_none(), "not loadable");
        // A real library with no `cinder_shape` in it: the C library this test runs on.
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
        if let Some(libc) = maps.split_whitespace().find(|w| w.contains("/libc.so")) {
            let bytes = std::fs::read(libc).unwrap();
            let right = (bytes.len(), crate::parts::fnv(&bytes));
            assert!(
                open(libc.as_ref(), right.0, right.1).is_none(),
                "no function"
            );
        }
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    /// Linked, or opened from `CINDER_PARTS_DIR` (tools/test_parts_files.sh): the tests of the
    /// drawing need it either way.
    #[test]
    fn the_library_is_there() {
        assert!(library().is_some(), "run tools/test_parts_files.sh");
        // Opened: it loads, so only the length and checksum keep another version's out.
        #[cfg(not(feature = "shape-linked"))]
        {
            let file = parts::dir().join(NAME);
            let bytes = std::fs::read(&file).unwrap();
            let (len, sum) = (bytes.len(), parts::fnv(&bytes));
            assert!(open(&file, len, sum).is_some());
            assert!(open(&file, len, sum ^ 1).is_none(), "another version");
            assert!(open(&file, len - 1, sum).is_none(), "another length");
        }
    }
}
