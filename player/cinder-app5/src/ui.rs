//! The UI half of v0.5: screen state, drawing and taps. Runs only on the shell's render/input
//! thread and reads the backend's latest snapshot; nothing here waits for the backend.

use crate::backend::{LoadState, Snapshot};
use cinder_core::display::Sink;
use cinder_ui::kit::Row;
use cinder_ui::lib5::{self, LibHit, View};
use cinder_ui::now_playing::{Hit, NowPlaying};
use cinder_ui::np5::{self, Size, Tool};
use cinder_ui::sheet5::{self, SheetHit, Tile};
use cinder_ui::theme::Theme;
use cinder_ui::{Canvas, FontSet};

/// The shell's action codes (`cinder.h`, `cinder_action_t`) the UI returns.
pub const ACT_NONE: i32 = 0;
pub const ACT_PLAYPAUSE: i32 = 1;
pub const ACT_NEXT: i32 = 2;
pub const ACT_PREV: i32 = 3;
pub const ACT_VOLUP: i32 = 6;
pub const ACT_VOLDOWN: i32 = 7;
/// Play `pending` from `pending_start` (`cinder_pending_play_*`).
pub const ACT_PLAY_INDEX: i32 = 8;
/// Toggle the screen: what the shell turns a Power tap into.
pub const ACT_SLEEP: i32 = 10;

/// The shell's button codes (`cinder_button_t`) v0.5 answers so far.
const BTN_PLAY: i32 = 7;
const BTN_BACK: i32 = 5;
const BTN_VOLUP: i32 = 9;
const BTN_VOLDOWN: i32 = 10;
const BTN_POWER: i32 = 11;
const BTN_NEXT: i32 = 13;
const BTN_PREV: i32 = 14;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sheet {
    Actions,
    Places,
    /// The Library's view picker (its header).
    Views,
    /// The Library's Sort and Filter chips, and Filter's genre picker.
    Sort,
    Filter,
    Genre,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    NowPlaying,
    Library,
}

pub struct Ui {
    pub sink: Option<Sink>,
    pub canvas: Canvas,
    pub fonts: FontSet,
    pub theme: Theme,
    /// The snapshot version last drawn; a newer one means repaint.
    pub drawn: u64,
    pub dirty: bool,
    pub size: Size,
    pub tools: Vec<Tool>,
    pub sheet: Option<Sheet>,
    pub screen: Screen,
    pub lib: lib5::State,
    /// Each view's own sort and filter, kept while another view shows (`View::ALL`'s order).
    views: [lib5::State; 3],
    order: lib5::Order,
    /// How far the genre picker is scrolled, px.
    genre_scroll: i32,
    /// Momentum after a drag, px/s; [`Ui::tick`] spends it.
    fling_v: f32,
    last_tick: Option<std::time::Instant>,
    /// The snapshot last drawn: what a tap acts on.
    snap: std::sync::Arc<Snapshot>,
    /// What a tap asked the shell to play, as file paths, and where to start.
    pub pending: Vec<String>,
    pub pending_start: usize,
    /// The cover placeholder for (song, size), baked once: at 432 px it is past `art`'s cache and
    /// cost ~30 ms a frame drawn fresh.
    cover: Option<(String, Size, cinder_ui::art::Image)>,
}

impl Ui {
    pub fn new(sink: Option<Sink>) -> Ui {
        cinder_ui::chrome::set_bare_bar(true);
        Ui {
            sink,
            canvas: Canvas::new(),
            fonts: FontSet::load(),
            theme: Theme::day(),
            drawn: u64::MAX,
            dirty: true,
            size: Size::default(),
            tools: Tool::DEFAULT.to_vec(),
            sheet: None,
            screen: Screen::NowPlaying,
            lib: lib5::State::default(),
            views: View::ALL.map(|view| lib5::State {
                view,
                ..Default::default()
            }),
            order: lib5::Order::default(),
            genre_scroll: 0,
            fling_v: 0.0,
            last_tick: None,
            snap: Default::default(),
            pending: Vec::new(),
            pending_start: 0,
            cover: None,
        }
    }

