//! The Shelf: what is on it, and its taps.

use super::*;
use crate::shelf::{self, Face, Place, Spot};
use crate::{bt, sound, wifi};
use cinder_ui::shelf5::{self, ShelfHit, PIN_W};

/// What is on the Shelf, in words the sheet borrows.
struct Words {
    carry: Vec<(String, String, i64, String, bool)>,
    pins: Vec<(String, String, Face)>,
    here: Option<String>,
}

fn words(s: &Snapshot, q: &Queue, here: Option<Place>) -> Words {
    let carry = q.parked.iter().map(|p| {
        let (list, idx) = (&p.saved.list, p.saved.idx);
        let song = list.get(idx).and_then(|id| s.row(*id));
        let time = cinder_core::library::fmt_time(p.saved.pos_ms as i64);
        let mut sub = cinder_ui::ui_format!(
            "{i} of {n} at {time}",
            i = idx + 1,
            n = list.len(),
            time = time
        );
        if let Some(r) = song {
            sub = format!("{sub}, {}", r.title);
        }
        let (album, art) = song.map_or((0, String::new()), |r| (r.album_id, r.art.clone()));
        (p.place.name(s), sub, album, art, p.keep)
    });
    let pinned = shelf::pins_for(s);
    // A moment is a new pin every time: the song plays on.
    let known = |h: &Place| !matches!(h, Place::Moment(..)) && pinned.iter().any(|p| p.same(h));
    let here = here.filter(|h| !known(h)).map(|h| match &h {
        Place::Moment(_, ms) => {
            let time = cinder_core::library::fmt_time(*ms as i64);
            format!("{time}, {}", h.name(s))
        }
        _ => h.name(s),
    });
    Words {
        carry: carry.collect(),
        pins: pinned.iter().map(|p| p.shown(s)).collect(),
        here,
    }
}

impl Words {
    fn sheet<'a>(
        &'a self,
        s: &'a Snapshot,
        asked: &[Option<Want>],
        edit: bool,
    ) -> shelf5::Shelf<'a> {
        let carry = self.carry.iter().map(|c| shelf5::Carry {
            title: &c.0,
            sub: &c.1,
            album: c.2,
            art: &c.3,
            kept: c.4,
        });
        let pins = self.pins.iter().enumerate().map(|(i, p)| shelf5::Pin {
            title: &p.0,
            sub: &p.1,
            face: match &p.2 {
                Face::Icon(icon) => shelf5::Face::Icon(*icon),
                Face::Cover(album, art, _) => {
                    let at = Slot::Pin(i as u8).index();
                    let img = s.covers[at].as_ref().filter(|c| Some(c.0) == asked[at]);
                    shelf5::Face::Cover(*album, art, img.map(|c| &*c.1))
                }
            },
        });
        shelf5::Shelf {
            carry: carry.collect(),
            pins: pins.collect(),
            here: self.here.as_deref(),
            edit,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    s: &Snapshot,
    q: &Queue,
    size: Size,
    asked: &[Option<Want>],
    here: Option<Place>,
    edit: bool,
) {
    let w = words(s, q, here);
    shelf5::render(c, t, f, &s.thumbs, size, &w.sheet(s, asked, edit));
}

impl Ui {
    /// The place the screen is, to pin; None where there is nothing to come back to: something
    /// half typed, a playlist's unsaved rules, the drives with the computer.
    pub(super) fn here(&self) -> Option<Place> {
        let place = match &self.screen {
            Screen::NowPlaying => {
                let id = self.snap.now_id?;
                // Until the playing file is known, the queue may still name the book.
                match self.q().src.as_ref() {
                    Some(book @ Place::Book(_)) if !self.snap.files.path.contains_key(&id) => {
                        book.clone()
                    }
                    _ => Place::Moment(id, self.snap.now_ms() as i32),
                }
            }
            Screen::UpNext => Place::UpNext,
            Screen::Lyrics => Place::Lyrics,
            Screen::Bt(bt::Page::Receiver) => Place::Spot(Spot::Receiver),
            Screen::Bt(_) => Place::Bt,
            Screen::Sound(p) => Place::Sound(*p),
            Screen::Settings(g) => Place::Settings(*g),
            Screen::EditList(id) => Place::Playlist(*id, list_name(&self.snap, *id)),
            Screen::Fm => Place::Spot(Spot::Fm),
            Screen::UsbDac => Place::Spot(Spot::UsbDac),
            Screen::Books => Place::Spot(Spot::Books),
            Screen::Wifi(wifi::Page::Stations) => Place::Wifi(wifi::Page::Radio),
            Screen::Wifi(wifi::Page::Folder(_)) => Place::Wifi(wifi::Page::Servers),
            Screen::Wifi(p) => Place::Wifi(*p),
            Screen::Page(Kind::Moods) => Place::Spot(Spot::Moods),
            Screen::Page(Kind::PlayFor) => Place::Spot(Spot::PlayFor),
            Screen::Search | Screen::Name(_) | Screen::Rules | Screen::Usb => return None,
            Screen::Library | Screen::Page(_) => self.source()?,
        };
        // Never offer a pin the file could not bring back: it would take a slot and show nothing.
        let place = place.pin_target(&self.snap);
        Place::parse(&place.line()).map(|_| place)
    }

