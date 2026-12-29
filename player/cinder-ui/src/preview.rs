//! The screens a theme is shown on (the site's pictures, the editor, the host's goldens): Now
//! Playing, Songs, an Album, Places, the Lock and an Equalizer, and for the editor also a Settings
//! page, the Shelf and the volume, so every choice a theme makes shows on one of them. Drawn as the app draws them with a
//! given theme and colours, at Big, Huge or with the cropped cover, by day or night, with one of four sample songs. The
//! one place this sample drawing lives.

use crate::canvas::{Canvas, H, W};
use crate::look::DataLook;
use crate::model::{AlbumRow, Library};
use crate::now_playing::NowPlaying;
use crate::np5::{self, Shown, Size};
use crate::page5::{self, Chip, Item, Page, Spot};
use crate::set5::{self, Glyph, Kind, Row};
use crate::text::FontSet;
use crate::theme::{Accent, Theme, Tokens};
use crate::{icons, lib5, lock5, sheet5};

/// Id and name of each screen, in the order `Shot::screen` counts them.
pub const SCREENS: [(&str, &str); 9] = [
    ("np", "Now Playing"),
    ("songs", "Songs"),
    ("album", "Album"),
    ("places", "Places"),
    ("lock", "Lock"),
    ("eq", "Equalizer"),
    ("settings", "Settings"),
    ("shelf", "Shelf"),
    ("volume", "Volume"),
];

/// How many of `SCREENS`, from the first, a theme's page on the site shows as pictures.
pub const GALLERY: usize = 6;

/// Title, artist, album and cover colours of each sample: a usual song, a long title, accents and
/// a song with no cover (the grey the library draws for one).
const SAMPLES: [(&str, &str, &str, &str); 4] = [
    (
        "Atlas Hands",
        "Benjamin Francis Leftwich",
        "Last Smoke Before the Snowstorm",
        "kind",
    ),
    (
        "Ǻngström Variations on a Theme by Somebody Else Entirely (Remastered 2023 Deluxe Edition)",
        "The Extraordinarily Long Named Orchestra and Chorus",
        "Complete Works for Orchestra, Chorus and Several Soloists, Volume Three",
        "kind",
    ),
    (
        "Éléphant Ångström Ünïcödé Ṩẞ",
        "Björk Guðmundsdóttir",
        "Þrjú Ævintýri",
        "kind",
    ),
    (
        "Atlas Hands",
        "Benjamin Francis Leftwich",
        "Last Smoke Before the Snowstorm",
        "static",
    ),
];

/// What to draw: a screen (an index into `SCREENS`), the size, the mode and the sample.
#[derive(Clone, Copy, Debug)]
pub struct Shot {
    pub screen: usize,
    pub huge: bool,
    /// Now Playing with the cropped cover (Big only): its own column of a theme's layout.
    pub crop: bool,
    pub night: bool,
    pub sample: usize,
}

/// The theme `Style::Data` draws with, for `tokens` by day or night.
pub fn theme(tokens: &Tokens, night: bool) -> Theme {
    let mut t = tokens.theme(night, Accent::Amber);
    t.style = crate::style::Style::Data;
    t
}

/// Background, panel, text, dim text and accent of `tokens` as the player draws them, as `#rrggbb`.
pub fn swatches(tokens: &Tokens, night: bool) -> [String; 5] {
    use embedded_graphics::prelude::RgbColor;
    let t = theme(tokens, night);
    [t.bg, t.panel, t.ink, t.dim, t.acc]
        .map(|c| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()))
}

/// Now Playing's sample song, with sample `i`'s words.
pub fn now(i: usize) -> NowPlaying<'static> {
    let (title, artist, album, art) = SAMPLES[i.min(SAMPLES.len() - 1)];
    NowPlaying {
        title,
        artist,
        album,
        art,
        ..np5::sample()
    }
}

/// A screen's start: the panel cleared and the status bar on it.
pub fn base(f: &FontSet, t: &Theme, np: &NowPlaying) -> Canvas {
    let mut c = Canvas::new();
    crate::look::clear_page(&mut c, t, 0, H as i32);
    bar(&mut c, f, t, np);
    c
}

fn bar(c: &mut Canvas, f: &FontSet, t: &Theme, np: &NowPlaying) {
    crate::chrome::status_bar5(c, t, f, np.clock, np.badge, np.battery, None, Some(""));
}

/// What the app draws at the right end of every header, or, under Look ▸ Top bar, above it.
pub fn stat(c: &mut Canvas, t: &Theme, f: &FontSet, np: &NowPlaying, size: Size) {
    stat_busy(c, t, f, np, size, None);
}

