//! A long press on a song opens its actions: the same sheet the ••• opens, so a theme can hide ••• .

use super::*;
use cinder_ui::search::Hit as Found;
use cinder_ui::type5::{self, TypeHit};
use cinder_ui::up5::Drag;

impl Ui {
    /// A still hold that the reorder did not take. Some = handled (the sheet is open); None = no
    /// song row here, nothing changed.
    pub fn hold(&mut self, x: i32, y: i32) -> Option<i32> {
        if self.locked {
            return None;
        }
        if self.sheet == Some(Sheet::Shelf) && !self.shelf_edit {
            return (self.hold_pin(x, y) || self.hold_carry(x, y)).then_some(ACT_NONE);
        }
        if self.sheet.is_some() {
            return None;
        }
        if self.viz_hold(x, y) {
            return Some(ACT_NONE);
        }
        if let Some(answer) = self.hold_folder(x, y) {
            return answer;
        }
        let Some(id) = self.song_at(x, y) else {
            if !self.hold_item(x, y) {
                return None;
            }
            self.dirty = true;
            return Some(ACT_NONE);
        };
        self.open_actions(id);
        self.dirty = true;
        Some(ACT_NONE)
    }

    /// The song whose row is under (x, y), whatever x: the row's own hit or its •••.
    fn song_at(&self, x: i32, y: i32) -> Option<i64> {
        match self.screen {
            Screen::Library if self.lib.song_rows() || self.lib.view == View::Folders => {
                let n = self.lists.order.rows.len();
                match lib5::hit(&self.fonts, &self.theme, self.size, &self.lib, n, x, y)? {
                    LibHit::Row(k) | LibHit::More(k) => self.lib_song(k),
                    _ => None,
                }
            }
            Screen::Page(_) => match self.page_hit(x, y)? {
                PageHit::Item(i) | PageHit::More(i) => match self.page.items[i] {
                    Item::Song(id, _) => Some(id),
                    _ => None,
                },
                _ => None,
            },
            Screen::Search => match type5::hit(
                self.size,
                &self.typing.typed,
                &self.typing.found.1,
                self.typing.scroll,
                x,
                y,
            )? {
                TypeHit::Row(i) | TypeHit::More(i) => match self.typing.found.1[i] {
                    Found::Song(k) => Some(self.snap.library.songs[k].object_id),
                    _ => None,
                },
                _ => None,
            },
            // Up Next's rows still to come are lifted to reorder (`lifted_in_place`); the playing
            // and the played ones open the sheet. Declined, the lift was a tap and replayed the
            // song (12-20).
            Screen::UpNext => {
                // The hit first: it reads the queue too, and the lock is not re-entrant.
                let hit = self.up_hit(x, y)?;
                let q = self.q();
                match hit {
                    UpHit::Now => q.now(),
                    UpHit::Heard(k) => q.hist.len().checked_sub(k + 1).map(|i| q.hist[i]),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// A held row lifted on its own place, the finger having gone less than half a row: opens
    /// that song's actions instead of shifting it. True when it did.
    pub(super) fn lifted_in_place(&mut self, d: Drag) -> bool {
        let half = self.with_up(|u| u.row_h()) / 2;
        if d.from != d.to || (d.y - self.up.reorder_y).abs() >= half {
            return false;
        }
        let id = match self.screen {
            Screen::EditList(l) => list_ids(&self.snap, l).get(d.from).copied(),
            _ => {
                let q = self.q();
                q.list.get(q.idx + 1 + d.from).copied()
            }
        };
        id.map(|id| self.open_actions(id)).is_some()
    }
}