    /// The list a tap on this screen starts.
    pub(super) fn source(&self) -> Option<Place> {
        Some(match &self.screen {
            Screen::Library if self.lib.view == View::Folders && self.lib.folder.is_some() => {
                Place::Folder(
                    self.snap
                        .library
                        .folders
                        .get(self.lib.folder?)?
                        .path
                        .clone(),
                )
            }
            Screen::Library => Place::View(self.lib.view),
            Screen::Search => Place::Search,
            Screen::Page(Kind::Book(i)) => {
                Place::Book(self.snap.library.books.get(*i)?.dir.clone())
            }
            Screen::Page(Kind::Album(id, name) | Kind::AlbumInfo(id, name)) => {
                let a = pages::find_album(&self.snap, *id, name);
                Place::Album(*id, a.map_or(name, |a| &a.name).clone())
            }
            Screen::Page(Kind::Artist(name) | Kind::ArtistInfo(name)) => {
                Place::Artist(name.clone())
            }
            Screen::Page(Kind::Playlist(id) | Kind::PlaylistInfo(id)) => {
                Place::Playlist(*id, list_name(&self.snap, *id))
            }
            Screen::Page(Kind::Info(id)) => Place::Moment(*id, 0),
            Screen::Page(Kind::Mix(m)) => Place::Mix(*m),
            Screen::Page(Kind::PlayFor) => self.play_for_place(),
            _ => return None,
        })
    }

    pub(super) fn say_aside(&mut self, aside: Option<Place>) {
        if let Some(p) = aside {
            let name = p.name(&self.snap);
            self.say(&cinder_ui::ui_format!(
                "{name} is on the Shelf",
                name = name
            ));
        }
    }

    /// True when it opened: not over a sheet, while typing, or on the lock screen.
    pub fn open_shelf(&mut self) -> bool {
        // Nor over USB storage, which is modal: the computer has the drives.
        let typing = matches!(self.screen, Screen::Search | Screen::Name(_) | Screen::Usb);
        if self.locked || self.sheet.is_some() || typing {
            return false;
        }
        (self.sheet, self.shelf_edit) = (Some(Sheet::Shelf), false);
        self.want_pins();
        self.dirty = true;
        true
    }

    /// Each pin's cover, read once; a thumbnail stands in until it is.
    fn want_pins(&mut self) {
        for (i, p) in shelf::pins_for(&self.snap).iter().enumerate() {
            if let Face::Cover(_, _, song) = p.shown(&self.snap).2 {
                self.want(Slot::Pin(i as u8), song, PIN_W);
            }
        }
    }

    pub(super) fn shelf_hit(&self, x: i32, y: i32) -> ShelfHit {
        // Before the queue is locked: `here` locks it too.
        let here = self.here();
        let w = words(&self.snap, &self.q(), here);
        let sheet = w.sheet(&self.snap, &self.asked, self.shelf_edit);
        shelf5::hit(self.size, &sheet, x, y)
    }

    pub(super) fn tap_shelf(&mut self, x: i32, y: i32) -> i32 {
        let snap = self.snap.clone();
        let hit = self.shelf_hit(x, y);
        let text = cinder_ui::i18n::text;
        match hit {
            ShelfHit::Close => self.sheet = None,
            ShelfHit::Panel => {}
            ShelfHit::Edit => self.shelf_edit = !self.shelf_edit,
            ShelfHit::Carry(i) if self.shelf_edit => self.q().drop_parked(i),
            ShelfHit::Pin(i) if self.shelf_edit => {
                self.cmds.extend(shelf::unpin(i).into_iter().map(Cmd::Save));
                self.want_pins();
            }
            ShelfHit::Carry(i) => {
                let ok = self.q().carry(i, &snap.files);
                if !ok {
                    self.say(text("Its songs are not in the library"));
                    return ACT_NONE;
                }
                let book = matches!(self.q().src, Some(Place::Book(_)));
                if book {
                    self.play_through();
                }
                self.sheet = None;
                self.go(Screen::NowPlaying);
                return ACT_PLAY_INDEX;
            }
            ShelfHit::Pin(i) => {
                if let Some(p) = shelf::pins_for(&snap).into_iter().nth(i) {
                    return self.open_place(p);
                }
            }
            ShelfHit::New => {
                let saves = self.here().and_then(|p| shelf::pin(&p, &self.snap));
                match saves {
                    Some(saves) => {
                        self.cmds.extend(saves.into_iter().map(Cmd::Save));
                        self.want_pins();
                        self.say(text("Pinned"));
                    }
                    None => self.say(text("Six pins is the most: Edit takes one off")),
                }
            }
        }
        // With the last one gone there is nothing to edit.
        let empty = self.q().parked.is_empty() && shelf::pins().is_empty();
        self.shelf_edit &= !empty;
        ACT_NONE
    }

