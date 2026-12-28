//! User playlists — the ones made ON the device.
//!
//! Sony's playlists are containers in the MediaStore database (`Db::playlists`), and Cinder reads
//! them. It does not write them, for three reasons: the database is owned by services that hold it
//! open, it is rebuilt from scratch whenever the library is rescanned, and its `object_id`s are
//! re-issued by that rebuild. A playlist the owner made by hand must outlive all three.
//!
//! So Cinder keeps its own, as ordinary **`.m3u8` files** in `/contents/cinder_playlists/`:
//!
//! * they hold **file paths**, not object ids, so a database rebuild cannot lose them;
//! * `.m3u8` is what the PC-side sync already reads and writes, so a playlist made on the device
//!   can be opened in MusicBee and one made on the PC can be dropped into the folder;
//! * they sit at `/contents`, which is the volume Windows mounts, so they can be backed up and
//!   edited without this program — the same reasoning as `cinder_liked.conf`;
//! * the folder is NOT the music root, where the PC-side sync sweeps away playlists it did not
//!   plan (see `Sony sync/sync.py`, `MANAGED_PLAYLISTS`).
//!
//! Ids are **negative**: MediaStore object ids are positive, so the sign alone tells the shell
//! whether a playlist row came from Sony's database or from here, and `Action::PlayPlaylist(id)`
//! keeps working for both without a second channel. An id is a hash of the file stem, so it is
//! stable across reboots and rebuilds without storing an id anywhere.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Where the files live by default, beside the liked list.
pub const DIR: &str = "/contents/cinder_playlists";
/// The SD-card counterpart of `DIR`. New user-made playlists always live under `DIR` (the
/// internal volume is the one the device boots from and the one USB-MSC exposes by default),
/// but synced playlists that arrived on a card are READ from here — see `SEARCH_DIRS`.
pub const EXT_DIR: &str = "/contents_ext/cinder_playlists";

/// All search directories for synced playlists on internal and external storage. The first two
/// entries are the canonical Cinder locations (`DIR` and `EXT_DIR`); the rest are the
/// conventions Sony's own software and third-party sync tools (Media Go, Music Center,
/// Clementine, etc.) use to lay a card out — they get picked up so a playlist the user syncs
/// from their PC appears on the device without a copy step.
pub const SEARCH_DIRS: &[&str] = &[
    DIR,
    EXT_DIR,
    "/contents/PLAYLISTS",
    "/contents_ext/PLAYLISTS",
    "/contents/playlists",
    "/contents_ext/playlists",
    "/contents/Playlists",
    "/contents_ext/Playlists",
    "/contents/MUSIC/Playlists",
    "/contents_ext/MUSIC/Playlists",
    "/contents/MUSIC/playlists",
    "/contents_ext/MUSIC/playlists",
    "/contents/MUSIC",
    "/contents_ext/MUSIC",
    "/contents",
    "/contents_ext",
];

const EXT: &str = "m3u8";

fn is_playlist_file(path: &Path) -> bool {
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        ext.eq_ignore_ascii_case("m3u8") || ext.eq_ignore_ascii_case("m3u")
    } else {
        false
    }
}

/// A playlist name that is longer than this is truncated for the FILE name only; the full name
/// still goes in the `#PLAYLIST:` directive, so nothing the user typed is lost on screen.
const MAX_STEM: usize = 48;
/// Guard against a stray file (or a corrupt one) taking the whole boot. A MusicBee playlist of
/// 7,000 songs was asked for (PLAN_2026-09-14 E4), and 4,096 cut it short without a word; a
/// 10,000-line file reads in a few milliseconds on the host
/// (`a_ten_thousand_line_playlist_is_read_whole`).
const MAX_TRACKS: usize = 20_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// The URI/path PlayerService keys on — the same string `cinder_db::Track::filename` carries.
    pub uri: String,
    /// "Artist - Title" for the `#EXTINF` comment. Finds a renamed song again ([`Store::relink`]).
    pub label: String,
    /// Glued to the entry above: the two always play together, in this order, however the
    /// playlist is shuffled (`#CINDER-GLUE` before it in the file; plan 1c).
    pub glued: bool,
}

/// Image extensions a playlist cover may use, lower-case. Exactly what `art_load::decode` can
/// read — listing anything else here would put a file on screen that silently never renders.
pub const COVER_EXTS: [&str; 4] = ["jpg", "jpeg", "png", "bmp"];

#[derive(Clone, Debug, Default)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub file: PathBuf,
    pub entries: Vec<Entry>,
    /// The playlist's own picture, as an `#EXTIMG:` path — set by the user, or by a PC-side tool.
    ///
    /// It may name EITHER an image file or a MUSIC file. A music file means "use this track's
    /// cover", which is how a cover gets chosen on a device with no file browser: every candidate
    /// is already a row in the playlist. Both resolve through the same art cache, keyed by the
    /// path, so neither needs a second decode path — see `cover_source`.
    pub cover: Option<String>,
    /// When the PLAYER last wrote this file, as unix seconds — the `#CINDER-EDITED:` line. None
    /// for a file the player has never changed (one a PC tool wrote, or wrote back). It is what
    /// the Playlists tab's EDITED tag reads, and what tells Flint a list has changes to take.
    pub edited: Option<i64>,
    /// One of Sony's own bookmark lists ([`sony_bookmarks`]): shown and played, never written.
    /// Every edit below refuses it, and its row draws no edit bar.
    pub read_only: bool,
}

impl Playlist {
    /// When the list was last changed: the player's stamp, else the file's mtime (a list a PC
    /// wrote carries no stamp).
    pub fn edited_at(&self) -> Option<i64> {
        self.edited.filter(|&t| t > 0).or_else(|| {
            let at = fs::metadata(&self.file).ok()?.modified().ok()?;
            let at = at.duration_since(std::time::UNIX_EPOCH).ok()?;
            Some(at.as_secs() as i64)
        })
    }
}

#[derive(Debug, Default)]
pub struct Store {
    pub dir: PathBuf,
    pub lists: Vec<Playlist>,
}

/// The file is not there while its drive is. The music folder itself must be there: a boot reads
/// the playlists ~8 s before the card mounts, and they are read again when it does.
pub(crate) fn gone(p: &str) -> bool {
    let root: PathBuf = Path::new(p).components().take(3).collect();
    p.starts_with('/') && !Path::new(p).exists() && root.exists()
}

/// Which of `paths`, files with the lost one's name in their tags, it is now: one that is there on
/// the same drive, in its old folder if it can be.
pub(crate) fn moved_to<'a>(lost: &str, paths: &'a [impl AsRef<str>]) -> Option<&'a str> {
    let drive = |p: &str| p.split('/').nth(1).map(str::to_string);
    let folder = Path::new(lost).parent();
    let here = || {
        let same = paths.iter().map(|p| p.as_ref());
        same.filter(|p| drive(p) == drive(lost) && Path::new(p).exists())
    };
    here()
        .find(|p| Path::new(p).parent() == folder)
        .or_else(|| here().min())
}

