//! The Library's Folders view: the drive as it is, a folder at a time. Its rows are one list of
//! `usize`s like the other views': a subfolder is its index in `Library::folders`, a track is its
//! place among the open folder's tracks with [`TRACK`] set, so a row says what it is by itself.

use crate::lib5::State;
use crate::model::{FolderRow, Library, SongRow};

/// The top bit: the player is 32-bit, so no index ever reaches it.
const TRACK: usize = 1 << (usize::BITS - 1);

pub enum Row {
    Dir(usize),
    Track(usize),
}

pub fn row(i: usize) -> Row {
    if i & TRACK != 0 {
        Row::Track(i & !TRACK)
    } else {
        Row::Dir(i)
    }
}

/// The folder shown: the one opened, or with one volume only that volume's root (the top level
/// would be a single row to tap through). None: the list of volumes.
pub fn here(lib: &Library, cur: Option<usize>) -> Option<usize> {
    cur.or(match lib.folder_roots[..] {
        [root] => Some(root),
        _ => None,
    })
}

/// The folder one level up from `cur`; None at the top.
pub fn up(lib: &Library, cur: usize) -> Option<usize> {
    lib.folders[cur]
        .parent
        .filter(|&p| here(lib, None) != Some(p))
}

/// The open folder's name, for the header; None at the top level.
pub fn title<'a>(lib: &'a Library, st: &State) -> Option<&'a str> {
    lib.folders.get(st.folder?).map(label)
}

/// A folder's name; a volume is said as the player's or the card's, not as its mount path.
pub fn label(f: &FolderRow) -> &str {
    match &*f.name {
        "/contents" => crate::i18n::text("Player"),
        "/contents_ext" => crate::i18n::text("SD card"),
        name => name,
    }
}

/// The rows: subfolders (Z–A when reversed), then the tracks in the order the files are in.
pub fn rows(lib: &Library, st: &State) -> Vec<usize> {
    let folder = here(lib, st.folder).map(|f| &lib.folders[f]);
    let mut r = folder.map_or(lib.folder_roots.clone(), |f| f.subdirs.clone());
    if st.desc {
        r.reverse();
    }
    r.extend((0..folder.map_or(0, |f| f.tracks.len())).map(|j| j | TRACK));
    r
}

/// The track a row stands for; None for a subfolder.
pub fn song<'a>(lib: &'a Library, st: &State, i: usize) -> Option<&'a SongRow> {
    match row(i) {
        Row::Track(j) => lib.folders[here(lib, st.folder)?].tracks.get(j),
        Row::Dir(_) => None,
    }
}

/// Every track in `dir` and below, for Shuffle.
pub fn all_tracks(lib: &Library, dir: usize, out: &mut Vec<i64>) {
    let f = &lib.folders[dir];
    out.extend(f.tracks.iter().map(|t| t.object_id));
    for &d in &f.subdirs {
        all_tracks(lib, d, out);
    }
}
