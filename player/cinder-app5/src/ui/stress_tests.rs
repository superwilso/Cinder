//! The whole `Ui` used at random, repeatable from its seed.
//! `STRESS_SEED=1 STRESS_SEEDS=20 STRESS_STEPS=5000 CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true
//! cargo test --release -p cinder-app5 stress -- --ignored --nocapture`
use super::scene_tests::{moods, player, reset, snapshot};
use super::*;
use crate::backend::{Built, Direct, Files};
use crate::{
    bt, fm,
    moods::Mix,
    prefs::{self, Group as G},
    settings,
    sound::Page as S,
    usbdac,
    wifi::{self, Page as W},
};
use cinder_ui::model::{AlbumRow, ArtistGroup, ArtistRow, FolderRow, Library, PlaylistRow};
use cinder_ui::{
    keyboard::Key as Kbd,
    lyrics,
    shuffle::Rng,
    type5::{self, TypeHit},
};
use std::ffi::CString;

fn env(k: &str, d: u64) -> u64 {
    std::env::var(k)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(d)
}

/// `n` songs numbered from `off`, in albums of 9 and artists of 2 albums.
fn library(n: usize, off: i64, zh: bool) -> (Library, Files) {
    let (base, mut lib) = (Library::sample(), Library::default());
    let word = |w: &str, z: &str, i: usize| format!("{} {i}", if zh { z } else { w });
    for i in 0..n {
        let mut r = base.songs[i % base.songs.len()].clone();
        (r.object_id, r.album_id, r.title) = (
            off + i as i64,
            off + (i / 9) as i64,
            word("Song", "一首名字很长很长的中文歌曲", i),
        );
        (r.artist, r.art) = (word("Artist", "歌手", i / 18), word("Album", "专辑", i / 9));
        lib.songs.push(r);
    }
    for songs in lib.songs.chunks(9) {
        let (art, artist) = (songs[0].art.clone(), songs[0].artist.clone());
        let album = AlbumRow {
            name: art.clone(),
            artist: artist.clone(),
            art,
            album_id: songs[0].album_id,
            tracks: songs.len() as u32,
            track_list: songs.to_vec(),
            ..Default::default()
        };
        match lib.album_groups.last_mut().filter(|g| g.artist == artist) {
            Some(g) => g.albums.push(album),
            None => lib.album_groups.push(ArtistGroup {
                artist,
                albums: vec![album],
            }),
        }
    }
    lib.artists = lib
        .album_groups
        .iter()
        .map(|g| ArtistRow {
            name: g.artist.clone(),
            albums: g.albums.len() as u32,
            tracks: 9,
            arts: g.albums.iter().map(|a| a.art.clone()).collect(),
            album_ids: g.albums.iter().map(|a| a.album_id).collect(),
        })
        .collect();
    if n > 0 {
        (lib.books, lib.folder_roots) = (base.books.clone(), vec![0]);
        lib.folders = vec![FolderRow {
            path: "/m".into(),
            name: "m".into(),
            parent: None,
            subdirs: vec![],
            tracks: lib.songs.clone(),
            total: n as u32,
        }];
    }
    lib.prepare_order();
    let path = |i: usize| (off + i as i64, format!("/m/{i}.flac"));
    let mut files = Files {
        path: (0..n).map(path).collect(),
        id: (0..n).map(path).map(|(i, p)| (p, i)).collect(),
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    for (c, p) in lib
        .books
        .iter()
        .flat_map(|b| b.chapters.iter().zip(&b.paths))
    {
        files.path.insert(c.object_id, p.clone());
        files.id.insert(p.clone(), c.object_id);
    }
    (lib, files)
}

struct World {
    u: Ui,
    b: Direct,
    s: Arc<Snapshot>,
    r: Rng,
    dir: std::path::PathBuf,
    zh: bool,
    big: usize,
    dark: bool,
    read_only: bool,
    log: Vec<String>,
}

impl World {
    fn n(&mut self, n: usize) -> i32 {
        self.r.below(n) as i32
    }
    fn pick<T: Clone>(&mut self, of: &[T]) -> T {
        of[self.r.below(of.len())].clone()
    }
    fn send(&mut self, c: Cmd) {
        self.s = self.b.send(c);
    }
    fn draw(&mut self) {
        let s = self.s.clone();
        self.u.draw(&s);
    }
    fn text(&mut self) -> String {
        (0..self.n(30))
            .map(|_| self.pick(&["a", " ", "中文歌", "é", "🎵", "0", "%", "/", "W", "\u{301}"]))
            .collect()
    }
    fn song(&mut self) -> i64 {
        let at = self.r.below(self.s.library.songs.len().max(1));
        self.s.library.songs.get(at).map_or(77, |r| r.object_id)
    }
    fn tap(&mut self, x: i32, y: i32) {
        let act = self.u.tap(x, y);
        self.act(act)
    }

    /// The library read again: fewer, renumbered or no songs, or the drive gone while it is read.
    fn reload(&mut self) {
        let n = match self.n(9) {
            0 => 0,
            1 => 1,
            2 => 2,
            3 => 9,
            4 => self.big,
            _ => 3 + self.r.below(80),
        };
        let off = self.pick(&[0, 1, 100, 100_000]);
        self.log.push(format!("reload {n} songs from {off}"));
        let (lib, files) = library(n, off, self.zh);
        let store = cinder_core::playlists::Store::open(self.dir.join("lists"));
        let songs: Vec<_> = lib.songs.iter().take(14).cloned().collect();
        let mut playlists = cinder_core::playlists::rows(&store, None);
        playlists.push(PlaylistRow {
            id: -6,
            name: "New".into(),
            smart: true,
            ..Default::default()
        });
        for p in &mut playlists {
            (p.tracks, p.track_list) = (songs.len() as u32, songs.clone());
        }
        playlists.push(PlaylistRow {
            id: lib5::NEW_LIST,
            ..Default::default()
        });
        self.send(Cmd::LibLoading);
        if self.n(8) == 0 {
            return self.send(Cmd::Library(Err(-1)));
        }
        let path = self.dir.join("no.db").to_string_lossy().into();
        self.send(Cmd::Library(Ok(Built {
            library: Arc::new(lib),
            files: Arc::new(files),
            liked: Default::default(),
            likes_saved: true,
            playlists,
            path,
            store,
        })));
    }

    /// What comes from files: moods, a song's words, and Up Next and the Shelf after a start.
    fn drive_files(&mut self) {
        match self.n(3) {
            0 if self.s.library.songs.len() > 5 && !self.read_only => {
                (self.b.s.moods, self.b.s.mood_rev) =
                    (Arc::new(moods(&self.dir, &self.s)), self.b.s.mood_rev + 1)
            }
            1 => {
                let line = |i| lyrics::Line {
                    at_ms: Some(i * 4_000),
                    text: "词 words ".repeat(1 + i as usize % 9),
                };
                self.b.s.lyrics = Some(Arc::new(lyrics::Lyrics {
                    lines: (0..self.n(60) as u32).map(line).collect(),
                }));
            }
            _ => {
                let ids = (0..self.n(6))
                    .map(|_| self.song().to_string())
                    .collect::<Vec<_>>()
                    .join(",");
                let list = format!("ctx={ids}\nidx={}\nhist={ids}\npre={ids}\n", self.n(9));
                let shelf = format!("now=artist|B\n\nplace=album|3|A\n{list}track=2\npos=95000\n");
                let pos = format!("track={}\npos={}\n", self.song(), self.n(3) * 200_000);
                self.log.push(format!("restore {ids}"));
                self.send(Cmd::Resume(list, pos, shelf));
            }
        }
        let pct = self.n(101) as u8;
        self.send(Cmd::Battery(pct));
    }

    fn play(&mut self, uri: String) {
        self.log.push(format!("song {uri}"));
        let (files, playing) = (self.s.files.clone(), self.n(3) > 0);
        self.u.q().service_track(&uri, &files);
        self.send(Cmd::NowPlaying {
            uri,
            progress: 0.0,
            playing,
            battery: 50,
        });
    }

    /// What the shell does with a tap's answer.
    fn act(&mut self, act: i32) {
        let files = self.s.files.clone();
        match act {
            ACT_PLAY_INDEX => {
                let uri = {
                    let q = self.u.q();
                    q.pending.get(q.start).cloned()
                };
                if let Some(uri) = uri {
                    self.play(uri)
                }
            }
            ACT_NEXT => drop(self.u.q().skip(&files)),
            ACT_PREV => drop(self.u.q().previous(&files)),
            ACT_LYRIC_SEEK => {
                let ms = self.u.scrub_end();
                if ms >= 0 {
                    self.send(Cmd::Seek(ms))
                }
            }
            crate::usb::ACT_EXIT => self.reload(),
            // The pairing is answered (ACT_YES, ACT_NO), and the question goes.
            33 | 34 => bt::cinder_bt_prompt_clear(),
            _ => {}
        }
    }

    /// The ways in that Places and the pages offer.
    fn open(&mut self) {
        let (id, k) = (self.song(), self.n(17));
        self.log.push(format!("open {k}"));
        self.u.sheet = None;
        match k {
            0 => self.u.open_places(),
            1 => self.u.open_search(),
            2 => drop(self.u.open_shelf()),
            3 => self.u.open_actions(id),
            4 => self.u.open_play_for(None),
            5 => self.u.open_moods(),
            6 => self.u.open_preview(),
            7 => self.u.open_viz_sheet(),
            8 => self.u.open_rules(Some(-6)),
            9 => {
                let g = self.pick(&[
                    G::All,
                    G::Look,
                    G::Playback,
                    G::Library,
                    G::Moods,
                    G::Controls,
                    G::Power,
                    G::Clock,
                    G::System,
                    G::About,
                    G::Licences,
                    G::Device,
                    G::Storage,
                    G::Language,
                    G::Quick,
                    G::Power2,
                    G::Themes,
                    G::ThemesNight,
                    G::Accent,
                    G::Colours,
                    G::Adjust,
                    G::AdjustNight,
                    G::Database,
                    G::Viz,
                    G::Updates,
                    G::Welcome,
                    G::Help,
                ]);
                self.u.open_settings(g)
            }
            10 => {
                let p = self.pick(&[
                    S::Main,
                    S::Eqs,
                    S::Eq,
                    S::Tone,
                    S::More,
                    S::Dac,
                    S::Curve,
                    S::Nc,
                    S::Scapes,
                    S::Presets,
                ]);
                self.u.go(Screen::Sound(p))
            }
            11 => {
                let p = self.pick(&[
                    W::Main,
                    W::Networks,
                    W::Options,
                    W::AirPlay,
                    W::Phone,
                    W::Radio,
                    W::Stations,
                    W::Speakers,
                    W::Servers,
                ]);
                self.u.go(Screen::Wifi(p))
            }
            12 => {
                use crate::bt::Page as B;
                let p = self.pick(&[B::Main, B::Pair, B::Quality, B::Forget, B::Receiver]);
                self.u.go(Screen::Bt(p))
            }
            13 => {
                let to = self.pick(&[
                    Screen::UpNext,
                    Screen::Library,
                    Screen::Fm,
                    Screen::UsbDac,
                    Screen::Books,
                    Screen::Lyrics,
                ]);
                self.u.go(to)
            }
            14 => {
                if let Some(p) = self.u.snap.playlists.iter().find(|p| p.user).map(|p| p.id) {
                    self.u.go(Screen::EditList(p));
                    if self.n(3) == 0 {
                        self.u.open_cover(p)
                    }
                }
            }
            15 => {
                let what = self.pick(&[
                    Naming::New(vec![]),
                    Naming::Rename(-1),
                    Naming::Smart,
                    Naming::Sound(true),
                    Naming::WifiName,
                    Naming::WifiPassword(b"net".to_vec()),
                    Naming::RadioQuery,
                    Naming::RadioAddress,
                    Naming::ServerQuery,
                ]);
                let start = self.text();
                self.u.name(what, &start)
            }
            _ => {
                let Some(r) = self.u.snap.library.songs.first().cloned() else {
                    return;
                };
                let (a, art, by) = (r.album_id, r.art.clone(), r.group_artist().to_string());
                let kind = self.pick(&[
                    Kind::Album(a, art.clone()),
                    Kind::Artist(by.clone()),
                    Kind::Info(r.object_id),
                    Kind::AlbumInfo(a, art),
                    Kind::ArtistInfo(by),
                    Kind::Playlist(-6),
                    Kind::PlaylistInfo(-6),
                    Kind::Book(0),
                    Kind::Moods,
                    Kind::Mix(Mix::Similar(r.object_id)),
                    Kind::Mix(Mix::Ranked(cinder_core::moods::Mood::Calm)),
                ]);
                self.u.go(Screen::Page(kind));
            }
        }
    }

    /// News from the shell.
    fn shell(&mut self) {
        let (name, k, v) = (CString::new(self.text()).unwrap(), self.n(14), self.n(3));
        self.log.push(format!("shell {k} {v} {name:?}"));
        unsafe {
            match k {
                0 => bt::cinder_bt_paired_add(name.as_ptr(), c"Speaker".as_ptr(), v),
                1 => bt::cinder_bt_found_add(name.as_ptr(), c"Headphones".as_ptr()),
                2 => {
                    bt::cinder_bt_paired_clear();
                    bt::cinder_bt_found_clear()
                }
                3 => bt::cinder_set_bt_on(v.min(1)),
                4 => bt::cinder_set_bt_connected(name.as_ptr()),
                5 => bt::cinder_bt_prompt_set(v, name.as_ptr(), 123_456),
                6 => bt::cinder_bt_prompt_clear(),
                7 => wifi::cinder_set_wifi_status(
                    [
                        c"state=connected\nssid=6162\n",
                        c"state=off\n",
                        c"state=scanning\n",
                    ][v as usize]
                        .as_ptr(),
                    name.as_ptr(),
                ),
                8 => wifi::cinder_set_wifi_scan(
                    c"-50\twpa2\t6162\n-60\topen\te4b8ade69687\n".as_ptr(),
                ),
                9 => fm::cinder_fm_report_stations([87_500, 99_900, 108_000].as_ptr(), v),
                10 => fm::cinder_fm_report_khz(76_000 + v * 16_000),
                11 => usbdac::cinder_set_usb_dac(v.min(1)),
                12 => self.u.set_live((v as _, v == 1)),
                _ => self.u.ask_usb_storage(),
            }
        }
    }

    fn setting(&mut self) {
        let themes: Vec<String> = self.s.looks.themes.iter().map(|l| l.id.clone()).collect();
        let (theme, bit) = (self.pick(&themes), self.pick(&["0", "1"]));
        let (key, value) = match self.n(8) {
            0 => ("v5_size", self.pick(&["big", "huge"])),
            1 => ("language", self.pick(&["en", "zh-CN"])),
            2 => ("v5_theme", theme.as_str()),
            3 => ("v5_row_swipe", self.pick(&["off", "queue", "swapped"])),
            4 => (
                "shuffle_by",
                self.pick(&["song", "album", "artist", "spread"]),
            ),
            _ => (
                self.pick(&[
                    "night_now",
                    "v5_top_bar",
                    "ignore_the",
                    "v5_park",
                    "v5_bars",
                ]),
                bit,
            ),
        };
        self.log.push(format!("set {key}={value}"));
        if let Some(save) = settings::set(key, value) {
            self.send(Cmd::Save(save))
        }
        // Top bar is changed on Settings, never under a page: that first frame is not checked.
        self.draw();
    }

    /// Saves fail, or work again.
    fn lock_drive(&mut self, on: bool) {
        use std::os::unix::fs::PermissionsExt;
        self.read_only = on;
        for d in [self.dir.clone(), self.dir.join("lists")] {
            std::fs::set_permissions(
                d,
                std::fs::Permissions::from_mode(if on { 0o555 } else { 0o755 }),
            )
            .unwrap();
        }
        self.send(Cmd::SaveAgain);
    }

    fn step(&mut self) {
        // A point, more often where the buttons are: the header, the side and the bottom bar.
        let x = match self.n(6) {
            0 => self.n(70),
            1 => 410 + self.n(70),
            _ => self.n(480),
        };
        let y = match self.n(8) {
            0 => self.n(100),
            1 => 690 + self.n(110),
            _ => self.n(800),
        };
        // With the screen off there is no touch: keys and the shell's news only.
        let k = match self.n(100) {
            k if self.dark && k < 62 => 62 + k % 38,
            k => k,
        };
        let d = self.n(1800) - 900;
        self.log.push(format!(
            "{k}: {x},{y} by {d} on {:?} {:?}",
            self.u.screen, self.u.sheet
        ));
        self.does(k, x, y, d);
    }

    /// Keys, songs and the backend's news go on while a finger is down.
    fn meanwhile(&mut self) {
        self.draw();
        if self.n(3) > 0 {
            return;
        }
        let k = self.pick(&[62, 73, 76, 78, 81, 94]);
        self.log.push(format!("meanwhile {k}"));
        self.does(k, 0, 0, 0);
        self.draw();
    }

    fn does(&mut self, k: i32, x: i32, y: i32, d: i32) {
        match k {
            0..=33 => self.tap(x, y),
            34..=37 => {
                if self.u.reorder_begin(x, y, true) {
                    self.u.reorder_track(d);
                    self.meanwhile();
                    self.u.reorder_release()
                } else {
                    self.u.hold(x, y);
                }
            }
            38..=45 => self.u.drag(if d % 10 == 0 { d * 100_000 } else { d }),
            46..=47 => {
                self.u.fling(d * 12);
                std::thread::sleep(Duration::from_millis(2));
                self.u.tick();
            }
            48..=51 => {
                if self.u.swipe_track(d / 3, y) {
                    self.meanwhile();
                    self.u.swipe_release()
                }
                let act = self.u.swipe(d.signum(), x, y);
                self.act(act)
            }
            52..=54 => match self.n(4) {
                0 => drop(self.u.np_swipe(d)),
                1 => drop(self.u.open_shelf()),
                2 => {
                    if self.u.pull_begin(y / 8) {
                        self.u.pull_open();
                    }
                }
                _ => {
                    if self.u.sbar_begin(x, y) {
                        self.u.sbar_track(d * 2);
                        self.meanwhile();
                        self.u.sbar_release()
                    }
                }
            },
            55..=57 => {
                if self.u.scrub_hit(x, y) {
                    self.u.scrub_to(x + d, y + d / 4);
                    self.meanwhile();
                    let ms = self.u.scrub_end();
                    if ms >= 0 {
                        self.send(Cmd::Seek(ms))
                    }
                }
            }
            58..=61 => self.open(),
            62..=67 => {
                let b = self.pick(&[
                    BTN_PLAY,
                    BTN_BACK,
                    BTN_BACK,
                    BTN_VOLUP,
                    BTN_VOLDOWN,
                    BTN_NEXT,
                    BTN_PREV,
                ]);
                let act = self.u.input(b);
                self.act(act)
            }
            68 => self.back_out(),
            69..=70 => {
                let hold = self.n(4) == 0;
                self.u.set_hold(hold);
                self.u.power_held();
            }
            71..=72 => (self.dark, self.u.dirty) = (self.n(2) == 0, true),
            73..=75 => {
                let id = self.song();
                let uri = self
                    .s
                    .files
                    .path
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| "/music/一首.flac".into());
                self.play(uri)
            }
            76..=77 => {
                let total = self.pick(&[0, 1, 999, 272_000, 36_000_000]);
                let cur_ms = self.pick(&[0, 1, 500, total / 2, total, total + 1500]);
                let (files, playing) = (self.s.files.clone(), cur_ms % 2 == 0);
                self.u.q().position(cur_ms, total, playing, &files, &[]);
                self.send(Cmd::Position {
                    cur_ms,
                    total_ms: total,
                    playing,
                });
            }
            78..=80 => self.reload(),
            81..=82 => self.drive_files(),
            83 => self.u.show_usb_storage(),
            84..=86 => self.setting(),
            87..=88 => self.lock_drive(!self.read_only),
            89..=90 => {
                // Time passes: every timer on screen is that much older.
                let by = Duration::from_secs(self.pick(&[1, 2, 5, 3600]));
                let ago = |t: &mut Instant| *t = t.checked_sub(by).unwrap_or(*t);
                self.u.toast.on.iter_mut().for_each(|t| ago(&mut t.1));
                [&mut self.u.sure, &mut self.u.del, &mut self.u.vol_at]
                    .into_iter()
                    .flatten()
                    .for_each(ago);
                self.u.tick();
                let clock = self.pick(&["00:00", "07:59", "23:59", ""]);
                self.send(Cmd::Clock(clock.into()));
            }
            91..=93 => {
                if matches!(self.u.screen, Screen::Search | Screen::Name(_)) {
                    self.u.typing.typed.text = self.text();
                    if self.n(3) == 0 {
                        self.done()
                    }
                }
            }
            _ => self.shell(),
        }
    }

    /// The keyboard's Done, where it is drawn.
    fn done(&mut self) {
        let (size, typed) = (self.u.size, self.u.typing.typed.clone());
        let mut points = (400..800)
            .step_by(10)
            .flat_map(|y| (0..480).step_by(20).map(move |x| (x, y)));
        if let Some((x, y)) = points
            .find(|&(x, y)| type5::hit(size, &typed, &[], 0, x, y) == Some(TypeHit::Key(Kbd::Done)))
        {
            self.tap(x, y)
        }
    }

    /// Back, again and again, reaches Now Playing.
    fn back_out(&mut self) {
        self.u.set_hold(false);
        for _ in 0..80 {
            if self.u.screen == Screen::NowPlaying && self.u.sheet.is_none() {
                return;
            }
            let act = self.u.input(BTN_BACK);
            self.act(act);
            self.draw();
        }
        panic!("Back never leaves {:?} {:?}", self.u.screen, self.u.sheet);
    }

    /// Lists stand inside their ends, and the queue's row inside the queue.
    fn check(&mut self) {
        let u = &self.u;
        let within = |at: i32, max: i32| {
            assert!(
                (0..=max.max(0)).contains(&at),
                "scrolled to {at} of {max} on {:?}",
                u.screen
            )
        };
        {
            let q = u.q();
            assert!(
                q.idx < q.list.len().max(1),
                "queue row {} of {}",
                q.idx,
                q.list.len()
            );
        }
        if self.dark || u.locked {
            return;
        }
        match u.screen {
            Screen::Library => within(
                u.lib.scroll_px,
                lib5::max_scroll(u.size, &u.lib, u.lists.order.rows.len()),
            ),
            Screen::Page(_) => within(u.page_scroll, u.page_max()),
            Screen::Search => within(
                u.typing.scroll,
                type5::max_scroll(u.size, u.typing.typed.keys, &u.typing.found.1),
            ),
            Screen::UpNext | Screen::EditList(_) if u.up.scroll != UP_HOME => {
                within(u.up.scroll, u.with_up(|v| v.max_scroll()))
            }
            Screen::Lyrics => within(
                u.page_scroll,
                u.lyr.words.as_ref().map_or(0, |w| w.2.max_scroll(u.size)),
            ),
            Screen::Usb | Screen::NowPlaying => {}
            _ => {
                if let Some(max) = u.set_max() {
                    within(u.page_scroll, max)
                }
            }
        }
    }

    /// What the settings files hold is what the player has.
    fn saved(&mut self) {
        if self.read_only {
            return;
        }
        // A frame's own saves (the Library's place) wait for the next step's drain.
        let (saves, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.u.cmds)
            .into_iter()
            .partition(|c| matches!(c, Cmd::Save(_)));
        self.u.cmds = rest;
        saves.into_iter().for_each(|c| self.send(c));
        for save in fm::due() {
            self.send(Cmd::Save(save))
        }
        self.send(Cmd::SaveAgain);
        let read = |f: &str| std::fs::read_to_string(self.dir.join(f)).unwrap_or_default();
        let files = read("cinder_settings.conf") + &read("cinder_v5.conf");
        // The radios and the volume are the shell's to report, and some live in memory only.
        let kept = [
            "night_now",
            "alarm_at",
            "clock_draft",
            "bt_on",
            "volume",
            "bt_volume127",
            "ambient_levels",
            settings::ALBUM_SOUND,
        ];
        for (k, v) in files
            .lines()
            .filter_map(|l| l.split_once('='))
            .filter(|l| !kept.contains(&l.0))
        {
            assert_eq!(settings::get(k).as_deref(), Some(v), "saved {k}");
        }
    }
}