impl Store {
    /// Read every `.m3u8` and `.m3u` in `dir` (or across all search directories if `dir == DIR`).
    /// A missing directory is skipped — the common case is an unmounted card or a device
    /// that has never had a playlist made on it.
    pub fn open(dir: impl AsRef<Path>) -> Store {
        let primary_dir = dir.as_ref().to_path_buf();
        let dirs_to_scan: Vec<PathBuf> = if primary_dir == Path::new(DIR) {
            SEARCH_DIRS.iter().map(PathBuf::from).collect()
        } else {
            vec![primary_dir.clone()]
        };

        let mut lists: Vec<Playlist> = Vec::new();
        let mut seen_files: BTreeSet<PathBuf> = BTreeSet::new();
        let mut seen_stems: BTreeSet<String> = BTreeSet::new();

        for d in dirs_to_scan {
            if let Ok(entries) = fs::read_dir(&d) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !is_playlist_file(&path) {
                        continue;
                    }
                    if let Ok(canonical) = path.canonicalize() {
                        if !seen_files.insert(canonical) {
                            continue;
                        }
                    } else if !seen_files.insert(path.clone()) {
                        continue;
                    }
                    if let Some(list) = parse_file(&path) {
                        let stem = list
                            .file
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_lowercase();
                        if !stem.is_empty() && !seen_stems.insert(stem) {
                            continue;
                        }
                        lists.push(list);
                    }
                }
            }
        }
        lists.sort_by(|a, b| cinder_ui::collate::cmp(&a.name, &b.name));
        Store {
            dir: primary_dir,
            lists,
        }
    }

    /// A song the PC renamed or moved: its entry names a file that is gone, but its label still says
    /// "Artist - Title". Each such entry takes the path that song has now, in its old folder if it
    /// is there. In memory only; the file follows at the next edit.
    ///
    /// Only within one drive, and only to a file that is there: with the card out, its entries
    /// must not move to another copy on the internal storage.
    pub fn relink(&mut self, tracks: impl FnOnce() -> Vec<cinder_db::Track>) {
        let gone = |e: &&mut Entry| !e.label.is_empty() && gone(&e.uri);
        let mut lost: Vec<&mut Entry> = self
            .lists
            .iter_mut()
            .filter(|l| !l.read_only)
            .flat_map(|l| l.entries.iter_mut())
            .filter(gone)
            .collect();
        if lost.is_empty() {
            return;
        }
        let mut by_label: std::collections::HashMap<String, Vec<String>> = Default::default();
        for t in tracks() {
            let label = crate::likes::base(&format!("{} - {}", t.artist, t.title));
            by_label.entry(label).or_default().push(t.filename);
        }
        for e in &mut lost {
            let Some(paths) = by_label.get(&crate::likes::base(&e.label)) else {
                continue;
            };
            if let Some(now) = moved_to(&e.uri, paths).map(str::to_string) {
                eprintln!("cinder: playlist song renamed: {} -> {now}", e.uri);
                e.uri = now;
            }
        }
    }

    pub fn get(&self, id: i64) -> Option<&Playlist> {
        self.lists.iter().find(|p| p.id == id)
    }

    /// The list an EDIT may write: every caller of this changes the file, so a read-only list is
    /// not found here, and [`Store::get`] still finds it to play.
    fn index_of(&self, id: i64) -> Option<usize> {
        self.lists.iter().position(|p| p.id == id && !p.read_only)
    }

    /// Create an empty playlist and write it. Returns its id.
    ///
    /// The file is written immediately rather than on first use: an empty playlist that exists
    /// only in memory would vanish on a reboot, and the reboot might be the crash the user is
    /// about to cause by testing something else.
    pub fn create(&mut self, name: &str) -> std::io::Result<i64> {
        let name = clean_name(name);
        let stem = unique_stem(&name, &self.taken_stems());
        let file = self.dir.join(format!("{stem}.{EXT}"));
        let mut list = Playlist {
            id: id_for(&stem),
            name,
            file,
            entries: Vec::new(),
            cover: None,
            edited: None,
            read_only: false,
        };
        write_file(&mut list)?;
        let id = list.id;
        self.lists.push(list);
        self.sort();
        Ok(id)
    }

    /// Rename in place. The FILE keeps its name — the id is derived from the stem, and renaming
    /// the file would change the id under the UI that is holding it. The display name lives in the
    /// `#PLAYLIST:` directive, which is what m3u readers use anyway.
    pub fn rename(&mut self, id: i64, name: &str) -> std::io::Result<()> {
        let Some(index) = self.index_of(id) else {
            return Ok(());
        };
        let was = self.lists[index].clone();
        self.lists[index].name = clean_name(name);
        self.save(index, was)?;
        self.sort();
        Ok(())
    }

    pub fn delete(&mut self, id: i64) -> std::io::Result<()> {
        let Some(index) = self.index_of(id) else {
            return Ok(());
        };
        let list = self.lists.remove(index);
        match fs::remove_file(&list.file) {
            Ok(()) => Ok(()),
            // Already gone is the outcome we wanted.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => {
                self.lists.insert(index, list);
                Err(e)
            }
        }
    }

    /// Write list `index`. A write the drive refuses puts `was` back: what the screens show is what
    /// is kept, and doing the same again works rather than answering "Already in".
    fn save(&mut self, index: usize, was: Playlist) -> std::io::Result<()> {
        let done = write_file(&mut self.lists[index]);
        if done.is_err() {
            self.lists[index] = was;
        }
        done
    }

    /// Append a track. A track already in the list is NOT added twice — a playlist is a set the
    /// user is curating, and the second tap is much more likely to be "did that register?" than
    /// "I want it twice".
    pub fn add(&mut self, id: i64, uri: &str, label: &str) -> std::io::Result<bool> {
        let Some(index) = self.index_of(id) else {
            return Ok(false);
        };
        if uri.trim().is_empty() || self.lists[index].entries.len() >= MAX_TRACKS {
            return Ok(false);
        }
        if self.lists[index].entries.iter().any(|e| e.uri == uri) {
            return Ok(false);
        }
        let was = self.lists[index].clone();
        self.lists[index].entries.push(Entry {
            uri: uri.to_string(),
            label: label.to_string(),
            glued: false,
        });
        self.save(index, was)?;
        Ok(true)
    }

    /// Append many tracks and write the file ONCE — `(uri, label)` pairs, the same rules as `add`
    /// (no duplicates, nothing past the cap). `add` rewrites the whole file per track, which for a
    /// saved Up Next of a few hundred songs is a few hundred rewrites of a growing file on FAT.
    /// Returns how many went in.
    pub fn add_many(&mut self, id: i64, items: &[(String, String)]) -> std::io::Result<usize> {
        let Some(index) = self.index_of(id) else {
            return Ok(0);
        };
        let was = self.lists[index].clone();
        let list = &mut self.lists[index];
        let mut added = 0;
        // A set, not a scan per item: a whole folder tree (#56) can be thousands of songs.
        let mut have: std::collections::HashSet<String> =
            list.entries.iter().map(|e| e.uri.clone()).collect();
        for (uri, label) in items {
            if list.entries.len() >= MAX_TRACKS {
                break;
            }
            if uri.trim().is_empty() || !have.insert(uri.clone()) {
                continue;
            }
            list.entries.push(Entry {
                uri: uri.clone(),
                label: label.clone(),
                glued: false,
            });
            added += 1;
        }
        if added > 0 {
            self.save(index, was)?;
        }
        Ok(added)
    }

    /// Replace the members with an edited order — the playlist editor's DONE.
    ///
    /// `resolved[i]` is the library object id entry `i` resolved to when the page was built, or
    /// None for an entry whose file the library does not have right now (a card that is out, a
    /// file deleted since). `order` is the editor's result: the ids to keep, in their new order.
    ///
    /// **An entry the library could not resolve is never dropped by an edit.** The editor never
    /// showed it, so the owner cannot have meant to remove it — and "the SD card was out when I
    /// reordered" must not cost a playlist its card half. Each one stays directly after the
    /// member it followed (or at the top, if it led the list); if that member was removed, after
    /// the nearest one before it that was kept.
    ///
    /// Returns false, writing nothing, when the result is the list as it already is.
    pub fn reorder(
        &mut self,
        id: i64,
        resolved: &[Option<i64>],
        order: &[i64],
        glued: &[bool],
    ) -> std::io::Result<bool> {
        let Some(index) = self.index_of(id) else {
            return Ok(false);
        };
        let entries = &self.lists[index].entries;
        if resolved.len() != entries.len() {
            return Ok(false);
        }
        // Which entry each id in `order` means: the first unused entry with that id, so a file
        // listed twice keeps both copies apart.
        let mut slots: std::collections::HashMap<i64, std::collections::VecDeque<usize>> =
            Default::default();
        for (i, r) in resolved.iter().enumerate() {
            if let Some(oid) = r {
                slots.entry(*oid).or_default().push_back(i);
            }
        }
        // With each kept member's glue (`glued[j]` belongs to `order[j]`; missing = not glued).
        let kept_glue: Vec<(usize, bool)> = order
            .iter()
            .enumerate()
            .filter_map(|(j, oid)| {
                Some((
                    slots.get_mut(oid)?.pop_front()?,
                    glued.get(j).copied().unwrap_or(false),
                ))
            })
            .collect();
        let glue_of: std::collections::HashMap<usize, bool> = kept_glue.iter().copied().collect();
        let kept: Vec<usize> = kept_glue.into_iter().map(|(i, _)| i).collect();
        let is_kept: std::collections::HashSet<usize> = kept.iter().copied().collect();
        // Each unresolved entry's anchor: the nearest KEPT member before it, or None for the top.
        let mut leading: Vec<usize> = Vec::new();
        let mut after: std::collections::HashMap<usize, Vec<usize>> = Default::default();
        let mut anchor: Option<usize> = None;
        for (i, r) in resolved.iter().enumerate() {
            match r {
                Some(_) => {
                    if is_kept.contains(&i) {
                        anchor = Some(i);
                    }
                }
                None => match anchor {
                    Some(a) => after.entry(a).or_default().push(i),
                    None => leading.push(i),
                },
            }
        }
        let mut next: Vec<usize> = leading;
        for k in kept {
            next.push(k);
            if let Some(tail) = after.remove(&k) {
                next.extend(tail);
            }
        }
        let new_entries: Vec<Entry> = next
            .into_iter()
            .map(|i| Entry {
                glued: glue_of.get(&i).copied().unwrap_or(entries[i].glued),
                ..entries[i].clone()
            })
            .collect();
        if new_entries == *entries {
            return Ok(false);
        }
        let was = self.lists[index].clone();
        self.lists[index].entries = new_entries;
        self.save(index, was)?;
        Ok(true)
    }

    /// Set (or clear) the playlist's picture. `path` names an image file or a music file whose
    /// embedded cover to borrow; `None` goes back to the automatic cover.
    ///
    /// Returns false for an id this store does not own — Sony's playlists live in a database this
    /// app must not write, so they can never carry one. Their rows still get the AUTOMATIC cover,
    /// which needs nothing stored anywhere.
    pub fn set_cover(&mut self, id: i64, path: Option<&str>) -> std::io::Result<bool> {
        let Some(index) = self.index_of(id) else {
            return Ok(false);
        };
        let next = path
            .map(|p| p.replace('\\', "/"))
            .filter(|p| !p.trim().is_empty());
        if self.lists[index].cover == next {
            return Ok(false);
        }
        let was = self.lists[index].clone();
        self.lists[index].cover = next;
        self.save(index, was)?;
        Ok(true)
    }

    fn taken_stems(&self) -> BTreeSet<String> {
        self.lists
            .iter()
            .filter_map(|p| {
                p.file
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(str::to_string)
            })
            .collect()
    }

    // The Library's one collation, so the store's order is the order the Playlists tab draws and
    // the A–Z rail files (`cinder_ui::collate`).
    fn sort(&mut self) {
        self.lists
            .sort_by(|a, b| cinder_ui::collate::cmp(&a.name, &b.name));
    }
}

