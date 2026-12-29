//! Every screen and sheet as `Ui::draw` makes it, against the hashes in `scenes.txt`.
//! `cinder-host --check5` calls `cinder-ui`'s drawing itself and never comes through `Ui`.
//!
//! The pictures are drawn in a process of their own: the glyph cache and the pages' states are one
//! per process. `CINDER_RECORD_SCENES=1 cargo test --release -p cinder-app5 every_scene` records
//! them again (also wanted after a version bump: About shows it).

use super::*;
use crate::{bt, sound, wifi};
use cinder_ui::i18n::Language;
use cinder_ui::model::{Library, PlaylistRow, TrackStat};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// Set in the drawing process: the chooser's tiles stand still.
pub(super) static STILL: AtomicBool = AtomicBool::new(false);

/// The song that plays.
const NOW: usize = 2;
/// The playlist of one's own.
const LIST: i64 = -5;

/// Set for a child: its worker does nothing in a run of every ignored test, beside other tests.
pub(super) const CHILD: &str = "CINDER_TEST_CHILD";

/// Run the ignored test `worker` in a process of its own, and answer what it printed.
pub(super) fn in_child(worker: &str) -> String {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", worker, "--ignored", "--nocapture"])
        .env_remove("CINDER_FONT_DIR")
        .env(CHILD, "1")
        .output()
        .expect("the test binary runs");
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}\n{err}");
    // A name that matches nothing passes too.
    assert!(said.contains("1 passed"), "{worker} did not run\n{said}");
    said
}

/// Every variant, listed. The match makes a new one fail to compile until it is listed.
macro_rules! every {
    ($t:ty; $($p:pat => [$($v:expr),* $(,)?]),+ $(,)?) => {{
        let _listed = |x: &$t| match x {
            $($p => (),)+
        };
        let all: Vec<$t> = vec![$($($v,)*)+];
        all
    }};
}

/// The sample library with files, playlists, likes, words, history and a song playing. Dates are
/// five days before now, so what a page says of them is the same on any day. (Today's date is in
/// none of the pictures: Cinder's own theme shows it nowhere.)
pub(super) fn snapshot() -> Snapshot {
    let then = crate::backend::now_unix() - 5 * 86_400;
    let mut lib = Library::sample();
    for r in &mut lib.songs {
        r.added = then;
    }
    for a in lib.album_groups.iter_mut().flat_map(|g| &mut g.albums) {
        a.added = then;
    }
    lib.genres = (1..=30)
        .map(|id| cinder_ui::model::GenreRow {
            id,
            name: format!("Genre {id}"),
            tracks: 31 - id as u32,
        })
        .collect();
    lib.prepare_order();
    let ids: Vec<i64> = lib.songs.iter().map(|r| r.object_id).collect();
    let path = |id: &i64| (*id, format!("/m/{id}.flac"));
    let mut files = crate::backend::Files {
        path: ids.iter().map(path).collect(),
        id: ids.iter().map(path).map(|(i, p)| (p, i)).collect(),
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    for (c, p) in lib.books[1].chapters.iter().zip(&lib.books[1].paths) {
        files.path.insert(c.object_id, p.clone());
        files.id.insert(p.clone(), c.object_id);
    }
    let list = |id, name: &str, user, smart| PlaylistRow {
        id,
        name: name.into(),
        art: name.into(),
        user,
        smart,
        rules: if smart {
            "Added in the last 30 days".into()
        } else {
            String::new()
        },
        tracks: 14,
        track_list: lib.songs.iter().cycle().take(14).cloned().collect(),
        glued: (0..14).map(|i| i == 1).collect(),
        ..Default::default()
    };
    let playlists = vec![
        list(LIST, "Long run", true, false),
        list(-6, "New this month", false, true),
        PlaylistRow {
            id: lib5::NEW_LIST,
            ..Default::default()
        },
    ];
    let stat = TrackStat {
        rating: 4,
        plays: 7,
        last_played: then,
    };
    let line = |i: u32| cinder_ui::lyrics::Line {
        at_ms: Some(i * 4_000),
        text: format!("Line {i} of the words, long enough to wrap on the screen"),
    };
    let now = lib.songs[NOW].clone();
    let mut looks = crate::looks::Looks::builtin();
    looks.refused.push(cinder_ui::look::Refused {
        id: "rust".into(),
        name: "Rust".into(),
        problems: vec!["Line 3: not a colour".into()],
    });
    Snapshot {
        title: now.title.clone(),
        artist: now.artist.clone(),
        art: now.art.clone(),
        uri: format!("/m/{}.flac", now.object_id),
        now_id: Some(now.object_id),
        progress: 0.4,
        playing: true,
        elapsed: "1:47".into(),
        remaining: "-2:45".into(),
        total_ms: 272_000,
        pos_ms: 107_000,
        badge: "FLAC HR".into(),
        clock: "14:32".into(),
        battery: 77,
        liked: Arc::new(ids.iter().copied().step_by(3).collect()),
        rated: Arc::new(ids.iter().map(|id| (*id, stat)).collect()),
        lyrics: Some(Arc::new(cinder_ui::lyrics::Lyrics {
            lines: (0..40).map(line).collect(),
        })),
        playlists: Arc::new(playlists),
        looks: Arc::new(looks),
        library: Arc::new(lib),
        files: Arc::new(files),
        lib: LoadState::Ready,
        ..Snapshot::default()
    }
}

/// Every page's state as at a first start, with Wi-Fi installed and the guard the tests that use
/// them take. The caller has let go of the last one.
pub(super) fn reset(books: &std::path::Path) -> MutexGuard<'static, ()> {
    let turn = crate::settings::fresh();
    // A list scrolled to its end leaves the return bar away, and a built-in theme read then is
    // refused (`look::builtins` panics), which `Snapshot::default` does.
    cinder_ui::hide5::set_bar(0);
    crate::books::reset(&books.to_string_lossy());
    crate::fm::reset();
    crate::glue::reset();
    crate::preview::reset();
    crate::radio::reset();
    crate::receiver::reset();
    crate::servers::reset();
    crate::usbdac::reset();
    wifi::cinder_set_wifi_installed(1);
    bt::cinder_set_bt_on(1);
    turn
}