    pub fn draw(&mut self, s: &std::sync::Arc<Snapshot>) {
        self.snap = s.clone();
        let edge = np5::cover_edge(self.size);
        if !matches!(&self.cover, Some((k, z, _)) if *k == s.art && *z == self.size) {
            let img = cinder_ui::art::gradient_image(&self.theme, edge, edge, &s.art, 1.0);
            self.cover = Some((s.art.clone(), self.size, img));
        }
        let mut np = now_playing(s);
        np.art_full = self.cover.as_ref().map(|c| &c.2);
        let (c, t, f) = (&mut self.canvas, &self.theme, &self.fonts);
        c.fill(t.bg);
        cinder_ui::scale::set_big_bar(self.size == Size::Huge);
        // The ring turns while the library builds; seconds mod 8, as v0.4's `busy_phase`.
        let busy = (s.lib == LoadState::Loading).then(|| {
            static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            T0.get_or_init(std::time::Instant::now)
                .elapsed()
                .as_secs_f32()
                % 8.0
        });
        cinder_ui::chrome::status_bar(c, t, f, np.clock, np.badge, np.battery, busy);
        cinder_ui::scale::set_big_bar(false);
        if self.screen == Screen::Library {
            let rows = self.order.update(&s.library, &self.lib);
            self.lib.scroll_px = self
                .lib
                .scroll_px
                .clamp(0, lib5::max_scroll(self.size, rows.len()));
            let now = lib5::Playing {
                id: s.now_id,
                title: &s.title,
                art: &s.art,
                playing: s.playing,
            };
            lib5::render(c, t, f, &s.library, rows, &self.lib, self.size, &now);
        } else {
            np5::render(c, t, f, &np, self.size, &self.tools);
        }
        match self.sheet {
            Some(Sheet::Actions) => sheet5::song_actions(c, t, f, np.title, &ACTIONS),
            Some(Sheet::Places) => sheet5::places(c, t, f, &TILES, &LIST),
            Some(Sheet::Views) => {
                let names = View::ALL.map(|v| v.name());
                let sel = View::ALL
                    .iter()
                    .position(|v| *v == self.lib.view)
                    .unwrap_or(0);
                let title = cinder_ui::i18n::text("Show");
                sheet5::sort(c, t, f, title, &names, sel, false, None);
            }
            Some(Sheet::Sort) => {
                let v = self.lib.view;
                let avail = v.sorts_for(&s.library);
                let names: Vec<&str> = avail.iter().map(|&i| v.sorts()[i].0).collect();
                let sel = avail.iter().position(|&i| i == self.lib.sort).unwrap_or(0);
                let title = format!(
                    "{} {}",
                    cinder_ui::i18n::text("Sort"),
                    v.name().to_lowercase()
                );
                sheet5::sort(
                    c,
                    t,
                    f,
                    &title,
                    &names,
                    sel,
                    self.lib.desc,
                    Some(dir_words(v, self.lib.sort)),
                );
            }
            Some(Sheet::Filter) => {
                let title = format!(
                    "{} {}",
                    cinder_ui::i18n::text("Show"),
                    self.lib.view.name().to_lowercase()
                );
                let g = genre_name(&s.library, self.lib.genre);
                let rows = [
                    sheet5::Switch {
                        label: "Hi-Res",
                        sub: "Better than CD: 24-bit, or above 48 kHz",
                        on: Some(self.lib.hires),
                    },
                    sheet5::Switch {
                        label: "Genre",
                        sub: &g,
                        on: None,
                    },
                ];
                sheet5::filter(c, t, f, &title, &rows);
            }
            Some(Sheet::Genre) => {
                let items = genre_items(&s.library);
                let sel = self
                    .lib
                    .genre
                    .and_then(|g| items.iter().position(|it| it.0 == Some(g)))
                    .unwrap_or(0);
                let rows: Vec<(&str, u32)> = items.iter().map(|it| (it.1.as_str(), it.2)).collect();
                sheet5::genres(
                    c,
                    t,
                    f,
                    cinder_ui::i18n::text("Genre"),
                    &rows,
                    sel,
                    self.genre_scroll,
                );
            }
            None => {}
        }
    }