/// Display name → a safe file stem. Everything that is not a letter, digit, space, dash or
/// underscore becomes `_`, because this string becomes a path on a FAT volume.
pub fn safe_stem(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_alphanumeric() || ch == ' ' || ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
        if out.chars().count() >= MAX_STEM {
            break;
        }
    }
    let out = out.trim().trim_matches('.').trim().to_string();
    if out.is_empty() {
        "Playlist".to_string()
    } else {
        out
    }
}

fn unique_stem(name: &str, taken: &BTreeSet<String>) -> String {
    let base = safe_stem(name);
    // FAT does not tell `road` from `Road`: writing one replaces the other.
    let taken = |s: &str| (taken.iter()).any(|t| t.to_lowercase() == s.to_lowercase());
    if !taken(&base) {
        return base;
    }
    for n in 2..1000 {
        let candidate = format!("{base} {n}");
        if !taken(&candidate) {
            return candidate;
        }
    }
    format!("{base} {}", std::process::id())
}

/// Trim and collapse whitespace; keep it to something a row can show.
pub fn clean_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control() && *c != '\t')
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let cleaned = cleaned.chars().take(64).collect::<String>();
    if cleaned.is_empty() {
        "Playlist".to_string()
    } else {
        cleaned
    }
}

/// Stable, negative id from the file stem. Negative because MediaStore ids are positive, so the
/// sign is what tells a playlist row where it came from.
pub fn id_for(stem: &str) -> i64 {
    // FNV-1a, 64-bit.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in stem.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    // Keep it comfortably inside i64 and never 0, then flip the sign.
    -(((hash % (i64::MAX as u64 - 1)) + 1) as i64)
}

impl Playlist {
    /// The FILE whose picture this playlist draws, or None to keep the generated gradient.
    ///
    /// Three sources, most deliberate first. Each one is a thing the user did, and the later ones
    /// only answer when the earlier ones have nothing to say:
    ///
    ///   1. **`#EXTIMG:`** — chosen on the device, or written by a PC-side tool.
    ///   2. **A picture beside the playlist file** (`Night Drives.m3u8` → `Night Drives.jpg`).
    ///      This is the whole PC story: drop a JPEG next to the playlist and it is the cover, with
    ///      nothing to edit and nothing to learn. Checked on every open rather than cached,
    ///      because the volume it lives on is the one Windows mounts.
    ///   3. **The first member track**, whose embedded art becomes the cover automatically. This
    ///      is what makes a playlist look like something without anyone doing anything, and it is
    ///      what Sony's own playlists get, since they cannot carry the other two.
    ///
    /// The returned path is handed to the art cache, which keys on it — so a cover shared with an
    /// album (case 3, the common one) costs nothing extra to decode or store.
    pub fn cover_source(&self) -> Option<String> {
        if let Some(explicit) = self.cover.as_ref().filter(|c| !c.trim().is_empty()) {
            return Some(explicit.clone());
        }
        if let Some(sidecar) = self.sidecar_cover() {
            return Some(sidecar);
        }
        self.entries.first().map(|e| e.uri.clone())
    }

    /// An image file sitting next to the playlist and sharing its stem, if there is one. Tried in
    /// [`COVER_EXTS`] order, and in both cases of each extension — this volume is exFAT, which is
    /// case-insensitive, but the SD card may be mounted by a driver that is not.
    fn sidecar_cover(&self) -> Option<String> {
        for ext in COVER_EXTS {
            for cand in [
                self.file.with_extension(ext),
                self.file.with_extension(ext.to_uppercase()),
            ] {
                if cand.is_file() {
                    return cand.to_str().map(str::to_string);
                }
            }
        }
        None
    }

    /// Was this playlist's picture CHOSEN, rather than inherited from its first track? True for
    /// an `#EXTIMG:` line and for a picture dropped beside the file; false for the automatic one.
    ///
    /// The page asks, so it knows whether it has anything to offer putting back.
    pub fn cover_is_custom(&self) -> bool {
        self.cover.as_ref().is_some_and(|c| !c.trim().is_empty()) || self.sidecar_cover().is_some()
    }

    /// Is this cover source a PICTURE (decode the file itself), rather than a music file whose
    /// embedded art we want?
    pub fn cover_is_image(path: &str) -> bool {
        Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| COVER_EXTS.contains(&e.to_lowercase().as_str()))
            .unwrap_or(false)
    }
}

