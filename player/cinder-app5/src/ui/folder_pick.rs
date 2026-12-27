//! Holding a folder in Library ▸ Folders picks it, taps pick more, and Add to playlist takes them
//! all with everything below (#56, as v0.4 had it). `folder_sel` empty: not picking.

use super::*;
use cinder_ui::folders5::{self, Row};
use cinder_ui::select5::{self, Tap};

impl Ui {
    /// The subfolder whose row is under (x, y) on the Folders view.
    fn folder_at(&self, x: i32, y: i32) -> Option<usize> {
        if self.screen != Screen::Library || self.lib.view != View::Folders {
            return None;
        }
        let n = self.lists.order.rows.len();
        match lib5::hit(&self.fonts, &self.theme, self.size, &self.lib, n, x, y)? {
            LibHit::Row(k) | LibHit::More(k) => match folders5::row(self.lists.order.rows[k]) {
                Row::Dir(d) => Some(d),
                Row::Track(_) => None,
            },
            _ => None,
        }
    }

    fn toggle_folder(&mut self, d: usize) {
        match self.folder_sel.iter().position(|&s| s == d) {
            Some(at) => drop(self.folder_sel.remove(at)),
            None => self.folder_sel.push(d),
        }
        self.dirty = true;
    }

    /// A hold while on the Folders view. Some: it was ours (the answer is `hold`'s); None: not.
    pub(super) fn hold_folder(&mut self, x: i32, y: i32) -> Option<Option<i32>> {
        if let Some(d) = self.folder_at(x, y) {
            self.toggle_folder(d);
            return Some(Some(ACT_NONE));
        }
        // Where the buttons are, Shuffle's own hold must not answer.
        let on_button = !self.folder_sel.is_empty() && select5::hit(self.size, y).is_some();
        on_button.then_some(None)
    }

    /// A tap on the Library while picking: nothing opens or plays but the way out.
    pub(super) fn tap_picking(&mut self, x: i32, y: i32) -> i32 {
        match select5::hit(self.size, y) {
            Some(Tap::Cancel) => drop(self.end_picking()),
            Some(Tap::Add) => self.add_picked(),
            None => {
                if let Some(d) = self.folder_at(x, y) {
                    self.toggle_folder(d);
                    return ACT_NONE;
                }
                let n = self.lists.order.rows.len();
                match lib5::hit(&self.fonts, &self.theme, self.size, &self.lib, n, x, y) {
                    Some(LibHit::View) if x < lib5::BACK_W => drop(self.end_picking()),
                    Some(LibHit::Return) => self.go(Screen::NowPlaying),
                    Some(LibHit::PlayPause) => return self.play_pause(),
                    _ => {}
                }
            }
        }
        ACT_NONE
    }

    /// Stop picking; false when nothing was.
    pub(super) fn end_picking(&mut self) -> bool {
        let was = !self.folder_sel.is_empty();
        self.folder_sel.clear();
        self.dirty |= was;
        was
    }

