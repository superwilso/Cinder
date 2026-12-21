//! A long press on a whole album, artist or playlist (a row or a grid cover) opens the item
//! sheet, and one on Shuffle asks what to shuffle by: the canvas's `holdFor` and `shuffleDown`.

use super::*;
use crate::settings;
use crate::shelf::{self, Place};
use cinder_ui::shuffle::ShuffleBy;

/// Open repeats a row tap, or follows the pin itself (the Shelf has been replaced by the sheet).
#[derive(Default)]
pub(super) struct Held {
    pub(super) ids: Vec<i64>,
    name: String,
    at: (i32, i32),
    pin: Option<Place>,
    /// `name` is an artist's: the sheet may offer to hide or show their own photo.
    artist: bool,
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
        "next" => i::queue_next,
        "shuffle" => i::shuffle,
        "folder" => i::folder,
        "person" => i::person,
        "close" => i::close,
        _ => i::queue,
    }
}

/// The last row, for an artist who has a photo of their own: hide it, or show it again.
fn photo_row(item: &Held) -> Option<(&'static str, &'static str)> {
    if !item.artist || !crate::artist_photo::has(&item.name) {
        return None;
    }
    Some(match crate::artist_photo::hidden(&item.name) {
        true => (cinder_ui::i18n::text("Show photo"), "person"),
        false => (cinder_ui::i18n::text("Hide photo"), "close"),
    })
}

impl Ui {
    /// Only pins with songs have an item menu. Resolve collections in their page's play order.
    pub(super) fn hold_pin(&mut self, x: i32, y: i32) -> bool {
        let cinder_ui::shelf5::ShelfHit::Pin(i) = self.shelf_hit(x, y) else {
            return false;
        };
        let Some(pin) = shelf::pins().into_iter().nth(i) else {
            return false;
        };
        let mut page = Built::default();
        match &pin {
            Place::Album(id, name) => page.update(&Kind::Album(*id, name.clone()), &self.snap),
            Place::Artist(name) => page.update(&Kind::Artist(name.clone()), &self.snap),
            Place::Playlist(id, _) => page.update(&Kind::Playlist(*id), &self.snap),
            Place::Moment(id, _) if self.snap.song(*id).is_some() => page.songs.push(*id),
            _ => return false,
        }
        if page.songs.is_empty() {
            return false;
        }
        self.item = Held {
            ids: page.songs,
            name: pin.name(&self.snap),
            artist: matches!(pin, Place::Artist(_)),
            pin: Some(pin),
            ..Held::default()
        };
        self.sheet = Some(Sheet::Item);
        self.dirty = true;
        true
    }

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
                pin: None,
                artist: self.screen == Screen::Library && self.lib.view == View::Artists,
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
            .map(|&(w, i)| (cinder_ui::i18n::text(w), i))
            .chain(photo_row(item))
            .map(|(w, i)| Row::new(w).icon(Some(icon(i))))
            .collect();
        sheet5::song_actions(c, t, f, size, &kicker, &item.name, &rows);
    }

    pub(super) fn tap_item(&mut self, y: i32) -> i32 {
        let rows = ROWS.len() + usize::from(photo_row(&self.item).is_some());
        let i = match sheet5::song_actions_hit(self.size, rows, y) {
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
                self.q().deal_ids(&mut ids, self.source().as_ref());
                return self.play(&ids, 0);
            }
            3 => (self.adding, self.pick_scroll, self.sheet) = (ids, 0, Some(Sheet::Pick)),
            5 => {
                let name = std::mem::take(&mut self.item.name);
                let hide = !crate::artist_photo::hidden(&name);
                self.cmds.push(Cmd::HidePhoto(name, hide));
            }
            _ => {
                if let Some(pin) = self.item.pin.take() {
                    self.sheet = Some(Sheet::Shelf);
                    return self.open_place(pin);
                }
                return self.tap(self.item.at.0, self.item.at.1);
            }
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
        match sheet5::sort_hit(self.size, SHUFFLE_BY.len(), false, 240, y) {
            SheetHit::Item(i) => {
                let by = ShuffleBy::ALL[i];
                // The last draw may have cleared grouping keys in Songs mode.
                // This tap deals immediately, before the next draw.
                {
                    let mut q = self.q();
                    q.by = by;
                    q.sync_keys(&self.snap.library.songs);
                }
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

/// A first tap from Songs goes straight to playback, with no intervening draw
/// to load album keys. Interleave the two tracks of every album in Library.
#[test]
fn first_album_shuffle_deals_every_album_in_track_order() {
    let _turn = crate::settings::fresh();
    let mut u = Ui::new(None, Default::default());
    u.screen = Screen::Library;
    u.lib.set_view(View::Songs);
    let mut library = cinder_ui::Library::sample();
    library.songs = (1..=1200)
        .map(|id| cinder_ui::model::SongRow {
            object_id: id,
            album_id: (id - 1) % 600 + 1,
            disc: 1,
            track: if id <= 600 { 1 } else { 2 },
            ..Default::default()
        })
        .collect();
    u.snap = Arc::new(Snapshot {
        library: Arc::new(library),
        files: Arc::new(crate::backend::Files {
            path: (1..=1200).map(|id| (id, format!("/music/{id}"))).collect(),
            ..Default::default()
        }),
        ..Default::default()
    });
    u.order.rows = (0..1200).collect();
    u.sheet = Some(Sheet::ShuffleBy);
    let y = (0..800)
        .find(|&y| sheet5::sort_hit(u.size, SHUFFLE_BY.len(), false, 240, y) == SheetHit::Item(1))
        .unwrap();
    assert_eq!(u.tap_shuffle_by(y), ACT_PLAY_INDEX);
    let q = u.q();
    assert_eq!(q.list.len(), 1200);
    for &[first, second] in q.list.as_chunks::<2>().0 {
        assert_eq!(second, first + 600);
    }
}