pub fn stat_busy(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    np: &NowPlaying,
    size: Size,
    busy: Option<f32>,
) {
    if lib5::top_bar() {
        use crate::chrome::{status_bar5, STATUS_H};
        crate::widgets::fill_rect(c, 0, 0, W as i32, STATUS_H, t.bg);
        crate::scale::set_big_bar(size == Size::Huge);
        status_bar5(c, t, f, np.clock, np.badge, np.battery, busy, Some(""));
        crate::scale::set_big_bar(false);
        return;
    }
    let s = lib5::Status {
        clock: np.clock,
        battery: np.battery,
        busy,
    };
    lib5::status(c, t, f, size, &s);
}

/// The song bar at the foot of the lists: `title` playing, 1:47 in.
pub fn playing<'a>(id: Option<i64>, title: &'a str, artist: &'a str) -> lib5::Playing<'a> {
    lib5::Playing {
        id,
        title,
        artist,
        art: "kind",
        album: 0,
        cover: None,
        playing: true,
        ends: false,
        elapsed: "1:47",
        progress: 0.4,
        up_new: 0,
    }
}

/// A page's buttons, as words: the first of `Play` and `Resume` is the main one. With Play later
/// among them they stand as the app places them on an album; else in one row, without icons.
pub fn chips(words: &[&str]) -> Vec<Chip> {
    let queue = words.contains(&"Play later");
    let chip = |w: &&str| {
        let (icon, at) = match *w {
            _ if !queue => (None, Spot::Row),
            "Play" => (Some(Glyph::Playback), Spot::Row),
            "Shuffle" => (Some(Glyph::Shuffle), Spot::Row),
            "Play next" => (Some(Glyph::Next), Spot::Low),
            "Play later" => (Some(Glyph::Later), Spot::Low),
            "Rules" => (Some(Glyph::Rules), Spot::Side),
            "Save" => (Some(Glyph::Plus), Spot::Side),
            _ => (Some(Glyph::Edit), Spot::Side),
        };
        Chip {
            word: w.to_string(),
            main: matches!(*w, "Play" | "Resume"),
            icon,
            at,
        }
    };
    words.iter().map(chip).collect()
}

/// What an album's page lists, and says under its name.
pub struct AlbumData {
    pub chips: Vec<Chip>,
    pub items: Vec<Item>,
    pub facts: [String; 2],
}

impl AlbumData {
    pub fn new(a: &AlbumRow) -> AlbumData {
        let songs = a.track_list.iter().enumerate();
        AlbumData {
            chips: chips(&["Play", "Shuffle", "Play next", "Play later"]),
            items: songs
                .map(|(i, t)| Item::Song(t.object_id, Some(i as u32 + 1)))
                .collect(),
            facts: [
                "2011 · 10 songs · 38 min".to_string(),
                "FLAC 16/44 · Folk".into(),
            ],
        }
    }

    pub fn page<'a>(&'a self, size: Size, title: &'a str, sub: &'a str, art: &'a str) -> Page<'a> {
        Page {
            size,
            head: "Album",
            title,
            sub,
            facts: &self.facts,
            rail: 0,
            links: true,
            bottom: false,
            round: false,
            smart: false,
            bare: false,
            cover: None,
            album: 0,
            art,
            stars: None,
            chips: &self.chips,
            items: &self.items,
            joined: &[],
            above: &[],
            scroll: 0,
        }
    }
}

/// A page on the status bar's screen, with the song bar and the header's status.
pub fn page_canvas(
    f: &FontSet,
    t: &Theme,
    np: &NowPlaying,
    lib: &Library,
    p: &Page,
    now: &lib5::Playing,
) -> Canvas {
    let size = p.size;
    crate::scale::set_big_bar(size == Size::Huge);
    let mut c = base(f, t, np);
    crate::scale::set_big_bar(false);
    let row = |id: i64| lib.songs.iter().find(|r| r.object_id == id);
    let l = page5::lay(f, t, p);
    page5::render(&mut c, t, f, &Default::default(), &row, p, &l, now);
    stat(&mut c, t, f, np, size);
    c
}