    /// Hand the shell these songs (object ids) to play from `start`: v0.4's rule of at most 512,
    /// the window around the chosen song. Songs without a file are left out. The shell drops the
    /// ones PlayerService cannot decode (`cinder_uri_undecodable`).
    fn play(&mut self, ids: &[i64], start: usize) -> i32 {
        const MAX: usize = 512;
        let lo = if ids.len() <= MAX {
            0
        } else {
            start.saturating_sub(MAX / 4).min(ids.len() - MAX)
        };
        let files = &self.snap.files;
        let mut out = Vec::new();
        let mut at = 0;
        for (k, id) in ids.iter().enumerate().skip(lo).take(MAX) {
            if let Some(p) = files.path.get(id) {
                if k == start {
                    at = out.len();
                }
                out.push(p.clone());
            }
        }
        if out.is_empty() {
            return ACT_NONE;
        }
        self.pending = out;
        self.pending_start = at;
        ACT_PLAY_INDEX
    }

    /// Show another view, with the sort and filter it had last.
    fn set_view(&mut self, v: View) {
        let at = |v: View| View::ALL.iter().position(|w| *w == v).unwrap_or(0);
        self.views[at(self.lib.view)] = self.lib;
        self.lib = self.views[at(v)];
        self.lib.scroll_px = 0;
    }

    /// The songs a row stands for, in play order, and the one to start at.
    fn row_songs(&self, k: usize) -> (Vec<i64>, usize) {
        let lib = &self.snap.library;
        let rows = &self.order.rows;
        match self.lib.view {
            View::Songs => (rows.iter().map(|&i| lib.songs[i].object_id).collect(), k),
            View::Albums => {
                let a = lib.albums_flat()[rows[k]];
                (a.track_list.iter().map(|t| t.object_id).collect(), 0)
            }
            View::Artists => {
                let name = &lib.artists[rows[k]].name;
                let ids = cinder_ui::library::song_order(lib, 5)
                    .into_iter()
                    .filter(|&i| lib.songs[i].artist == *name)
                    .map(|i| lib.songs[i].object_id)
                    .collect();
                (ids, 0)
            }
        }
    }

