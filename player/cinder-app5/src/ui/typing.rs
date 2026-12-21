//! The typing screens and the playlist edits: Search, naming, "Add to playlist", and a playlist
//! being edited.

use super::*;
use cinder_ui::keyboard;
use cinder_ui::search::Hit as Found;
use cinder_ui::type5::TypeHit;

impl Ui {
    pub(super) fn edit(&mut self, e: Edit) {
        self.cmds.push(Cmd::List(e));
    }

    pub(super) fn open_search(&mut self) {
        self.typed = Typed {
            keys: true,
            ..Default::default()
        };
        self.go(Screen::Search);
    }

    /// Ask for a name, starting from `start`.
    pub(super) fn name(&mut self, what: Naming, start: &str) {
        self.typed = Typed {
            text: start.to_string(),
            shift: start.is_empty(),
            keys: true,
            page: 0,
        };
        self.go(Screen::Name(what));
    }

    /// The results for what is typed, found again only when it or the library changed.
    pub(super) fn settle_search(&mut self, s: &Snapshot) {
        let key = (Arc::as_ptr(&s.library) as usize, self.typed.text.clone());
        if self.found.0 != key {
            self.found.1 = type5::results(&s.library, &key.1);
            self.found.0 = key;
            self.type_scroll = 0;
        }
    }

    /// The list moved: the keyboard makes room for it.
    pub(super) fn drag_search(&mut self, dy: i32) {
        self.typed.keys &= dy == 0 || self.found.1.is_empty();
        let max = type5::max_scroll(self.size, self.typed.keys, &self.found.1);
        self.type_scroll = (self.type_scroll + dy).clamp(0, max);
        self.dirty = true;
    }

    fn type_hit(&self, x: i32, y: i32) -> Option<TypeHit> {
        type5::hit(
            self.size,
            &self.typed,
            &self.found.1,
            self.type_scroll,
            x,
            y,
        )
    }

    /// A key; true when Done was.
    fn key(&mut self, k: keyboard::Key) -> bool {
        let w = &mut self.typed;
        keyboard::apply(k, &mut w.text, &mut w.shift, &mut w.page)
    }

    pub(super) fn tap_search(&mut self, x: i32, y: i32) -> i32 {
        match self.type_hit(x, y) {
            Some(TypeHit::Back) => self.back(),
            Some(TypeHit::Field) => self.typed.keys = true,
            Some(TypeHit::Clear) => {
                self.typed.text.clear();
                self.typed.keys = true;
            }
            Some(TypeHit::Key(k)) => {
                if self.key(k) || k == keyboard::Key::Done {
                    self.typed.keys = false;
                }
            }
            Some(TypeHit::More(i)) => {
                if let Found::Song(k) = self.found.1[i] {
                    let id = self.snap.library.songs[k].object_id;
                    self.open_actions(id);
                }
            }
            Some(TypeHit::Row(i)) => {
                let snap = self.snap.clone();
                let lib = &snap.library;
                match self.found.1[i] {
                    Found::Artist(k) => {
                        self.go(Screen::Page(Kind::Artist(lib.artists[k].name.clone())));
                    }
                    Found::Album(k) => {
                        let a = lib.albums_flat()[k];
                        self.go(Screen::Page(Kind::Album(a.album_id, a.art.clone())));
                    }
                    // The songs found, from this one.
                    Found::Song(k) => {
                        let songs: Vec<usize> = self
                            .found
                            .1
                            .iter()
                            .filter_map(|f| match f {
                                Found::Song(k) => Some(*k),
                                _ => None,
                            })
                            .collect();
                        let at = songs.iter().position(|s| *s == k).unwrap_or(0);
                        let ids: Vec<i64> = songs.iter().map(|&s| lib.songs[s].object_id).collect();
                        return self.play(&ids, at);
                    }
                    Found::Book(_) => {}
                }
            }
            Some(TypeHit::Return) => self.go(Screen::NowPlaying),
            Some(TypeHit::PlayPause) => return self.play_pause(),
            None => {}
        }
        ACT_NONE
    }

