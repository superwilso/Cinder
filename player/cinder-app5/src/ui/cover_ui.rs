//! A playlist's Cover chip: a list of the covers it can have (Automatic, then each album in
//! it), the canvas's "An album" choice. Pictures from the drive (the canvas's third choice) are
//! not offered: v0.5's library does not list them.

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
        self.sheet = Some(Sheet::Cover(id));
    }

    pub(super) fn cover_rows(&self, id: i64) -> usize {
        choices(&self.snap, id).0.len()
    }

    pub(super) fn draw_cover(
        c: &mut Canvas,
        t: &Theme,
        f: &FontSet,
        (size, snap, scroll): (Size, &Snapshot, i32),
        id: i64,
    ) {
        let (all, sel) = choices(snap, id);
        let text = cinder_ui::i18n::text;
        let rows: Vec<(&str, u32)> = all
            .iter()
            .map(|c| match c {
                Choice::Album { name, .. } => (name.as_str(), 0),
                _ => (text("Automatic"), 0),
            })
            .collect();
        let head = ("", text("Cover"));
        sheet5::genres(c, t, f, size, head, &rows, sel, scroll);
    }

    pub(super) fn tap_cover_sheet(&mut self, id: i64, y: i32) {
        let (all, _) = choices(&self.snap, id);
        match sheet5::genre_hit(all.len(), self.pick_scroll, y) {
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
