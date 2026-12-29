//! A playlist's Cover chip: a list of the covers it can have (Automatic, then each album in
//! it, then Picture), the canvas's three choices. Picture opens a second list of the files in
//! `cinder_covers` (`cinder_core::playlist_pictures`); the one picked is saved as the playlist's
//! `#EXTIMG:` line, and drawn through `playlist_picture`.

use super::*;
use cinder_ui::playlist_cover::{self as pc, Choice};

/// What the cover of playlist `id` can be, and which one it is now.
fn choices(s: &Snapshot, id: i64) -> (Vec<Choice>, usize) {
    let Some(pl) = s.playlists.iter().find(|p| p.id == id) else {
        return (Vec::new(), 0);
    };
    let all: Vec<Choice> = pc::choices(&s.library, pl)
        .into_iter()
        .filter(|c| !matches!(c, Choice::Picture(_)))
        .collect();
    let at = all.iter().position(|c| pc::is_current(&s.library, pl, c));
    (all, at.unwrap_or(0))
}

impl Ui {
    pub(super) fn open_cover(&mut self, id: i64) {
        self.pick_scroll = 0;
        self.cover_pictures = None;
        self.cover_listing = None;
        self.sheet = Some(Sheet::Cover(id));
    }

    /// Rows on the sheet now: the choices and the Picture row, or the pictures (or the one hint).
    pub(super) fn cover_rows(&self, id: i64) -> usize {
        match &self.cover_pictures {
            Some(pics) => pics.len().max(1),
            None => choices(&self.snap, id).0.len() + 1,
        }
    }

    /// The listing asked for has come: fill the second list.
    pub(super) fn settle_cover(&mut self, s: &Snapshot) {
        if self.cover_listing.is_some_and(|n| n != s.pictures.0) {
            self.cover_listing = None;
            self.cover_pictures = Some(s.pictures.1.to_vec());
        }
    }

    pub(super) fn draw_cover(
        c: &mut Canvas,
        t: &Theme,
        f: &FontSet,
        (size, snap, scroll): (Size, &Snapshot, i32),
        pictures: Option<&[std::path::PathBuf]>,
        listing: bool,
        id: i64,
    ) {
        let text = cinder_ui::i18n::text;
        let head = ("", text("Cover"));
        if let Some(pics) = pictures {
            let names: Vec<String> = pics.iter().map(|p| stem(p)).collect();
            let mut rows: Vec<(&str, u32)> = names.iter().map(|n| (n.as_str(), 0)).collect();
            if rows.is_empty() {
                // The folder is where a PC puts them: say so rather than show nothing.
                let hint = match listing {
                    true => text("Loading…"),
                    false => text("Copy pictures into the cinder_covers folder to use them"),
                };
                rows.push((hint, 0));
            }
            let worn = snap
                .playlists
                .iter()
                .find(|p| p.id == id)
                .and_then(|p| crate::playlist_picture::path_by_key(p.cover_album_id));
            let sel = pics.iter().position(|p| Some(p) == worn.as_ref());
            // `usize::MAX` marks no row: the picture on show is not one of these.
            sheet5::genres(
                c,
                t,
                f,
                size,
                head,
                &rows,
                sel.unwrap_or(usize::MAX),
                scroll,
            );
            return;
        }
        let (all, mut sel) = choices(snap, id);
        // A picture on the playlist marks the Picture row, as an album marks its own.
        let wears = snap
            .playlists
            .iter()
            .find(|p| p.id == id)
            .is_some_and(|p| crate::playlist_picture::path_by_key(p.cover_album_id).is_some());
        if wears {
            sel = all.len();
        }
        let mut rows: Vec<(&str, u32)> = all
            .iter()
            .map(|c| match c {
                Choice::Album { name, .. } => (cinder_ui::song_lists::album_shown(name), 0),
                _ => (text("Automatic"), 0),
            })
            .collect();
        rows.push((text("Picture"), 0));
        sheet5::genres(c, t, f, size, head, &rows, sel, scroll);
    }

    pub(super) fn tap_cover_sheet(&mut self, id: i64, y: i32) {
        if let Some(pics) = self.cover_pictures.clone() {
            match sheet5::genre_hit(self.cover_rows(id), self.pick_scroll, y) {
                // "Loading…" is not a choice.
                SheetHit::Item(_) if self.cover_listing.is_some() => {}
                SheetHit::Item(i) => {
                    // The hint row (empty folder) has no picture behind it: it only closes.
                    self.sheet = None;
                    if let Some(path) = pics.get(i).and_then(|p| p.to_str()) {
                        // `album` 0: the row takes the picture's key when the list is rebuilt.
                        self.edit(Edit::Cover(id, Some(path.to_string()), 0));
                    }
                }
                SheetHit::Close => self.sheet = None,
                SheetHit::Panel => {}
            }
            return;
        }
        let (all, _) = choices(&self.snap, id);
        match sheet5::genre_hit(all.len() + 1, self.pick_scroll, y) {
            SheetHit::Item(i) if i == all.len() => {
                self.cover_pictures = Some(Vec::new());
                self.cover_listing = Some(self.snap.pictures.0);
                self.cmds.push(Cmd::Pictures);
                self.pick_scroll = 0;
            }
            SheetHit::Item(i) => {
                self.sheet = None;
                let (path, album) = match &all[i] {
                    Choice::Album {
                        object_id,
                        album_id,
                        ..
                    } => (self.snap.files.path.get(object_id).cloned(), *album_id),
                    _ => (None, 0),
                };
                self.edit(Edit::Cover(id, path, album));
            }
            SheetHit::Close => self.sheet = None,
            SheetHit::Panel => {}
        }
    }
}

/// A picture's name as the list shows it: the file name without its extension.
fn stem(p: &std::path::Path) -> String {
    p.file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}
