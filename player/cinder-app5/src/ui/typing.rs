//! The typing screens and the playlist edits: Search, naming, "Add to playlist", and a playlist
//! being edited.

use super::*;
use cinder_ui::keyboard;
use cinder_ui::search::Hit as Found;
use cinder_ui::type5::{self, Secret, TypeHit, Typed};

/// What the typing screens and the playlist sheet hold.
#[derive(Default)]
pub(super) struct TypingUi {
    pub(super) typed: Typed,
    /// Search's results, for this library and these words. The `Weak` keeps the next library off
    /// this one's address.
    pub(super) found: (
        (std::sync::Weak<cinder_ui::Library>, String),
        Vec<cinder_ui::search::Hit>,
    ),
    pub(super) scroll: i32,
    /// The songs the playlist sheet adds.
    pub(super) adding: Vec<i64>,
    /// Playlists made when the one being made was named (`Snapshot::made`).
    pub(super) making: Option<u64>,
}

/// Search: the words, the results and the keys.
pub(super) fn draw_search(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    s: &Snapshot,
    size: Size,
    typing: &TypingUi,
    now: &lib5::Playing,
) {
    let (w, rows) = (&typing.typed, &typing.found.1);
    type5::search(
        c,
        t,
        f,
        &s.library,
        &s.thumbs,
        size,
        w,
        rows,
        typing.scroll,
        now,
    );
}

/// The one line being typed, and what Done does with it.
pub(super) fn draw_name(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    typed: &Typed,
    what: &Naming,
) {
    let text = cinder_ui::i18n::text;
    let saves = text("Done saves it. Back leaves it as it was.").to_string();
    let (title, hint, note) = match what {
        Naming::New(_) => ("New playlist", "Its name", saves),
        Naming::Rename(_) => ("Rename playlist", "Its name", saves),
        Naming::Smart => ("Smart playlist", "Its name", saves),
        Naming::Sound(true) => ("Save this sound", "Its name", saves),
        Naming::Sound(false) => ("Rename", "Its name", saves),
        Naming::WifiName => (
            "Add a network",
            "Its name",
            text("Done asks for its password next").to_string(),
        ),
        Naming::RadioQuery => (
            "Find a station",
            "Station, genre or town",
            text("Done searches radio-browser.info").to_string(),
        ),
        Naming::RadioAddress => (
            "Add an address",
            "The stream's link",
            text("Done keeps it in Internet radio").to_string(),
        ),
        Naming::ServerQuery => (
            "Search this server",
            "Title, artist or album",
            text("Done searches the server").to_string(),
        ),
        Naming::WifiPassword(ssid) => (
            "Password",
            "Its password",
            cinder_ui::ui_format!("Done joins {name}", name = String::from_utf8_lossy(ssid)),
        ),
    };
    type5::name(c, t, f, size, typed, text(title), text(hint), &note);
}

impl Ui {
    pub(super) fn edit(&mut self, e: Edit) {
        self.cmds.push(Cmd::List(e));
    }

    pub(super) fn open_search(&mut self) {
        self.typing.typed = Typed {
            keys: true,
            ..Default::default()
        };
        self.go(Screen::Search);
    }

    /// Ask for a name, starting from `start`.
    pub(super) fn name(&mut self, what: Naming, start: &str) {
        let secret = match what {
            Naming::WifiPassword(_) => Secret::Hidden,
            _ => Secret::No,
        };
        self.typing.typed = Typed {
            text: start.to_string(),
            shift: start.is_empty() && secret == Secret::No,
            keys: true,
            page: 0,
            secret,
        };
        self.go(Screen::Name(what));
    }

    /// The results for what is typed, found again only when it or the library changed.
    pub(super) fn settle_search(&mut self, s: &Snapshot) {
        let (of, words) = &self.typing.found.0;
        if of.as_ptr() != Arc::as_ptr(&s.library) || *words != self.typing.typed.text {
            let words = self.typing.typed.text.clone();
            self.typing.found.1 = type5::results(&s.library, &words);
            self.typing.found.0 = (Arc::downgrade(&s.library), words);
            self.typing.scroll = 0;
        }
    }

    /// The list moved: the keyboard makes room for it.
    pub(super) fn drag_search(&mut self, dy: i32) {
        self.typing.typed.keys &= dy == 0 || self.typing.found.1.is_empty();
        let max = type5::max_scroll(self.size, self.typing.typed.keys, &self.typing.found.1);
        self.typing.scroll = (self.typing.scroll + dy).clamp(0, max);
        self.dirty = true;
    }

    fn type_hit(&self, x: i32, y: i32) -> Option<TypeHit> {
        type5::hit(
            self.size,
            &self.typing.typed,
            &self.typing.found.1,
            self.typing.scroll,
            x,
            y,
        )
    }