    pub(super) fn open_place(&mut self, p: Place) -> i32 {
        let gone = match &p {
            Place::Album(id, name) => pages::find_album(&self.snap, *id, name).is_none(),
            Place::Artist(name) => !self.snap.library.artists.iter().any(|a| a.name == *name),
            Place::Playlist(id, _) => !self.snap.playlists.iter().any(|l| l.id == *id),
            Place::Moment(id, _) => self.snap.row(*id).is_none(),
            Place::Mix(crate::moods::Mix::Similar(id)) => self.snap.song(*id).is_none(),
            Place::Folder(path) => shelf::folder_at(&self.snap, path).is_none(),
            Place::Book(dir) => shelf::book_at(&self.snap, dir).is_none(),
            _ => false,
        };
        if gone {
            self.say(cinder_ui::i18n::text("It is not in the library any more"));
            return ACT_NONE;
        }
        // The Shelf closes after the page opens, so Back comes back to it.
        let act = match p {
            Place::Album(id, name) => self.go_none(Screen::Page(Kind::Album(id, name))),
            Place::Artist(name) => self.go_none(Screen::Page(Kind::Artist(name))),
            Place::Playlist(id, _) => self.go_none(Screen::Page(Kind::Playlist(id))),
            Place::View(v) => {
                self.open_list(v);
                ACT_NONE
            }
            Place::Liked => {
                self.open_list(View::Songs);
                (self.lib.liked, self.lib.scroll_px) = (true, 0);
                ACT_NONE
            }
            Place::Search => {
                self.open_search();
                ACT_NONE
            }
            Place::UpNext => self.go_none(Screen::UpNext),
            Place::Lyrics => self.go_none(Screen::Lyrics),
            Place::Bt => self.open_bt(bt::Page::Main),
            Place::Wifi(p) => self.open_wifi(p),
            Place::Spot(Spot::Fm) => self.open_fm(),
            Place::Spot(Spot::UsbDac) => self.open_usbdac(),
            Place::Spot(Spot::Books) => self.open_books(),
            Place::Spot(Spot::Receiver) => self.open_bt(bt::Page::Receiver),
            Place::Spot(Spot::PlayFor) => {
                self.open_play_for(None);
                ACT_NONE
            }
            Place::Mix(m) if crate::moods::enabled() && !self.snap.moods.is_empty() => {
                self.go_none(Screen::Page(Kind::Mix(m)))
            }
            // Moods off, or nothing analysed: its settings say what to do.
            Place::Spot(Spot::Moods) | Place::Mix(_) => {
                self.open_moods();
                ACT_NONE
            }
            Place::Book(dir) => match shelf::book_at(&self.snap, &dir) {
                Some(i) => self.go_none(Screen::Page(Kind::Book(i))),
                None => ACT_NONE,
            },
            Place::Folder(path) => {
                let at = shelf::folder_at(&self.snap, &path);
                let act = self.open_folders();
                self.lib.folder = at;
                act
            }
            // The page is there only while Sony's NC earphones are in.
            Place::Sound(sound::Page::Nc) if !crate::sound_pages::nc_in() => {
                self.go_none(Screen::Sound(sound::Page::Main))
            }
            Place::Settings(g) => {
                self.open_settings(g);
                ACT_NONE
            }
            Place::Sound(page) => self.go_none(Screen::Sound(page)),
            Place::Moment(id, ms) => self.play_moment(id, ms),
            // It is never pinned, so nothing opens it.
            Place::PlayFor { .. } => ACT_NONE,
        };
        self.sheet = None;
        act
    }

    fn go_none(&mut self, to: Screen) -> i32 {
        self.go(to);
        ACT_NONE
    }

    /// The song from `ms`: where it is in Up Next, or on its own.
    fn play_moment(&mut self, id: i64, ms: i32) -> i32 {
        let files = self.snap.files.clone();
        let (ok, aside) = {
            let mut q = self.q();
            match q.list.iter().position(|x| *x == id) {
                Some(i) => (q.jump(i, &files), None),
                None => q.play_from(Some(Place::Moment(id, ms)), &[id], 0, &files),
            }
        };
        if !ok {
            return ACT_NONE;
        }
        self.q().start_at(ms);
        self.say_aside(aside);
        self.go(Screen::NowPlaying);
        ACT_PLAY_INDEX
    }
}