    /// Everything the list shows, shuffled.
    fn shuffled(&self) -> Vec<i64> {
        let lib = &self.snap.library;
        let rows = &self.order.rows;
        let mut ids: Vec<i64> = match self.lib.view {
            View::Songs => rows.iter().map(|&i| lib.songs[i].object_id).collect(),
            View::Albums => {
                let flat = lib.albums_flat();
                rows.iter()
                    .flat_map(|&i| flat[i].track_list.iter().map(|t| t.object_id))
                    .collect()
            }
            View::Artists => lib.songs.iter().map(|r| r.object_id).collect(),
        };
        // Fisher-Yates on a xorshift seeded from the clock: no crate for one shuffle.
        let mut x = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64)
            | 1;
        for i in (1..ids.len()).rev() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            ids.swap(i, (x % (i as u64 + 1)) as usize);
        }
        ids
    }

    /// A vertical drag: the Library's list follows the finger.
    pub fn drag(&mut self, dy: i32) {
        if self.sheet == Some(Sheet::Genre) {
            let max = sheet5::genre_max_scroll(genre_items(&self.snap.library).len());
            self.genre_scroll = (self.genre_scroll + dy).clamp(0, max);
            self.dirty = true;
            return;
        }
        if self.screen == Screen::Library && self.sheet.is_none() {
            let max = lib5::max_scroll(self.size, self.order.rows.len());
            self.lib.scroll_px = (self.lib.scroll_px + dy).clamp(0, max);
            self.dirty = true;
        }
    }

    /// The release velocity of a drag; [`Ui::tick`] carries the list on.
    pub fn fling(&mut self, v: i32) {
        if self.screen == Screen::Library && self.sheet.is_none() {
            self.fling_v = (v as f32).clamp(-8000.0, 8000.0);
            self.last_tick = None;
        }
    }

    pub fn stop_fling(&mut self) {
        self.fling_v = 0.0;
    }

    /// Spend the fling: v0.4's rule (0.92 a 60 fps frame, over real time; stops under 30 px/s or
    /// at either end). True while it moves, so the frame draws.
    pub fn tick(&mut self) -> bool {
        let now = std::time::Instant::now();
        let dt = self
            .last_tick
            .replace(now)
            .map_or(16.7, |t| (now - t).as_secs_f32() * 1000.0)
            .min(100.0);
        if self.fling_v == 0.0 {
            return false;
        }
        let before = self.lib.scroll_px;
        let step = (self.fling_v * dt / 1000.0) as i32;
        self.drag(step);
        self.fling_v *= 0.92f32.powf(dt / 16.7);
        if self.fling_v.abs() < 30.0 || (step != 0 && self.lib.scroll_px == before) {
            self.fling_v = 0.0;
        }
        true
    }

    /// A tap at UI coordinates. Returns a `cinder_action_t` for the shell.
    pub fn tap(&mut self, x: i32, y: i32) -> i32 {
        self.dirty = true;
        if let Some(sheet) = self.sheet {
            let hit = match sheet {
                Sheet::Actions => sheet5::song_actions_hit(ACTIONS.len(), y),
                Sheet::Places => sheet5::places_hit(TILES.len(), LIST.len(), x, y),
                Sheet::Views => sheet5::sort_hit(View::ALL.len(), false, x, y),
                Sheet::Sort => {
                    let avail = self.lib.view.sorts_for(&self.snap.library);
                    let hit = sheet5::sort_hit(avail.len(), true, x, y);
                    match hit {
                        SheetHit::Item(i) if i < avail.len() => self.lib.set_sort(avail[i]),
                        SheetHit::Item(i) => {
                            self.lib.desc = i > avail.len();
                            self.lib.scroll_px = 0;
                        }
                        SheetHit::Close => self.sheet = None,
                        SheetHit::Panel => {}
                    }
                    return ACT_NONE;
                }
                Sheet::Filter => {
                    match sheet5::filter_hit(2, y) {
                        SheetHit::Item(0) => {
                            self.lib.hires = !self.lib.hires;
                            self.lib.scroll_px = 0;
                        }
                        SheetHit::Item(_) => {
                            self.genre_scroll = 0;
                            self.sheet = Some(Sheet::Genre);
                        }
                        SheetHit::Close => self.sheet = None,
                        SheetHit::Panel => {}
                    }
                    return ACT_NONE;
                }
                Sheet::Genre => {
                    let items = genre_items(&self.snap.library);
                    match sheet5::genre_hit(items.len(), self.genre_scroll, y) {
                        SheetHit::Item(i) => {
                            self.lib.genre = items[i].0;
                            self.lib.scroll_px = 0;
                            self.sheet = Some(Sheet::Filter);
                        }
                        SheetHit::Close => self.sheet = Some(Sheet::Filter),
                        SheetHit::Panel => {}
                    }
                    return ACT_NONE;
                }
            };
            match (sheet, hit) {
                (Sheet::Views, SheetHit::Item(i)) => self.set_view(View::ALL[i]),
                (Sheet::Places, SheetHit::Item(0)) => self.screen = Screen::Library,
                _ => {}
            }
            // ponytail: the other items open screens v0.5 builds in P3-P5; until then they close.
            if hit != SheetHit::Panel {
                self.sheet = None;
            }
            return ACT_NONE;
        }
        if self.screen == Screen::Library {
            let n = self.order.rows.len();
            return match lib5::hit(&self.fonts, &self.theme, self.size, &self.lib, n, x, y) {
                Some(LibHit::View) => {
                    self.sheet = Some(Sheet::Views);
                    ACT_NONE
                }
                Some(LibHit::Sort) => {
                    self.sheet = Some(Sheet::Sort);
                    ACT_NONE
                }
                Some(LibHit::Filter) => {
                    self.sheet = Some(Sheet::Filter);
                    ACT_NONE
                }
                Some(LibHit::Return) => {
                    self.screen = Screen::NowPlaying;
                    ACT_NONE
                }
                Some(LibHit::PlayPause) => ACT_PLAYPAUSE,
                Some(LibHit::Row(k)) => {
                    let (ids, start) = self.row_songs(k);
                    self.play(&ids, start)
                }
                Some(LibHit::Shuffle) => {
                    let ids = self.shuffled();
                    self.play(&ids, 0)
                }
                // ponytail: search needs the keyboard (P5).
                _ => ACT_NONE,
            };
        }
        match np5::layout(self.size, false, self.tools.len()).hit(x, y) {
            Some(Hit::PlayPause) => ACT_PLAYPAUSE,
            Some(Hit::Next) => ACT_NEXT,
            Some(Hit::Prev) => ACT_PREV,
            Some(Hit::Info) => {
                self.sheet = Some(Sheet::Actions);
                ACT_NONE
            }
            Some(Hit::Toolbar(i)) => {
                match self.tools.get(i as usize) {
                    Some(Tool::Places) => self.sheet = Some(Sheet::Places),
                    Some(Tool::Library) => self.screen = Screen::Library,
                    _ => {}
                }
                ACT_NONE
            }
            _ => ACT_NONE,
        }
    }

    /// A horizontal swipe on Now Playing skips; on a sheet it does nothing.
    pub fn swipe(&mut self, dir: i32) -> i32 {
        match (self.sheet, dir < 0) {
            (Some(_), _) => ACT_NONE,
            _ if self.screen == Screen::Library => ACT_NONE,
            (None, true) => ACT_NEXT,
            (None, false) => ACT_PREV,
        }
    }

    /// A hardware button.
    pub fn input(&mut self, button: i32) -> i32 {
        match button {
            // Power toggles the screen (cinder.h). Without it a dark screen never came back
            // (51.64 run 3, 11-30): the shell asks, and anything but Sleep does nothing.
            BTN_POWER => ACT_SLEEP,
            BTN_PLAY => ACT_PLAYPAUSE,
            BTN_NEXT => ACT_NEXT,
            BTN_PREV => ACT_PREV,
            BTN_VOLUP => ACT_VOLUP,
            BTN_VOLDOWN => ACT_VOLDOWN,
            BTN_BACK if self.sheet.is_some() => {
                self.sheet = (self.sheet == Some(Sheet::Genre)).then_some(Sheet::Filter);
                self.dirty = true;
                ACT_NONE
            }
            BTN_BACK if self.screen == Screen::Library => {
                self.screen = Screen::NowPlaying;
                self.dirty = true;
                ACT_NONE
            }
            _ => ACT_NONE,
        }
    }
}