/// The Equalizer page's rows: a preset and the ten bands.
pub fn eq_rows() -> Vec<Row> {
    let row = |label: &str, sub: &str, kind| Row {
        label: label.into(),
        sub: sub.into(),
        kind,
    };
    let slide = |v, w: &str| Kind::Slider(-20, 20, v, w.to_string());
    let presets = ["Flat", "Rock", "Jazz", "A1", "A2"]
        .map(String::from)
        .to_vec();
    let mut rows = vec![row(
        "Preset",
        "Moving a band makes it your own",
        Kind::Pick(presets, 1),
    )];
    let bands = [
        ("32 Hz", 8, "+4 dB"),
        ("64 Hz", 6, "+3 dB"),
        ("125 Hz", 2, "+1 dB"),
        ("250 Hz", -2, "-1 dB"),
        ("500 Hz", -5, "-2.5 dB"),
        ("1k Hz", 0, "0 dB"),
        ("2k Hz", 4, "+2 dB"),
        ("4k Hz", 6, "+3 dB"),
        ("8k Hz", 8, "+4 dB"),
        ("16k Hz", 10, "+5 dB"),
    ];
    rows.extend(bands.map(|(l, v, w)| row(l, "", slide(v, w))));
    rows
}

/// A Settings page's rows: a choice in words, switches both ways, a page and a level.
pub fn settings_rows() -> Vec<Row> {
    let row = |label: &str, sub: &str, kind| Row {
        label: label.into(),
        sub: sub.into(),
        kind,
    };
    let sizes = ["Big", "Huge"].map(String::from).to_vec();
    vec![
        row("Size", "Text and buttons", Kind::Pick(sizes, 0)),
        row(
            "Top bar",
            "Clock and battery above every page",
            Kind::Toggle(false),
        ),
        row("Swipe to Places", "Down from the top", Kind::Toggle(true)),
        row("Theme", "", Kind::Nav("Cinder".into())),
        row("Brightness", "", Kind::Slider(0, 20, 13, "13".into())),
    ]
}

/// A page of settings rows under `title`, with the return bar.
fn rows_page(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    np: &NowPlaying,
    size: Size,
    (title, rows): (&str, &[Row]),
) {
    crate::scale::set_big_bar(false);
    let l = set5::lay(f, t, size, rows);
    let now = playing(None, np.title, np.artist);
    set5::render(c, t, f, &Default::default(), size, title, rows, &l, 0, &now);
    stat(c, t, f, np, size);
}

/// Now Playing as a theme starts it: the choices of `look::NP_KEYS` it makes are on it.
fn now_playing(c: &mut Canvas, t: &Theme, f: &FontSet, np: &NowPlaying, v: Shown, d: &DataLook) {
    // The middle of the sample cover's gradient stands in for the colour a real cover gives.
    const COVER: embedded_graphics::pixelcolor::Rgb888 =
        embedded_graphics::pixelcolor::Rgb888::new(0x8b, 0x3a, 0x1e);
    let tinted = d.np[2].then(|| t.tinted(crate::samples::tint().unwrap_or(COVER)));
    let t = tinted.as_ref().unwrap_or(t);
    if tinted.is_some() {
        crate::look::clear_np(c, t, 0, H as i32);
        if !crate::scene::bar_hidden() {
            bar(c, f, t, np);
        }
    }
    let tools = np5::tools_of(&d.sizes);
    let tools = tools.as_deref().unwrap_or(&np5::Tool::DEFAULT);
    np5::render(c, t, f, np, v, tools);
    np5::render_words(c, t, f, np, v, PLACE);
    // A cover under the status bar (Big Art) gets the bar again on top.
    if np5::cover_under_bar(v) {
        bar(c, f, t, np);
    }
    if d.np[1] {
        np5::render_count(c, t, f, v, np.elapsed, (3, 12));
    }
    if d.np[3] {
        np5::render_line(c, t, f, v, "Atlas hands, atlas hands");
    }
    if d.np[6] {
        let songs = [
            ("Pictures", np.artist),
            ("Shine", np.artist),
            ("Butterfly Culture", np.artist),
        ];
        np5::render_next(c, t, f, v, d.np[3], &songs);
    }
}

/// The places Places shows, in order: nine tiles, then the list.
pub fn places_tiles() -> Vec<sheet5::Tile<'static>> {
    let tile = |name, sub, icon| sheet5::Tile {
        name,
        sub,
        icon: Some(icon),
    };
    vec![
        tile("Library", "412 albums", icons::books),
        tile("Up Next", "14 songs · 52 min", icons::queue),
        tile("Sound", "DSEE HX · VPT", icons::eq),
        tile("Bluetooth", "WH-1000XM5 · LDAC", icons::bt),
        tile("Wi-Fi", "Home network", icons::wifi),
        tile("Settings", "Look, playback", icons::settings),
        tile("Folders", "", icons::folder),
        tile("FM radio", "", icons::radio),
        tile("Soundscapes", "", icons::waves),
        tile("USB-DAC", "", icons::usb),
        tile("Audiobooks", "", icons::book),
        tile("Help", "", icons::help),
    ]
}