    pub(super) fn tap_name(&mut self, what: Naming, x: i32, y: i32) -> i32 {
        match type5::hit(self.size, &self.typed, &[], 0, x, y) {
            Some(TypeHit::Back) => self.back(),
            Some(TypeHit::Clear) => self.typed.text.clear(),
            // An empty name is not saved: Done does nothing until there is one.
            Some(TypeHit::Key(k)) if self.key(k) => {
                let name = self.typed.text.trim().to_string();
                match what {
                    Naming::New(ids) => {
                        self.making = ids.is_empty().then_some(self.snap.made.0);
                        self.edit(Edit::New(name, ids));
                    }
                    Naming::Rename(id) => self.edit(Edit::Rename(id, name)),
                    Naming::Smart => self.rules.view.name = name,
                    Naming::Sound(new) => {
                        let saves = crate::presets::name_it(new, &name);
                        self.cmds.extend(saves.into_iter().map(Cmd::Save));
                    }
                    Naming::WifiName => {
                        // The password comes next, and Back from it comes to the networks.
                        self.back();
                        self.name(Naming::WifiPassword(name.into_bytes()), "");
                        return ACT_NONE;
                    }
                    Naming::RadioQuery => {
                        self.back();
                        crate::radio::find(&name);
                        if self.screen != Screen::Wifi(crate::wifi::Page::Stations) {
                            self.go(Screen::Wifi(crate::wifi::Page::Stations));
                        }
                        self.page_scroll = 0;
                        return ACT_NONE;
                    }
                    Naming::ServerQuery => {
                        self.back();
                        if let Screen::Wifi(crate::wifi::Page::Folder(d)) = self.screen {
                            crate::servers::search(d, &name);
                            self.go(Screen::Wifi(crate::wifi::Page::Folder(d + 1)));
                        }
                        return ACT_NONE;
                    }
                    Naming::RadioAddress => {
                        let said = crate::radio::add_address(&name);
                        self.back();
                        self.say(said);
                        return ACT_NONE;
                    }
                    Naming::WifiPassword(ssid) => {
                        // The password is not trimmed: a space can be part of it.
                        let pass = std::mem::take(&mut self.typed.text);
                        self.back();
                        return crate::wifi::join(ssid, pass);
                    }
                }
                self.back();
            }
            _ => {}
        }
        ACT_NONE
    }

    /// "Add to playlist": a new one, or one of the player's own.
    pub(super) fn tap_pick(&mut self, y: i32) {
        let items = pick_items(&self.snap);
        match sheet5::genre_hit(items.len(), self.pick_scroll, y) {
            SheetHit::Item(i) => {
                self.sheet = None;
                let ids = std::mem::take(&mut self.adding);
                match items[i].0 {
                    Some(id) => self.edit(Edit::Add(id, ids)),
                    None => self.name(Naming::New(ids), ""),
                }
            }
            SheetHit::Close => self.sheet = None,
            SheetHit::Panel => {}
        }
    }

    pub(super) fn take_out(&mut self, id: i64, k: usize) {
        let mut ids = list_ids(&self.snap, id);
        if k < ids.len() {
            ids.remove(k);
            self.edit(Edit::Order(id, ids));
            self.say(cinder_ui::i18n::text("Removed"));
        }
    }

    /// A playlist being edited.
    pub(super) fn tap_edit(&mut self, id: i64, x: i32, y: i32) -> i32 {
        let hit = self.up_hit(x, y);
        if hit != Some(UpHit::Clear) {
            self.sure = None;
        }
        match hit {
            Some(UpHit::Back) => self.back(),
            Some(UpHit::Return) => self.go(Screen::NowPlaying),
            Some(UpHit::PlayPause) => return self.play_pause(),
            Some(UpHit::Mix) => {
                let name = list_name(&self.snap, id);
                self.name(Naming::Rename(id), &name);
            }
            Some(UpHit::Clear) if self.sure.take().is_none() => self.sure = Some(Instant::now()),
            Some(UpHit::Clear) => {
                self.edit(Edit::Delete(id));
                // Its page is gone with it.
                self.back();
                if self.screen == Screen::Page(Kind::Playlist(id)) {
                    self.back();
                }
            }
            Some(UpHit::Remove(k)) => self.take_out(id, k),
            Some(UpHit::Cover) => self.open_cover(id),
            Some(UpHit::AddSongs) => {
                // Coming from the + in Playlists, the Library would show playlists again.
                if self.lib.view == cinder_ui::lib5::View::Playlists {
                    self.set_view(cinder_ui::lib5::View::Songs);
                }
                self.go(Screen::Library);
            }
            Some(UpHit::Row(k)) => self.join_tap(id, k),
            _ => {}
        }
        ACT_NONE
    }
}
