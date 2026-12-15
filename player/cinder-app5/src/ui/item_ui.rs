//! A long press on a whole album, artist or playlist (a row or a grid cover) opens the item
//! sheet, and one on Shuffle asks what to shuffle by: the canvas's `holdFor` and `shuffleDown`.

use super::*;
use crate::settings;
use cinder_ui::shuffle::ShuffleBy;

/// What the item sheet is about: the songs, their name, and where the hold was, so Open can
/// tap the row again.
#[derive(Default)]
pub(super) struct Held {
    pub(super) ids: Vec<i64>,
    name: String,
    at: (i32, i32),
}

/// The item sheet's rows, in order.
const ROWS: [(&str, &str); 5] = [
    ("Play next", "next"),
    ("Add to Up Next", "queue"),
    ("Shuffle it", "shuffle"),
    ("Add to playlist", "queue"),
    ("Open", "folder"),
];

fn icon(word: &str) -> cinder_ui::kit::Icon {
    use cinder_ui::icons as i;
    match word {
        "next" => i::next,
        "shuffle" => i::shuffle,
        "folder" => i::folder,
        _ => i::queue,
    }
}

impl Ui {
    /// The songs a collection row, grid cover or album line under (x, y) stands for, and its name.
    pub(super) fn collection_at(&self, x: i32, y: i32) -> Option<(Vec<i64>, String)> {
        match self.screen {
            Screen::Library if !matches!(self.lib.view, View::Songs | View::Folders) => {
                let n = self.order.rows.len();
                let (LibHit::Row(k) | LibHit::More(k)) =
                    lib5::hit(&self.fonts, &self.theme, self.size, &self.lib, n, x, y)?
                else {
                    return None;
                };
                let lib = &self.snap.library;
                let at = self.order.rows[k];
                let name = match self.lib.view {
                    View::Albums => lib.albums_flat()[at].name.clone(),
                    View::Artists => lib.artists[at].name.clone(),
                    _ => self.snap.playlists[at].name.clone(),
                };
                Some((self.row_songs(k).0, name))
            }
            Screen::Page(_) => {
                let (PageHit::Item(i) | PageHit::More(i)) = self.page_hit(x, y)? else {
                    return None;
                };
                let Item::Album(id, name, _) = &self.page.items[i] else {
                    return None;
                };
                let a = pages::find_album(&self.snap, *id, name)?;
                Some((
                    a.track_list.iter().map(|t| t.object_id).collect(),
                    name.clone(),
                ))
            }
            _ => None,
        }
    }

    /// A hold on a collection opens its sheet; on Shuffle, the "Shuffle by" one; on a page's "+",
    /// it plays the page next. True when it did something.
    pub(super) fn hold_item(&mut self, x: i32, y: i32) -> bool {
        if let Some((ids, name)) = self.collection_at(x, y).filter(|c| !c.0.is_empty()) {
            self.item = Held {
                ids,
                name,
                at: (x, y),
            };
            self.sheet = Some(Sheet::Item);
            return true;
        }
        match self.screen {
            Screen::Library
                if lib5::hit(&self.fonts, &self.theme, self.size, &self.lib, 0, x, y)
                    == Some(LibHit::Shuffle) =>
            {
                self.sheet = Some(Sheet::ShuffleBy);
                true
            }
            Screen::Page(_) => match self.page_hit(x, y) {
                Some(PageHit::Chip(i)) if self.page.acts.get(i) == Some(&Do::AddUp) => {
                    let songs = self.page.songs.clone();
                    let label = Some(self.page.title.clone()).filter(|t| !t.is_empty());
                    self.queued(&songs, true, label);
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }

    pub(super) fn draw_item(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, item: &Held) {
        let n = item.ids.len();
        let kicker = format!(
            "{n} {}",
            cinder_ui::i18n::text(if n == 1 { "SONG" } else { "SONGS" })
        );
        let rows: Vec<Row> = ROWS
            .iter()
            .map(|(w, i)| Row::new(cinder_ui::i18n::text(w)).icon(Some(icon(i))))
            .collect();
        sheet5::song_actions(c, t, f, size, &kicker, &item.name, &rows);
    }

    pub(super) fn tap_item(&mut self, y: i32) -> i32 {
        let i = match sheet5::song_actions_hit(self.size, ROWS.len(), y) {
            SheetHit::Item(i) => i,
            SheetHit::Close => {
                self.sheet = None;
                return ACT_NONE;
            }
            SheetHit::Panel => return ACT_NONE,
        };
        self.sheet = None;
        let mut ids = std::mem::take(&mut self.item.ids);
        match i {
            0 | 1 => {
                let label = Some(self.item.name.clone());
                self.queued(&ids, i == 0, label);
            }
            2 => {
                self.q().deal_ids(&mut ids);
                return self.play(&ids, 0);
            }
            3 => (self.adding, self.pick_scroll, self.sheet) = (ids, 0, Some(Sheet::Pick)),
            _ => return self.tap(self.item.at.0, self.item.at.1),
        }
        ACT_NONE
    }

    pub(super) fn draw_shuffle_by(
        c: &mut Canvas,
        t: &Theme,
        f: &FontSet,
        size: Size,
        by: ShuffleBy,
    ) {
        let text = cinder_ui::i18n::text;
        let names = SHUFFLE_BY.map(text);
        let sel = ShuffleBy::ALL.iter().position(|b| *b == by);
        let head = ("", text("Shuffle by"));
        sheet5::sort(c, t, f, size, head, &names, sel.unwrap_or(0), false, None);
    }

    pub(super) fn tap_shuffle_by(&mut self, y: i32) -> i32 {
        match sheet5::sort_hit(SHUFFLE_BY.len(), false, 240, y) {
            SheetHit::Item(i) => {
                let by = ShuffleBy::ALL[i];
                self.q().by = by;
                self.cmds
                    .extend(settings::set("shuffle_by", by.token()).map(Cmd::Save));
                self.sheet = None;
                let ids = self.shuffled();
                return self.play(&ids, 0);
            }
            SheetHit::Close => self.sheet = None,
            SheetHit::Panel => {}
        }
        ACT_NONE
    }
}

/// The "Shuffle by" rows: `ShuffleBy::ALL` in order.
const SHUFFLE_BY: [&str; 4] = ["Songs", "Albums", "Artists", "Spread"];
