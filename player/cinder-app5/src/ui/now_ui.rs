//! Now Playing and the lock screen: what `np` is filled from, their drawing and their taps.

use super::*;
use cinder_core::viz_feed::VizFeed;
use cinder_ui::now_playing::{Hit, NowPlaying};
use cinder_ui::scene::Do;
use cinder_ui::theme::Theme;
use cinder_ui::viz::Signal;

/// The words `np` borrows that the snapshot does not hold.
pub(super) struct NpText {
    /// The album a sender or a media server names, for a song that is not in the library.
    theirs: String,
    date: String,
    /// The finger's place on the seek bar, the time there and the time left.
    scrub: Option<(f32, String, String)>,
}

pub(super) fn now_playing(s: &Snapshot) -> NowPlaying<'_> {
    NowPlaying {
        title: &s.title,
        artist: &s.artist,
        album: "",
        badge: &s.badge,
        clock: &s.clock,
        battery: s.battery,
        progress: s.progress,
        playing: s.playing,
        art: &s.art,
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

/// The visualiser's part of `np`, from the frame `draw` holds.
pub(super) fn np_viz<'a>(
    np: &mut NowPlaying<'a>,
    vz: Option<&'a VizFeed>,
    vsig: Option<&'a Signal<'a>>,
) {
    if let Some(g) = vz {
        np.viz_size = match crate::viz::over() {
            true => np5::viz::OVER,
            false => np5::viz::ON,
        };
        np.viz_kind = crate::viz::kind();
        np.viz_levels = Some(&g.levels[..]).filter(|l| !l.is_empty());
        np.viz_peaks = Some(&g.peaks[..]).filter(|l| !l.is_empty());
        np.viz_sig = vsig;
    }
}

/// The rest of `np`: the queue's modes, the song's marks and the words in `text`.
pub(super) fn np_fill<'a>(
    np: &mut NowPlaying<'a>,
    s: &'a Snapshot,
    q: &Queue,
    text: &'a NpText,
    now_album: i64,
    art: Option<&'a cinder_ui::art::Image>,
) {
    np.art_full = art;
    (np.shuffle, np.repeat) = (q.shuffle, q.repeat);
    np.lyrics = LYRICS_CHIP && s.lyrics.is_some();
    np.liked = s.now_id.is_some_and(|id| s.liked.contains(&id));
    // Not every theme shows the album: the lookup is skipped where none of its sizes does.
    let album = (np5::shows_album() && now_album != 0)
        .then(|| crate::pages::find_album(s, now_album, "").map(|a| a.name.as_str()))
        .flatten();
    np.album = album.unwrap_or(&text.theirs);
    np.date = &text.date;
    if let Some((at, done, left)) = &text.scrub {
        (np.progress, np.elapsed, np.remaining) = (*at, done, left);
    }
}

/// Where the song is in the queue, and what comes after it.
pub(super) fn np_place<'a>(s: &'a Snapshot, q: &Queue) -> np5::Place<'a> {
    let next = q.next().first().and_then(|id| s.row(*id));
    let song = s.now_id.and_then(|id| s.row(id));
    let file = s.now_id.and_then(|id| s.files.file.get(&id));
    np5::Place {
        n: q.idx + 1,
        count: q.list.len(),
        next: next.map_or("", |r| &r.title),
        year: song.map_or(0, |r| r.year),
        track: song.map_or(0, |r| r.track),
        khz: file.map_or(0, |f| f.sample_rate / 1000),
        kbps: file.map_or(0, |f| f.bitrate / 1000),
    }
}

/// Unix `at` in local time, as the status bar's clock is.
pub(super) fn local_time(at: i64) -> libc::tm {
    let at = at as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&at, &mut tm) };
    tm
}

