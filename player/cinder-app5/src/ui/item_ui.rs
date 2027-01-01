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
    /// The album, artist or playlist it is, for Play for… (the songs kept together are its).
    list: Option<Place>,
    /// `name` is an artist's: the sheet may offer to hide or show their own photo.
    artist: bool,
    /// The Carry on card it is.
    carry: Option<crate::shelf::Parked>,
}

/// What a row of the item sheet does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Does {
    Next,
    Queue,
    Shuffle,
    PlayFor,
    AddTo,
    Open,
    Photo,
    /// Keep, or Stop keeping, a Carry on card.
    Keep,
}

/// The item sheet's rows, in order.
const ROWS: [(Does, &str, &str); 6] = [
    (Does::Next, "Play next", "next"),
    (Does::Queue, "Add to Up Next", "queue"),
    (Does::Shuffle, "Shuffle it", "shuffle"),
    (Does::PlayFor, "Play for…", "clock"),
    (Does::AddTo, "Add to playlist", "queue"),
    (Does::Open, "Open", "folder"),
];

fn icon(word: &str) -> cinder_ui::kit::Icon {
    use cinder_ui::icons as i;
    match word {
        "next" => i::queue_next,
        "shuffle" => i::shuffle,
        "folder" => i::folder,
        "clock" => i::clock,
        "person" => i::person,
        "pin" => i::pin,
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

/// Whether the row suits a Carry on card. Only a list with a page of its own opens, and a book
/// is not shuffled. Every row but Open needs songs that are here.
fn suits(does: Does, item: &Held, card: &crate::shelf::Parked) -> bool {
    match does {
        Does::Open => matches!(
            card.place,
            Place::Album(..)
                | Place::Artist(_)
                | Place::Playlist(..)
                | Place::Folder(_)
                | Place::Book(_)
                | Place::Mix(_)
                | Place::View(_)
                | Place::Liked
        ),
        Does::Shuffle if matches!(card.place, Place::Book(_)) => false,
        _ => !item.ids.is_empty(),
    }
}

/// The rows shown, each with what it does: its words and icon are translated here.
fn rows_of(item: &Held) -> Vec<(Does, &'static str, &'static str)> {
    let photo = photo_row(item).map(|(w, i)| (Does::Photo, w, i));
    let keep = item.carry.as_ref().map(|c| {
        let word = if c.keep { "Stop keeping" } else { "Keep" };
        (Does::Keep, cinder_ui::i18n::text(word), "pin")
    });
    let rows = ROWS
        .iter()
        .filter(|r| item.carry.as_ref().is_none_or(|c| suits(r.0, item, c)))
        .map(|&(r, w, i)| (r, cinder_ui::i18n::text(w), i));
    keep.into_iter().chain(rows).chain(photo).collect()
}

impl Ui {
    /// Only pins with songs have an item menu. Resolve collections in their page's play order.
    pub(super) fn hold_pin(&mut self, x: i32, y: i32) -> bool {
        let cinder_ui::shelf5::ShelfHit::Pin(i) = self.shelf_hit(x, y) else {
            return false;
        };
        let Some(pin) = shelf::pins_for(&self.snap).into_iter().nth(i) else {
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
            list: Some(pin.clone()).filter(|p| !matches!(p, Place::Moment(..))),
            pin: Some(pin),
            ..Held::default()
        };
        self.sheet = Some(Sheet::Item);
        self.dirty = true;
        true
    }

    /// Holding a Carry on card: Keep, and what a list's sheet does.
    pub(super) fn hold_carry(&mut self, x: i32, y: i32) -> bool {
        let cinder_ui::shelf5::ShelfHit::Carry(i) = self.shelf_hit(x, y) else {
            return false;
        };
        let Some(card) = self.q().parked.get(i).cloned() else {
            return false;
        };
        let here = |id: &i64| self.snap.files.path.contains_key(id);
        let place = card.place.clone();
        let named = matches!(
            place,
            Place::Album(..) | Place::Artist(_) | Place::Playlist(..)
        );
        self.item = Held {
            ids: card.saved.list.iter().copied().filter(here).collect(),
            name: place.name(&self.snap),
            list: named.then(|| place.clone()),
            pin: Some(place),
            carry: Some(card),
            ..Held::default()
        };
        self.sheet = Some(Sheet::Item);
        self.dirty = true;
        true
    }

    /// Keep or stop keeping the card the sheet is of, and back to the Shelf.
    fn toggle_keep(&mut self) {
        self.sheet = Some(Sheet::Shelf);
        let Some(card) = self.item.carry.take() else {
            return;
        };
        let full = {
            let mut q = self.q();
            let at = (q.parked.iter()).position(|p| p.place == card.place && p.saved == card.saved);
            at.is_some_and(|i| !q.set_keep(i, !card.keep))
        };
        if full {
            self.say(cinder_ui::i18n::text(
                "Two lists can be kept: stop keeping one first",
            ));
        }
    }

    /// The songs a collection row, grid cover or album line under (x, y) stands for, and its name.
    pub(super) fn collection_at(&self, x: i32, y: i32) -> Option<(Vec<i64>, String, Place)> {
        match self.screen {
            Screen::Library
                if matches!(
                    self.lib.view,
                    View::Albums | View::Artists | View::Playlists
                ) =>
            {
                let n = lib5::Count::from(&self.lists.order);
                let (LibHit::Row(k) | LibHit::More(k)) =
                    lib5::hit(&self.fonts, &self.theme, self.size, &self.lib, n, x, y)?
                else {
                    return None;
                };
                let lib = &self.snap.library;
                let at = self.lists.order.rows[k];
                let (name, place) = match self.lib.view {
                    View::Albums => {
                        let a = lib.albums_flat()[at];
                        (a.name.clone(), Place::Album(a.album_id, a.name.clone()))
                    }
                    View::Artists => {
                        let name = lib.artists[at].name.clone();
                        (name.clone(), Place::Artist(name))
                    }
                    _ => {
                        let p = &self.snap.playlists[at];
                        (p.name.clone(), Place::Playlist(p.id, p.name.clone()))
                    }
                };
                Some((self.row_songs(k).0, name, place))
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
                    Place::Album(a.album_id, a.name.clone()),
                ))
            }
            _ => None,
        }
    }

    /// A hold on a collection opens its sheet; on Shuffle, the "Shuffle by" one. True when it did
    /// something.
    pub(super) fn hold_item(&mut self, x: i32, y: i32) -> bool {
        if let Some((ids, name, place)) = self.collection_at(x, y).filter(|c| !c.0.is_empty()) {
            self.item = Held {
                ids,
                name,
                at: (x, y),
                pin: None,
                list: Some(place),
                artist: self.screen == Screen::Library && self.lib.view == View::Artists,
                carry: None,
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
            _ => false,
        }
    }

    pub(super) fn draw_item(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, item: &Held) {
        let n = item.ids.len();
        let kicker = format!(
            "{n} {}",
            cinder_ui::i18n::text(if n == 1 { "SONG" } else { "SONGS" })
        );
        let rows: Vec<Row> = rows_of(item)
            .into_iter()
            .map(|(_, w, i)| Row::new(w).icon(Some(icon(i))))
            .collect();
        sheet5::song_actions(c, t, f, size, &kicker, &item.name, &rows);
    }

    pub(super) fn tap_item(&mut self, y: i32) -> i32 {
        let rows = rows_of(&self.item);
        let i = match sheet5::song_actions_hit(self.size, rows.len(), y) {
            SheetHit::Item(i) => i,
            SheetHit::Close => {
                self.sheet = None;
                return ACT_NONE;
            }
            SheetHit::Panel => return ACT_NONE,
        };
        self.sheet = None;
        let mut ids = std::mem::take(&mut self.item.ids);
        match rows[i].0 {
            row @ (Does::Next | Does::Queue) => {
                let label = Some(self.item.name.clone());
                self.queued(&ids, row == Does::Next, label);
            }
            Does::Shuffle => {
                // A card's songs are its own list's, not the screen's under the Shelf.
                let place = match self.item.carry.take() {
                    Some(card) => Some(card.place),
                    None => self.source(),
                };
                self.q().deal_ids(&mut ids, place.as_ref());
                return self.play_at(place, &ids, 0, &self.snap.clone());
            }
            Does::Keep => self.toggle_keep(),
            Does::PlayFor => {
                let from = (self.item.name.clone(), self.item.list.take(), ids);
                // From the Shelf, Back comes back to it, as after Open.
                let shelf = self.item.pin.is_some();
                self.sheet = shelf.then_some(Sheet::Shelf);
                self.open_play_for(Some(from));
                self.sheet = None;
            }
            Does::AddTo => self.add_to_list(ids, String::new()),
            Does::Photo => {
                let name = std::mem::take(&mut self.item.name);
                let hide = !crate::artist_photo::hidden(&name);
                self.cmds.push(Cmd::HidePhoto(name, hide));
            }
            Does::Open => {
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
        let names = shuffle_options();
        let sel = ShuffleBy::ALL.iter().position(|b| *b == by);
        let head = ("", text("Shuffle by"));
        sheet5::sort(c, t, f, size, head, &names, sel.unwrap_or(0), false, None);
    }

    pub(super) fn tap_shuffle_by(&mut self, y: i32) -> i32 {
        match sheet5::sort_hit(self.size, shuffle_options().len(), false, 240, y) {
            SheetHit::Item(i) => {
                if i == SHUFFLE_BY.len() {
                    self.sheet = Some(Sheet::Moods);
                    return ACT_NONE;
                }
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

pub(super) fn shuffle_options() -> Vec<&'static str> {
    SHUFFLE_BY
        .into_iter()
        .chain(crate::moods::enabled().then_some("Mood"))
        .map(cinder_ui::i18n::text)
        .collect()
}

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
    u.lists.order.rows = (0..1200).collect();
    u.sheet = Some(Sheet::ShuffleBy);
    let y = (0..800)
        .find(|&y| {
            sheet5::sort_hit(u.size, shuffle_options().len(), false, 240, y) == SheetHit::Item(1)
        })
        .unwrap();
    assert_eq!(u.tap_shuffle_by(y), ACT_PLAY_INDEX);
    let q = u.q();
    assert_eq!(q.list.len(), 1200);
    for &[first, second] in q.list.as_chunks::<2>().0 {
        assert_eq!(second, first + 600);
    }
}