/// A player with the song playing and a list in Up Next.
pub(super) fn player(size: Size, s: &Snapshot) -> Ui {
    let mut u = super::tests::test_ui();
    u.size = size;
    let ids: Vec<i64> = s.library.songs.iter().map(|r| r.object_id).collect();
    u.q().play_from(None, &ids, NOW, &s.files);
    u.queue.lock().unwrap().take_kept();
    u
}

fn wifi_status(text: &std::ffi::CStr) {
    unsafe { wifi::cinder_set_wifi_status(text.as_ptr(), c"".as_ptr()) }
}

fn wifi_connected() {
    wifi_status(c"state=connected\nssid=6162\nip=192.168.1.20\n");
    unsafe { wifi::cinder_set_wifi_scan(c"-50\twpa2\t6162\n-60\twpa2\t6364\n".as_ptr()) };
}

/// Enough paired and found devices to scroll.
pub(super) fn bt_devices() {
    for i in 0..14 {
        let name = std::ffi::CString::new(format!("Speaker {i}")).unwrap();
        unsafe {
            bt::cinder_bt_paired_add(name.as_ptr(), c"Speaker".as_ptr(), (i == 0) as i32);
            bt::cinder_bt_found_add(name.as_ptr(), c"Headphones".as_ptr());
        }
    }
}

/// Six moods to pick from: an analysis of `n` of the library's songs, as Flint writes one.
pub(super) fn moods(dir: &std::path::Path, s: &Snapshot) -> cinder_core::moods::transfer::Library {
    fn adler32(body: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in body {
            a = (a + u32::from(byte)) % 65521;
            b = (b + a) % 65521;
        }
        (b << 16) | a
    }
    let ids: Vec<i64> = s.library.songs.iter().map(|r| r.object_id).collect();
    let (mut body, mut lines) = (Vec::new(), String::new());
    for (i, id) in ids.iter().enumerate() {
        let key = (i as u128 + 1).to_be_bytes();
        body.extend(key);
        body.extend((i as i16).to_le_bytes());
        body.extend([0; 10]);
        body.push(127);
        body.extend([0; 127]);
        lines += &format!("{:032x}\t0\t10\t{id}\n", i + 1);
    }
    let mut raw = b"CMOOD001VE12P001".to_vec();
    raw.extend((ids.len() as u32).to_le_bytes());
    raw.extend(adler32(&body).to_le_bytes());
    raw.extend(body);
    let map = format!(
        "CMAP001\t{}\t-\t{}\n{lines}",
        adler32(&raw),
        adler32(lines.as_bytes())
    );
    let home = dir.join("cinder_moods");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("current"), b"a").unwrap();
    std::fs::write(home.join("a.mood"), raw).unwrap();
    std::fs::write(home.join("a.map"), map).unwrap();
    cinder_core::moods::transfer::Library::load(dir, dir, |_, name, _| name.parse().ok())
        .expect("the analysis loads")
}