/// Today as the lock says it ("Saturday 6 December").
fn today() -> String {
    let tm = local_time(crate::backend::now_unix());
    cinder_ui::lock5::date(tm.tm_wday as usize, tm.tm_mday, tm.tm_mon as usize)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_lock(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    s: &Snapshot,
    size: Size,
    np: &NowPlaying,
    place: np5::Place,
    album: i64,
    real: Option<&(Want, Arc<cinder_ui::art::Image>)>,
    sent: Option<(i64, &cinder_ui::art::Image)>,
) {
    let song = cinder_ui::lock5::Song {
        now: np,
        place,
        album,
        // Ids under zero are no album's: this one is the song's own cover.
        cover: real.map(|(w, img)| (-w.song - 1_000_000, &**img)).or(sent),
    };
    cinder_ui::lock5::render(c, t, f, &s.thumbs, size, &song);
}

/// Now Playing. `viz`: the visualiser is showing; `bar` draws the status bar again.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_now(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    s: &Snapshot,
    np: &NowPlaying,
    v: np5::Shown,
    tools: &[Tool],
    q: &Queue,
    place: np5::Place,
    viz: bool,
    vfade: Option<u8>,
    bar: &dyn Fn(&mut Canvas),
) {
    np5::render(c, t, f, np, v, tools);
    np5::render_words(c, t, f, np, v, place);
    // A cover under the status bar (Big Art) was drawn over it: the bar goes on top again.
    if np5::cover_under_bar(v) {
        bar(c);
    }
    if on(Key::Count) {
        np5::render_count(c, t, f, v, np.elapsed, (q.idx + 1, q.list.len()));
    }
    if let Some(fade) = vfade {
        np5::viz::render_label(c, t, f, v, np.viz_kind, fade);
    }
    // The visualiser has the small cover's band: no lyric line or next songs under it.
    let line = sung(s).filter(|_| !viz);
    if let Some(words) = line {
        np5::render_line(c, t, f, v, words);
    }
    if on(Key::NightNext) && !viz {
        let songs: Vec<(&str, &str)> = (q.next().iter())
            .filter_map(|id| s.row(*id))
            .take(3)
            .map(|r| (r.title.as_str(), r.artist.as_str()))
            .collect();
        np5::render_next(c, t, f, v, line.is_some(), &songs);
    }
}