/// The editor and the layout tests ask for an explicit column. Its parts use the same
/// Big or Huge coordinates even when a theme starts with Crop on the player.
pub fn draw(f: &FontSet, d: &DataLook, tokens: &Tokens, shot: Shot) -> Canvas {
    draw_column(f, d, tokens, shot, live(), None)
}

/// [`draw`] with a theme's own controls as `live` says: a finger down, a moment of motion.
pub fn draw_live(
    f: &FontSet,
    d: &DataLook,
    tokens: &Tokens,
    shot: Shot,
    live: crate::scene::Live,
) -> Canvas {
    draw_column(f, d, tokens, shot, live, None)
}

/// A moment of the preview that moves (the editor): `ms` of the sample song on screen, its buttons
/// as `playing`, `shuffle`, `repeat` and `liked` say, and the control under a finger.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub ms: u32,
    pub playing: bool,
    pub shuffle: bool,
    pub repeat: bool,
    pub liked: bool,
    pub press: Option<crate::scene::Control>,
}

/// [`draw`] at a moment of the song: reels turn, frames step, the bar and times move on.
pub fn draw_moment(f: &FontSet, d: &DataLook, tokens: &Tokens, shot: Shot, m: Moment) -> Canvas {
    let live = crate::scene::Live {
        clock_ms: m.ms.into(),
        press: m.press,
        ..live()
    };
    draw_column(f, d, tokens, shot, live, Some(m))
}

/// What a theme's own list and sliders show in a picture of it.
pub fn live() -> crate::scene::Live {
    let rows = [
        ("Pictures", "3:58"),
        ("Atlas Hands", "4:12"),
        ("Shine", "3:31"),
        ("Butterfly Culture", "5:02"),
        ("Box of Stones", "2:47"),
        ("One Another", "4:40"),
        ("The Meantime", "3:09"),
        ("Don't Go Slow", "3:55"),
    ];
    crate::scene::Live {
        volume: 0.7,
        balance: 0.5,
        list: crate::scene::Rows {
            first: 1,
            shift: 0,
            playing: 2,
            rows: (rows.iter().enumerate())
                .map(|(i, (title, time))| (format!("{}. {title}", i + 2), time.to_string()))
                .collect(),
        },
        ..Default::default()
    }
}

/// A gallery visitor sees the cover the theme starts with on the player.
pub fn gallery(f: &FontSet, d: &DataLook, tokens: &Tokens, shot: Shot) -> Canvas {
    let crop = d.np[0];
    draw_column(f, d, tokens, Shot { crop, ..shot }, live(), None)
}