/// The Sort sheet's direction pair for sort `i` of `v`: words that fit what is sorted.
fn dir_words(v: View, i: usize) -> [&'static str; 2] {
    match v.sorts()[i.min(v.sorts().len() - 1)].0 {
        "Title" | "Name" | "Artist" | "Album" => ["A–Z", "Z–A"],
        "Most played" => ["Most first", "Least first"],
        _ => ["Newest first", "Oldest first"],
    }
}

/// The genre picker's items: (filter, name, songs), "Any genre" first, then most songs first.
fn genre_items(lib: &cinder_ui::model::Library) -> Vec<(Option<i64>, String, u32)> {
    let mut g: Vec<_> = lib
        .genres
        .iter()
        .map(|r| (Some(r.id), r.name.clone(), r.tracks))
        .collect();
    g.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(&b.1)));
    g.insert(0, (None, cinder_ui::i18n::text("Any genre").to_string(), 0));
    g
}

fn genre_name(lib: &cinder_ui::model::Library, g: Option<i64>) -> String {
    g.and_then(|id| lib.genres.iter().find(|r| r.id == id))
        .map_or_else(
            || cinder_ui::i18n::text("Any").to_string(),
            |r| r.name.clone(),
        )
}

// ponytail: the sheets' content is the boards' until the backend owns the library (P3).
const ACTIONS: [Row; 6] = [
    Row::new("Lyrics"),
    Row::new("Track info and rating"),
    Row::new("Go to album"),
    Row::new("Add to playlist"),
    Row::new("Sleep timer"),
    Row::new("Output"),
];
const TILES: [Tile; 6] = [
    Tile {
        name: "Library",
        sub: "",
    },
    Tile {
        name: "Up Next",
        sub: "",
    },
    Tile {
        name: "Sound",
        sub: "",
    },
    Tile {
        name: "Bluetooth",
        sub: "",
    },
    Tile {
        name: "Wi-Fi",
        sub: "",
    },
    Tile {
        name: "Settings",
        sub: "",
    },
];
const LIST: [&str; 6] = [
    "Folders",
    "FM radio",
    "Soundscapes",
    "USB-DAC",
    "Audiobooks",
    "Help",
];

