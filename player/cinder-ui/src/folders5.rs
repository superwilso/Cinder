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

impl Library {
    /// Is folder `i` one of the audiobooks'?
    pub fn is_book_folder(&self, i: usize) -> bool {
        self.book_folders.is_some_and(|from| i >= from)
    }

    /// Put the audiobooks in Folders, each where its files are, or take them out again. They come
    /// after the music's folders, whose own counts stay the music's.
    pub fn show_book_folders(&mut self, on: bool) {
        if self.book_folders.is_some() == on {
            return;
        }
        if let Some(from) = self.book_folders.take() {
            self.folders.truncate(from);
            self.folder_roots.retain(|&i| i < from);
            for f in &mut self.folders {
                f.subdirs.retain(|&i| i < from);
            }
            return;
        }
        let from = self.folders.len();
        self.book_folders = Some(from);
        for b in 0..self.books.len() {
            let dir = self.books[b].dir.clone();
            let i = self.folder_for(&dir);
            self.folders[i].tracks = self.books[b].chapters.clone();
            let (n, mut up) = (self.folders[i].tracks.len() as u32, Some(i));
            while let Some(f) = up.filter(|&f| f >= from) {
                self.folders[f].total += n;
                up = self.folders[f].parent;
            }
        }
    }

    /// The folder at `path`, made with the ones above it when it is not there.
    fn folder_for(&mut self, path: &str) -> usize {
        if let Some(i) = self.folders.iter().position(|f| f.path == path) {
            return i;
        }
        let cut = path.rfind('/').unwrap_or(0);
        let parent = (cut > 0).then(|| self.folder_for(&path[..cut]));
        let name = if cut > 0 { &path[cut + 1..] } else { path };
        let me = self.folders.len();
        self.folders.push(FolderRow {
            path: path.into(),
            name: name.into(),
            parent,
            ..Default::default()
        });
        let of = |i: &usize| crate::collate::cmp(&self.folders[*i].name, name).is_lt();
        let list = parent.map_or(&self.folder_roots, |p| &self.folders[p].subdirs);
        let at = list.partition_point(of);
        match parent {
            Some(p) => self.folders[p].subdirs.insert(at, me),
            None => self.folder_roots.insert(at, me),
        }
        me
    }
}

/// Every track in `dir` and below, for Shuffle and playlists. An audiobook only from inside the
/// audiobooks: it is not music's to shuffle.
pub fn all_tracks(lib: &Library, dir: usize, out: &mut Vec<i64>) {
    let f = &lib.folders[dir];
    out.extend(f.tracks.iter().map(|t| t.object_id));
    for &d in &f.subdirs {
        if lib.is_book_folder(dir) || !lib.is_book_folder(d) {
            all_tracks(lib, d, out);
        }
    }
}
