//! Places: the sheet that leads everywhere, its tiles and where each goes.

use super::*;

/// Where a Places tile leads.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Go {
    Library,
    UpNext,
    Sound,
    Bluetooth,
    Wifi,
    Settings,
    PlayFor,
    Fm,
    Scapes,
    UsbDac,
    Books,
    Moods,
    Preview,
    Folders,
    Help,
}

type Entry = (&'static str, sheet5::Icon, Go);

/// The Places tiles: name, icon and where each leads.
const TILES: [Entry; 6] = [
    ("Library", cinder_ui::icons::books, Go::Library),
    ("Up Next", cinder_ui::icons::queue, Go::UpNext),
    ("Sound", cinder_ui::icons::eq, Go::Sound),
    ("Bluetooth", cinder_ui::icons::bt, Go::Bluetooth),
    ("Wi-Fi", cinder_ui::icons::wifi, Go::Wifi),
    ("Settings", cinder_ui::icons::settings, Go::Settings),
];
/// [`TILES`], without Wi-Fi where the shell says it is not installed.
pub(super) fn tiles() -> Vec<Entry> {
    let on = crate::wifi::installed();
    TILES
        .iter()
        .copied()
        .filter(|t| on || t.2 != Go::Wifi)
        .collect()
}
/// The places after the tiles: a list row in Cinder's own grid, a tile if a theme asks for more.
const LIST: [Entry; 9] = [
    ("Folders", cinder_ui::icons::folder, Go::Folders),
    ("Play for…", cinder_ui::icons::clock, Go::PlayFor),
    ("FM radio", cinder_ui::icons::radio, Go::Fm),
    ("Soundscapes", cinder_ui::icons::waves, Go::Scapes),
    ("USB-DAC", cinder_ui::icons::usb, Go::UsbDac),
    ("Audiobooks", cinder_ui::icons::book, Go::Books),
    ("Moods", cinder_ui::icons::noise, Go::Moods),
    ("Preview", cinder_ui::icons::play, Go::Preview),
    ("Help", cinder_ui::icons::help, Go::Help),
];

/// [`LIST`], without Folders when Settings ▸ Library ▸ Folders is off, and without Audiobooks when
/// the installer left the component out, and the same for Preview.
pub(super) fn places_list() -> Vec<Entry> {
    let on = crate::settings::flag("v5_folders", true);
    let books = crate::books::on();
    LIST.iter()
        .copied()
        .filter(|l| {
            (on || l.2 != Go::Folders)
                && (books || l.2 != Go::Books)
                && (crate::moods::enabled() || l.2 != Go::Moods)
                && (crate::preview::on() || l.2 != Go::Preview)
        })
        .collect()
}

/// A tile's second line: what is there now. The list rows have none.
fn tile_sub(go: Go, s: &Snapshot, queue: &Queue) -> String {
    let text = cinder_ui::i18n::text;
    match go {
        Go::Library => cinder_ui::song_lists::n_albums(s.library.albums_flat().len() as u32),
        // What is still to come, as Up Next itself counts it.
        Go::UpNext => lib5::n_songs(queue.next().len()),
        Go::Sound => crate::sound::summary(),
        Go::Bluetooth => crate::bt::tile_sub(),
        Go::Wifi => crate::wifi::tile_sub(),
        Go::Settings => text("Look, playback").to_string(),
        _ => String::new(),
    }
}

impl Ui {
    pub(super) fn draw_places(&mut self, s: &Snapshot, t: &Theme) {
        let all: Vec<Entry> = tiles().into_iter().chain(places_list()).collect();
        let subs: Vec<String> = {
            let q = self.queue.lock().unwrap();
            all.iter().map(|p| tile_sub(p.2, s, &q)).collect()
        };
        let tiles: Vec<Tile> = all
            .iter()
            .zip(&subs)
            .map(|(&(name, icon, _), sub)| Tile {
                name,
                sub,
                icon: Some(icon),
            })
            .collect();
        let (c, f) = (&mut self.canvas, &self.fonts);
        sheet5::places(c, t, f, self.size, &tiles, self.places_scroll);
    }

    pub(super) fn tap_places(&mut self, x: i32, y: i32) -> i32 {
        let (tiles, list) = (tiles(), places_list());
        let (size, at) = (self.size, self.places_scroll);
        let act = match sheet5::places_hit(size, tiles.len(), list.len(), at, x, y) {
            SheetHit::Item(i) => match tiles.iter().chain(&list).nth(i) {
                Some(&(_, _, go)) => self.go_place(go),
                None => ACT_NONE,
            },
            SheetHit::Close => ACT_NONE,
            SheetHit::Panel => return ACT_NONE,
        };
        // Preview has put its own sheet up; the screens close this one, after `go` has noted it
        // for Back.
        if self.sheet == Some(Sheet::Places) {
            self.sheet = None;
        }
        act
    }

    fn go_place(&mut self, to: Go) -> i32 {
        match to {
            Go::Library => self.go(Screen::Library),
            Go::UpNext => self.go(Screen::UpNext),
            Go::Sound => self.go(Screen::Sound(crate::sound::Page::Main)),
            Go::Bluetooth => return self.open_bt(crate::bt::Page::Main),
            Go::Wifi => return self.open_wifi(crate::wifi::Page::Main),
            Go::Settings => self.go(Screen::Settings(Group::All)),
            Go::PlayFor => self.open_play_for(None),
            Go::Fm => return self.open_fm(),
            Go::Scapes => self.go(Screen::Sound(crate::sound::Page::Scapes)),
            Go::UsbDac => return self.open_usbdac(),
            Go::Books => return self.open_books(),
            Go::Moods => self.open_moods(),
            Go::Preview => self.open_preview(),
            Go::Folders => return self.open_folders(),
            Go::Help => self.go(Screen::Settings(Group::Help)),
        }
        ACT_NONE
    }

    pub(super) fn drag_places(&mut self, dy: i32) {
        let max = sheet5::places_max_scroll(self.size, tiles().len() + places_list().len());
        self.places_scroll = (self.places_scroll + dy).clamp(0, max);
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the tile called `name` is, scrolling the sheet until it can be hit.
    fn find(u: &mut Ui, name: &str) -> (i32, i32) {
        let (tiles, list) = (tiles(), places_list());
        let i = (tiles.iter().map(|p| p.0))
            .chain(list.iter().map(|p| p.0))
            .position(|n| n == name)
            .unwrap_or_else(|| panic!("no {name}"));
        let max = sheet5::places_max_scroll(u.size, tiles.len() + list.len());
        for scroll in (0..max).step_by(40).chain([max]) {
            for y in (0..800).step_by(4) {
                for x in (20..480).step_by(40) {
                    let hit = sheet5::places_hit(u.size, tiles.len(), list.len(), scroll, x, y);
                    if hit == SheetHit::Item(i) {
                        u.places_scroll = scroll;
                        return (x, y);
                    }
                }
            }
        }
        panic!("{name} cannot be hit")
    }

    /// Every tile, with the optional ones there and not: where it lands, what is left open, what
    /// it asks of the shell, and that Back shows Places again.
    #[test]
    fn every_places_tile_lands_where_it_says() {
        use std::sync::atomic::Ordering::SeqCst;
        let _one = crate::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _turn = crate::settings::fresh();
        let books = crate::books::ON.load(SeqCst);
        let go = |s: Screen| (s, None, ACT_NONE);
        // Which of the five options is installed or switched on, one bit each.
        for on in 0..32 {
            let [wifi, folders, book, moods, preview] = std::array::from_fn(|k| on >> k & 1 == 1);
            crate::wifi::cinder_set_wifi_installed(wifi as i32);
            let _ = crate::settings::set("v5_folders", if folders { "1" } else { "0" });
            let _ = crate::settings::set("v5_moods", if moods { "1" } else { "0" });
            crate::books::ON.store(book, SeqCst);
            crate::preview::set_on(preview);
            let mut all = vec![
                ("Library", true, go(Screen::Library)),
                ("Up Next", true, go(Screen::UpNext)),
                ("Sound", true, go(Screen::Sound(crate::sound::Page::Main))),
                (
                    "Bluetooth",
                    true,
                    (Screen::Bt(crate::bt::Page::Main), None, 30), // bt::ACT_PAIRED,
                ),
                (
                    "Wi-Fi",
                    wifi,
                    (
                        Screen::Wifi(crate::wifi::Page::Main),
                        None,
                        crate::radio::ACT_OPEN,
                    ),
                ),
                ("Settings", true, go(Screen::Settings(Group::All))),
                ("Folders", folders, go(Screen::Library)),
                ("Play for…", true, go(Screen::Page(Kind::PlayFor))),
                ("FM radio", true, go(Screen::Fm)),
                (
                    "Soundscapes",
                    true,
                    go(Screen::Sound(crate::sound::Page::Scapes)),
                ),
                ("USB-DAC", true, go(Screen::UsbDac)),
                ("Audiobooks", book, go(Screen::Books)),
                // Nothing analysed yet: its settings say how.
                ("Moods", moods, go(Screen::Settings(Group::Moods))),
                (
                    "Preview",
                    preview,
                    (Screen::NowPlaying, Some(Sheet::Preview), ACT_NONE),
                ),
                ("Help", true, go(Screen::Settings(Group::Help))),
            ];
            all.retain(|p| p.1);
            assert_eq!(tiles().len() + places_list().len(), all.len());
            for size in [Size::Big, Size::Huge] {
                for (name, _, want) in &all {
                    let mut u = Ui::new(None, Default::default());
                    (u.size, u.prefs_rev) = (size, None);
                    u.open_places();
                    let (x, y) = find(&mut u, name);
                    let act = u.tap(x, y);
                    let got = (u.screen.clone(), u.sheet, act);
                    assert_eq!(&got, want, "{name}, {size:?}, options {on:05b}");
                    if *name == "Folders" {
                        assert_eq!(u.lib.view, View::Folders);
                    }
                    if want.1.is_none() {
                        u.input(BTN_BACK);
                        assert_eq!(
                            (u.screen.clone(), u.sheet),
                            (Screen::NowPlaying, Some(Sheet::Places)),
                            "Back from {name}"
                        );
                    }
                }
            }
        }
        crate::wifi::cinder_set_wifi_installed(0);
        crate::books::ON.store(books, SeqCst);
        crate::preview::set_on(false);
    }
}