fn parse_file(path: &Path) -> Option<Playlist> {
    // An `.m3u` from Windows can start with a mark or be in Windows' own letters. Read as broken
    // UTF-8, the first edit wrote every such path back broken.
    let body = crate::lyrics::decode(&fs::read(path).unwrap_or_default());
    if body.is_empty() {
        return None;
    }
    let stem = path.file_stem()?.to_str()?.to_string();
    let mut name = stem.clone();
    let mut entries: Vec<Entry> = Vec::new();
    let mut pending_label = String::new();
    let mut cover: Option<String> = None;
    let mut edited: Option<i64> = None;
    let mut pending_glue = false;
    // `%20` for a space is a PC tool's spelling. A list the player wrote (the stamp comes first in
    // it) holds real file names, and those can have the letters `%20` in them.
    let real = |p: &str, ours: bool| {
        let p = p.replace('\\', "/");
        if ours {
            p
        } else {
            p.replace("%20", " ")
        }
    };

    for line in body.lines() {
        let line = line.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("#PLAYLIST:") {
            let candidate = clean_name(rest);
            if !candidate.is_empty() {
                name = candidate;
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("#EXTIMG:") {
            let rest = rest.trim();
            if !rest.is_empty() {
                cover = Some(real(rest, edited.is_some()));
            }
            continue;
        }
        if trimmed == GLUE_TAG {
            pending_glue = true;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix(EDITED_TAG) {
            // A line with no readable time still says "edited": the flag is the fact.
            edited = Some(rest.trim().parse::<i64>().unwrap_or(0).max(0));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("#EXTINF:") {
            // "#EXTINF:<seconds>,<label>"
            pending_label = rest
                .split_once(',')
                .map(|(_, l)| l.trim().to_string())
                .unwrap_or_default();
            continue;
        }
        if trimmed.starts_with('#') {
            continue;
        }
        if entries.len() >= MAX_TRACKS {
            break;
        }
        entries.push(Entry {
            uri: real(trimmed, edited.is_some()),
            label: std::mem::take(&mut pending_label),
            // The first member has nothing above it to be glued to.
            glued: std::mem::take(&mut pending_glue) && !entries.is_empty(),
        });
    }

    Some(Playlist {
        id: id_for(&stem),
        name,
        file: path.to_path_buf(),
        entries,
        cover,
        edited,
        read_only: false,
    })
}

/// The line that marks a playlist as changed on the player: `#CINDER-EDITED:<unix seconds>`.
/// Every other m3u reader skips it as a comment. A PC tool that takes the playlist back writes
/// the file without it, and the tag on the row goes with it. See `docs/PLAYLISTS.md`.
const EDITED_TAG: &str = "#CINDER-EDITED:";

/// `#CINDER-GLUE` on the line(s) before a member: glued to the member above (`Entry::glued`).
/// A comment to every other m3u reader. See `docs/PLAYLISTS.md`.
const GLUE_TAG: &str = "#CINDER-GLUE";

/// Write `list` to its file, and stamp it as edited on the player: every caller is the player
/// changing a playlist, which is exactly what the stamp records.
fn write_file(list: &mut Playlist) -> std::io::Result<()> {
    if let Some(parent) = list.file.parent() {
        fs::create_dir_all(parent)?;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    list.edited = Some(now);
    let mut body = String::from("#EXTM3U\n");
    body.push_str(&format!("#PLAYLIST:{}\n", list.name));
    body.push_str(&format!("{EDITED_TAG}{now}\n"));
    // Written back on every save, so adding a track or renaming the list cannot quietly drop the
    // cover the user chose. Before the members, where a header directive belongs.
    if let Some(cover) = &list.cover {
        body.push_str(&format!("#EXTIMG:{cover}\n"));
    }
    for (i, entry) in list.entries.iter().enumerate() {
        if entry.glued && i > 0 {
            body.push_str(GLUE_TAG);
            body.push('\n');
        }
        if !entry.label.is_empty() {
            // A tag can hold a line break, and what follows it would read back as a song.
            let label = entry.label.replace(['\r', '\n'], " ");
            body.push_str(&format!("#EXTINF:-1,{label}\n"));
        }
        body.push_str(&entry.uri);
        body.push('\n');
    }
    // A half-written playlist would be a list of tracks with the tail missing rather than an
    // obvious failure.
    crate::write_atomic(&list.file, body)
}

/// Where Sony's player keeps its ten bookmark lists, `bookmark01.json` … `bookmark10.json`. Owned
/// by uid 100, the user Cinder runs as, so they are read directly.
pub const BOOKMARK_DIR: &str = "/cache";

/// Sony's bookmark lists that have anything in them, as read-only playlists named the way Sony's
/// own player names them ("Bookmark List 1"). Nothing here writes: a list made on stock stays
/// Sony's, and appears again on stock exactly as it was.
///
/// The file, as Sony's player writes it (copied from the owner's player, 2026-10-24):
/// `{"children": [{"id": 805334073, "uri": "/data/mnt/external/MUSIC/….flac"}], "id": 0}`. The
/// `id` is an object id from the database Sony's scan built, which a rescan re-issues, so only the
/// path is kept, spelt the way the library spells it (`/contents_ext/…`).
pub fn sony_bookmarks(dir: impl AsRef<Path>) -> Vec<Playlist> {
    (1..=10)
        .filter_map(|n| {
            let file = dir.as_ref().join(format!("bookmark{n:02}.json"));
            let text = fs::read_to_string(&file).ok()?;
            let entries: Vec<Entry> = bookmark_uris(&text)
                .into_iter()
                .take(MAX_TRACKS)
                .map(|uri| Entry {
                    uri: crate::shared::canonical(&uri),
                    ..Default::default()
                })
                .collect();
            (!entries.is_empty()).then(|| Playlist {
                // \x1e cannot be in a file stem, so no `.m3u8` can take this id.
                id: id_for(&format!("\u{1e}sony-bookmark{n:02}")),
                name: format!("Bookmark List {n}"),
                file,
                entries,
                cover: None,
                edited: None,
                read_only: true,
            })
        })
        .collect()
}

/// Every `"uri"` string in one bookmark file, in order. Not a JSON parser: the file is Sony's,
/// one shape, and a string value is all that is read from it.
fn bookmark_uris(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("\"uri\"") {
        rest = rest[i + 5..].trim_start();
        let Some(value) = rest.strip_prefix(':').map(str::trim_start) else {
            continue;
        };
        let Some(value) = value.strip_prefix('"') else {
            continue;
        };
        let mut chars = value.chars();
        let Some(uri) = crate::net::read_str(&mut chars) else {
            break;
        };
        if !uri.is_empty() {
            out.push(uri);
        }
        rest = chars.as_str();
    }
    out
}

/// Build the UI rows for Cinder's own playlists, resolving each member path back to a library
/// track. A path that no longer resolves is dropped from the list but still counts in `tracks`,
/// which is the same honesty the Sony rows already have: "3 OF 4 TRACKS AVAILABLE" says the file
/// is missing rather than quietly shortening the playlist.
pub fn rows(store: &Store, db: Option<&cinder_db::Db>) -> Vec<cinder_ui::model::PlaylistRow> {
    // ONE QUERY FOR EVERY ENTRY OF EVERY PLAYLIST. This used to call `track_by_filename` per
    // entry, and that function runs a full `object_body` scan per call — so the cost was
    // (entries x library size), with no bound on either. On device (2026-09-05, 8 playlists over a
    // 3,456-track library) this function measured **3,802 ms**, which was 83% of the whole boot
    // dead time: `refresh_playlists` calls it during `cinder_db_open`, on every boot.
    //
    // `tracks_by_filenames` does one scan and indexes it, and is pinned to resolve every name
    // identically to `track_by_filename` (cinder-db: `batch_filename_resolution_matches_single`).
    // A miss stays a miss, so the `filter_map` below drops exactly the entries it dropped before.
    let resolved = db
        .map(|db| {
            // The members, PLUS each list's cover source when that names a music file: an
            // `#EXTIMG:` can point at a track the playlist does not contain, and resolving it in
            // the same batch keeps this one query per boot rather than one per playlist.
            let covers: Vec<String> = store
                .lists
                .iter()
                .filter_map(|l| l.cover_source())
                .filter(|src| !Playlist::cover_is_image(src))
                .collect();
            let names: Vec<&str> = store
                .lists
                .iter()
                .flat_map(|l| l.entries.iter().map(|e| e.uri.as_str()))
                .chain(covers.iter().map(String::as_str))
                .collect();
            db.tracks_by_filenames(&names).unwrap_or_default()
        })
        .unwrap_or_default();
    store
        .lists
        .iter()
        .map(|list| {
            let members: Vec<(&cinder_db::Track, bool)> = list
                .entries
                .iter()
                .filter_map(|entry| Some((resolved.get(entry.uri.as_str())?, entry.glued)))
                .collect();
            // Glue to "the member above" means the one above ON THE PAGE: a missing file between
            // two glued members does not break them apart, and the first member has nothing above.
            let glued: Vec<bool> = members
                .iter()
                .enumerate()
                .map(|(i, (_, g))| *g && i > 0)
                .collect();
            let track_list: Vec<cinder_ui::model::SongRow> = members
                .into_iter()
                .map(|(t, _)| crate::library::song_row_of(t))
                .collect();
            cinder_ui::model::PlaylistRow {
                id: list.id,
                name: list.name.clone(),
                tracks: list.entries.len() as u32,
                art: list.name.clone(),
                track_list,
                glued,
                user: !list.read_only,
                smart: false,
                rules: String::new(),
                edited: list.edited.is_some(),
                edited_at: list.edited_at(),
                // An `#EXTIMG:` line or a picture dropped beside the file — either way, a cover
                // the owner chose, which is what the page offers to put back to automatic.
                cover_custom: list.cover_is_custom(),
                // The album whose decoded cover this playlist borrows. An `#EXTIMG:` naming a
                // MUSIC file means "use that track's art", and resolves through the same map the
                // members just did — no extra query, and no second decode. A picture file has no
                // album behind it and is handled by `playlist_cover_images`.
                cover_album_id: list
                    .cover_source()
                    .filter(|src| !Playlist::cover_is_image(src))
                    .and_then(|src| resolved.get(src.as_str())?.album_id)
                    .unwrap_or(0),
            }
        })
        .collect()
}

/// Combine OUR editable playlists with Sony's read-only index of them: all of ours, and Sony's
/// rows of names we do not have.
///
/// Pure, and separated out so the precedence below is testable — it shipped wrong precisely
/// because nothing asserted it.
pub fn merge(
    ours: Vec<cinder_ui::model::PlaylistRow>,
    sonys: &[cinder_ui::model::PlaylistRow],
) -> Vec<cinder_ui::model::PlaylistRow> {
    // Two of OURS can share a name (New or Rename typed it twice), and both are the listener's:
    // only Sony's rows are folded away.
    let mut seen_names: std::collections::BTreeSet<String> =
        ours.iter().map(|r| r.name.to_lowercase()).collect();
    let mut rows = ours;
    rows.extend(
        (sonys.iter())
            .filter(|r| seen_names.insert(r.name.to_lowercase()))
            .cloned(),
    );
    rows.sort_by(|a, b| cinder_ui::collate::cmp(&a.name, &b.name));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The member paths, in order — what every assertion below actually cares about.
    fn uris(list: &Playlist) -> Vec<String> {
        list.entries.iter().map(|e| e.uri.clone()).collect()
    }

    struct Dir(PathBuf);
    impl Dir {
        fn new(tag: &str) -> Dir {
            let path = std::env::temp_dir().join(format!(
                "cinder_pl_{tag}_{}_{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Dir(path)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_change_the_drive_refuses_is_not_kept_in_memory_either() {
        let dir = Dir::new("refused");
        let mut store = Store::open(&dir.0);
        let id = store.create("Mine").unwrap();
        store.add(id, "/x/a.flac", "a").unwrap();
        let block = dir.0.join("Mine.m3u8.tmp");
        fs::create_dir(&block).unwrap(); // the drive is full: a folder where the new file goes
        let more = [("/x/b.flac".to_string(), "b".to_string())];
        assert!(store.add(id, "/x/b.flac", "b").is_err());
        assert!(store.add_many(id, &more).is_err());
        assert!(store.rename(id, "Other").is_err());
        assert!(store.set_cover(id, Some("/x/c.jpg")).is_err());
        assert!(store.reorder(id, &[Some(1)], &[], &[]).is_err());
        let list = store.get(id).unwrap();
        assert_eq!((list.name.as_str(), &list.cover), ("Mine", &None));
        assert_eq!(uris(list), ["/x/a.flac"]);
        fs::remove_dir(&block).unwrap();
        assert_eq!(
            store.add_many(id, &more).unwrap(),
            1,
            "the same again works"
        );
        assert_eq!(
            uris(&Store::open(&dir.0).lists[0]),
            ["/x/a.flac", "/x/b.flac"]
        );

        // Nor a delete: a folder in the file's place is one the drive will not remove.
        let file = dir.0.join("Mine.m3u8");
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(store.delete(id).is_err());
        assert!(store.get(id).is_some(), "still listed");
    }

    /// The player's drives are FAT: `road.m3u8` is `Road.m3u8`, and writing it replaced that list.
    #[test]
    fn a_name_that_differs_only_in_case_gets_its_own_file() {
        let dir = Dir::new("case");
        let mut store = Store::open(&dir.0);
        store.create("Road").unwrap();
        store.create("road").unwrap();
        let mut files: Vec<String> = (store.lists.iter())
            .map(|l| l.file.to_string_lossy().to_lowercase())
            .collect();
        files.dedup();
        assert_eq!(files.len(), 2, "{files:?}");
    }

    #[test]
    fn a_windows_m3u_reads_without_its_mark_and_in_its_own_letters() {
        let dir = Dir::new("windows");
        let bom = "\u{feff}#EXTM3U\n/contents/MUSIC/a.flac\n";
        fs::write(dir.0.join("bom.m3u8"), bom).unwrap();
        fs::write(dir.0.join("latin.m3u"), b"/contents/MUSIC/Bj\xf6rk.flac\n").unwrap();
        let get = |n: &str| uris(&parse_file(&dir.0.join(n)).unwrap());
        assert_eq!(get("bom.m3u8"), ["/contents/MUSIC/a.flac"]);
        assert_eq!(get("latin.m3u"), ["/contents/MUSIC/Bj\u{f6}rk.flac"]);
    }

    /// A tag can hold a line break, and a file name the letters `%20`: neither may change what the
    /// list reads back as.
    #[test]
    fn what_the_player_writes_reads_back_the_same() {
        let dir = Dir::new("roundtrip");
        let mut store = Store::open(&dir.0);
        let id = store.create("Mix").unwrap();
        let file = "/contents/MUSIC/My%20Song.mp3";
        store.add(id, file, "A - Intro\r\nReprise").unwrap();
        assert_eq!(uris(&Store::open(&dir.0).lists[0]), vec![file]);
    }

    /// Two of the listener's own lists can have one name (New, or Rename, typed it twice): both
    /// are shown. Only Sony's index of them is folded away.
    #[test]
    fn two_lists_of_one_name_are_both_shown() {
        let row = |id, name: &str, user| cinder_ui::model::PlaylistRow {
            id,
            name: name.into(),
            user,
            ..Default::default()
        };
        let ours = vec![row(-1, "Road", true), row(-2, "road", true)];
        let sonys = [
            row(7, "Road", false),
            row(8, "Gym", false),
            row(9, "gym", false),
        ];
        let mut ids: Vec<i64> = merge(ours, &sonys).iter().map(|r| r.id).collect();
        ids.sort();
        assert_eq!(ids, [-2, -1, 8]);
    }

    #[test]
    fn create_add_and_reopen() {
        let dir = Dir::new("create");
        let mut store = Store::open(&dir.0);
        assert!(store.lists.is_empty());

        let id = store.create("Night Bus").unwrap();
        assert!(id < 0, "user playlist ids must be negative");
        assert!(store.add(id, "/contents/MUSIC/a.flac", "A - One").unwrap());
        assert!(store.add(id, "/contents/MUSIC/b.flac", "B - Two").unwrap());

        let reopened = Store::open(&dir.0);
        assert_eq!(reopened.lists.len(), 1);
        assert_eq!(reopened.lists[0].name, "Night Bus");
        assert_eq!(reopened.lists[0].id, id, "the id must survive a reopen");
        assert_eq!(
            uris(&reopened.lists[0]),
            vec!["/contents/MUSIC/a.flac", "/contents/MUSIC/b.flac"]
        );
        assert_eq!(reopened.lists[0].entries[1].label, "B - Two");
    }

    /// A song renamed on the PC keeps its place; one that is really gone, or whose only other copy
    /// is on another drive, keeps its old path.
    #[test]
    fn a_renamed_song_is_found_by_its_label() {
        let dir = Dir::new("relink");
        let at = |n: &str| dir.0.join(n).to_str().unwrap().to_string();
        for n in ["02-09 Ebony Eyes.flac", "here.flac"] {
            fs::write(at(n), "x").unwrap();
        }
        let mut store = Store::open(&dir.0);
        let id = store.create("eyes").unwrap();
        let adds = [
            (at("09 - Ebony Eyes.flac"), "Stevie Wonder - Ebony Eyes"),
            (at("here.flac"), "A - Here"),
            (at("gone.flac"), "A - Gone"),
            ("/contents_ext/MUSIC/b.flac".into(), "A - Here"),
        ];
        for (p, l) in &adds {
            store.add(id, p, l).unwrap();
        }
        let track = |n: &str, artist: &str, title: &str| cinder_db::Track {
            filename: at(n),
            artist: artist.into(),
            title: title.into(),
            ..Default::default()
        };
        store.relink(|| {
            vec![
                track("02-09 Ebony Eyes.flac", "Stevie Wonder", "Ebony  eyes"),
                track("here.flac", "A", "Here"),
                track("not-there.flac", "A", "Gone"),
            ]
        });
        let want = [
            at("02-09 Ebony Eyes.flac"),
            at("here.flac"),
            at("gone.flac"),
            "/contents_ext/MUSIC/b.flac".into(),
        ];
        assert_eq!(uris(&store.lists[0]), want);
        // Nothing missing: the library is not read.
        store.lists[0].entries.truncate(2);
        store.relink(|| unreachable!());
    }

    /// The editor's DONE: the new order is written, and a member the library could not resolve —
    /// one the editor never showed — stays in the file, after the member it followed.
    #[test]
    fn reorder_keeps_the_entries_the_editor_never_saw() {
        let dir = Dir::new("reorder");
        let mut store = Store::open(&dir.0);
        let id = store.create("Mix").unwrap();
        for n in ["a", "sd1", "b", "c", "sd2"] {
            store.add(id, &format!("/x/{n}.flac"), n).unwrap();
        }
        // a, b, c resolve to ids 1, 2, 3; the two card tracks do not.
        let resolved = [Some(1), None, Some(2), Some(3), None];
        // Unchanged order: nothing written.
        assert!(!store.reorder(id, &resolved, &[1, 2, 3], &[]).unwrap());
        // c first, b removed.
        assert!(store.reorder(id, &resolved, &[3, 1], &[]).unwrap());
        let got = uris(&Store::open(&dir.0).lists[0]);
        assert_eq!(
            got,
            ["/x/c.flac", "/x/sd2.flac", "/x/a.flac", "/x/sd1.flac"]
        );
        // A stale description of the file (the wrong length) changes nothing.
        assert!(!store.reorder(id, &[Some(1)], &[1], &[]).unwrap());
        // Remove everything shown: the card tracks are all that is left, in their order.
        let resolved = [Some(3), None, Some(1), None];
        assert!(store.reorder(id, &resolved, &[], &[]).unwrap());
        assert_eq!(
            uris(&Store::open(&dir.0).lists[0]),
            ["/x/sd2.flac", "/x/sd1.flac"]
        );
    }

    /// A file listed twice keeps both copies apart through a reorder.
    #[test]
    fn reorder_tells_duplicates_apart() {
        let dir = Dir::new("reorder_dup");
        fs::write(
            dir.0.join("d.m3u8"),
            "#EXTM3U\n/x/a.flac\n/x/b.flac\n/x/a.flac\n",
        )
        .unwrap();
        let mut store = Store::open(&dir.0);
        let id = store.lists[0].id;
        assert!(store
            .reorder(id, &[Some(1), Some(2), Some(1)], &[2, 1, 1], &[])
            .unwrap());
        assert_eq!(
            uris(&Store::open(&dir.0).lists[0]),
            ["/x/b.flac", "/x/a.flac", "/x/a.flac"]
        );
    }

    #[test]
    fn a_list_with_no_stamp_is_dated_by_its_file() {
        let dir = Dir::new("mtime");
        let file = dir.0.join("pc.m3u8");
        fs::write(&file, "#EXTM3U\n/x/a.flac\n").unwrap();
        let then = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        let pc = fs::File::options().write(true).open(&file).unwrap();
        pc.set_modified(then).unwrap();
        let mut list = Store::open(&dir.0).lists.remove(0);
        assert_eq!(list.edited_at(), Some(1_000_000_000));
        // The player's stamp wins; one with no readable time does not.
        list.edited = Some(77);
        assert_eq!(list.edited_at(), Some(77));
        list.edited = Some(0);
        assert_eq!(list.edited_at(), Some(1_000_000_000));
    }

    /// Every write by the player stamps the file as edited; a file a PC wrote carries no stamp,
    /// and other m3u readers see the stamp as a comment.
    #[test]
    fn a_playlist_changed_on_the_player_is_stamped_edited() {
        let dir = Dir::new("edited");
        fs::write(
            dir.0.join("pc.m3u8"),
            "#EXTM3U\n#PLAYLIST:From the PC\n/x/a.flac\n",
        )
        .unwrap();
        let mut store = Store::open(&dir.0);
        assert_eq!(
            store.lists[0].edited, None,
            "a PC-written file is not edited"
        );
        let id = store.lists[0].id;
        store.add(id, "/x/b.flac", "B").unwrap();
        let body = fs::read_to_string(dir.0.join("pc.m3u8")).unwrap();
        assert!(
            body.lines().any(|l| l.starts_with("#CINDER-EDITED:")),
            "{body}"
        );
        let reopened = Store::open(&dir.0);
        assert!(reopened.lists[0].edited.is_some());
        assert_eq!(
            uris(&reopened.lists[0]),
            ["/x/a.flac", "/x/b.flac"],
            "the stamp is not a member"
        );
        // A stamp with no readable time still counts.
        fs::write(
            dir.0.join("odd.m3u8"),
            "#EXTM3U\n#CINDER-EDITED:soon\n/x/a.flac\n",
        )
        .unwrap();
        let odd = Store::open(&dir.0);
        assert!(odd
            .lists
            .iter()
            .find(|l| l.name == "odd")
            .unwrap()
            .edited
            .is_some());
    }

    #[test]
    fn adding_the_same_track_twice_is_a_no_op() {
        let dir = Dir::new("dup");
        let mut store = Store::open(&dir.0);
        let id = store.create("Dupes").unwrap();
        assert!(store.add(id, "/x/a.flac", "A").unwrap());
        assert!(!store.add(id, "/x/a.flac", "A").unwrap());
        assert_eq!(store.get(id).unwrap().entries.len(), 1);
    }

    /// Save Up Next's bulk add: the order kept, duplicates and blanks skipped, one file written that
    /// reopens with every track.
    #[test]
    fn add_many_keeps_order_and_skips_duplicates() {
        let dir = Dir::new("many");
        let mut store = Store::open(&dir.0);
        let id = store.create("Up Next").unwrap();
        let items: Vec<(String, String)> = ["b", "a", "b", "", "c"]
            .iter()
            .map(|n| {
                (
                    if n.is_empty() {
                        String::new()
                    } else {
                        format!("/x/{n}.flac")
                    },
                    n.to_string(),
                )
            })
            .collect();
        assert_eq!(store.add_many(id, &items).unwrap(), 3);
        assert_eq!(
            uris(&Store::open(&dir.0).lists[0]),
            vec!["/x/b.flac", "/x/a.flac", "/x/c.flac"]
        );
        assert_eq!(
            store.add_many(id, &items).unwrap(),
            0,
            "a second save of the same list adds nothing"
        );
        assert_eq!(
            store.add_many(-1, &items).unwrap(),
            0,
            "an unknown playlist takes nothing"
        );
    }

    #[test]
    fn rename_keeps_the_id_and_the_tracks() {
        let dir = Dir::new("rename");
        let mut store = Store::open(&dir.0);
        let id = store.create("Old").unwrap();
        store.add(id, "/x/a.flac", "A").unwrap();
        store.rename(id, "  New   Name  ").unwrap();

        let reopened = Store::open(&dir.0);
        assert_eq!(
            reopened.lists[0].name, "New Name",
            "whitespace is collapsed"
        );
        assert_eq!(reopened.lists[0].id, id, "renaming must not move the id");
        assert_eq!(reopened.lists[0].entries.len(), 1);
    }

    #[test]
    fn delete_removes_the_file() {
        let dir = Dir::new("delete");
        let mut store = Store::open(&dir.0);
        let id = store.create("Gone").unwrap();
        let file = store.get(id).unwrap().file.clone();
        store.delete(id).unwrap();
        assert!(!file.exists());
        assert!(Store::open(&dir.0).lists.is_empty());
        // Deleting twice is not an error — the second call has nothing to do.
        store.delete(id).unwrap();
    }

    /// Glue (plan 1c) is saved by the editor's DONE as `#CINDER-GLUE`, read back, and cleared.
    #[test]
    fn glue_round_trips_through_the_file() {
        let dir = Dir::new("glue");
        let mut store = Store::open(&dir.0);
        let id = store.create("Glued").unwrap();
        let items: Vec<(String, String)> = ["/x/a.flac", "/x/b.flac", "/x/c.flac"]
            .iter()
            .map(|u| (u.to_string(), String::new()))
            .collect();
        store.add_many(id, &items).unwrap();
        let resolved = [Some(1), Some(2), Some(3)];
        // Glue b to a. A glue flag on the top row means nothing and is not written.
        assert!(store
            .reorder(id, &resolved, &[1, 2, 3], &[true, true, false])
            .unwrap());
        let body = std::fs::read_to_string(&store.get(id).unwrap().file).unwrap();
        assert_eq!(body.matches(GLUE_TAG).count(), 1, "{body}");
        let back = Store::open(&dir.0);
        let glued: Vec<bool> = back.lists[0].entries.iter().map(|e| e.glued).collect();
        assert_eq!(glued, [false, true, false]);
        // Unchanged order and glue writes nothing; clearing the glue does.
        let mut store = back;
        assert!(!store
            .reorder(id, &resolved, &[1, 2, 3], &[false, true, false])
            .unwrap());
        assert!(store
            .reorder(id, &resolved, &[1, 2, 3], &[false; 3])
            .unwrap());
        assert!(!std::fs::read_to_string(&store.get(id).unwrap().file)
            .unwrap()
            .contains(GLUE_TAG));
    }

    #[test]
    fn names_that_are_not_filenames_still_work() {
        let dir = Dir::new("names");
        let mut store = Store::open(&dir.0);
        let id = store.create("2 a.m. / rain :: ЛЕТО").unwrap();
        let list = store.get(id).unwrap();
        let stem = list.file.file_stem().unwrap().to_str().unwrap();
        assert!(
            !stem.contains('/') && !stem.contains(':'),
            "stem must be path-safe: {stem}"
        );
        // The name the user typed survives in full, in the file, not in the file NAME.
        assert_eq!(Store::open(&dir.0).lists[0].name, "2 a.m. / rain :: ЛЕТО");
    }

    #[test]
    fn two_playlists_with_the_same_name_get_different_files() {
        let dir = Dir::new("clash");
        let mut store = Store::open(&dir.0);
        let first = store.create("Mix").unwrap();
        let second = store.create("Mix").unwrap();
        assert_ne!(first, second);
        assert_eq!(Store::open(&dir.0).lists.len(), 2);
    }

    #[test]
    fn an_empty_name_becomes_a_usable_one() {
        assert_eq!(clean_name("   "), "Playlist");
        assert_eq!(safe_stem("///"), "___");
    }

    #[test]
    fn junk_lines_are_skipped_when_reading() {
        let dir = Dir::new("junk");
        fs::write(dir.0.join("Hand Made.m3u8"),
                  "#EXTM3U\n#PLAYLIST:Hand Made\n\n# a comment\n#EXTINF:200,A - One\n/x/a.flac\n/x/b.flac\n")
            .unwrap();
        let store = Store::open(&dir.0);
        assert_eq!(store.lists.len(), 1);
        assert_eq!(store.lists[0].name, "Hand Made");
        assert_eq!(uris(&store.lists[0]), vec!["/x/a.flac", "/x/b.flac"]);
        assert_eq!(store.lists[0].entries[0].label, "A - One");
    }

    /// The cover survives every other edit, and `#EXTIMG:` round-trips.
    #[test]
    fn a_chosen_cover_is_written_back_and_survives_the_other_edits() {
        let d = Dir::new("cover");
        let mut store = Store::open(&d.0);
        let id = store.create("Night Bus").unwrap();
        store.add(id, "/contents/MUSIC/a.flac", "A - a").unwrap();
        assert!(
            !store.get(id).unwrap().cover_is_custom(),
            "a new playlist has no chosen cover"
        );
        // …and its AUTOMATIC cover is its first member.
        assert_eq!(
            store.get(id).unwrap().cover_source().as_deref(),
            Some("/contents/MUSIC/a.flac")
        );

        assert!(store.set_cover(id, Some("/contents/MUSIC/b.flac")).unwrap());
        assert!(
            !store.set_cover(id, Some("/contents/MUSIC/b.flac")).unwrap(),
            "no-op is reported"
        );
        assert!(store.get(id).unwrap().cover_is_custom());
        assert_eq!(
            store.get(id).unwrap().cover_source().as_deref(),
            Some("/contents/MUSIC/b.flac")
        );

        // It is IN THE FILE, and it survives adding a track and a rename — both rewrite the file,
        // and a cover dropped by an unrelated edit is exactly the bug this asserts against.
        let body = fs::read_to_string(&store.get(id).unwrap().file).unwrap();
        assert!(body.contains("#EXTIMG:/contents/MUSIC/b.flac"), "{body}");
        store.add(id, "/contents/MUSIC/c.flac", "C - c").unwrap();
        store.rename(id, "Late Bus").unwrap();
        let reopened = Store::open(&d.0);
        let pl = reopened.get(id).unwrap();
        assert_eq!(
            pl.cover.as_deref(),
            Some("/contents/MUSIC/b.flac"),
            "an edit dropped the cover"
        );
        assert_eq!(pl.name, "Late Bus");
        assert_eq!(uris(pl).len(), 2);

        // Clearing puts it back to automatic — the first member again.
        let mut store = reopened;
        assert!(store.set_cover(id, None).unwrap());
        assert!(!store.get(id).unwrap().cover_is_custom());
        assert_eq!(
            store.get(id).unwrap().cover_source().as_deref(),
            Some("/contents/MUSIC/a.flac")
        );
        assert!(!fs::read_to_string(&store.get(id).unwrap().file)
            .unwrap()
            .contains("#EXTIMG"));
    }

    /// A picture dropped beside the playlist is its cover, with nothing to configure. This is the
    /// whole PC story for arbitrary artwork, so it is the one that must not need a directive.
    #[test]
    fn a_picture_beside_the_playlist_is_its_cover() {
        let d = Dir::new("sidecar");
        let mut store = Store::open(&d.0);
        let id = store.create("Night Bus").unwrap();
        store.add(id, "/contents/MUSIC/a.flac", "A - a").unwrap();
        let jpg = store.get(id).unwrap().file.with_extension("jpg");
        fs::write(&jpg, b"not really a jpeg").unwrap();

        let store = Store::open(&d.0);
        let pl = store.get(id).unwrap();
        assert_eq!(
            pl.cover_source().as_deref(),
            jpg.to_str(),
            "the sidecar wins over the member"
        );
        assert!(
            pl.cover_is_custom(),
            "a picture the owner placed is a chosen cover"
        );
        assert!(pl.cover.is_none(), "…and it needed no #EXTIMG to say so");
        assert!(Playlist::cover_is_image(jpg.to_str().unwrap()));
        assert!(!Playlist::cover_is_image("/contents/MUSIC/a.flac"));

        // An explicit #EXTIMG still beats it: it is the more deliberate of the two.
        let mut store = store;
        store.set_cover(id, Some("/contents/MUSIC/z.flac")).unwrap();
        assert_eq!(
            store.get(id).unwrap().cover_source().as_deref(),
            Some("/contents/MUSIC/z.flac"),
        );
    }

    #[test]
    fn a_playlist_written_by_the_pc_without_our_directives_still_loads() {
        let dir = Dir::new("plain");
        fs::write(dir.0.join("From PC.m3u8"), "/x/a.flac\r\n/x/b.flac\r\n").unwrap();
        let store = Store::open(&dir.0);
        assert_eq!(
            store.lists[0].name, "From PC",
            "falls back to the file name"
        );
        assert_eq!(uris(&store.lists[0]).len(), 2);
    }

    #[test]
    fn m3u_and_windows_paths_supported() {
        let dir = Dir::new("m3u_win");
        fs::write(
            dir.0.join("Synced Playlist.m3u"),
            "MUSIC\\Artist\\Album\\01%20Track.flac\r\n..\\MUSIC\\b.mp3\n",
        )
        .unwrap();
        let store = Store::open(&dir.0);
        assert_eq!(store.lists.len(), 1);
        assert_eq!(store.lists[0].name, "Synced Playlist");
        assert_eq!(
            uris(&store.lists[0]),
            vec!["MUSIC/Artist/Album/01 Track.flac", "../MUSIC/b.mp3"]
        );
    }

    #[test]
    fn ids_are_stable_and_distinct() {
        assert_eq!(id_for("Night Bus"), id_for("Night Bus"));
        assert_ne!(id_for("Night Bus"), id_for("Night Bus 2"));
        assert!(id_for("anything") < 0);
    }

    /// The playlist as Cinder writes it (`contracts/cinder-playlist.m3u8`; Flint's `read_player`
    /// and `without_stamp` are held to the same file): name, stamp, cover, label, both volumes.
    #[test]
    fn the_shared_playlist_reads_as_flint_expects() {
        let file =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/cinder-playlist.m3u8");
        let list = parse_file(&file).unwrap();
        assert_eq!(
            (list.name.as_str(), list.edited, list.cover.as_deref()),
            (
                "Late Night On The Bus",
                Some(1790000000),
                Some("/contents/Art/late-night.jpg")
            )
        );
        assert_eq!(
            uris(&list),
            [
                "/contents/MUSIC/Wunderhorse - Cub/06 - Wunderhorse - Teal.flac",
                "/contents_ext/MUSIC/Nick Drake/01 Pink Moon.flac"
            ]
        );
        assert_eq!(list.entries[0].label, "Wunderhorse - Teal");
        assert!(list.entries[1].glued, "Pink Moon is glued to Teal");
    }

    #[test]
    fn a_ten_thousand_line_playlist_is_read_whole() {
        let dir = Dir::new("big");
        let file = dir.0.join("big.m3u8");
        let body: String = (0..10_000)
            .map(|i| format!("#EXTINF:-1,Artist {i} - Song {i}\n/contents/MUSIC/Artist {i}/{i:05} Song.flac\n"))
            .collect();
        fs::write(&file, format!("#EXTM3U\n{body}")).unwrap();
        let t = std::time::Instant::now();
        let list = parse_file(&file).unwrap();
        eprintln!("10,000 lines read in {:?}", t.elapsed());
        assert_eq!(list.entries.len(), 10_000);
        assert_eq!(list.entries[9_999].label, "Artist 9999 - Song 9999");
    }

    // Sony's bookmark files, byte for byte as they came off the owner's player (2026-10-24).
    const BOOKMARK01: &str = "{\n \"children\" : \n [\n  {\n   \"id\" : 805334073,\n   \"uri\" : \"/data/mnt/external/MUSIC/Bowery Electric - Beat/02 - Bowery Electric - Empty Words.flac\"\n  }\n ],\n \"id\" : 0\n}";
    const BOOKMARK02: &str = "{\n \"children\" : \n [\n  {\n   \"id\" : 805334371,\n   \"uri\" : \"/data/mnt/external/MUSIC/Nina Simone - Pastel Blues/07 - Nina Simone - Ain't No Use.flac\"\n  }\n ],\n \"id\" : 0\n}";
    const BOOKMARK_EMPTY: &str = "{\n \"children\" : [],\n \"id\" : 0\n}";

    #[test]
    fn sony_bookmark_lists_are_read_and_never_written() {
        let dir = Dir::new("bookmarks");
        fs::write(dir.0.join("bookmark01.json"), BOOKMARK01).unwrap();
        fs::write(dir.0.join("bookmark02.json"), BOOKMARK02).unwrap();
        for n in 3..=10 {
            fs::write(dir.0.join(format!("bookmark{n:02}.json")), BOOKMARK_EMPTY).unwrap();
        }
        let lists = sony_bookmarks(&dir.0);
        let names: Vec<&str> = lists.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(
            names,
            ["Bookmark List 1", "Bookmark List 2"],
            "empty lists are left out"
        );
        assert_eq!(
            uris(&lists[1]),
            ["/contents_ext/MUSIC/Nina Simone - Pastel Blues/07 - Nina Simone - Ain't No Use.flac"]
        );
        assert!(lists[0].id < 0 && lists[0].id != lists[1].id);

        let mut store = Store::open(&dir.0);
        store.lists.extend(lists);
        let id = store.lists[0].id;
        assert!(store.get(id).is_some(), "found to play");
        assert!(!store.add(id, "/contents/MUSIC/a.flac", "a").unwrap());
        assert_eq!(
            store
                .add_many(id, &[("/x.flac".into(), "x".into())])
                .unwrap(),
            0
        );
        assert!(!store.set_cover(id, Some("/x.jpg")).unwrap());
        store.rename(id, "Mine").unwrap();
        store.delete(id).unwrap();
        assert_eq!(
            store.get(id).map(|l| l.name.as_str()),
            Some("Bookmark List 1")
        );
        assert_eq!(
            fs::read_to_string(dir.0.join("bookmark01.json")).unwrap(),
            BOOKMARK01
        );
    }

    #[test]
    fn bookmark_strings_unescape() {
        let text = r#"{"children":[{"id":1,"uri":"/data/mnt/internal/MUSIC/A \"B\"\\C\/D \u00e9\ud83c\udfb5.flac"},{"uri" : ""}]}"#;
        assert_eq!(
            bookmark_uris(text),
            ["/data/mnt/internal/MUSIC/A \"B\"\\C/D é🎵.flac"]
        );
        assert!(bookmark_uris(r#"{"uri":"never closes"#).is_empty());
        assert!(sony_bookmarks("/nonexistent-cinder-dir").is_empty());
    }
}