fn draw_column(
    f: &FontSet,
    d: &DataLook,
    tokens: &Tokens,
    shot: Shot,
    live: crate::scene::Live,
    moment: Option<Moment>,
) -> Canvas {
    crate::look::set_active_if_new(d);
    crate::scene::set_live(live);
    crate::chrome::set_bare_bar(!lib5::top_bar());
    let size = if shot.huge { Size::Huge } else { Size::Big };
    let t = theme(tokens, shot.night);
    let mut np = now(shot.sample);
    // The sample song is 4:32 long and starts 1:47 in, as the still picture has it.
    const LONG: u32 = 272;
    let at = moment.map_or(107, |m| (107 + m.ms / 1000) % LONG);
    let clock = |s: u32| format!("{}:{:02}", s / 60, s % 60);
    let (elapsed, remaining) = (clock(at), format!("-{}", clock(LONG - at)));
    if let Some(m) = moment {
        np.playing = m.playing;
        np.shuffle = m.shuffle;
        np.repeat = if m.repeat { 2 } else { 0 };
        np.liked = m.liked;
        np.progress = (107.0 + m.ms as f32 / 1000.0) % LONG as f32 / LONG as f32;
        np.viz_seed = m.ms as f32 / 400.0;
    }
    let np = NowPlaying {
        elapsed: &elapsed,
        remaining: &remaining,
        ..np
    };
    crate::scale::set_big_bar(shot.huge);
    let mut c = Canvas::new();
    match shot.screen {
        0 | 3 | 7 | 8 => crate::look::clear_np(&mut c, &t, 0, H as i32),
        _ => crate::look::clear_page(&mut c, &t, 0, H as i32),
    }
    // Now Playing, and what opens over it, may hide the bar.
    if !(matches!(shot.screen, 0 | 3 | 7 | 8) && crate::scene::bar_hidden()) {
        bar(&mut c, f, &t, &np);
    }
    // Night starts with the small cover, unless the theme has one already or asks for the big.
    let small = shot.night && np5::small_at_night(d);
    let cover = if shot.crop {
        np5::Cover::Crop
    } else {
        np5::Cover::Whole
    };
    let v = Shown {
        small,
        ..np5::shown(size, cover)
    };
    // A visualiser with a place of its own is shown on, so the picture has it.
    let mut np = np;
    if crate::scene::here(v).0.viz.is_some() {
        np.viz_size = np5::viz::ON;
        if moment.is_none() {
            np.viz_seed = 0.8;
        }
    }
    match shot.screen {
        0 | 3 | 7 | 8 => {
            now_playing(&mut c, &t, f, &np, v, d);
            crate::scale::set_big_bar(false);
            match shot.screen {
                3 => {
                    let sheet = crate::look::skin::words(&t, crate::look::skin::Part::Sheet);
                    sheet5::places(&mut c, &sheet, f, size, &places_tiles(), 0)
                }
                7 => {
                    let s = crate::shelf5::sample();
                    crate::shelf5::render(&mut c, &t, f, &Default::default(), size, &s);
                }
                8 if d.np[4] => crate::overlay::volume_minimal(&mut c, &t, 64),
                8 => crate::overlay::volume5(&mut c, &t, f, 64, None),
                _ => {}
            }
        }
        1 => songs(&mut c, &t, f, &np, shot, size),
        2 => {
            let mut lib = Library::sample();
            lib.prepare_order();
            let a = lib.albums_flat()[0];
            let data = AlbumData::new(a);
            let sub = if shot.sample == 0 {
                &a.artist
            } else {
                np.artist
            };
            let art = if shot.sample == 3 { np.art } else { &a.art };
            let p = data.page(size, np.album, sub, art);
            let first = &lib.songs[0];
            let now = playing(Some(first.object_id), &first.title, np.artist);
            crate::scale::set_big_bar(false);
            return page_canvas(f, &t, &np, &lib, &p, &now);
        }
        4 => {
            // The lock starts from a cleared screen and the status bar, as on the player.
            crate::look::clear_page(&mut c, &t, 0, H as i32);
            bar(&mut c, f, &t, &np);
            crate::scale::set_big_bar(false);
            let np = NowPlaying {
                date: "Saturday 6 December",
                ..np
            };
            let song = lock5::Song {
                now: &np,
                place: PLACE,
                album: 0,
                cover: None,
            };
            lock5::render(&mut c, &t, f, &Default::default(), size, &song);
        }
        6 => rows_page(&mut c, &t, f, &np, size, ("Settings", &settings_rows())),
        _ => rows_page(&mut c, &t, f, &np, size, ("Equalizer", &eq_rows())),
    }
    crate::scale::set_big_bar(false);
    debug_assert_eq!((c.buf.len(), W, H), (W * H, 480, 800));
    c
}

/// Where the sample song is in Up Next.
const PLACE: np5::Place = np5::Place {
    n: 3,
    count: 12,
    next: "Box of Stones",
    year: 1977,
    track: 3,
    khz: 44,
    kbps: 921,
};

/// The Songs list with the first song playing. A sample other than the first renames every third.
fn songs(c: &mut Canvas, t: &Theme, f: &FontSet, np: &NowPlaying, shot: Shot, size: Size) {
    use lib5::{Order, State, View};
    let mut lib = Library::sample();
    if shot.sample > 0 {
        for s in lib.songs.iter_mut().step_by(3) {
            (s.title, s.artist, s.art) = (np.title.into(), np.artist.into(), np.art.into());
        }
    }
    lib.prepare_order();
    let mut st = State::default();
    st.set_view(View::Songs);
    st.search = true;
    // Both words beside Music, for a theme with tabs.
    (st.folders_on, st.books_on) = (true, true);
    let src = lib5::Src {
        lib: &lib,
        thumbs: &Default::default(),
        liked: &Default::default(),
        playlists: &lib.playlists,
        grid: &Default::default(),
        joined: &[],
        picked: &[],
        heads: &[],
        books: &crate::lib5::NO_BOOKS,
        recent: &[],
    };
    let rows = Order::default().update(&src, &st).to_vec();
    let first = &lib.songs[rows[0].min(lib.songs.len() - 1)];
    let now = playing(Some(first.object_id), &first.title, np.artist);
    crate::scale::set_big_bar(false);
    lib5::render(c, t, f, &src, &rows, &st, size, &now);
    // A header with icons at its end has no room for the clock (the bar above it has).
    if lib5::top_bar() || lib5::has_clock(&st) {
        stat(c, t, f, np, size);
    }
}
