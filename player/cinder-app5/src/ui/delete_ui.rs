//! Delete from the player, on Song info and Album info (`settings::flag("delete_music")`): one
//! tap arms the button for [`SURE`], a second deletes the file or every file of the album.

use super::*;
use cinder_ui::i18n::text;

impl Ui {
    /// The songs a Delete on this page takes, and whether it is the album's (also a song of a CUE
    /// album: its one file holds every track, as in v0.4); with the album's or song's name.
    pub(super) fn delete_target(&self) -> Option<(Vec<i64>, bool, String)> {
        let Screen::Page(kind) = &self.screen else {
            return None;
        };
        match kind {
            Kind::Info(id) => {
                let r = self.snap.song(*id)?;
                let cue = pages::find_album(&self.snap, r.album_id, &r.art).filter(|a| {
                    !a.cue.is_empty() && a.track_list.iter().any(|t| t.object_id == *id)
                });
                Some(match cue {
                    Some(a) => (
                        a.track_list.iter().map(|t| t.object_id).collect(),
                        true,
                        a.name.clone(),
                    ),
                    None => (vec![*id], false, r.title.clone()),
                })
            }
            Kind::AlbumInfo(id, name) => {
                let a = pages::find_album(&self.snap, *id, name)?;
                let ids = a.track_list.iter().map(|t| t.object_id).collect();
                let ids = cinder_ui::delete::only_here(&self.snap.library, ids);
                (!ids.is_empty()).then(|| (ids, true, a.name.clone()))
            }
            _ => None,
        }
    }

    /// The button's words, or none where it is not wanted (the switch is off, or another page).
    pub(super) fn delete_label(&self) -> Option<String> {
        if !crate::settings::flag("delete_music", false) {
            return None;
        }
        let (ids, album, _) = self.delete_target()?;
        Some(match (album, self.del.is_some()) {
            (false, false) => text("Delete from the player").into(),
            (false, true) => text("Tap again to delete the file").into(),
            (true, false) => text("Delete the album from the player").into(),
            (true, true) if ids.len() == 1 => text("Tap again to delete 1 song").into(),
            (true, true) => cinder_ui::ui_format!("Tap again to delete {n} songs", n = ids.len()),
        })
    }

    /// A tap on the button: arm it, or (armed) delete, go back a screen and skip the song if it
    /// was the one playing. Up Next loses what was still to come of it, as v0.4.
    pub(super) fn tap_delete(&mut self) -> i32 {
        let Some((ids, _, title)) = self.delete_target() else {
            return ACT_NONE;
        };
        self.dirty = true;
        if self.del.take().is_none() {
            self.del = Some(Instant::now());
            return ACT_NONE;
        }
        let paths: Vec<String> = ids
            .iter()
            .filter_map(|id| self.snap.files.path.get(id).cloned())
            .collect();
        self.cmds.push(Cmd::Delete(paths, title));
        {
            let mut q = self.q();
            for k in (0..q.next().len()).rev() {
                if ids.contains(&q.next()[k]) {
                    q.remove(k);
                }
            }
        }
        // Back would open the song's own menu again, here or further down, without its song.
        for (_, _, sheet) in &mut self.trail {
            sheet.take_if(|s| matches!(s.0, Sheet::Actions | Sheet::Item));
        }
        self.back();
        match self.snap.now_id {
            Some(now) if ids.contains(&now) => ACT_NEXT,
            _ => ACT_NONE,
        }
    }
}