impl Ui {
    /// The big cover of the song on Now Playing, once it is there. A file that is not in the library
    /// asks for no cover, and must not keep the last one's.
    pub(super) fn real_cover<'a>(
        &self,
        s: &'a Snapshot,
    ) -> Option<&'a (Want, Arc<cinder_ui::art::Image>)> {
        (s.covers[0].as_ref()).filter(|c| Some(c.0) == self.asked[0] && Some(c.0.song) == s.now_id)
    }

    /// The cover placeholder for this song at this size, baked if it is needed and not the one kept.
    pub(super) fn bake_cover(&mut self, s: &Snapshot, edge: i32) {
        if self.real_cover(s).is_some() {
            self.cover = None;
            return;
        }
        if !matches!(&self.cover, Some((k, z, _)) if *k == s.art && *z == edge) {
            let img = if self.live.0 == cinder_ui::live::AIRPLAY {
                crate::airplay::cover(&s.art, edge)
            } else {
                crate::servers::cover(&s.art, edge)
            }
            .unwrap_or_else(|| {
                cinder_ui::art::gradient_image(&self.theme, edge, edge, &s.art, 1.0)
            });
            self.cover = Some((s.art.clone(), edge, img));
        }
    }

    pub(super) fn np_text(&self, s: &Snapshot) -> NpText {
        let theirs = match self.live.0 {
            cinder_ui::live::AIRPLAY if np5::shows_album() => crate::airplay::names().album,
            0 if np5::shows_album() && crate::servers::on() => crate::servers::album(),
            _ => String::new(),
        };
        // The lock shows today, and so does a theme with a clock band (Clock) or its own words.
        let date = (self.locked || np5::shows_date())
            .then(today)
            .unwrap_or_default();
        let scrub = self.scrub.map(|at| {
            let ms = (at * s.total_ms as f32) as i64;
            let time = cinder_core::library::fmt_time;
            let left = format!("-{}", time(s.total_ms as i64 - ms));
            (at, time(ms), left)
        });
        NpText {
            theirs,
            date,
            scrub,
        }
    }

    /// A tap on Now Playing.
    pub(super) fn tap_now(&mut self, x: i32, y: i32) -> i32 {
        // A theme's own controls lie over the page's parts.
        if let Some(c) = self.scene_on(x, y) {
            return self.scene_tap(c, x, y);
        }
        let lyrics = LYRICS_CHIP && self.snap.lyrics.is_some();
        let hit = np5::layout(self.np(), lyrics, self.tools.len()).hit(x, y);
        // A theme may lay the heart, the title or a button on the cover, and they go first. Only
        // Night's small cover lies inside a target of its own: the header's, which is the title's.
        let over = hit.is_some_and(|h| h != Hit::Info || !self.np().small);
        if !over && self.tap_cover(x, y) {
            return ACT_NONE;
        }
        let line = crate::adjust::sung(&self.snap).is_some();
        let night_next = np5::next_rect(self.np(), line)
            .filter(|_| !self.viz_shown() && on(Key::NightNext) && !self.q().next().is_empty());
        if let Some((rx, ry, rw, rh)) = night_next {
            if (rx..rx + rw).contains(&x) && (ry..ry + rh).contains(&y) {
                self.go(Screen::UpNext);
                return ACT_NONE;
            }
        }
        let act = match hit {
            Some(Hit::Back) => Do::Back,
            Some(Hit::PlayPause) => Do::PlayPause,
            Some(Hit::Shuffle) => Do::Shuffle,
            Some(Hit::Repeat) => Do::Repeat,
            Some(Hit::Next) => Do::Next,
            Some(Hit::Prev) => Do::Prev,
            Some(Hit::Lyrics) => Do::Lyrics,
            Some(Hit::Like) => Do::Like,
            Some(Hit::Info) => Do::Info,
            Some(Hit::Toolbar(i)) => match self.tools.get(i as usize) {
                Some(Tool::Places) => Do::Places,
                Some(Tool::Library) => Do::Library,
                Some(Tool::UpNext) => Do::UpNext,
                Some(Tool::Settings) => Do::Settings,
                Some(Tool::Lyrics) => Do::Lyrics,
                Some(Tool::Shelf) => Do::Shelf,
                Some(Tool::Sound) => Do::Sound,
                Some(Tool::Bluetooth) => Do::Bluetooth,
                Some(Tool::Sleep) => Do::Sleep,
                _ => return ACT_NONE,
            },
            _ => return ACT_NONE,
        };
        self.np_do(act)
    }

    /// What a button on Now Playing does, one of Cinder's own or a theme's.
    pub(super) fn np_do(&mut self, act: Do) -> i32 {
        use cinder_ui::live::{AIRPLAY, DLNA, FM, RADIO, RECEIVER, USB_DAC};
        match act {
            Do::PlayPause => return self.play_pause(),
            Do::Play if !self.snap.playing => return self.play_pause(),
            Do::Pause if self.snap.playing => return self.play_pause(),
            Do::Play | Do::Pause => {}
            Do::Stop if self.ends() => return self.end_source(),
            // A live source has no place to go back to: stop is pause.
            Do::Stop if self.live.0 != 0 || crate::servers::on() || crate::receiver::on() => {
                if self.snap.playing {
                    return ACT_PLAYPAUSE;
                }
            }
            Do::Stop => return ACT_STOP,
            // AirPlay and a DLNA controller have no local track. Leave the paused queue and its
            // saved modes intact.
            Do::Shuffle | Do::Repeat | Do::Like if matches!(self.live.0, AIRPLAY | DLNA) => {
                self.say(cinder_ui::i18n::text("Use the sending device"));
            }
            Do::Shuffle => {
                let on = {
                    let mut q = self.q();
                    q.toggle_shuffle();
                    q.shuffle
                };
                self.keep("shuffle", on as u8);
            }
            Do::Repeat => {
                let now = {
                    let mut q = self.q();
                    q.cycle_repeat();
                    q.repeat
                };
                self.keep("repeat", now);
                return ACT_REPEAT;
            }
            Do::Next => return self.skip(1),
            Do::Prev => return self.skip(-1),
            Do::Lyrics => self.go(Screen::Lyrics),
            Do::Like => self.cmds.extend(self.snap.now_id.map(Cmd::Like)),
            // A live source has no song sheet: the title opens its own screen.
            Do::Info if self.live.0 == FM => return self.open_fm(),
            Do::Info if self.live.0 == USB_DAC => return self.open_usbdac(),
            Do::Info if self.live.0 == AIRPLAY => {
                return self.open_wifi(crate::wifi::Page::AirPlay)
            }
            Do::Info if self.live.0 == RADIO => return self.open_wifi(crate::wifi::Page::Radio),
            Do::Info if self.live.0 == RECEIVER => return self.open_bt(crate::bt::Page::Receiver),
            Do::Info if crate::servers::on() => return self.open_server_folder(),
            Do::Info if self.live.0 != 0 => {}
            Do::Info => self.open_actions(self.snap.now_id.unwrap_or(0)),
            // The left-edge swipe, drawn.
            Do::Back => return self.input(BTN_BACK),
            Do::Library => self.go(Screen::Library),
            Do::Places => self.open_places(),
            Do::UpNext => self.go(Screen::UpNext),
            Do::Settings => self.go(Screen::Settings(Group::All)),
            Do::Look => self.go(Screen::Settings(Group::Look)),
            Do::Shelf => {
                self.open_shelf();
            }
            Do::Sound => self.go(Screen::Sound(crate::sound::Page::Main)),
            Do::Bluetooth => return self.open_bt(crate::bt::Page::Main),
            Do::Sleep => {
                let next = Sleep::get().step();
                next.set();
                self.say(&sleep_words(next));
            }
            // A turned page draws no visualiser but the theme's own.
            Do::Visualiser if self.live.0 != AIRPLAY => {
                self.cmds
                    .extend(crate::viz::set_on(!crate::viz::on()).map(Cmd::Save));
            }
            Do::Visualiser => {}
            Do::Time => self.scene.time_left ^= true,
        }
        ACT_NONE
    }
}
