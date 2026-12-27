//! The typing screens and the playlist edits: Search, naming, "Add to playlist", and a playlist
//! being edited.

use super::*;
use cinder_ui::keyboard;
use cinder_ui::search::Hit as Found;
use cinder_ui::type5::{self, Secret, TypeHit, Typed};

/// (top, height) of a row, or (top, bottom) of where rows show.
type Span = (i32, i32);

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
    /// What a new playlist made from them is called to start with.
    pub(super) adding_name: String,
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

    /// The result row under `y` as a swipe takes it: its band, where rows show, and its songs
    /// in the Library's order.
    pub(super) fn found_row(&self, y: i32) -> Option<(Span, Span, Vec<i64>)> {
        let TypeHit::Row(i) = self.type_hit(cinder_ui::canvas::W as i32 / 2, y)? else {
            return None;
        };
        let lib = &self.snap.library;
        let ids: Vec<i64> = match self.typing.found.1[i] {
            Found::Song(k) => vec![lib.songs[k].object_id],
            Found::Album(k) => {
                let tracks = &lib.albums_flat()[k].track_list;
                tracks.iter().map(|t| t.object_id).collect()
            }
            Found::Artist(k) => self.artist_songs(&lib.artists[k].name),
            Found::Book(_) => Vec::new(),
        };
        let (keys, rows) = (self.typing.typed.keys, &self.typing.found.1);
        let top = type5::row_y(self.size, keys, rows, i) - self.typing.scroll;
        let band = (top, type5::row_h(self.size));
        (!ids.is_empty()).then(|| (band, type5::list_clip(self.size, keys), ids))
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
                        return self.play_row(&ids, at);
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

    /// Search for "a" over the sample library: artists, albums and songs.
    fn found() -> (Ui, Arc<Snapshot>) {
        let mut u = test_ui();
        let mut lib = cinder_ui::Library::sample();
        lib.prepare_order();
        let s = Arc::new(Snapshot {
            library: Arc::new(lib),
            ..Snapshot::default()
        });
        u.open_search();
        u.typing.typed.text = "a".into();
        u.typing.typed.keys = false;
        crate::ui::tests::draw(&mut u, &s);
        (u, s)
    }

    /// Scroll result `i` to the top of the list, or as far as it goes; a y on its row.
    fn show(u: &mut Ui, i: usize) -> i32 {
        let (z, keys, rows) = (u.size, u.typing.typed.keys, u.typing.found.1.clone());
        let top = type5::list_clip(z, keys).0;
        let at = type5::row_y(z, keys, &rows, i);
        u.typing.scroll = (at - top).min(type5::max_scroll(z, keys, &rows));
        at - u.typing.scroll + type5::row_h(z) / 2
    }

    fn first(u: &Ui, want: impl Fn(&Found) -> bool) -> usize {
        u.typing.found.1.iter().position(want).unwrap()
    }

    fn flick(u: &mut Ui, dir: i32, y: i32) -> bool {
        let took = u.swipe_track(dir * 85, y);
        u.swipe(dir, 240, y);
        u.swipe_release();
        took
    }

    #[test]
    fn a_swiped_result_queues_what_its_library_row_would() {
        let _turn = crate::settings::fresh();
        let (mut u, s) = found();
        let lib = &s.library;
        let songs = first(&u, |h| matches!(h, Found::Song(_)));
        let Found::Song(k) = u.typing.found.1[songs] else {
            unreachable!()
        };
        let mut cases = vec![(songs, vec![lib.songs[k].object_id])];
        // An album and an artist, each as its Library view's own row has it: the fullest found.
        let found = u.typing.found.1.clone();
        for view in [View::Albums, View::Artists] {
            u.go(Screen::Library);
            u.set_view(view);
            crate::ui::tests::draw(&mut u, &s);
            let (i, ids) = (found.iter().enumerate())
                .filter_map(|(i, hit)| {
                    let k = match (view, hit) {
                        (View::Albums, Found::Album(k)) | (View::Artists, Found::Artist(k)) => *k,
                        _ => return None,
                    };
                    let row = u.lists.order.rows.iter().position(|&r| r == k)?;
                    Some((i, u.row_songs(row).0))
                })
                .max_by_key(|c| c.1.len())
                .unwrap();
            assert!(ids.len() > 1, "{view:?}");
            cases.push((i, ids));
            u.back();
        }
        crate::ui::tests::draw(&mut u, &s);
        for (i, ids) in cases {
            for dir in [1, -1] {
                u.q().list = vec![-1, -2];
                let y = show(&mut u, i);
                assert!(flick(&mut u, dir, y), "result {i}");
                let mut want = vec![-1, -2];
                let at = if dir < 0 { 1 } else { 2 };
                want.splice(at..at, ids.iter().copied());
                assert_eq!(u.q().list, want, "result {i} to the {dir}");
                assert!(u.fx_note().is_some());
                assert_eq!((&u.screen, &*u.typing.typed.text), (&Screen::Search, "a"));
                assert!(!u.typing.typed.keys && u.sheet.is_none());
                assert!(u.note_undo(400, u.toast_bot() - 32));
                assert_eq!(u.q().list, [-1, -2]);
            }
        }
    }

    #[test]
    fn the_row_the_finger_landed_on_is_queued_though_the_results_change() {
        let _turn = crate::settings::fresh();
        let (mut u, s) = found();
        let i = first(&u, |h| matches!(h, Found::Song(_)));
        let Found::Song(k) = u.typing.found.1[i] else {
            unreachable!()
        };
        u.q().list = vec![-1];
        let y = show(&mut u, i);
        assert!(u.swipe_track(85, y));
        u.typing.typed.text = "zzzz".into();
        crate::ui::tests::draw(&mut u, &s);
        assert!(u.typing.found.1.is_empty());
        u.swipe(1, 240, y);
        u.swipe_release();
        assert_eq!(u.q().list, [-1, s.library.songs[k].object_id]);
        // A release no row followed (the Back band's) queues nothing.
        u.swipe(-1, 20, y);
        assert_eq!(u.q().list.len(), 2);
    }

    #[test]
    fn only_result_rows_swipe() {
        let _turn = crate::settings::fresh();
        let (mut u, s) = found();
        let z = u.size;
        let (top, _) = type5::list_clip(z, false);
        assert!(!u.swipe_track(85, top + 10), "a heading");
        assert!(!u.swipe_track(85, top - 30), "the field");
        assert!(!u.swipe_track(85, 790), "the return bar");
        u.typing.typed.keys = true;
        let (top, foot) = type5::list_clip(z, true);
        assert!(!u.swipe_track(85, foot + 40), "the keyboard");
        // A row the keyboard cuts off swipes by the part that shows, and stays inside the list.
        let row_h = type5::row_h(z);
        let rows = u.typing.found.1.clone();
        let (i, at) = (0..rows.len())
            .map(|i| (i, type5::row_y(z, true, &rows, i)))
            .find(|&(_, at)| at < foot && at + row_h > foot)
            .expect("a row across the keys' edge");
        let (band, clip, _) = u.found_row(at + 1).unwrap();
        assert_eq!((band, clip), ((at, row_h), (top, foot)), "result {i}");
        // Nor a book, were there one.
        u.typing.found.1 = vec![cinder_ui::search::Hit::Book(0)];
        let y = show(&mut u, 0);
        assert!(!u.swipe_track(85, y));
        let _ = crate::settings::set("v5_row_swipe", "off");
        u.typing.found.0 = Default::default();
        crate::ui::tests::draw(&mut u, &s);
        let y = show(&mut u, 0);
        assert!(!u.swipe_track(85, y), "switched off");
    }

    /// Half under the field or the keys, the row slides inside the list only.
    #[test]
    fn a_sliding_result_stays_between_the_field_and_the_keys() {
        let _turn = crate::settings::fresh();
        let (mut u, s) = found();
        for keys in [false, true] {
            u.typing.typed.keys = keys;
            let z = u.size;
            let (top, foot) = type5::list_clip(z, keys);
            let row_h = type5::row_h(z);
            let rows = u.typing.found.1.clone();
            // Scrolled so result 2 is half under the field.
            u.typing.scroll = type5::row_y(z, keys, &rows, 2) - top + row_h / 2;
            let across = (0..rows.len())
                .map(|i| type5::row_y(z, keys, &rows, i) - u.typing.scroll)
                .find(|&at| at < foot && at + row_h > foot);
            for y in [Some(top + 2), across.map(|at| at.max(top) + 1)]
                .into_iter()
                .flatten()
            {
                u.fx = Default::default();
                crate::ui::tests::draw(&mut u, &s);
                let still = u.canvas.buf.clone();
                assert!(u.swipe_track(120, y), "keys {keys} y {y}");
                crate::ui::tests::draw(&mut u, &s);
                let w = cinder_ui::canvas::W;
                let changed: Vec<i32> = (0..800)
                    .filter(|&r| {
                        let r = r as usize * w..(r as usize + 1) * w;
                        u.canvas.buf[r.clone()] != still[r]
                    })
                    .collect();
                assert!(!changed.is_empty(), "keys {keys} y {y}");
                assert!(
                    changed.iter().all(|&r| (top..foot).contains(&r)),
                    "keys {keys}: {:?} outside {top}..{foot}",
                    (changed.first(), changed.last())
                );
            }
        }
    }
}