fn now_playing(s: &Snapshot) -> NowPlaying<'_> {
    NowPlaying {
        title: &s.title,
        artist: &s.artist,
        badge: "",
        clock: &s.clock,
        battery: s.battery,
        progress: s.progress,
        playing: s.playing,
        art: "kind",
        lyrics: false,
        liked: false,
        elapsed: &s.elapsed,
        remaining: &s.remaining,
        // ponytail: no codec or modes until the backend owns playback state (P2b).
        codec: "",
        shuffle: false,
        repeat: 0,
        ..np5::sample()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests' taps are at Big's coordinates.
    fn test_ui() -> Ui {
        let mut u = Ui::new(None);
        u.size = Size::Big;
        u
    }

    #[test]
    fn the_transport_answers_and_the_title_opens_this_songs_actions() {
        let mut u = test_ui();
        let l = np5::layout(Size::Big, false, 4);
        let (x, y) = l.at(Hit::PlayPause).unwrap().centre();
        assert_eq!(u.tap(x, y), ACT_PLAYPAUSE);
        let (x, y) = l.at(Hit::Info).unwrap().centre();
        assert_eq!(u.tap(x, y), ACT_NONE);
        assert_eq!(u.sheet, Some(Sheet::Actions));
        assert_eq!(u.tap(240, 790), ACT_NONE, "Close");
        assert_eq!(u.sheet, None);
    }

    /// The Library opens from the toolbar, its header picks the view, the list scrolls and stops
    /// at its ends, a fling carries it, and Back (or the return bar) goes back to Now Playing.
    #[test]
    fn the_library_opens_scrolls_and_goes_back() {
        let mut lib = cinder_ui::Library::sample();
        // Enough songs to scroll: the sample's, eight times over.
        lib.songs = (0..8).flat_map(|_| lib.songs.clone()).collect();
        lib.prepare_order();
        let s = std::sync::Arc::new(Snapshot {
            library: std::sync::Arc::new(lib),
            title: "Atlas Hands".into(),
            ..Snapshot::default()
        });
        let mut u = test_ui();
        assert_eq!(u.tap(60, 780), ACT_NONE, "Library is the first tool");
        assert_eq!(u.screen, Screen::Library);
        u.draw(&s);
        assert!(!u.order.rows.is_empty());
        u.tap(60, 70);
        assert_eq!(u.sheet, Some(Sheet::Views));
        let item = (0..800)
            .find(|&y| sheet5::sort_hit(3, false, 240, y) == SheetHit::Item(1))
            .unwrap();
        u.tap(240, item);
        assert_eq!((u.sheet, u.lib.view), (None, View::Albums));
        u.lib.set_sort(2);
        u.set_view(View::Songs);
        u.set_view(View::Albums);
        assert_eq!(u.lib.sort, 2, "a view keeps its own sort");
        u.set_view(View::Songs);
        assert_eq!(u.lib.sort, 0);
        u.draw(&s);
        u.drag(-50);
        assert_eq!(u.lib.scroll_px, 0, "stops at the top");
        u.drag(100_000);
        let max = lib5::max_scroll(u.size, u.order.rows.len());
        assert!(max > 0);
        assert_eq!(u.lib.scroll_px, max, "and at the bottom");
        u.fling(-3000);
        assert!(u.tick());
        assert!(u.lib.scroll_px < max, "the fling carries it up");
        u.stop_fling();
        assert!(!u.tick());
        assert_eq!(u.input(BTN_BACK), ACT_NONE);
        assert_eq!(u.screen, Screen::NowPlaying);
        u.tap(60, 780);
        assert_eq!(u.tap(100, 795), ACT_NONE, "the return bar");
        assert_eq!(u.screen, Screen::NowPlaying);
    }

    /// Sort opens a sheet of the view's sorts with a direction; Filter a sheet of switches, whose
    /// Genre row opens a picker that scrolls; Back from the picker returns to Filter.
    #[test]
    fn sort_and_filter_open_sheets_that_change_the_list() {
        let mut lib = cinder_ui::Library::sample();
        for (i, s) in lib.songs.iter_mut().enumerate() {
            s.genre_id = 1 + (i % 2) as i64;
        }
        lib.genres = (1..=40)
            .map(|id| cinder_ui::model::GenreRow {
                id,
                name: format!("Genre {id}"),
                tracks: 41 - id as u32,
            })
            .collect();
        lib.prepare_order();
        let s = std::sync::Arc::new(Snapshot {
            library: std::sync::Arc::new(lib),
            ..Snapshot::default()
        });
        let mut u = test_ui();
        u.tap(60, 780);
        u.draw(&s);
        let find = |u: &Ui, want: LibHit| {
            (0..300)
                .flat_map(|y| (0..480).step_by(4).map(move |x| (x, y)))
                .find(|&(x, y)| {
                    lib5::hit(&u.fonts, &u.theme, u.size, &u.lib, u.order.rows.len(), x, y)
                        == Some(want)
                })
                .unwrap()
        };
        let (x, y) = find(&u, LibHit::Sort);
        u.tap(x, y);
        assert_eq!(u.sheet, Some(Sheet::Sort));
        u.draw(&s);
        let n = View::Songs.sorts_for(&s.library).len();
        let y1 = (0..800)
            .find(|&y| sheet5::sort_hit(n, true, 240, y) == SheetHit::Item(1))
            .unwrap();
        u.tap(240, y1);
        assert_eq!(
            (u.lib.sort, u.sheet),
            (1, Some(Sheet::Sort)),
            "a choice applies and the sheet stays"
        );
        let yd = (0..800)
            .find(|&y| sheet5::sort_hit(n, true, 400, y) == SheetHit::Item(n + 1))
            .unwrap();
        u.tap(400, yd);
        assert!(u.lib.desc, "the second direction reverses");
        u.tap(240, 790);
        assert_eq!(u.sheet, None, "Done");
        let (x, y) = find(&u, LibHit::Filter);
        u.tap(x, y);
        assert_eq!(u.sheet, Some(Sheet::Filter));
        let yh = (0..800)
            .find(|&y| sheet5::filter_hit(2, y) == SheetHit::Item(0))
            .unwrap();
        u.tap(240, yh);
        assert!(u.lib.hires);
        u.tap(240, yh);
        let yg = (0..800)
            .find(|&y| sheet5::filter_hit(2, y) == SheetHit::Item(1))
            .unwrap();
        u.tap(240, yg);
        assert_eq!(u.sheet, Some(Sheet::Genre));
        u.drag(100_000);
        assert!(u.genre_scroll > 0, "forty genres scroll");
        u.genre_scroll = 0;
        let y2 = (0..800)
            .find(|&y| sheet5::genre_hit(41, 0, y) == SheetHit::Item(1))
            .unwrap();
        u.tap(240, y2);
        assert_eq!(
            (u.lib.genre, u.sheet),
            (Some(1), Some(Sheet::Filter)),
            "most songs first, back to Filter"
        );
        u.draw(&s);
        assert!(u
            .order
            .rows
            .iter()
            .all(|&i| s.library.songs[i].genre_id == 1));
        u.tap(240, yg);
        assert_eq!(u.input(BTN_BACK), ACT_NONE);
        assert_eq!(
            u.sheet,
            Some(Sheet::Filter),
            "Back leaves the picker for Filter"
        );
        u.input(BTN_BACK);
        assert_eq!(u.sheet, None);
    }

    /// A song row plays the list from that song, an album row its album, Shuffle all of it; the
    /// shell gets file paths. Over 512 songs it gets the window around the tapped one.
    #[test]
    fn a_row_or_shuffle_hands_the_shell_files_to_play() {
        let mut lib = cinder_ui::Library::sample();
        lib.prepare_order();
        let files = crate::backend::Files {
            path: lib
                .songs
                .iter()
                .map(|r| (r.object_id, format!("/m/{}.flac", r.object_id)))
                .collect(),
            ..Default::default()
        };
        let s = std::sync::Arc::new(Snapshot {
            library: std::sync::Arc::new(lib),
            files: std::sync::Arc::new(files),
            ..Snapshot::default()
        });
        let mut u = test_ui();
        u.screen = Screen::Library;
        u.draw(&s);
        let row = |k: i32| 180 + 78 * k + 30;
        assert_eq!(u.tap(240, row(2)), ACT_PLAY_INDEX);
        let want: Vec<String> = u
            .order
            .rows
            .iter()
            .map(|&i| format!("/m/{}.flac", s.library.songs[i].object_id))
            .collect();
        assert_eq!((u.pending.clone(), u.pending_start), (want.clone(), 2));
        assert_eq!(u.tap(60, 140), ACT_PLAY_INDEX, "Shuffle");
        let mut got = u.pending.clone();
        got.sort();
        let mut all = want;
        all.sort();
        assert_eq!(got, all, "every song, once");
        u.lib.set_view(View::Albums);
        u.draw(&s);
        assert_eq!(u.tap(240, row(0)), ACT_PLAY_INDEX);
        let a = s.library.albums_flat()[u.order.rows[0]];
        assert_eq!(u.pending.len(), a.track_list.len());
        assert_eq!(u.pending_start, 0);
        // 600 songs, the 550th tapped: 512 of them, starting 128 before it.
        let ids: Vec<i64> = (0..600).collect();
        let mut big = s.files.path.clone();
        big.extend(ids.iter().map(|&i| (i, format!("/b/{i}"))));
        u.snap = std::sync::Arc::new(Snapshot {
            files: std::sync::Arc::new(crate::backend::Files {
                path: big,
                ..Default::default()
            }),
            ..(*s).clone()
        });
        assert_eq!(u.play(&ids, 550), ACT_PLAY_INDEX);
        assert_eq!(u.pending.len(), 512);
        assert_eq!(u.pending[u.pending_start], "/b/550");
        assert_eq!(u.pending[0], "/b/88");
    }

    #[test]
    fn places_opens_from_the_bar_and_back_closes_it() {
        let mut u = test_ui();
        assert_eq!(u.tap(420, 780), ACT_NONE);
        assert_eq!(u.sheet, Some(Sheet::Places));
        assert_eq!(u.input(BTN_BACK), ACT_NONE);
        assert_eq!(u.sheet, None);
        assert_eq!(u.input(BTN_NEXT), ACT_NEXT);
        assert_eq!(
            u.input(BTN_POWER),
            ACT_SLEEP,
            "Power wakes and darkens the screen"
        );
        assert_eq!(u.swipe(-1), ACT_NEXT);
    }
}