    /// A key; true when Done was.
    fn key(&mut self, k: keyboard::Key) -> bool {
        let w = &mut self.typing.typed;
        keyboard::apply(k, &mut w.text, &mut w.shift, &mut w.page)
    }

    pub(super) fn tap_search(&mut self, x: i32, y: i32) -> i32 {
        match self.type_hit(x, y) {
            Some(TypeHit::Back) => self.back(),
            Some(TypeHit::Field) => self.typing.typed.keys = true,
            Some(TypeHit::Clear) => {
                self.typing.typed.text.clear();
                self.typing.typed.keys = true;
            }
            Some(TypeHit::Key(k)) => {
                if self.key(k) || k == keyboard::Key::Done {
                    self.typing.typed.keys = false;
                }
            }
            Some(TypeHit::More(i)) => {
                if let Found::Song(k) = self.typing.found.1[i] {
                    let id = self.snap.library.songs[k].object_id;
                    self.open_actions(id);
                }
            }
            Some(TypeHit::Row(i)) => {
                let snap = self.snap.clone();
                let lib = &snap.library;
                match self.typing.found.1[i] {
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
                            .typing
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
            // Search is no password.
            Some(TypeHit::Reveal) | None => {}
        }
        ACT_NONE
    }

    pub(super) fn tap_name(&mut self, what: Naming, x: i32, y: i32) -> i32 {
        match type5::hit(self.size, &self.typing.typed, &[], 0, x, y) {
            Some(TypeHit::Back) => self.back(),
            Some(TypeHit::Clear) => self.typing.typed.text.clear(),
            Some(TypeHit::Reveal) => {
                let s = &mut self.typing.typed.secret;
                *s = match *s {
                    Secret::Hidden => Secret::Shown,
                    _ => Secret::Hidden,
                };
            }
            // An empty name is not saved: Done does nothing until there is one.
            Some(TypeHit::Key(k)) if self.key(k) => {
                let name = self.typing.typed.text.trim().to_string();
                match what {
                    Naming::New(ids) => {
                        self.typing.making = ids.is_empty().then_some(self.snap.made.0);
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
                        let pass = std::mem::take(&mut self.typing.typed.text);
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
                let ids = std::mem::take(&mut self.typing.adding);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::test_ui;

    #[test]
    fn a_wifi_password_opens_as_dots_and_show_changes_only_that() {
        let _turn = crate::settings::fresh();
        let mut u = test_ui();
        let what = Naming::WifiPassword(b"Home".to_vec());
        u.name(what.clone(), "");
        assert_eq!(u.typing.typed.secret, Secret::Hidden);
        assert!(!u.typing.typed.shift, "no capital nobody can see");
        u.typing.typed.text = "a horse".into();
        let before = u.typing.typed.clone();
        // Left of the ✕, level with the field.
        let at = |y| type5::hit(u.size, &u.typing.typed, &[], 0, 360, y);
        let y = (0..800).find(|&y| at(y) == Some(TypeHit::Reveal)).unwrap() + 10;
        u.tap(360, y);
        let shown = Typed {
            secret: Secret::Shown,
            ..before.clone()
        };
        assert_eq!(
            (&u.typing.typed, &u.screen),
            (&shown, &Screen::Name(what.clone()))
        );
        u.tap(360, y);
        assert_eq!(u.typing.typed, before, "Hide");
        u.tap(360, y);
        u.name(what, "");
        assert_eq!(u.typing.typed.secret, Secret::Hidden, "each time");
        u.name(Naming::WifiName, "");
        u.typing.typed.text = "a horse".into();
        u.tap(360, y);
        assert_eq!(u.typing.typed.secret, Secret::No);
    }

    /// Back to Search after the library was read twice: the second can land where the first was.
    #[test]
    fn search_finds_again_in_a_library_at_the_old_ones_address() {
        let _turn = crate::settings::fresh();
        let mut u = test_ui();
        let blank = Arc::new(Snapshot::default());
        let songs = |n: usize| {
            let mut lib = cinder_ui::Library::sample();
            lib.songs = (lib.songs.iter().cycle().take(n).cloned()).collect();
            Arc::new(Snapshot {
                library: Arc::new(lib),
                ..(*blank).clone()
            })
        };
        let at = |s: &Snapshot| Arc::as_ptr(&s.library) as usize;
        let first = songs(200);
        let freed = at(&first);
        u.open_search();
        u.typing.typed.text = "a".into();
        crate::ui::tests::draw(&mut u, &first);
        u.back();
        crate::ui::tests::draw(&mut u, &blank);
        drop(first);
        let s = &crate::ui::tests::at_address(freed, || songs(3), |s| at(s));
        u.go(Screen::Search);
        crate::ui::tests::draw(&mut u, s);
        assert_eq!(u.typing.found.1, type5::results(&s.library, "a"));
    }
}
