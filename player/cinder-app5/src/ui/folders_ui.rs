//! The Folders view of the Library: the drive as it is, a folder at a time.

use super::*;
use cinder_ui::folders5::{self, Row};

/// The views the header offers: Folders only while Settings ▸ Library ▸ Folders is on.
pub(super) fn pickable() -> Vec<View> {
    let on = crate::settings::flag("v5_folders", true);
    View::ALL
        .into_iter()
        .filter(|v| on || *v != View::Folders)
        .collect()
}

impl Ui {
    /// Places ▸ Folders: the Library on its Folders view, at the top.
    pub(super) fn open_folders(&mut self) -> i32 {
        self.go(Screen::Library);
        self.set_view(View::Folders);
        ACT_NONE
    }

    /// The folder being shown, for Folders only.
    fn folder_here(&self) -> Option<usize> {
        folders5::here(&self.snap.library, self.lib.folder)
    }

    /// The song row `k` stands for, when it is a song (Songs, or a track in a folder).
    pub(super) fn lib_song(&self, k: usize) -> Option<i64> {
        let (lib, i) = (&self.snap.library, self.lists.order.rows[k]);
        match self.lib.view {
            View::Songs => Some(lib.songs[i].object_id),
            View::Folders => folders5::song(lib, &self.lib, i).map(|s| s.object_id),
            _ => None,
        }
    }

    /// The open folder's tracks and the one row `k` is; none for a subfolder.
    pub(super) fn folder_songs(&self, k: usize) -> (Vec<i64>, usize) {
        let lib = &self.snap.library;
        match (self.folder_here(), folders5::row(self.lists.order.rows[k])) {
            (Some(f), Row::Track(j)) => (
                lib.folders[f].tracks.iter().map(|t| t.object_id).collect(),
                j,
            ),
            _ => (Vec::new(), 0),
        }
    }

    /// Shuffle: everything from the open folder down (or from every volume at the top).
    pub(super) fn folder_all(&self) -> Vec<i64> {
        let lib = &self.snap.library;
        let mut ids = Vec::new();
        let tops = self
            .folder_here()
            .map_or(lib.folder_roots.clone(), |f| vec![f]);
        for d in tops {
            folders5::all_tracks(lib, d, &mut ids);
        }
        ids
    }

    /// A tap on row `k`: a subfolder opens, a track plays its folder from there.
    pub(super) fn tap_folder_row(&mut self, k: usize) -> i32 {
        match folders5::row(self.lists.order.rows[k]) {
            Row::Dir(d) => {
                self.lib.folder = Some(d);
                self.lib.scroll_px = 0;
                self.motion.fling_v = 0.0;
                self.dirty = true;
                ACT_NONE
            }
            Row::Track(_) => {
                let (ids, start) = self.folder_songs(k);
                self.play(&ids, start)
            }
        }
    }

    /// Back inside a folder: one level up. False at the top, where Back is the Library's.
    pub(super) fn folder_up(&mut self) -> bool {
        let up = match (self.lib.view, self.lib.folder) {
            (View::Folders, Some(f)) => folders5::up(&self.snap.library, f),
            _ => return false,
        };
        (self.lib.folder, self.lib.scroll_px, self.motion.fling_v) = (up, 0, 0.0);
        self.dirty = true;
        true
    }

    /// The header's back arrow (its left end) goes up.
    pub(super) fn folder_up_at(&mut self, x: i32) -> bool {
        x < lib5::BACK_W && self.folder_up()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn snap(two_roots: bool) -> Arc<Snapshot> {
        let mut lib = cinder_ui::Library::sample();
        if two_roots {
            // A second volume: the top level is then a real choice.
            lib.folders.push(cinder_ui::model::FolderRow {
                path: "/sd".into(),
                name: "/sd".into(),
                ..Default::default()
            });
            lib.folder_roots.push(lib.folders.len() - 1);
        }
        lib.prepare_order();
        let files = crate::backend::Files {
            path: lib
                .songs
                .iter()
                .map(|r| (r.object_id, format!("/m/{}", r.object_id)))
                .collect(),
            song: crate::backend::rows_of(&lib),
            ..Default::default()
        };
        Arc::new(Snapshot {
            library: Arc::new(lib),
            files: Arc::new(files),
            ..Snapshot::default()
        })
    }

    fn open(s: &Arc<Snapshot>) -> Ui {
        let mut u = Ui::new(None, Default::default());
        u.size = Size::Big;
        u.prefs_rev = None;
        u.open_folders();
        u.draw(s);
        u
    }

    /// The tap point of row `k`.
    fn row_y(u: &Ui, k: usize) -> i32 {
        (0..800)
            .find(|&y| {
                lib5::hit(
                    &u.fonts,
                    &u.theme,
                    u.size,
                    &u.lib,
                    u.lists.order.rows.len(),
                    100,
                    y,
                ) == Some(LibHit::Row(k))
            })
            .unwrap()
    }

    #[test]
    fn one_volume_skips_its_root_and_a_folder_opens_and_goes_back() {
        let _turn = crate::settings::fresh();
        let s = snap(false);
        let mut u = open(&s);
        assert_eq!(
            (u.screen.clone(), u.lib.view),
            (Screen::Library, View::Folders)
        );
        assert_eq!(u.lib.folder, None, "the top level");
        assert_eq!(u.lists.order.rows.len(), 2, "the root's two folders");
        let y = row_y(&u, 0);
        u.tap(100, y);
        u.draw(&s);
        assert_eq!(u.lib.folder, Some(1));
        assert_eq!(u.lists.order.rows.len(), s.library.folders[1].tracks.len());
        assert_eq!(u.input(BTN_BACK), ACT_NONE);
        assert_eq!((u.lib.folder, u.screen.clone()), (None, Screen::Library));
        assert_eq!(u.input(BTN_BACK), ACT_NONE);
        assert_eq!(u.screen, Screen::NowPlaying, "at the top Back leaves");
    }

    #[test]
    fn two_volumes_list_the_roots() {
        let _turn = crate::settings::fresh();
        let s = snap(true);
        let u = open(&s);
        assert_eq!(u.lists.order.rows, s.library.folder_roots);
    }

    #[test]
    fn a_track_tap_plays_that_folders_tracks_from_it() {
        let _turn = crate::settings::fresh();
        let s = snap(false);
        let mut u = open(&s);
        let y = row_y(&u, 0);
        u.tap(100, y);
        u.draw(&s);
        let y = row_y(&u, 2);
        assert_eq!(u.tap(100, y), ACT_PLAY_INDEX);
        let want: Vec<String> = s.library.folders[1]
            .tracks
            .iter()
            .map(|t| format!("/m/{}", t.object_id))
            .collect();
        let q = u.q();
        assert_eq!((q.pending.clone(), q.start), (want, 2));
    }

    #[test]
    fn the_picker_hides_folders_when_the_setting_is_off() {
        let _turn = crate::settings::fresh();
        assert!(pickable().contains(&View::Folders));
        let _ = crate::settings::set("v5_folders", "0");
        assert!(!pickable().contains(&View::Folders));
    }

    /// Found on the player 12-09: Folders off, and the Library still opened inside a folder.
    #[test]
    fn the_library_leaves_folders_once_the_setting_is_off() {
        let _turn = crate::settings::fresh();
        let s = snap(false);
        let mut u = open(&s);
        u.go(Screen::NowPlaying);
        let _ = crate::settings::set("v5_folders", "0");
        u.go(Screen::Library);
        assert_eq!(u.lib.view, View::Songs);
    }
}