    /// The picked folders and everything below them, in the rows' order, to the playlist sheet.
    fn add_picked(&mut self) {
        let lib = &self.snap.library;
        let picked: Vec<usize> = (self.lists.order.rows.iter())
            .copied()
            .filter(|d| self.folder_sel.contains(d))
            .collect();
        let mut ids = Vec::new();
        for &d in &picked {
            folders5::all_tracks(lib, d, &mut ids);
        }
        // One folder: a new playlist starts out with its name.
        let name = match picked[..] {
            [d] => folders5::label(&lib.folders[d]).to_string(),
            _ => String::new(),
        };
        self.end_picking();
        self.add_to_list(ids, name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::folders_ui::tests::{open, row_y};
    use cinder_ui::model::{FolderRow, Library};
    use std::sync::Arc;

    const SIZES: [Size; 2] = [Size::Big, Size::Huge];

    /// Music: Artist (two songs, and Album with one), Empty, Other (two songs).
    fn snap() -> Arc<Snapshot> {
        let mut lib = Library::sample();
        let songs: Vec<_> = lib.songs.iter().take(5).cloned().collect();
        let folder = |name: &str, tracks: &[usize], subdirs: Vec<usize>, parent| FolderRow {
            path: format!("/contents/{name}"),
            name: name.into(),
            parent,
            tracks: tracks.iter().map(|&i| songs[i].clone()).collect(),
            subdirs,
            ..Default::default()
        };
        lib.folders = vec![
            folder("Music", &[], vec![1, 3, 4], None),
            folder("Artist", &[0, 1], vec![2], Some(0)),
            folder("Album", &[2], vec![], Some(1)),
            folder("Empty", &[], vec![], Some(0)),
            folder("Other", &[3, 4], vec![], Some(0)),
        ];
        lib.folder_roots = vec![0];
        lib.prepare_order();
        Arc::new(Snapshot {
            library: Arc::new(lib),
            ..Snapshot::default()
        })
    }

    fn ids(s: &Snapshot, at: &[usize]) -> Vec<i64> {
        at.iter().map(|&i| s.library.songs[i].object_id).collect()
    }

    fn at(s: &Arc<Snapshot>, size: Size) -> Ui {
        let mut u = open(s);
        u.size = size;
        u.draw(s);
        u
    }

    /// Press the middle of row `k`, having drawn what is there now.
    fn row(u: &mut Ui, s: &Arc<Snapshot>, k: usize) -> (i32, i32) {
        u.draw(s);
        (200, row_y(u, k))
    }

    fn button(u: &mut Ui, s: &Arc<Snapshot>, want: Tap) -> (i32, i32) {
        u.draw(s);
        let y = (0..800).find(|&y| select5::hit(u.size, y) == Some(want));
        (240, y.unwrap() + 4)
    }

    fn pick(u: &mut Ui, s: &Arc<Snapshot>, k: usize) {
        let (x, y) = row(u, s, k);
        assert_eq!(u.hold(x, y), Some(ACT_NONE));
    }

    fn tap_row(u: &mut Ui, s: &Arc<Snapshot>, k: usize) {
        let (x, y) = row(u, s, k);
        assert_eq!(u.tap(x, y), ACT_NONE);
    }

    #[test]
    fn a_hold_picks_taps_tick_and_add_takes_the_trees_in_the_rows_order() {
        let _turn = crate::settings::fresh();
        let s = snap();
        for size in SIZES {
            let mut u = at(&s, size);
            pick(&mut u, &s, 2);
            assert_eq!((u.folder_sel.clone(), u.sheet), (vec![4], None));
            // A tap ticks, a second unticks; neither opens the folder.
            tap_row(&mut u, &s, 1);
            tap_row(&mut u, &s, 1);
            tap_row(&mut u, &s, 0);
            assert_eq!((u.folder_sel.clone(), u.lib.folder), (vec![4, 1], None));
            let (x, y) = button(&mut u, &s, Tap::Add);
            u.tap(x, y);
            // Ticked Other first; the Library shows Artist first, its own songs and then Album's.
            assert_eq!(u.typing.adding, ids(&s, &[0, 1, 2, 3, 4]), "{size:?}");
            assert_eq!(u.typing.adding_name, "", "two folders name nothing");
            assert_eq!(u.sheet, Some(Sheet::Pick));
            assert!(u.folder_sel.is_empty());
        }
    }

    #[test]
    fn a_new_playlist_from_one_folder_starts_with_its_name() {
        let _turn = crate::settings::fresh();
        let s = snap();
        let mut u = at(&s, Size::Big);
        pick(&mut u, &s, 0);
        let (x, y) = button(&mut u, &s, Tap::Add);
        u.tap(x, y);
        u.draw(&s);
        let new = (0..800)
            .find(|&y| cinder_ui::sheet5::pick::hit(u.size, 0, 0, y) == SheetHit::Item(0))
            .unwrap();
        u.tap_pick(new);
        assert!(matches!(&u.screen, Screen::Name(Naming::New(i)) if *i == ids(&s, &[0, 1, 2])));
        assert_eq!(u.typing.typed.text, "Artist");
        // The next list asked for from anywhere starts blank.
        u.add_to_list(vec![1], String::new());
        assert_eq!(u.typing.adding_name, "");
    }

    #[test]
    fn back_cancel_and_the_arrow_end_it_and_change_nothing() {
        let _turn = crate::settings::fresh();
        let s = snap();
        for size in SIZES {
            let mut u = at(&s, size);
            tap_row(&mut u, &s, 0);
            assert_eq!(u.lib.folder, Some(1), "inside Artist");
            let cmds = u.cmds.len();
            for way in 0..3 {
                pick(&mut u, &s, 0);
                assert_eq!(u.folder_sel, vec![2]);
                match way {
                    0 => assert_eq!(u.input(BTN_BACK), ACT_NONE),
                    1 => {
                        let (x, y) = button(&mut u, &s, Tap::Cancel);
                        assert_eq!(u.tap(x, y), ACT_NONE);
                    }
                    _ => {
                        u.draw(&s);
                        let y = cinder_ui::lib5::header_mid(u.size);
                        assert_eq!(u.tap(20, y), ACT_NONE);
                    }
                }
                assert!(u.folder_sel.is_empty(), "way {way}");
                assert_eq!(
                    (u.lib.folder, u.screen.clone(), u.sheet),
                    (Some(1), Screen::Library, None),
                    "way {way}"
                );
            }
            assert_eq!(u.cmds.len(), cmds, "no edit, no play");
        }
    }

    #[test]
    fn hold_on_the_buttons_and_under_the_lock_does_nothing() {
        let _turn = crate::settings::fresh();
        let s = snap();
        let mut u = at(&s, Size::Huge);
        u.locked = true;
        let (x, y) = row(&mut u, &s, 0);
        assert_eq!(u.hold(x, y), None);
        assert!(u.folder_sel.is_empty());
        u.locked = false;
        pick(&mut u, &s, 0);
        // Shuffle's hold is where Add is now.
        let (x, y) = button(&mut u, &s, Tap::Add);
        assert_eq!((u.hold(x, y), u.sheet), (None, None));
        assert_eq!(u.folder_sel, vec![1]);
    }

    #[test]
    fn it_ends_when_a_rescan_changes_the_folders_or_the_page_is_left() {
        let _turn = crate::settings::fresh();
        let s = snap();
        let mut u = at(&s, Size::Big);
        pick(&mut u, &s, 0);
        // The same folders read again.
        let again = Arc::new(Snapshot {
            library: Arc::new((*s.library).clone()),
            ..(*s).clone()
        });
        u.draw(&again);
        assert_eq!(u.folder_sel, vec![1]);
        let mut lib = (*s.library).clone();
        lib.folders[4].path = "/contents/Renamed".into();
        u.draw(&Arc::new(Snapshot {
            library: Arc::new(lib),
            ..(*s).clone()
        }));
        assert!(u.folder_sel.is_empty());
        pick(&mut u, &s, 0);
        u.go(Screen::NowPlaying);
        assert!(u.folder_sel.is_empty());
        u.open_folders();
        pick(&mut u, &s, 0);
        u.open_folders();
        assert!(
            u.folder_sel.is_empty(),
            "Places > Folders starts at the top"
        );
    }
}