fn run(seed: u64, steps: u64) {
    let dir = std::env::temp_dir().join(format!("stress-{}-{seed}", std::process::id()));
    std::fs::create_dir_all(dir.join("lists")).unwrap();
    std::fs::write(
        dir.join("lists/Run.m3u8"),
        "/m/1.flac\n/m/2.flac\n/m/1.flac\n",
    )
    .unwrap();
    let _turn = reset(&dir);
    let conf = CString::new(dir.join("cinder_settings.conf").to_str().unwrap()).unwrap();
    unsafe { settings::cinder_settings_load(conf.as_ptr()) };
    let mut r = Rng::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 1);
    let (zh, size) = (r.below(3) == 0, [Size::Big, Size::Huge][r.below(2)]);
    let big = env("STRESS_BIG", if r.below(6) == 0 { 5000 } else { 300 }) as usize;
    for (k, v) in [
        ("v5_intro", "1"),
        ("v5_size", if size == Size::Huge { "huge" } else { "big" }),
        ("language", if zh { "zh-CN" } else { "en" }),
    ] {
        let _ = settings::set(k, v);
    }
    let s = snapshot();
    let mut u = player(size, &s);
    u.prefs_rev = Some(0);
    let b = Direct::new(s.clone(), u.queue.clone());
    let mut w = World {
        u,
        b,
        s: Arc::new(s),
        r,
        dir: dir.clone(),
        zh,
        big,
        dark: false,
        read_only: false,
        log: vec![],
    };
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        w.reload();
        for step in 0..steps {
            let _language = cinder_ui::i18n::enter(prefs::language());
            let start = Instant::now();
            w.step();
            for c in std::mem::take(&mut w.u.cmds) {
                match c {
                    Cmd::Want(want) => {
                        let px = want.edge.clamp(1, 480) as usize;
                        w.send(Cmd::Cover(
                            want,
                            Arc::new(cinder_ui::art::Image {
                                w: px,
                                h: px,
                                rgb: vec![90; px * px * 3],
                            }),
                        ));
                    }
                    Cmd::Phone(_) => {} // No network.
                    c => w.send(c),
                }
            }
            w.u.q().take_flush();
            if !w.dark {
                w.u.tick();
                w.draw();
            }
            w.check();
            if step % 97 == 0 {
                w.saved()
            }
            // The first steps load the fonts.
            assert!(
                start.elapsed() < Duration::from_secs(5) || step < 3,
                "a step took {:?}",
                start.elapsed()
            );
        }
        w.back_out();
    }));
    w.lock_drive(false);
    if let Err(e) = done {
        eprintln!("--- seed {seed} ({size:?}, zh {zh}, big {big}), last steps:");
        w.log
            .iter()
            .skip(w.log.len().saturating_sub(40))
            .for_each(|l| eprintln!("  {l}"));
        std::panic::resume_unwind(e);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "thousands of random steps; run by hand"]
fn stress() {
    let (first, steps) = (env("STRESS_SEED", 1), env("STRESS_STEPS", 3000));
    for seed in first..first + env("STRESS_SEEDS", 1) {
        // A hang cannot be caught from inside: say which seed, and end the run.
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            if rx.recv_timeout(Duration::from_secs(600))
                == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            {
                eprintln!("seed {seed} hangs");
                std::process::abort();
            }
        });
        run(seed, steps);
        eprintln!("seed {seed}: {steps} steps ok");
        drop(tx);
    }
}