fn fnv(buf: &[u32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &px in buf {
        h ^= px as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

struct Shots {
    size: Size,
    dir: PathBuf,
    base: Arc<Snapshot>,
    /// Name, hash and picture, in drawing order.
    taken: Vec<(String, u64, Vec<u32>)>,
    /// Words past the panel's side or over other words, where the canvas keeps track of them.
    faults: Vec<String>,
}

impl Shots {
    /// From a first start: `set` puts the screen up (and may draw and touch it), then it is drawn.
    fn take(&mut self, name: &str, set: impl FnOnce(&mut Ui, &mut Arc<Snapshot>)) {
        let _turn = reset(&self.dir);
        let mut s = self.base.clone();
        let mut u = player(self.size, &s);
        set(&mut u, &mut s);
        u.draw(&s);
        assert!(
            u.motion.ring.is_none(),
            "{name}: the busy ring turns with time"
        );
        let name = format!("{:?}-{name}", self.size).to_lowercase();
        assert!(!name.contains(' '), "{name}");
        assert!(
            self.taken.iter().all(|t| t.0 != name),
            "two scenes are called {name}"
        );
        if u.canvas.oob_x() > 0 {
            let px = u.canvas.oob_x();
            self.faults.push(format!("{name}: {px} px past the side"));
        }
        for (a, b, px) in u.canvas.text_collisions() {
            self.faults
                .push(format!("{name}: {a:?} runs into {b:?} ({px} px)"));
        }
        let hash = fnv(&u.canvas.buf);
        self.taken.push((name, hash, u.canvas.buf.clone()));
    }

    /// A list page as it opens, part-way down and at its end.
    fn scrolled(&mut self, name: &str, set: impl Fn(&mut Ui, &mut Arc<Snapshot>)) {
        self.take(name, &set);
        for (at, dy) in [("part", 170), ("end", 100_000)] {
            self.take(&format!("{name}-{at}"), |u, s| {
                set(u, s);
                u.draw(s);
                u.drag(dy);
            });
        }
    }
}

fn kinds(s: &Snapshot) -> Vec<Kind> {
    let r = &s.library.songs[NOW];
    let a = s.library.albums_flat()[0];
    let (id, album) = (a.album_id, a.art.clone());
    let artist = r.group_artist().to_string();
    every!(Kind;
        Kind::Album(..) => [Kind::Album(id, album.clone())],
        Kind::Artist(_) => [Kind::Artist(artist.clone())],
        Kind::Info(_) => [Kind::Info(r.object_id)],
        Kind::Playlist(_) => [Kind::Playlist(LIST), Kind::Playlist(-6)],
        Kind::AlbumInfo(..) => [Kind::AlbumInfo(id, album.clone())],
        Kind::ArtistInfo(_) => [Kind::ArtistInfo(artist.clone())],
        Kind::PlaylistInfo(_) => [Kind::PlaylistInfo(LIST)],
        Kind::Book(_) => [Kind::Book(1)],
        Kind::PlayFor => [Kind::PlayFor],
        Kind::Moods => [Kind::Moods],
        Kind::Mix(_) => [
            Kind::Mix(crate::moods::Mix::Ranked(cinder_core::moods::Mood::Calm)),
            Kind::Mix(crate::moods::Mix::Similar(r.object_id)),
        ],
    )
}

/// A page's state: what the backend would have read for it, and for Play for… a fixed list.
fn page(u: &mut Ui, s: &mut Arc<Snapshot>, kind: &Kind, dir: &std::path::Path) {
    let now = s.now_id.unwrap();
    let w = Arc::make_mut(s);
    match kind {
        Kind::Info(id) => {
            w.info = Some(Arc::new((
                *id,
                vec![("Size", "31.4 MB".into()), ("Bit rate", "914 kbps".into())],
            )))
        }
        Kind::AlbumInfo(..) | Kind::Playlist(_) | Kind::PlaylistInfo(_) => {
            let extra = pages::Extra {
                gain: Some(-7.5),
                updated: crate::backend::now_unix() - 5 * 86_400,
            };
            w.extra = Some(Arc::new((kind.clone(), extra)));
        }
        Kind::Moods | Kind::PlayFor | Kind::Mix(crate::moods::Mix::Ranked(_)) => {
            w.moods = Arc::new(moods(dir, w));
        }
        Kind::Mix(crate::moods::Mix::Similar(id)) => {
            let like = w.library.songs.iter().map(|r| r.object_id);
            w.related = Arc::new(vec![(*id, like.filter(|i| *i != now).take(10).collect())]);
        }
        _ => {}
    }
    if *kind == Kind::PlayFor {
        u.draw(s);
        u.open_play_for(None);
        // The list is dealt by the clock.
        let ids: Vec<i64> = s
            .library
            .songs
            .iter()
            .take(8)
            .map(|r| r.object_id)
            .collect();
        u.play_for.mix = Ok(crate::play_for::Mix { ids, secs: 1_800 });
    } else {
        u.screen = Screen::Page(kind.clone());
    }
}

/// What a screen other than a page, the Library, or one with pages of its own needs.
fn screen(u: &mut Ui, to: &Screen) {
    match to {
        Screen::Search => u.open_search(),
        Screen::Name(what) => u.name(what.clone(), "Morning"),
        Screen::Rules => u.rules.n = 3,
        _ => {}
    }
    u.screen = to.clone();
}

fn screens(t: &mut Shots) {
    let s = t.base.clone();
    let name = |v: &str| v.replace([' ', '"'], "").replace(['(', ',', '['], "-");
    let short = |v: String| name(&v).replace([')', ']'], "");

    let plain = every!(Screen;
        Screen::NowPlaying => [Screen::NowPlaying],
        // Each view, below.
        Screen::Library => [],
        Screen::UpNext => [Screen::UpNext],
        // Each kind, below.
        Screen::Page(_) => [],
        Screen::Search => [Screen::Search],
        // Each naming, group and page, below.
        Screen::Name(_) => [],
        Screen::EditList(_) => [Screen::EditList(LIST)],
        Screen::Settings(_) => [],
        Screen::Rules => [Screen::Rules],
        Screen::Bt(_) => [],
        Screen::Wifi(_) => [],
        Screen::Sound(_) => [],
        Screen::Lyrics => [Screen::Lyrics],
        Screen::Usb => [Screen::Usb],
        Screen::Fm => [Screen::Fm],
        Screen::UsbDac => [Screen::UsbDac],
        Screen::Books => [Screen::Books],
    );
    for to in plain {
        let n = short(format!("{to:?}"));
        match to {
            Screen::UpNext
            | Screen::EditList(_)
            | Screen::Rules
            | Screen::Lyrics
            | Screen::Fm
            | Screen::UsbDac
            | Screen::Books => t.scrolled(&n, |u, _| screen(u, &to)),
            _ => t.take(&n, |u, _| screen(u, &to)),
        }
    }
    t.scrolled("fm-stations", |u, _| {
        let khz: Vec<i32> = (0..18).map(|i| 88_000 + i * 900).collect();
        unsafe { crate::fm::cinder_fm_report_stations(khz.as_ptr(), khz.len() as i32) };
        u.screen = Screen::Fm;
    });
    for (n, words) in [("search-words", "a"), ("search-nothing", "zzqx")] {
        t.scrolled(n, |u, s| {
            screen(u, &Screen::Search);
            u.typing.typed.text = words.into();
            u.typing.typed.keys = false;
            u.draw(s);
        });
    }

    let views = every!(View;
        View::Songs => [View::Songs],
        View::Albums => [View::Albums],
        View::Artists => [View::Artists],
        View::Playlists => [View::Playlists],
        View::Folders => [View::Folders],
        // Not listed unless chosen: the arranged scenes show these.
        View::Books => [],
        View::Genres => [],
        View::Recent => [],
    );
    for v in views {
        t.scrolled(&format!("library-{v:?}"), |u, s| {
            // Enough of everything to scroll: the sample's, eight times over.
            let w = Arc::make_mut(s);
            let lib = Arc::make_mut(&mut w.library);
            lib.songs = (0..8).flat_map(|_| lib.songs.clone()).collect();
            lib.album_groups = (0..8).flat_map(|_| lib.album_groups.clone()).collect();
            lib.artists = (0..8).flat_map(|_| lib.artists.clone()).collect();
            lib.prepare_order();
            w.playlists = Arc::new((0..8).flat_map(|_| w.playlists.to_vec()).collect());
            u.set_view(v);
            u.screen = Screen::Library;
        });
    }

    for kind in kinds(&s) {
        let dir = t.dir.clone();
        t.scrolled(&format!("page-{}", short(format!("{kind:?}"))), |u, s| {
            page(u, s, &kind, &dir)
        });
    }

    let namings = every!(Naming;
        Naming::New(_) => [Naming::New(vec![])],
        Naming::Rename(_) => [Naming::Rename(LIST)],
        Naming::Smart => [Naming::Smart],
        Naming::Sound(_) => [Naming::Sound(true), Naming::Sound(false)],
        Naming::WifiName => [Naming::WifiName],
        Naming::WifiPassword(_) => [Naming::WifiPassword(b"Home".to_vec())],
        Naming::RadioQuery => [Naming::RadioQuery],
        Naming::RadioAddress => [Naming::RadioAddress],
        Naming::ServerQuery => [Naming::ServerQuery],
    );
    for what in namings {
        let n = format!("name-{}", short(format!("{what:?}")));
        t.take(&n, |u, _| screen(u, &Screen::Name(what.clone())));
    }

    let groups = every!(Group;
        Group::All => [Group::All], Group::Look => [Group::Look],
        Group::Playback => [Group::Playback], Group::Library => [Group::Library],
        Group::Moods => [Group::Moods], Group::Controls => [Group::Controls],
        Group::Power => [Group::Power], Group::Clock => [Group::Clock],
        Group::System => [Group::System], Group::About => [Group::About],
        Group::Licences => [Group::Licences],
        Group::Device => [Group::Device], Group::Storage => [Group::Storage],
        Group::Language => [Group::Language], Group::Quick => [Group::Quick],
        Group::Power2 => [Group::Power2], Group::Themes => [Group::Themes],
        Group::ThemesNight => [Group::ThemesNight], Group::Accent => [Group::Accent],
        Group::Colours => [Group::Colours], Group::Adjust => [Group::Adjust],
        Group::AdjustNight => [Group::AdjustNight], Group::Database => [Group::Database],
        Group::Viz => [Group::Viz], Group::Updates => [Group::Updates],
        Group::Welcome => [Group::Welcome], Group::Help => [Group::Help],
        Group::LibLayout => [Group::LibLayout], Group::LibLists => [Group::LibLists],
    );
    for g in groups {
        t.scrolled(&format!("settings-{g:?}"), |u, _| {
            // The Clock page shows the time now unless one is picked.
            crate::settings::remember("clock_draft", "870");
            u.screen = Screen::Settings(g);
        });
    }

    let bts = every!(bt::Page;
        bt::Page::Main => [bt::Page::Main],
        bt::Page::Pair => [bt::Page::Pair],
        bt::Page::Quality => [bt::Page::Quality],
        bt::Page::Forget => [bt::Page::Forget],
        bt::Page::Receiver => [bt::Page::Receiver],
    );
    for p in bts {
        t.scrolled(&format!("bt-{p:?}"), |u, _| {
            bt_devices();
            u.screen = Screen::Bt(p);
        });
    }
    t.take("bt-off", |u, _| {
        bt::cinder_set_bt_on(0);
        u.screen = Screen::Bt(bt::Page::Main);
    });

    let wifis = every!(wifi::Page;
        wifi::Page::Main => [wifi::Page::Main],
        wifi::Page::Networks => [wifi::Page::Networks],
        wifi::Page::Options => [wifi::Page::Options],
        wifi::Page::AirPlay => [wifi::Page::AirPlay],
        wifi::Page::Phone => [wifi::Page::Phone],
        wifi::Page::Radio => [wifi::Page::Radio],
        wifi::Page::Stations => [wifi::Page::Stations],
        wifi::Page::Speakers => [wifi::Page::Speakers],
        wifi::Page::Servers => [wifi::Page::Servers],
        wifi::Page::Folder(_) => [wifi::Page::Folder(1)],
    );
    for p in wifis {
        let n = format!("wifi-{}", short(format!("{p:?}")));
        t.take(&format!("{n}-off"), |u, _| {
            wifi_status(c"state=off\n");
            u.screen = Screen::Wifi(p);
        });
        t.scrolled(&n, |u, _| {
            wifi_connected();
            if let wifi::Page::Folder(_) = p {
                crate::servers::fake_folder(30);
            }
            u.screen = Screen::Wifi(p);
        });
    }

    let sounds = every!(sound::Page;
        sound::Page::Main => [sound::Page::Main],
        sound::Page::Eqs => [sound::Page::Eqs],
        sound::Page::Eq => [sound::Page::Eq],
        sound::Page::Tone => [sound::Page::Tone],
        sound::Page::More => [sound::Page::More],
        sound::Page::Dac => [sound::Page::Dac],
        sound::Page::Curve => [sound::Page::Curve],
        sound::Page::Nc => [sound::Page::Nc],
        sound::Page::Scapes => [sound::Page::Scapes],
        sound::Page::Presets => [sound::Page::Presets],
    );
    for p in sounds {
        t.scrolled(&format!("sound-{p:?}"), |u, _| u.screen = Screen::Sound(p));
    }

    t.take("lock", |u, _| u.set_hold(true));
}

fn sheets(t: &mut Shots) {
    let now = t.base.now_id.unwrap();
    let all = every!(Sheet;
        Sheet::Actions => [Sheet::Actions],
        Sheet::Places => [Sheet::Places],
        Sheet::Views => [Sheet::Views],
        Sheet::Menu => [Sheet::Menu],
        Sheet::Sort => [Sheet::Sort],
        Sheet::Filter => [Sheet::Filter],
        Sheet::Genre => [Sheet::Genre],
        Sheet::Pick => [Sheet::Pick],
        Sheet::Size => [Sheet::Size],
        Sheet::Quick => [Sheet::Quick],
        Sheet::Power => [Sheet::Power],
        Sheet::BtPrompt => [Sheet::BtPrompt],
        Sheet::Shelf => [Sheet::Shelf],
        Sheet::Refused(_) => [Sheet::Refused(0)],
        Sheet::Family(_) => [Sheet::Family(0)],
        Sheet::Layout => [Sheet::Layout],
        Sheet::Item => [Sheet::Item],
        Sheet::ShuffleBy => [Sheet::ShuffleBy],
        Sheet::Moods => [Sheet::Moods],
        Sheet::PlayForMood => [Sheet::PlayForMood],
        Sheet::Glue => [Sheet::Glue],
        Sheet::Cover(_) => [Sheet::Cover(LIST)],
        Sheet::Viz => [Sheet::Viz],
        Sheet::Tool(_) => [Sheet::Tool(0)],
        Sheet::UsbAsk => [Sheet::UsbAsk],
        Sheet::Preview => [Sheet::Preview],
    );
    for sheet in all {
        let n = format!("sheet-{sheet:?}")
            .replace('(', "-")
            .replace(')', "");
        // Over the screen it is opened from.
        let set = |u: &mut Ui, s: &mut Arc<Snapshot>| {
            match sheet {
                Sheet::Views
                | Sheet::Menu
                | Sheet::Sort
                | Sheet::Filter
                | Sheet::Genre
                | Sheet::ShuffleBy => u.screen = Screen::Library,
                Sheet::Moods | Sheet::Layout | Sheet::Item => {
                    u.set_view(View::Albums);
                    u.screen = Screen::Library;
                }
                Sheet::PlayForMood => u.open_play_for(None),
                Sheet::Family(_) => {
                    // Cinder's tile has the bundle's Small and Medium.
                    let looks = Arc::make_mut(&mut Arc::make_mut(s).looks);
                    looks.themes.extend(cinder_ui::look::bundle::themes());
                    u.screen = Screen::Settings(crate::prefs::Group::Themes);
                }
                Sheet::Cover(id) => u.screen = Screen::Page(Kind::Playlist(id)),
                Sheet::Glue => {
                    u.screen = Screen::Page(pages::album_of(&s.library.songs[0]));
                }
                _ => {}
            }
            u.draw(s);
            match sheet {
                Sheet::Actions => u.open_actions(now),
                Sheet::Glue => {
                    u.open_actions(u.page.songs[0]);
                    u.sheet = Some(sheet);
                }
                Sheet::Item => {
                    let y = (0..800).find(|&y| u.collection_at(120, y).is_some());
                    assert!(u.hold_item(120, y.expect("an album row")));
                }
                Sheet::Pick => (u.typing.adding, u.sheet) = (vec![now], Some(sheet)),
                Sheet::BtPrompt => {
                    unsafe { bt::cinder_bt_prompt_set(1, c"Buds".as_ptr(), 42) };
                    u.sheet = Some(sheet);
                }
                Sheet::Cover(id) => u.open_cover(id),
                Sheet::Shelf => {
                    let a = s.library.albums_flat()[0];
                    let ids: Vec<i64> = a.track_list.iter().map(|t| t.object_id).collect();
                    let place = crate::shelf::Place::Album(a.album_id, a.art.clone());
                    // A list set aside with its place, and two pins.
                    u.q().play_from(Some(place.clone()), &ids, 1, &s.files);
                    u.q().play_from(None, &[now], 0, &s.files);
                    for p in [place, crate::shelf::Place::UpNext] {
                        assert!(crate::shelf::pin(&p, &u.snap).is_some());
                    }
                    u.sheet = Some(sheet);
                }
                _ => u.sheet = Some(sheet),
            }
        };
        t.take(&n, set);
        if matches!(
            sheet,
            Sheet::Places | Sheet::Genre | Sheet::Pick | Sheet::Viz
        ) {
            t.take(&format!("{n}-end"), |u, s| {
                set(u, s);
                u.draw(s);
                u.drag(100_000);
            });
        }
    }
    t.take("sheet-cover-pictures", |u, s| {
        u.screen = Screen::Page(Kind::Playlist(LIST));
        u.draw(s);
        u.open_cover(LIST);
        u.cover_pictures = Some(vec!["Queen.jpg".into(), "Rain.png".into()]);
    });
    t.take("sheet-actions-up-next", |u, s| {
        u.screen = Screen::UpNext;
        u.draw(s);
        let next = u.q().next()[0];
        u.open_actions(next);
    });
}

/// The states a touch leaves behind, and what is drawn over a screen.
fn states(t: &mut Shots) {
    // The first row that answers the second tap's question, by the page's own words for it.
    fn asking(u: &mut Ui, rows: impl Fn(Option<usize>) -> Vec<cinder_ui::set5::Row>) {
        let plain = rows(None);
        let i = (0..plain.len()).find(|&i| rows(Some(i)) != plain);
        (u.asking, u.sure) = (Some(i.expect("a row that asks")), Some(Instant::now()));
    }
    t.take("ask-bt-forget", |u, _| {
        bt_devices();
        u.screen = Screen::Bt(bt::Page::Forget);
        // Its question belongs to a device, as the tap notes it.
        asking(u, |a| {
            a.into_iter().for_each(bt::ask_forget);
            bt::rows(bt::Page::Forget, a).0
        });
    });
    for full in [true, false] {
        t.take(&format!("settings-unsaved-{full}"), |u, _| {
            crate::settings::pretend_unsaved(full);
            u.screen = Screen::Settings(crate::prefs::Group::All);
        });
    }
    t.take("ask-wifi-forget", |u, _| {
        wifi_connected();
        u.screen = Screen::Wifi(wifi::Page::Networks);
        asking(u, |a| wifi::rows(wifi::Page::Networks, a).0);
    });
    t.take("ask-sound-delete", |u, _| {
        // The sound that plays, saved: only then does the page offer Delete.
        let _ = crate::presets::name_it(true, "Night");
        u.screen = Screen::Sound(sound::Page::Presets);
        let rows = sound::rows(sound::Page::Presets).0;
        let delete = cinder_ui::i18n::text("Delete");
        let i = rows.iter().position(|r| r.label == delete);
        (u.asking, u.sure) = (Some(i.expect("Delete")), Some(Instant::now()));
    });
    t.take("ask-up-next-clear", |u, _| {
        u.screen = Screen::UpNext;
        u.sure = Some(Instant::now());
    });
    t.take("ask-song-delete", |u, s| {
        let id = s.now_id.unwrap();
        u.screen = Screen::Page(Kind::Info(id));
        u.draw(s);
        u.del = Some(Instant::now());
        u.drag(100_000);
    });
    t.take("toast", |u, _| {
        u.screen = Screen::Library;
        u.say("Bookmarked");
    });
    t.take("toast-undo", |u, _| {
        u.say("Playing next — 3 songs");
        u.toast.undo = true;
    });
    t.take("queued-card", |u, s| {
        u.screen = Screen::Library;
        u.draw(s);
        u.queued(&[s.now_id.unwrap()], true, None);
    });
    t.take("volume", |u, _| u.vol_at = Some(Instant::now()));
    for (name, shown) in [("password-hidden", false), ("password-shown", true)] {
        t.take(name, |u, _| {
            u.name(Naming::WifiPassword(b"Home".to_vec()), "");
            u.typing.typed.text = "correct horse".into();
            if shown {
                u.typing.typed.secret = cinder_ui::type5::Secret::Shown;
            }
        });
    }
    t.take("speaker-playing", |u, _| {
        wifi_connected();
        crate::speakers::playing_for_test(Some(34));
        u.screen = Screen::Wifi(wifi::Page::Speakers);
    });
    crate::speakers::playing_for_test(None);
    t.take("alarm-sound", |u, _| {
        crate::settings::remember("clock_draft", "870");
        crate::settings::remember(crate::alarm::PLAY_KEY, "2");
        u.screen = Screen::Settings(Group::Clock);
        u.page_scroll = 100_000;
    });
    t.take("theme-trial", |u, s| {
        u.draw(s);
        u.try_theme(1, false);
        u.trial.at = Some(Instant::now());
    });
    t.take("top-bar", |u, _| {
        let _ = crate::settings::set("v5_top_bar", "1");
        u.screen = Screen::Library;
    });
    t.take("night", |u, _| u.theme = Theme::night());
    t.take("np-visualiser", |_, _| {
        let _ = crate::viz::set_on(true);
    });
    t.take("np-preview", |u, s| {
        u.draw(s);
        crate::preview::begin(4_000, &u.q(), s);
    });
    t.take("np-cover", |u, s| {
        u.draw(s);
        let edge = np5::cover_edge(u.np());
        let want = Want {
            slot: Slot::Now,
            song: s.now_id.unwrap(),
            edge,
        };
        let img = cinder_ui::art::gradient_image(&u.theme, edge, edge, "cover", 1.0);
        Arc::make_mut(s).covers[0] = Some((want, Arc::new(img)));
    });
    t.take("np-idle", |_, s| *s = Arc::default());

    use cinder_ui::live::{AIRPLAY, FM, RADIO, RECEIVER, USB_DAC};
    let lives: [(&str, u8); 5] = [
        ("fm", FM),
        ("radio", RADIO),
        ("usbdac", USB_DAC),
        ("receiver", RECEIVER),
        // Last: what a sender says has no reset.
        ("airplay", AIRPLAY),
    ];
    for (n, kind) in lives {
        t.take(&format!("live-{n}"), |u, _| {
            match kind {
                RADIO => unsafe {
                    crate::radio::cinder_set_radio_status(
                        c"state=playing\nstation=0\ntitle=A song on the air\n".as_ptr(),
                    )
                },
                USB_DAC => {
                    crate::usbdac::cinder_set_usb_dac(1);
                    crate::usbdac::cinder_set_usb_dac_format(96_000, 24, 2);
                }
                RECEIVER => {
                    crate::receiver::choose(crate::receiver::Do::Switch, 0, 0);
                }
                AIRPLAY => unsafe {
                    crate::airplay::cinder_set_airplay_meta(
                        c"Sender song".as_ptr(),
                        c"The artist".as_ptr(),
                        c"Album".as_ptr(),
                    );
                    crate::airplay::cinder_set_airplay_progress(30_000, 120_000);
                },
                _ => {}
            }
            u.set_live((kind, true));
        });
    }
}

/// Every screen, sheet and state at both sizes.
fn every_scene() -> Shots {
    STILL.store(true, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("app5-scenes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut t = Shots {
        size: Size::Big,
        dir,
        base: Arc::new(snapshot()),
        taken: Vec::new(),
        faults: Vec::new(),
    };
    for size in [Size::Big, Size::Huge] {
        t.size = size;
        screens(&mut t);
        sheets(&mut t);
        states(&mut t);
    }
    let _ = std::fs::remove_dir_all(&t.dir);
    t
}

#[test]
#[ignore = "every_scene_matches_its_recorded_picture runs it in a process of its own"]
fn scene_worker() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let taken = every_scene().taken;
    let tmp = std::env::temp_dir();

    let got: String = taken
        .iter()
        .map(|t| format!("{} {:016x}\n", t.0, t.1))
        .collect();
    println!("{} scenes", taken.len());
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/ui/scenes.txt");
    if std::env::var_os("CINDER_RECORD_SCENES").is_some() {
        std::fs::write(file, got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(file).unwrap_or_default();
    let want: std::collections::HashMap<&str, &str> =
        want.lines().filter_map(|l| l.split_once(' ')).collect();
    let mut wrong = Vec::new();
    for (name, hash, buf) in &taken {
        if want.get(name.as_str()) == Some(&format!("{hash:016x}").as_str()) {
            continue;
        }
        let out = tmp.join(format!("cinder-scene-{name}.ppm"));
        let (w, h) = (cinder_ui::canvas::W, cinder_ui::canvas::H);
        let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
        ppm.extend(
            buf.iter()
                .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]),
        );
        std::fs::write(&out, ppm).unwrap();
        wrong.push(format!("{name}: {}", out.display()));
    }
    let gone = want.keys().filter(|n| taken.iter().all(|t| t.0 != **n));
    wrong.extend(gone.map(|n| format!("{n}: recorded, not drawn")));
    assert!(
        wrong.is_empty(),
        "{} scenes differ from src/ui/scenes.txt:\n{}\nIf meant, look at them and record with \
         CINDER_RECORD_SCENES=1.",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn every_scene_matches_its_recorded_picture() {
    in_child("ui::scene_tests::scene_worker");
}

#[test]
#[ignore = "no_words_overlap_in_any_language runs it in a process of its own"]
fn words_worker() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    cinder_ui::canvas::audit_new_canvases(true);
    let mut faults = Vec::new();
    for l in Language::ALL {
        let _language = cinder_ui::i18n::enter(l);
        let found = every_scene().faults;
        faults.extend(found.iter().map(|f| format!("{} {f}", l.token())));
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// The previews `cinder-host --audit5` looks at are in English only.
#[test]
fn no_words_overlap_in_any_language() {
    in_child("ui::scene_tests::words_worker");
}
