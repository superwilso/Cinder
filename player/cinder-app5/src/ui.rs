//! The UI half of v0.5: screen state, drawing and taps. Runs only on the shell's render/input
//! thread and reads the backend's latest snapshot; nothing here waits for the backend.

use crate::adjust::{on, sung, Key};
use crate::backend::{Cmd, LoadState, Snapshot};
use crate::covers::{Slot, Want, SLOTS};
use crate::lists::Edit;
use crate::pages::{self, Built, Do, Kind};
use crate::prefs::Group;
use crate::queue::Queue;
use crate::sleep::Sleep;
use cinder_core::display::Sink;
use cinder_ui::chrome::STATUS_H;
use cinder_ui::kit::Row;
use cinder_ui::lib5::{self, LibHit, View};
use cinder_ui::lyr5::{self, LyrHit};
use cinder_ui::now_playing::{Hit, NowPlaying};
use cinder_ui::np5::{self, Size, Tool};
use cinder_ui::page5::{self, Item, Page, PageHit};
use cinder_ui::sheet5::{self, SheetHit, Tile};
use cinder_ui::theme::Theme;
use cinder_ui::type5::{self, Typed};
use cinder_ui::up5::{self, UpHit};
use cinder_ui::views::is_smart_id;
use cinder_ui::{Canvas, FontSet};
use song_ui::{act_icon, act_sub, act_word, acts, Act};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

mod bars_ui;
mod books_ui;
mod bt_ui;
mod cover_ui;
mod cue_ui;
mod delete_ui;
mod fm_ui;
mod folders_ui;
mod glue_ui;
mod hold;
mod item_ui;
mod layout_ui;
mod mood_ui;
mod play_for_ui;
mod prefs_ui;
mod preview_ui;
mod queue_fx;
mod receiver_ui;
mod rules_ui;
mod servers_ui;
mod shelf_ui;
mod song_ui;
mod sound_ui;
mod step_ui;
mod theme_ui;
mod typing;
mod usb_ui;
mod usbdac_ui;
mod viz_ui;
mod wifi_ui;

/// A slider's last action, taken once.
pub fn take_slid() -> i32 {
    sound_ui::SLID.swap(0, std::sync::atomic::Ordering::SeqCst)
}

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
/// Day or Night changed: the shell reads `cinder_get_night`.
pub const ACT_THEME: i32 = 16;
/// Repeat moved: the shell reads `cinder_get_repeat_*`.
pub const ACT_REPEAT: i32 = 23;
/// Take the tapped line's exact timestamp through the existing seek path.
pub const ACT_LYRIC_SEEK: i32 = 76;

/// The shell's button codes (`cinder_button_t`) v0.5 answers so far.
const BTN_PLAY: i32 = 7;
const BTN_BACK: i32 = 5;

/// No Lyrics button on Cinder's cover (owner 12-02: fewer things on screen, no setting for it).
/// Lyrics stays in this song's actions and as a toolbar slot; a theme can bring the button back as
/// a part (T2).
const LYRICS_CHIP: bool = false;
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
    /// Which playlist the songs go into.
    Pick,
    Size,
    /// The pull-down panel, and Power's menu.
    Quick,
    Power,
    BtPrompt,
    Shelf,
    /// Why refused theme `i` did not load.
    Refused(u8),
    /// The Library's List / Compact / Grid choice.
    Layout,
    /// A held album, artist or playlist: what to do with its songs.
    Item,
    /// A held Shuffle: what to deal by.
    ShuffleBy,
    /// Shuffle by ▸ Mood.
    Moods,
    /// Keep with next: where the join holds.
    Glue,
    /// The Cover chip of playlist `id`.
    Cover(i64),
    /// "Show on Now Playing": the cover or one of the 13 visualisers.
    Viz,
    /// What toolbar button `i` does (Settings ▸ Controls).
    Tool(u8),
    /// A computer was plugged in: use as USB storage, or only charge.
    UsbAsk,
    /// Places ▸ Preview: how long each clip is.
    Preview,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Screen {
    NowPlaying,
    Library,
    UpNext,
    Page(Kind),
    Search,
    Name(Naming),
    /// A playlist being edited.
    EditList(i64),
    Settings(crate::prefs::Group),
    /// A smart playlist's rules (`Ui::rules`).
    Rules,
    Bt(crate::bt::Page),
    Wifi(crate::wifi::Page),
    Sound(crate::sound::Page),
    Lyrics,
    /// The computer has the drives (`usb.rs`).
    Usb,
    /// FM radio (`fm.rs`).
    Fm,
    /// USB-DAC (`usbdac.rs`).
    UsbDac,
    /// Audiobooks: the books, by author (`books.rs`).
    Books,
}

/// What a typed name is for.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Naming {
    New(Vec<i64>),
    Rename(i64),
    /// The name of the smart playlist on the rules page.
    Smart,
    /// A sound preset's: a new one (true), or the one that plays.
    Sound(bool),
    /// A network's name, typed to add it; then its password.
    WifiName,
    /// The password of the network with this name.
    WifiPassword(Vec<u8>),
    /// What to look for among the world's radio stations.
    RadioQuery,
    /// A station's link.
    RadioAddress,
    /// What to look for on the media server.
    ServerQuery,
}

/// How long a message stays over the return bar.
const TOAST: Duration = Duration::from_millis(1800);
/// A toast with Undo stays long enough to reach it.
const TOAST_UNDO: Duration = Duration::from_millis(4000);

/// The toast's foot: where a bottom bar would start.
fn toast_bot(screen: &Screen, v: np5::Shown, trial: bool) -> i32 {
    let bot = match screen {
        // Preview's card stays up while clips play: ◁ ▷ and play stay clear of it.
        Screen::NowPlaying if crate::preview::holding() => np5::cover_foot(v),
        Screen::NowPlaying => np5::toolbar_top(v),
        Screen::Settings(_) => cinder_ui::canvas::H as i32,
        _ => lib5::ret_top(v.size),
    };
    match trial {
        true => bot.min(cinder_ui::theme5::trial_top(v.size)),
        false => bot,
    }
}
/// How long Clear waits for its second tap.
/// How long the volume's readout stays.
const VOLUME: Duration = Duration::from_millis(1600);
const SURE: Duration = Duration::from_secs(3);

pub struct Ui {
    pub sink: Option<Sink>,
    pub canvas: Canvas,
    pub fonts: FontSet,
    pub theme: Theme,
    /// The snapshot version last drawn; a newer one means repaint.
    pub drawn: u64,
    pub dirty: bool,
    /// When a sliding title next looks different (ms on its own clock).
    slides_at: Option<u32>,
    /// The bolt's last drawn state: None with no pulse, else whether it was the dim half.
    pulse: Option<bool>,
    /// The playing bars' frame, None while they stand still.
    bars: Option<u32>,
    moving_bars: bool,
    /// The busy ring as drawn (`ring`).
    ring: Option<u64>,
    pub size: Size,
    /// Look ▸ Cover.
    np_cover: np5::Cover,
    pub tools: Vec<Tool>,
    pub sheet: Option<Sheet>,
    pub screen: Screen,
    /// Where Back goes, the last one first.
    /// Where Back goes: each screen left, its scroll, and the sheet it was opened from.
    trail: Vec<(Screen, i32, Option<Sheet>)>,
    /// Where a drag on the A–Z rail or scroll bar began (y), while it lasts.
    sbar: Option<i32>,
    /// The letter the A–Z rail last showed in the toast, so a drag says each letter once.
    rail_letter: Option<u8>,
    /// The song the sheet is about.
    about: i64,
    /// Its first row still to come, when the sheet was opened in Up Next (`song_ui::acts`).
    up_at: Option<usize>,
    /// The collection the item sheet is about.
    item: item_ui::Held,
    joins: glue_ui::Joins,
    /// The Play for… page's choices and list.
    play_for: play_for_ui::PlayFor,
    related_request: Option<(i64, u64)>,
    /// What the held song can be kept with (`glue_ui`).
    offer: Option<glue_ui::Offer>,
    page: Built,
    page_scroll: i32,
    /// The smart playlist's rules page.
    rules: crate::smart::Draft,
    typed: Typed,
    /// Search's results, for this library and these words.
    found: ((usize, String), Vec<cinder_ui::search::Hit>),
    type_scroll: i32,
    pub search_on: bool,
    /// The songs the playlist sheet adds, and its scroll.
    adding: Vec<i64>,
    pick_scroll: i32,
    /// The Cover sheet's second list: the pictures it can use (`None` = the first list).
    cover_pictures: Option<Vec<std::path::PathBuf>>,
    /// The words as laid out (for which lyrics, at which size), the line shown, and whether the
    /// list follows the song.
    words: Option<(usize, Size, lyr5::Laid)>,
    line: Option<usize>,
    follow: bool,
    /// The settings change last put to use, and what it set. None: a test that does without.
    prefs_rev: Option<u64>,
    night: bool,
    the: bool,
    started: bool,
    /// The settings row that was tapped once and asks (while `sure` runs).
    asking: Option<usize>,
    /// The last message the backend sent that was shown.
    said: u64,
    /// Playlists made when the one being made was named (`Snapshot::made`).
    making: Option<u64>,
    /// What a tap asked the backend for; `lib.rs` sends them.
    pub cmds: Vec<Cmd>,
    /// Up Next's list, shared with the shell's calls.
    queue: Arc<Mutex<Queue>>,
    /// The queue change last drawn, and the text of its time left.
    drawn_rev: u64,
    left: (u64, String),
    up_scroll: i32,
    up_drag: Option<up5::Drag>,
    /// The drag began with a hold, not on the grip: lifted unmoved it opens the song's actions.
    held: bool,
    reorder_y: i32,
    /// A − or + of the Clock page held down (`step_ui.rs`).
    stepping: Option<step_ui::Held>,
    sure: Option<Instant>,
    /// Delete on Song info or Album info was tapped once and asks (for [`SURE`]).
    del: Option<Instant>,
    toast: Option<(String, Instant)>,
    /// The toast carries Undo for the playing song's tap (owner 12-07).
    toast_undo: bool,
    /// The queue card, the row following the finger and the Up Next count.
    fx: queue_fx::Fx,
    pub lib: lib5::State,
    /// Each view's own sort and filter, kept while another view shows (`View::ALL`'s order).
    views: [lib5::State; 5],
    order: lib5::Order,
    /// How far the genre picker is scrolled, px.
    genre_scroll: i32,
    /// How far the Places sheet is scrolled, px; opening it resets this.
    places_scroll: i32,
    /// Momentum after a drag, px/s; [`Ui::tick`] spends it.
    fling_v: f32,
    /// The bars and the A–Z rail that go and come with a scroll.
    hide: cinder_ui::hide5::Hide,
    last_tick: Option<std::time::Instant>,
    /// The snapshot last drawn: what a tap acts on.
    pub(crate) snap: std::sync::Arc<Snapshot>,
    /// Hold is on: the lock screen, and no touch.
    locked: bool,
    /// The slider in the finger's hand, and the writes its last move makes.
    sliding: Option<usize>,
    slide_saves: Vec<crate::settings::Save>,
    slide_act: i32,
    /// The Bluetooth change last drawn.
    bt_rev: u64,
    wifi_rev: u64,
    /// FM's, USB-DAC's and Internet radio's revs, summed: either moving repaints.
    live_rev: u64,
    /// What makes the sound when it is not the library (`live.rs`).
    live: crate::live::Source,
    /// The Wi-Fi page on screen: its rows and their layout.
    laid: Option<(Size, Vec<cinder_ui::set5::Row>, cinder_ui::set5::Laid)>,
    /// Its search was opened here, and ends when its page is left.
    searching: bool,
    /// When the volume last moved: its readout shows for a moment.
    vol_at: Option<Instant>,
    /// The seek bar in the finger's hand, 0..1.
    scrub: Option<f32>,
    /// A tapped timed lyric, in ms: `scrub_end` hands it to the shell once.
    lyric_seek: Option<i32>,
    /// The covers asked for, so each is asked for once.
    asked: [Option<Want>; SLOTS],
    /// The Shelf is being edited.
    shelf_edit: bool,
    /// A theme on trial since then (`theme_ui`), and the seconds its bar last showed.
    trial: Option<Instant>,
    /// It is tried for Night, so it is drawn in Night's colours.
    trial_night: bool,
    trial_shown: u32,
    /// The Accent page's colour before the first tap there (`theme_ui`).
    accent_was: Option<String>,
    /// A theme changed then: the freed heap goes back to the system a second later (`theme_ui`).
    trim_at: Option<Instant>,
    /// The themes and palettes last put to use.
    looks_seen: Arc<crate::looks::Looks>,
    /// The cover placeholder for (song, px), baked once: at 432 px it is past `art`'s cache and
    /// cost ~30 ms a frame drawn fresh.
    cover: Option<(String, i32, cinder_ui::art::Image)>,
    /// The style's name is showing since then (it changed), and when the visualiser last drew.
    viz_label: Option<Instant>,
    viz_at: Instant,
    /// When the visualiser's last frame was due, on `ear_clock::now_us`.
    viz_due_us: i64,
}

impl Ui {
    pub fn new(sink: Option<Sink>, queue: Arc<Mutex<Queue>>) -> Ui {
        lib5::set_top_bar(false);
        Ui {
            sink,
            canvas: Canvas::new(),
            fonts: FontSet::load(),
            theme: Theme::day(),
            drawn: u64::MAX,
            dirty: true,
            slides_at: None,
            pulse: None,
            bars: None,
            moving_bars: true,
            ring: None,
            size: Size::default(),
            np_cover: Default::default(),
            tools: Tool::DEFAULT.to_vec(),
            sheet: None,
            screen: Screen::NowPlaying,
            trail: Vec::new(),
            sbar: None,
            rail_letter: None,
            about: 0,
            up_at: None,
            item: Default::default(),
            joins: Default::default(),
            play_for: Default::default(),
            related_request: None,
            offer: None,
            page: Built::default(),
            page_scroll: 0,
            rules: Default::default(),
            typed: Typed::default(),
            found: Default::default(),
            type_scroll: 0,
            search_on: false,
            adding: Vec::new(),
            pick_scroll: 0,
            cover_pictures: None,
            words: None,
            line: None,
            follow: true,
            prefs_rev: Some(0),
            night: false,
            the: false,
            started: false,
            asking: None,
            said: 0,
            making: None,
            cmds: Vec::new(),
            queue,
            drawn_rev: 0,
            left: (u64::MAX, String::new()),
            up_scroll: 0,
            up_drag: None,
            held: false,
            reorder_y: 0,
            stepping: None,
            sure: None,
            del: None,
            toast: None,
            toast_undo: false,
            fx: Default::default(),
            lib: {
                let mut st = lib5::State::default();
                st.set_view(View::ALL[0]);
                st
            },
            views: View::ALL.map(|view| {
                let mut st = lib5::State::default();
                st.set_view(view);
                st
            }),
            order: lib5::Order::default(),
            genre_scroll: 0,
            places_scroll: 0,
            fling_v: 0.0,
            hide: Default::default(),
            last_tick: None,
            snap: Default::default(),
            locked: false,
            sliding: None,
            slide_saves: Vec::new(),
            slide_act: 0,
            bt_rev: 0,
            wifi_rev: 0,
            live_rev: 0,
            live: (0, false),
            searching: false,
            vol_at: None,
            scrub: None,
            lyric_seek: None,
            asked: [None; SLOTS],
            shelf_edit: false,
            trial: None,
            trim_at: None,
            trial_night: false,
            trial_shown: 0,
            accent_was: None,
            looks_seen: Default::default(),
            cover: None,
            laid: None,
            viz_label: None,
            viz_at: Instant::now(),
            viz_due_us: 0,
        }
    }

    pub fn draw(&mut self, s: &std::sync::Arc<Snapshot>) {
        // The status bar's size and signs are one per process (`cinder_ui::scale`, `chrome`), and
        // the player has one screen. Tests draw on many threads, so they take turns.
        #[cfg(test)]
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        #[cfg(test)]
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        // Take this before reading the sender. Art arriving during draw needs another frame.
        self.wifi_rev = crate::wifi::rev();
        let s = &crate::live::view(s, self.live);
        self.snap = s.clone();
        self.apply_prefs();
        if !matches!(self.screen, Screen::Wifi(_)) {
            self.laid = None;
        }
        self.q().sync_keys(&s.library.songs);
        self.refresh_joins();
        self.settle_bt();
        if let Screen::Page(kind) = &self.screen {
            if *kind == Kind::PlayFor {
                let pf = &self.play_for;
                self.page.update_with(pf.rev(), s, || pf.build(s));
            } else {
                if let Kind::Mix(crate::moods::Mix::Similar(id)) = kind {
                    if s.moods.contains(*id)
                        && !s.related.iter().any(|(key, _)| key == id)
                        && self.related_request != Some((*id, s.mood_rev))
                    {
                        self.cmds.push(Cmd::Similar(*id));
                        self.related_request = Some((*id, s.mood_rev));
                    }
                }
                self.page.update(kind, s);
            }
            let label = self.delete_label();
            self.page.set_delete(label);
            let max = self.page_max();
            self.page_scroll = self.page_scroll.clamp(0, max);
        }
        if s.say.0 != self.said {
            self.said = s.say.0;
            self.say(&s.say.1);
        }
        // The + in Playlists: its new list opens, empty, where Add songs is.
        if self.making.is_some_and(|n| n != s.made.0) {
            self.making = None;
            if self.screen == Screen::Library {
                self.go(Screen::EditList(s.made.1));
            }
        }
        match self.screen {
            Screen::UpNext | Screen::EditList(_) => self.settle_up_next(),
            Screen::Search => self.settle_search(s),
            Screen::Lyrics => self.settle_lyrics(s),
            _ => {}
        }
        let v = self.np();
        let edge = np5::cover_edge(v);
        self.want(Slot::Now, s.now_id, edge);
        let page = matches!(self.screen, Screen::Page(_));
        let song = self.page.cover_want().filter(|_| page);
        self.want(Slot::Page, song, page5::hero(self.size));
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
        // The visualiser's frame, held while Now Playing is drawn from it.
        let vz = self.viz_shown().then(crate::viz::lock);
        let vsig = vz.as_ref().map(|g| g.sig.view());
        let mut np = now_playing(s);
        if let Some(g) = &vz {
            np.viz_size = match crate::viz::over() {
                true => np5::viz::OVER,
                false => np5::viz::ON,
            };
            np.viz_kind = crate::viz::kind();
            np.viz_levels = Some(&g.levels[..]).filter(|l| !l.is_empty());
            np.viz_peaks = Some(&g.peaks[..]).filter(|l| !l.is_empty());
            np.viz_sig = vsig.as_ref();
        }
        let vfade = vz.as_ref().and_then(|_| self.viz_label_fade());
        // A file that is not in the library asks for no cover, and must not keep the last one's.
        let real = s.covers[0]
            .as_ref()
            .filter(|c| Some(c.0) == self.asked[0] && Some(c.0.song) == s.now_id);
        np.art_full = match real {
            Some((_, img)) => Some(img),
            None => self.cover.as_ref().map(|c| &c.2),
        };
        let here = (self.sheet == Some(Sheet::Shelf))
            .then(|| self.here())
            .flatten();
        let now_album = s.now_id.and_then(|id| s.song(id)).map_or(0, |r| r.album_id);
        let q = self.queue.lock().unwrap();
        self.drawn_rev = q.rev;
        (np.shuffle, np.repeat) = (q.shuffle, q.repeat);
        np.lyrics = LYRICS_CHIP && s.lyrics.is_some();
        np.liked = s.now_id.is_some_and(|id| s.liked.contains(&id));
        // Not every theme shows the album: the lookup is skipped where none of its sizes does.
        let album = (np5::shows_album() && now_album != 0)
            .then(|| crate::pages::find_album(s, now_album, "").map(|a| a.name.as_str()))
            .flatten();
        let theirs = match self.live.0 {
            cinder_ui::live::AIRPLAY if np5::shows_album() => crate::airplay::names().album,
            0 if np5::shows_album() && crate::servers::on() => crate::servers::album(),
            _ => String::new(),
        };
        np.album = album.unwrap_or(&theirs);
        // Ids under zero are no album's: a sent cover for the return bar and lock screen.
        let sent = (self.cover.as_ref())
            .filter(|c| {
                crate::servers::has_cover(&c.0)
                    || (self.live.0 == cinder_ui::live::AIRPLAY && c.0.starts_with("airplay "))
            })
            .map(|c| (crate::servers::cover_id(&c.0), &c.2));
        // The lock shows today, and so does a theme with a clock band (Clock) or its own words.
        let date = (self.locked || np5::shows_date())
            .then(today)
            .unwrap_or_default();
        np.date = &date;
        let now = lib5::Playing {
            id: s.now_id,
            title: &s.title,
            artist: &s.artist,
            art: &s.art,
            album: now_album,
            cover: sent,
            playing: s.playing,
            ends: v.ends,
            elapsed: &s.elapsed,
            progress: s.progress,
            up_new: self.fx.badge,
        };
        let scrub = self.scrub.map(|at| {
            let ms = (at * s.total_ms as f32) as i64;
            let time = cinder_core::library::fmt_time;
            let left = format!("-{}", time(s.total_ms as i64 - ms));
            (at, time(ms), left)
        });
        if let Some((at, done, left)) = &scrub {
            (np.progress, np.elapsed, np.remaining) = (*at, done, left);
        }
        // Look ▸ Top bar: every screen but the lock screen moves down under the status bar.
        lib5::set_top_bar(crate::settings::flag("v5_top_bar", false) && !self.locked);
        // Adjust ▸ Cover tint: Now Playing only, status bar included, so the rest of the player keeps
        // its palette (v0.4's rule).
        let np_here = self.screen == Screen::NowPlaying && !self.locked;
        let tint = real
            .and_then(|r| r.1.tint())
            .filter(|_| np_here && on(Key::Tint));
        let tinted = tint.map(|col| self.theme.tinted(col));
        let (c, t, f) = (
            &mut self.canvas,
            tinted.as_ref().unwrap_or(&self.theme),
            &self.fonts,
        );
        cinder_ui::look::clear_page(c, t, 0, cinder_ui::canvas::H as i32);
        // The return bar is in its place, but for the lists that `fit` it below.
        cinder_ui::hide5::set_bar(0);
        cinder_ui::scale::set_big_bar(self.size == Size::Huge);
        self.ring = ring(s.lib == LoadState::Loading);
        let busy = self.ring.map(|step| step as f32 / 8.0);
        cinder_ui::chrome::set_charge(crate::device::charge(), pulse_dim());
        set_link();
        let sleep = Sleep::get();
        let words = match sleep {
            Sleep::Off => String::new(),
            Sleep::SongEnd => cinder_ui::i18n::text("END").to_string(),
            Sleep::At(_) => format!("{}m", sleep.minutes()),
        };
        let bar = |c: &mut Canvas| {
            let (clock, badge, batt) = (np.clock, np.badge, np.battery);
            cinder_ui::chrome::status_bar5(c, t, f, clock, badge, batt, busy, Some(&words))
        };
        bar(c);
        cinder_ui::scale::set_big_bar(false);
        let next = q.next().first().and_then(|id| s.song(*id));
        let place = np5::Place {
            n: q.idx + 1,
            count: q.list.len(),
            next: next.map_or("", |r| &r.title),
        };
        if self.locked {
            let song = cinder_ui::lock5::Song {
                now: &np,
                place,
                album: now_album,
                // Ids under zero are no album's: this one is the song's own cover.
                cover: real.map(|(w, img)| (-w.song - 1_000_000, &**img)).or(sent),
            };
            cinder_ui::lock5::render(c, t, f, &s.thumbs, self.size, &song);
        } else if self.screen == Screen::Library {
            self.lib.search = self.search_on;
            let mut src = lib5::Src {
                lib: &s.library,
                thumbs: &s.thumbs,
                liked: &s.liked,
                playlists: &s.playlists,
                grid: &s.grid,
                joined: &[],
            };
            let rows = self.order.update(&src, &self.lib);
            let joined = match self.lib.view {
                lib5::View::Songs => self
                    .joins
                    .songs(rows.iter().map(|&i| s.library.songs[i].object_id)),
                _ => Vec::new(),
            };
            src.joined = &joined;
            let max = lib5::max_scroll(self.size, &self.lib, rows.len());
            self.lib.scroll_px = self.lib.scroll_px.clamp(0, max);
            self.hide.fit(self.lib.scroll_px, max, self.size);
            (self.lib.up, self.lib.rail) = (self.hide.chips(), self.hide.shade());
            if let Some((albums, edge)) = lib5::grid_wants(&src, rows, &self.lib, self.size) {
                self.cmds.push(Cmd::GridWant(albums, edge));
            }
            lib5::render(c, t, f, &src, rows, &self.lib, self.size, &now);
        } else if self.screen == Screen::UpNext {
            let mut u = up_view(self.size, &q, self.up_scroll, self.up_drag, &self.left.1);
            u.sure = self.sure.is_some();
            (u.joined, u.now_joined) = (&self.joins.up, self.joins.now);
            let row = |id: i64| s.song(id);
            up5::render(c, t, f, &s.thumbs, &row, &u, &now);
        } else if let Screen::Page(_) = self.screen {
            let mut p = page_view(self.size, &self.page, self.page_scroll);
            p.joined = &self.joins.page;
            // An empty list wants no cover: not the last page's either.
            let real = s.covers[1].as_ref().filter(|c| Some(c.0) == self.asked[1]);
            p.cover = real
                .filter(|_| self.page.cover_want().is_some())
                .map(|c| &*c.1);
            let l = page5::lay(f, t, &p);
            self.hide
                .fit(self.page_scroll, l.max_scroll(self.size), self.size);
            if matches!(self.screen, Screen::Page(Kind::Album(..))) {
                p.rail = self.hide.shade();
            }
            page5::render(c, t, f, &s.thumbs, &|id| s.song(id), &p, &l, &now);
        } else if let Screen::EditList(id) = self.screen {
            let ids = list_ids(s, id);
            let name = list_name(s, id);
            let mut u = list_view(self.size, &ids, &name, self.up_scroll, self.up_drag);
            u.sure = self.sure.is_some();
            u.joined = &self.joins.up;
            let row = |id: i64| s.song(id);
            up5::render(c, t, f, &s.thumbs, &row, &u, &now);
        } else if self.screen == Screen::Lyrics {
            let l = self.words.as_ref().map(|w| &w.2);
            let (z, at) = (self.size, self.page_scroll);
            lyr5::render(c, t, f, &s.thumbs, z, l, self.line, at, &now);
        } else if let Screen::Sound(p) = self.screen {
            let (mut rows, _) = crate::sound::rows(p);
            if let Some(r) = self.sure.and(self.asking).and_then(|i| rows.get_mut(i)) {
                // Delete, tapped once.
                r.sub = cinder_ui::i18n::text("Tap again to delete").into();
                r.kind = cinder_ui::set5::Kind::Act(true);
            }
            let l = cinder_ui::set5::lay(f, t, self.size, &rows);
            let max = l.max_scroll(self.size);
            self.page_scroll = self.page_scroll.clamp(0, max);
            self.hide.fit(self.page_scroll, max, self.size);
            let (z, at) = (self.size, self.page_scroll);
            let title = crate::sound::title(p);
            cinder_ui::set5::render(c, t, f, &s.thumbs, z, title, &rows, &l, at, &now);
        } else if let Screen::Bt(p) = self.screen {
            let (rows, _) = crate::bt::rows(p, self.sure.and(self.asking));
            let l = cinder_ui::set5::lay(f, t, self.size, &rows);
            let max = l.max_scroll(self.size);
            self.page_scroll = self.page_scroll.clamp(0, max);
            self.hide.fit(self.page_scroll, max, self.size);
            let (z, at) = (self.size, self.page_scroll);
            let title = crate::bt::title(p);
            cinder_ui::set5::render(c, t, f, &s.thumbs, z, title, &rows, &l, at, &now);
        } else if self.screen == Screen::Usb {
            let rows = crate::usb::rows();
            let l = cinder_ui::set5::lay(f, t, self.size, &rows);
            let (z, title) = (self.size, crate::usb::title());
            cinder_ui::set5::render(c, t, f, &s.thumbs, z, title, &rows, &l, 0, &now);
        } else if matches!(self.screen, Screen::Fm | Screen::UsbDac | Screen::Books) {
            let (rows, title) = match self.screen {
                Screen::Fm => (crate::fm::rows().0, crate::fm::title()),
                Screen::Books => (crate::books::rows(&s.library).0, crate::books::title()),
                _ => (crate::usbdac::rows().0, crate::usbdac::title()),
            };
            let l = cinder_ui::set5::lay(f, t, self.size, &rows);
            let max = l.max_scroll(self.size);
            self.page_scroll = self.page_scroll.clamp(0, max);
            self.hide.fit(self.page_scroll, max, self.size);
            let (z, at) = (self.size, self.page_scroll);
            cinder_ui::set5::render(c, t, f, &s.thumbs, z, title, &rows, &l, at, &now);
        } else if let Screen::Wifi(p) = self.screen {
            let (rows, _) = crate::wifi::rows(p, self.sure.and(self.asking));
            // Laid out again only when a row changes: a server's folder has 200, and wrapping their
            // words each frame made the scroll stutter. Another screen drops it (a theme's type).
            if !matches!(&self.laid, Some((z, r, _)) if *z == self.size && *r == rows) {
                let l = cinder_ui::set5::lay(f, t, self.size, &rows);
                self.laid = Some((self.size, rows, l));
            }
            let (_, rows, l) = self.laid.as_ref().unwrap();
            let max = l.max_scroll(self.size);
            self.page_scroll = self.page_scroll.clamp(0, max);
            self.hide.fit(self.page_scroll, max, self.size);
            let (z, at) = (self.size, self.page_scroll);
            let title = crate::wifi::title(p);
            cinder_ui::set5::render(c, t, f, &s.thumbs, z, &title, rows, l, at, &now);
        } else if self.screen == Screen::Rules {
            let (rows, _) = crate::smart::rows(&self.rules);
            let l = cinder_ui::set5::lay(f, t, self.size, &rows);
            let max = l.max_scroll(self.size);
            self.page_scroll = self.page_scroll.clamp(0, max);
            self.hide.fit(self.page_scroll, max, self.size);
            let (z, at) = (self.size, self.page_scroll);
            let title = crate::smart::title();
            cinder_ui::set5::render(c, t, f, &s.thumbs, z, title, &rows, &l, at, &now);
        } else if let Screen::Settings(g) = self.screen {
            let (rows, _) = crate::prefs::rows(g, s, self.sure.and(self.asking));
            let l = cinder_ui::set5::settings(f, t, self.size, &rows);
            let max = l.max_scroll(self.size);
            self.page_scroll = self.page_scroll.clamp(0, max);
            self.hide.fit(self.page_scroll, max, self.size);
            let title = crate::prefs::title(g);
            let (z, at) = (self.size, self.page_scroll);
            cinder_ui::set5::render(c, t, f, &s.thumbs, z, title, &rows, &l, at, &now);
        } else if self.screen == Screen::Search {
            let (w, rows) = (&self.typed, &self.found.1);
            type5::search(
                c,
                t,
                f,
                &s.library,
                &s.thumbs,
                self.size,
                w,
                rows,
                self.type_scroll,
                &now,
            );
        } else if let Screen::Name(what) = &self.screen {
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
                    cinder_ui::ui_format!(
                        "Done joins {name}",
                        name = String::from_utf8_lossy(ssid)
                    ),
                ),
            };
            type5::name(
                c,
                t,
                f,
                self.size,
                &self.typed,
                text(title),
                text(hint),
                &note,
            );
        } else {
            np5::render(c, t, f, &np, v, &self.tools);
            np5::render_words(c, t, f, &np, v, place);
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
            let line = sung(s).filter(|_| vz.is_none());
            if let Some(words) = line {
                np5::render_line(c, t, f, v, words);
            }
            if on(Key::NightNext) && vz.is_none() {
                let songs: Vec<(&str, &str)> = (q.next().iter())
                    .filter_map(|id| s.song(*id))
                    .take(3)
                    .map(|r| (r.title.as_str(), r.artist.as_str()))
                    .collect();
                np5::render_next(c, t, f, v, line.is_some(), &songs);
            }
        }
        drop(q);
        self.fx.paint(c, t, f);
        // Every other screen's header has the clock and battery at its right end, or, under
        // Look ▸ Top bar, the status bar above it.
        let typing = matches!(self.screen, Screen::Search | Screen::Name(_));
        if lib5::top_bar() && self.screen != Screen::NowPlaying {
            cinder_ui::widgets::fill_rect(c, 0, 0, cinder_ui::canvas::W as i32, STATUS_H, t.bg);
            bar(c);
        } else if !self.locked && !typing && self.screen != Screen::NowPlaying {
            let st = lib5::Status {
                clock: np.clock,
                battery: np.battery,
                busy,
            };
            lib5::status(c, t, f, self.size, &st);
        }
        match self.sheet {
            Some(Sheet::Actions) => {
                let (kicker, title) = match s.song(self.about) {
                    Some(r) if s.now_id != Some(self.about) => ("SONG", r.title.as_str()),
                    _ => ("THIS SONG", np.title),
                };
                let acts = glue_ui::with_glue(
                    acts(s, self.about, self.up_at.is_some()),
                    self.offer.is_some(),
                );
                let subs: Vec<String> = acts
                    .iter()
                    .map(|a| act_sub(s, self.about, *a, self.offer.as_ref()))
                    .collect();
                let rows: Vec<Row> = acts
                    .iter()
                    .zip(&subs)
                    .map(|(a, sub)| {
                        Row::new(act_word(s, self.about, *a, self.offer.as_ref()))
                            .sub(sub)
                            .icon(Some(act_icon(*a)))
                    })
                    .collect();
                let kicker = cinder_ui::i18n::text(kicker);
                sheet5::song_actions(c, t, f, self.size, kicker, title, &rows);
            }
            Some(Sheet::Places) => {
                let subs = tile_subs(s, &self.queue.lock().unwrap());
                let none = String::new();
                let subs = subs.iter().chain(std::iter::repeat(&none));
                let list = places_list();
                let tiles: Vec<Tile> = tiles()
                    .iter()
                    .chain(&list)
                    .zip(subs)
                    .map(|(&(name, icon), sub)| Tile {
                        name,
                        sub,
                        icon: Some(icon),
                    })
                    .collect();
                sheet5::places(c, t, f, self.size, &tiles, self.places_scroll)
            }
            Some(Sheet::Preview) => Self::draw_preview_sheet(c, t, f, self.size),
            Some(Sheet::Views) => {
                let views = folders_ui::pickable();
                let names: Vec<&str> = views.iter().map(|v| v.name()).collect();
                let sel = views.iter().position(|v| *v == self.lib.view).unwrap_or(0);
                let head = ("", cinder_ui::i18n::text("Show"));
                sheet5::sort(c, t, f, self.size, head, &names, sel, false, None);
            }
            Some(Sheet::Sort) => {
                let v = self.lib.view;
                let avail = v.sorts_for(&s.library);
                let names: Vec<&str> = avail.iter().map(|&i| v.sorts()[i].0).collect();
                let sel = avail.iter().position(|&i| i == self.lib.sort).unwrap_or(0);
                let head = (&*v.name().to_uppercase(), cinder_ui::i18n::text("Sort"));
                sheet5::sort(
                    c,
                    t,
                    f,
                    self.size,
                    head,
                    &names,
                    sel,
                    self.lib.desc,
                    Some(dir_words(self.lib.view)),
                );
            }
            Some(Sheet::Filter) => {
                let kicker = self.lib.view.name().to_uppercase();
                let title = match self.lib.view {
                    View::Folders => "Folders are not filtered",
                    _ => "Filter",
                };
                let head = (&*kicker, cinder_ui::i18n::text(title));
                let g = genre_name(&s.library, self.lib.genre);
                let on = |b| Some(b);
                let rows = match self.lib.view {
                    View::Playlists => vec![
                        sheet5::Switch {
                            label: "Yours",
                            sub: "Playlists you can change on the player",
                            on: on(self.lib.own),
                        },
                        sheet5::Switch {
                            label: "Smart",
                            sub: "Playlists made from rules",
                            on: on(self.lib.smart),
                        },
                    ],
                    // Folders show the drive as it is: the title says so, with no rows.
                    View::Folders => Vec::new(),
                    _ => vec![
                        sheet5::Switch {
                            label: "Liked",
                            sub: "Songs you like",
                            on: on(self.lib.liked),
                        },
                        sheet5::Switch {
                            label: "Hi-Res",
                            sub: "Better than CD: 24-bit, or above 48 kHz",
                            on: on(self.lib.hires),
                        },
                        sheet5::Switch {
                            label: "Genre",
                            sub: &g,
                            on: None,
                        },
                    ],
                };
                sheet5::filter(c, t, f, self.size, head, &rows);
            }
            Some(Sheet::UsbAsk) => {
                let rows = crate::usb::ask_rows();
                let l = cinder_ui::set5::lay_tight(f, t, self.size, &rows);
                let head = ("", crate::usb::ask_title(), "Close");
                sheet5::rows(c, t, f, self.size, head, &rows, &l);
            }
            Some(Sheet::BtPrompt) => {
                if let Some(p) = crate::bt::prompt() {
                    let (rows, _) = crate::bt::prompt_rows(&p);
                    let l = cinder_ui::set5::lay_tight(f, t, self.size, &rows);
                    let head = ("", crate::bt::prompt_title(&p), "Close");
                    sheet5::rows(c, t, f, self.size, head, &rows, &l);
                }
            }
            Some(Sheet::Shelf) => {
                let q = self.queue.lock().unwrap();
                shelf_ui::draw(
                    c,
                    t,
                    f,
                    s,
                    &q,
                    self.size,
                    &self.asked,
                    here,
                    self.shelf_edit,
                );
            }
            Some(Sheet::Refused(i)) => {
                let (title, rows) = Self::refused_rows(s, i as usize);
                let l = cinder_ui::set5::lay_tight(f, t, self.size, &rows);
                let head = ("", &*title, "Close");
                sheet5::rows(c, t, f, self.size, head, &rows, &l);
            }
            Some(sheet @ (Sheet::Quick | Sheet::Power)) => {
                let g = group_of(sheet);
                let (rows, _) = crate::prefs::rows(g, s, None);
                let l = cinder_ui::set5::lay_tight(f, t, self.size, &rows);
                let head = ("", crate::prefs::title(g), "Close");
                sheet5::rows(c, t, f, self.size, head, &rows, &l);
            }
            Some(Sheet::Layout) => layout_ui::draw_layout(c, t, f, self.size, &self.lib),
            Some(Sheet::Cover(id)) => Ui::draw_cover(
                c,
                t,
                f,
                (self.size, &self.snap, self.pick_scroll),
                self.cover_pictures.as_deref(),
                id,
            ),
            Some(Sheet::Item) => Ui::draw_item(c, t, f, self.size, &self.item),
            Some(Sheet::Glue) => {
                let name = |id| s.song(id).map_or("", |r| r.title.as_str());
                let next = self.offer.as_ref().map_or("", |o| name(o.next()));
                let title = format!("{} \u{2192} {next}", name(self.about));
                Ui::draw_glue(c, t, f, self.size, self.offer.as_ref(), &title);
            }
            Some(Sheet::Moods) => mood_ui::draw(c, t, f, self.size),
            Some(Sheet::ShuffleBy) => {
                let by = self.queue.lock().unwrap().by;
                Ui::draw_shuffle_by(c, t, f, self.size, by)
            }
            Some(Sheet::Viz) => {
                let (sel, over) = (crate::viz::chosen(), crate::viz::over());
                let at = (self.pick_scroll, viz_ui::seed());
                sheet5::viz::draw(c, t, f, self.size, sel, over, at);
            }
            Some(Sheet::Tool(i)) => Ui::draw_tool(c, t, f, self.size, i as usize),
            Some(Sheet::Size) => {
                let sel = (self.size == Size::Huge) as usize;
                let text = cinder_ui::i18n::text;
                let names = ["Big, text 130 %", "Huge, text 150 %"];
                let head = ("", text("Size"));
                sheet5::sort(c, t, f, self.size, head, &names, sel, false, None);
            }
            Some(Sheet::Pick) => {
                let items = pick_items(s);
                let rows: Vec<(&str, u32)> = items.iter().map(|i| (i.1.as_str(), i.2)).collect();
                let title = cinder_ui::i18n::text("Add to playlist");
                let none = usize::MAX;
                let head = ("", title);
                sheet5::genres(c, t, f, self.size, head, &rows, none, self.pick_scroll);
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
                    self.size,
                    ("", cinder_ui::i18n::text("Genre")),
                    &rows,
                    sel,
                    self.genre_scroll,
                );
            }
            None => {}
        }
        if self.vol_at.is_some() {
            let level = crate::volume::shown();
            if crate::adjust::on(crate::adjust::Key::Hud) {
                cinder_ui::overlay::volume_minimal(c, t, level)
            } else {
                cinder_ui::overlay::volume5(c, t, f, level, crate::volume::trim_shown())
            }
        }
        let bot = toast_bot(&self.screen, v, self.trial.is_some());
        let carded = self.fx.draw_note(c, t, f, bot);
        Self::draw_preview_card(c, t, f, bot, !carded && self.toast.is_none());
        if let Some((words, _)) = self.toast.as_ref().filter(|_| !carded) {
            if self.toast_undo {
                sheet5::toast_with(c, t, f, bot, words, cinder_ui::i18n::text("Undo"));
            } else {
                sheet5::toast(c, t, f, bot, words);
            }
        }
        self.draw_trial();
    }

    /// How Now Playing is laid out.
    fn np(&self) -> np5::Shown {
        let small = self.theme.night
            && !crate::adjust::on(crate::adjust::Key::NightCover)
            && !np5::small_cover(&cinder_ui::look::active().sizes);
        np5::Shown {
            small,
            ends: self.ends(),
            ..np5::shown(self.size, self.np_cover)
        }
    }

    /// A setting v0.4 keeps under the same key.
    fn keep(&mut self, key: &str, value: u8) {
        let save = crate::settings::set(key, &value.to_string());
        self.cmds.extend(save.map(Cmd::Save));
    }

    pub(crate) fn q(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap()
    }

    /// Hand the shell these songs (object ids) to play from `start`. The shell drops the ones
    /// PlayerService cannot decode (`cinder_uri_undecodable`).
    fn play(&mut self, ids: &[i64], start: usize) -> i32 {
        self.play_at(self.source(), ids, start, &self.snap.clone())
    }

    // A phone selection has no relationship to the page open on the player.
    // Use the current backend snapshot even when the panel is asleep.
    pub(crate) fn phone_action(&mut self, s: &Snapshot, action: cinder_core::remote::Cmd) -> i32 {
        use cinder_core::remote::Cmd as Remote;
        self.dirty = true;
        match action {
            Remote::Play(ids, start) => return self.play_at(None, &ids, start, s),
            Remote::Queue(ids, next) => self.queued(&ids, next, None),
            Remote::Jump(i) if self.q().jump(i, &s.files) => return ACT_PLAY_INDEX,
            Remote::Like => self.cmds.extend(s.now_id.map(Cmd::Like)),
            _ => {}
        }
        ACT_NONE
    }

    fn play_at(
        &mut self,
        place: Option<crate::shelf::Place>,
        ids: &[i64],
        start: usize,
        s: &Snapshot,
    ) -> i32 {
        let (ok, aside, kept) = {
            let mut q = self.q();
            let (ok, aside) = q.play_from(place, ids, start, &s.files);
            let kept = q.take_kept();
            // A live source has the output, so the paused song is started again, at its place.
            let restart = ok && kept && self.live.0 != 0;
            if restart {
                let (at, ms) = (q.idx, q.position_ms());
                q.jump(at, &s.files);
                q.start_at(ms);
            }
            (ok, aside, kept && !restart)
        };
        self.up_scroll = UP_HOME;
        self.say_aside(aside);
        if ok && kept {
            let n = self.q().next().len();
            self.say(&cinder_ui::ui_format!("Playing next — {} songs", n));
            self.toast_undo = true;
        }
        match (ok, kept) {
            // The playing song, tapped: it plays on (a paused one plays), the list is edited in.
            (true, true) if s.playing => ACT_NONE,
            (true, true) => ACT_PLAYPAUSE,
            (true, false) => ACT_PLAY_INDEX,
            (false, _) => ACT_NONE,
        }
    }

    /// ▶: a list made by adding songs to nothing starts here.
    fn play_pause(&mut self) -> i32 {
        if self.ends() {
            return self.end_source();
        }
        if self.live.0 != 0 || crate::servers::on() || crate::receiver::on() {
            return ACT_PLAYPAUSE; // the live source's own (the shell's `live_transport`)
        }
        let mut q = self.q();
        if q.take_armed() && q.jump(0, &self.snap.files) {
            return ACT_PLAY_INDEX;
        }
        ACT_PLAYPAUSE
    }

    /// Next (1) or back (-1): on FM and Internet radio the next saved station, else the shell's
    /// skip.
    fn skip(&mut self, dir: i32) -> i32 {
        if self.ends() {
            return ACT_NONE;
        }
        if self.live.0 == cinder_ui::live::FM {
            let act = crate::fm::step(dir);
            self.cmds
                .extend(crate::fm::due().into_iter().map(Cmd::Save));
            return act.unwrap_or(ACT_NONE);
        }
        if self.live.0 == cinder_ui::live::RADIO {
            return crate::radio::step(dir).unwrap_or(ACT_NONE);
        }
        if dir > 0 {
            ACT_NEXT
        } else {
            ACT_PREV
        }
    }

    pub fn live(&self) -> crate::live::Source {
        self.live
    }

    pub fn set_live(&mut self, live: crate::live::Source) {
        self.dirty |= self.live != live;
        self.live = live;
    }

    /// Ask for a big cover, once per song and size.
    fn want(&mut self, slot: Slot, song: Option<i64>, edge: i32) {
        let w = song.map(|song| Want { slot, song, edge });
        let at = &mut self.asked[slot.index()];
        if w.is_some() && *at != w {
            self.cmds.extend(w.map(Cmd::Want));
            *at = w;
        }
    }

    pub fn say(&mut self, words: &str) {
        self.toast = Some((words.to_string(), Instant::now()));
        self.toast_undo = false;
        self.fx.note = None;
        self.dirty = true;
    }

    /// The toast's foot: where a bottom bar would start.
    fn toast_bot(&self) -> i32 {
        toast_bot(&self.screen, self.np(), self.trial.is_some())
    }

    fn go(&mut self, to: Screen) {
        if to == self.screen {
            return;
        }
        self.type_scroll = 0;
        let from = std::mem::replace(&mut self.screen, to);
        match self.screen {
            Screen::NowPlaying => self.trail.clear(),
            // Back reopens the sheet this was opened from (owner 12-01: Places ▸ Settings ▸ Back
            // shows Places again); a question or a refusal is not reopened.
            _ => {
                let sheet = self
                    .sheet
                    .filter(|s| !matches!(s, Sheet::BtPrompt | Sheet::UsbAsk | Sheet::Refused(_)));
                self.trail.push((from, self.page_scroll, sheet));
            }
        }
        // Folders turned off while the Library was on it: Songs, not a view Show no longer lists.
        if self.screen == Screen::Library && !folders_ui::pickable().contains(&self.lib.view) {
            self.set_view(View::Songs);
        }
        match &self.screen {
            Screen::UpNext | Screen::EditList(_) => {
                self.up_scroll = UP_HOME;
                if self.screen == Screen::UpNext {
                    self.fx.badge = 0;
                }
            }
            Screen::Lyrics => self.follow = true,
            Screen::Page(Kind::Info(id)) => self.cmds.push(Cmd::Info(*id)),
            Screen::Page(k) if pages::wants_extra(k) => self.cmds.push(Cmd::Extra(k.clone())),
            _ => {}
        }
        self.page_scroll = 0;
        self.hide = Default::default();
        (self.fling_v, self.up_drag, self.sure, self.del) = (0.0, None, None, None);
    }

    /// The Library's or album's A–Z rail or scroll bar: scroll to where `y` points on it. Whether (x, y) is
    /// on it decides only when `x` is given. A `tap` is the letters' alone: the thin bar leaves the
    /// rows' "•••" in sight, so a tap there is theirs.
    fn rail_to(&mut self, x: Option<i32>, y: i32, tap: bool) -> bool {
        if matches!(self.screen, Screen::Page(Kind::Album(..))) {
            use cinder_ui::rail5;
            let rail = rail5::for_page(self.size, self.page_max());
            let bounds = rail5::page_area(self.size);
            if tap || x.is_some_and(|x| !rail5::in_rail(&rail, x, y, bounds)) {
                return false;
            }
            let Some(px) = rail5::hit(&rail, bounds, 0, y) else {
                return false;
            };
            (self.page_scroll, self.fling_v, self.dirty) = (px as i32, 0.0, true);
            self.hide.rail_used();
            return true;
        }
        let s = self.snap.clone();
        self.lib.search = self.search_on;
        let src = lib5::Src {
            lib: &s.library,
            thumbs: &s.thumbs,
            liked: &s.liked,
            playlists: &s.playlists,
            grid: &s.grid,
            joined: &[],
        };
        let rows = self.order.update(&src, &self.lib);
        let rail = cinder_ui::rail5::for_list(&src, rows, &self.lib, self.size);
        if x.is_some_and(|x| {
            !cinder_ui::rail5::in_rail(&rail, x, y, cinder_ui::rail5::area(self.size))
        }) {
            return false;
        }
        if tap && matches!(rail, cinder_ui::rail5::Rail::Bar { .. }) {
            return false;
        }
        let letter = cinder_ui::rail5::letter_at(&rail, self.size, y);
        let to = cinder_ui::rail5::scroll_for(&rail, &self.lib, rows.len(), self.size, y);
        // A new touch on the rail says its letter even if it is the last one said.
        if x.is_some() {
            self.rail_letter = None;
        }
        if let Some(l) = letter.filter(|&l| to.is_some() && Some(l) != self.rail_letter) {
            self.rail_letter = Some(l);
            self.say(&(l as char).to_string());
        }
        if let Some(px) = to {
            (self.lib.scroll_px, self.fling_v, self.dirty) = (px, 0.0, true);
            self.hide.rail_used();
        }
        to.is_some()
    }

    /// A touch that starts on the rail: it owns the drag (the shell's scrollbar gesture).
    pub fn sbar_begin(&mut self, x: i32, y: i32) -> bool {
        let here = matches!(self.screen, Screen::Library | Screen::Page(Kind::Album(..)))
            && self.sheet.is_none()
            && !self.locked;
        let on = here && self.hide.rail() && self.rail_to(Some(x), y, false);
        self.sbar = on.then_some(y);
        on
    }

    pub fn sbar_track(&mut self, dy: i32) {
        if let Some(y) = self.sbar {
            self.rail_to(None, y + dy, false);
        }
    }

    pub fn sbar_release(&mut self) {
        self.sbar = None;
    }

    /// Open Places from the top.
    fn open_places(&mut self) {
        (self.sheet, self.places_scroll) = (Some(Sheet::Places), 0);
    }

    /// One screen back; Now Playing is the root.
    fn back(&mut self) {
        (self.screen, self.page_scroll, self.sheet) =
            self.trail.pop().unwrap_or((Screen::NowPlaying, 0, None));
        // The Shelf comes up again as it opens, not with its crosses still on.
        self.shelf_edit = false;
        match &self.screen {
            Screen::Page(Kind::Info(id)) => self.cmds.push(Cmd::Info(*id)),
            Screen::Page(k) if pages::wants_extra(k) => self.cmds.push(Cmd::Extra(k.clone())),
            _ => {}
        }
        self.hide = Default::default();
        (self.fling_v, self.up_drag, self.sure, self.del) = (0.0, None, None, None);
        self.dirty = true;
    }

    /// Up Next's scroll (or an edited playlist's) within its list, a held row's edge scroll, and
    /// the time left.
    fn settle_up_next(&mut self) {
        let (q, snap) = (self.queue.clone(), self.snap.clone());
        let q = q.lock().unwrap();
        if self.left.0 != q.rev {
            self.left = (q.rev, left_text(&snap, q.next()));
        }
        let (ids, name) = (self.list_ids_now(), String::new());
        let mut u = match &ids {
            Some(ids) => list_view(self.size, ids, &name, self.up_scroll, None),
            None => up_view(self.size, &q, self.up_scroll, None, ""),
        };
        if self.up_scroll == UP_HOME {
            u.scroll = u.home();
        }
        if let Some(d) = self.up_drag {
            u.scroll = (u.scroll + u.edge_scroll(d.y)).clamp(0, u.max_scroll());
            self.up_drag = (d.from < u.next.len()).then(|| u.drag_to(d, d.y));
        }
        self.up_scroll = u.scroll.clamp(0, u.max_scroll());
    }

    /// The songs of the playlist being edited; None on Up Next.
    fn list_ids_now(&self) -> Option<Vec<i64>> {
        match self.screen {
            Screen::EditList(id) => Some(list_ids(&self.snap, id)),
            _ => None,
        }
    }

    /// Run `f` on the list screen as drawn: Up Next, or the playlist being edited.
    fn with_up<R>(&self, f: impl FnOnce(&up5::Up) -> R) -> R {
        let q = self.q();
        let ids = self.list_ids_now();
        let mut u = match &ids {
            Some(ids) => list_view(self.size, ids, "", self.up_scroll, None),
            None => up_view(self.size, &q, self.up_scroll, None, ""),
        };
        u.sure = self.sure.is_some();
        f(&u)
    }

    fn up_hit(&self, x: i32, y: i32) -> Option<UpHit> {
        self.with_up(|u| up5::hit(&self.fonts, &self.theme, u, x, y))
    }

    fn on_list(&self) -> bool {
        matches!(self.screen, Screen::UpNext | Screen::EditList(_))
    }

    fn page_max(&self) -> i32 {
        let p = page_view(self.size, &self.page, 0);
        page5::lay(&self.fonts, &self.theme, &p).max_scroll(self.size)
    }

    fn up_max(&self) -> i32 {
        self.with_up(|u| u.max_scroll())
    }

    /// The row under the finger picked up: it owns the contact until it lifts.
    pub fn reorder_begin(&mut self, x: i32, y: i32, hold: bool) -> bool {
        if hold && self.step_hold(x, y) {
            return true;
        }
        if !self.on_list() || self.sheet.is_some() || self.locked {
            return false;
        }
        let d = self.with_up(|u| u.pick_up(x, y, hold));
        self.up_drag = d;
        self.held = hold && d.is_some();
        self.reorder_y = y;
        self.dirty |= d.is_some();
        d.is_some()
    }

    /// `dy`: the finger's whole travel since the row was picked up.
    pub fn reorder_track(&mut self, dy: i32) {
        if let Some(d) = self.up_drag {
            let y = self.reorder_y + dy;
            self.up_drag = Some(self.with_up(|u| u.drag_to(d, y)));
            self.dirty = true;
        }
    }

    pub fn reorder_release(&mut self) {
        self.step_end();
        if let Some(d) = self.up_drag.take() {
            if self.held && self.lifted_in_place(d) {
                self.dirty = true;
                return;
            }
            match self.screen {
                Screen::EditList(id) => {
                    let mut ids = list_ids(&self.snap, id);
                    if d.from != d.to && d.from.max(d.to) < ids.len() {
                        let moved = ids.remove(d.from);
                        ids.insert(d.to, moved);
                        self.edit(Edit::Order(id, ids));
                    }
                }
                _ => self.q().shift(d.from, d.to),
            }
            self.dirty = true;
        }
    }

    /// Something other than the snapshot moved: the queue, a message, a held row.
    pub fn moved(&self) -> bool {
        self.q().rev != self.drawn_rev
            || crate::bt::rev() != self.bt_rev
            || crate::wifi::rev() != self.wifi_rev
            || self.live_rev() != self.live_rev
    }

    /// FM's, USB-DAC's and Internet radio's revs, and on the USB-DAC screen its running time's second.
    fn live_rev(&self) -> u64 {
        let secs = (self.screen == Screen::UsbDac).then(crate::usbdac::secs);
        crate::fm::rev()
            + crate::usbdac::rev()
            + crate::receiver::rev()
            + crate::radio::rev()
            + crate::speakers::rev()
            + crate::servers::rev(self.screen == Screen::NowPlaying)
            + if self.live.0 == cinder_ui::live::AIRPLAY {
                crate::airplay::second()
            } else {
                0
            }
            + secs.unwrap_or(0)
    }

    /// Show another view, with the sort and filter it had last.
    fn set_view(&mut self, v: View) {
        let at = |v: View| View::ALL.iter().position(|w| *w == v).unwrap_or(0);
        // Leaving a folder view puts it back at the top.
        self.views[at(self.lib.view)] = lib5::State {
            folder: None,
            ..self.lib
        };
        self.lib = self.views[at(v)];
        self.lib.scroll_px = 0;
        self.hide = Default::default();
    }

    /// The songs a row stands for, in play order, and the one to start at.
    fn row_songs(&self, k: usize) -> (Vec<i64>, usize) {
        let lib = &self.snap.library;
        let rows = &self.order.rows;
        match self.lib.view {
            View::Folders => self.folder_songs(k),
            View::Songs => (rows.iter().map(|&i| lib.songs[i].object_id).collect(), k),
            View::Albums => {
                let a = lib.albums_flat()[rows[k]];
                (a.track_list.iter().map(|t| t.object_id).collect(), 0)
            }
            View::Playlists => {
                let p = &self.snap.playlists[rows[k]];
                (p.track_list.iter().map(|t| t.object_id).collect(), 0)
            }
            View::Artists => {
                let name = &lib.artists[rows[k]].name;
                let ids = cinder_ui::library::song_order(lib, 5)
                    .into_iter()
                    .filter(|&i| lib.songs[i].group_artist() == name)
                    .map(|i| lib.songs[i].object_id)
                    .collect();
                (ids, 0)
            }
        }
    }

    /// The scope the Library shuffle bar represents.
    fn selection(&self) -> Vec<i64> {
        let lib = &self.snap.library;
        let rows = &self.order.rows;
        match self.lib.view {
            View::Songs => rows.iter().map(|&i| lib.songs[i].object_id).collect(),
            View::Albums => {
                let flat = lib.albums_flat();
                rows.iter()
                    .flat_map(|&i| flat[i].track_list.iter().map(|t| t.object_id))
                    .collect()
            }
            View::Artists => {
                let names: std::collections::HashSet<_> =
                    rows.iter().map(|&j| lib.artists[j].name.as_str()).collect();
                lib.songs
                    .iter()
                    .filter(|r| names.contains(r.group_artist()))
                    .map(|r| r.object_id)
                    .collect()
            }
            View::Folders => self.folder_all(),
            View::Playlists => rows
                .iter()
                .flat_map(|&i| self.snap.playlists[i].track_list.iter())
                .map(|t| t.object_id)
                .collect(),
        }
    }
    fn shuffled(&self) -> Vec<i64> {
        let mut ids = self.selection();
        self.q().deal_ids(&mut ids, self.source().as_ref());
        ids
    }

    /// A vertical drag: the list on screen follows the finger, and what hides with it does.
    pub fn drag(&mut self, dy: i32) {
        let at = |s: &Ui| s.lib.scroll_px + s.page_scroll;
        let before = at(self);
        self.drag_by(dy);
        self.hide.scrolled(at(self) - before, self.size);
    }

    fn drag_by(&mut self, dy: i32) {
        if self.locked {
            return;
        }
        if self.sheet == Some(Sheet::Places) {
            let max = sheet5::places_max_scroll(self.size, tiles().len() + places_list().len());
            self.places_scroll = (self.places_scroll + dy).clamp(0, max);
            self.dirty = true;
            return;
        }
        if self.sheet == Some(Sheet::Genre) {
            let max = sheet5::genre_max_scroll(genre_items(&self.snap.library).len());
            self.genre_scroll = (self.genre_scroll + dy).clamp(0, max);
            self.dirty = true;
            return;
        }
        let max = match self.sheet {
            Some(Sheet::Cover(id)) => Some(sheet5::genre_max_scroll(self.cover_rows(id))),
            Some(Sheet::Pick) => Some(sheet5::genre_max_scroll(pick_items(&self.snap).len())),
            Some(Sheet::Viz) => Some(sheet5::viz::max_scroll()),
            _ => None,
        };
        if let Some(max) = max {
            self.pick_scroll = (self.pick_scroll + dy).clamp(0, max);
            self.dirty = true;
            return;
        }
        if self.screen == Screen::Search && self.sheet.is_none() {
            self.drag_search(dy);
            return;
        }
        if self.on_list() && self.sheet.is_none() {
            self.up_scroll = (self.up_scroll + dy).clamp(0, self.up_max());
            self.dirty = true;
            return;
        }
        if (&self.screen, self.sheet) == (&Screen::Lyrics, None) {
            let max = self.words.as_ref().map_or(0, |w| w.2.max_scroll(self.size));
            self.page_scroll = (self.page_scroll + dy).clamp(0, max);
            self.follow &= dy == 0;
            self.dirty = true;
            return;
        }
        if let (Screen::Sound(p), None) = (&self.screen, self.sheet) {
            let (rows, _) = crate::sound::rows(*p);
            let l = cinder_ui::set5::lay(&self.fonts, &self.theme, self.size, &rows);
            self.page_scroll = (self.page_scroll + dy).clamp(0, l.max_scroll(self.size));
            self.dirty = true;
            return;
        }
        if let (Screen::Bt(p), None) = (&self.screen, self.sheet) {
            let (rows, _) = self.bt_rows(*p);
            let l = cinder_ui::set5::lay(&self.fonts, &self.theme, self.size, &rows);
            self.page_scroll = (self.page_scroll + dy).clamp(0, l.max_scroll(self.size));
            self.dirty = true;
            return;
        }
        if let (Screen::Wifi(p), None) = (&self.screen, self.sheet) {
            // The layout `draw` kept: a server's folder has 200 rows, and this runs for every step.
            let max = match &self.laid {
                Some((z, _, l)) if *z == self.size => l.max_scroll(*z),
                _ => {
                    let (rows, _) = self.wifi_rows(*p);
                    cinder_ui::set5::lay(&self.fonts, &self.theme, self.size, &rows)
                        .max_scroll(self.size)
                }
            };
            self.page_scroll = (self.page_scroll + dy).clamp(0, max);
            self.dirty = true;
            return;
        }
        if matches!(self.screen, Screen::Fm | Screen::UsbDac | Screen::Books)
            && self.sheet.is_none()
        {
            let rows = match self.screen {
                Screen::Fm => crate::fm::rows().0,
                Screen::Books => crate::books::rows(&self.snap.library).0,
                _ => crate::usbdac::rows().0,
            };
            let l = cinder_ui::set5::lay(&self.fonts, &self.theme, self.size, &rows);
            self.page_scroll = (self.page_scroll + dy).clamp(0, l.max_scroll(self.size));
            self.dirty = true;
            return;
        }
        if (&self.screen, self.sheet) == (&Screen::Rules, None) {
            let (rows, _) = crate::smart::rows(&self.rules);
            let l = cinder_ui::set5::lay(&self.fonts, &self.theme, self.size, &rows);
            self.page_scroll = (self.page_scroll + dy).clamp(0, l.max_scroll(self.size));
            self.dirty = true;
            return;
        }
        if let (Screen::Settings(g), None) = (&self.screen, self.sheet) {
            self.page_scroll = (self.page_scroll + dy).clamp(0, self.set_max(*g));
            self.dirty = true;
            return;
        }
        if matches!(self.screen, Screen::Page(_)) && self.sheet.is_none() {
            self.page_scroll = (self.page_scroll + dy).clamp(0, self.page_max());
            self.dirty = true;
            return;
        }
        if self.screen == Screen::Library && self.sheet.is_none() {
            let max = lib5::max_scroll(self.size, &self.lib, self.order.rows.len());
            self.lib.scroll_px = (self.lib.scroll_px + dy).clamp(0, max);
            self.dirty = true;
        }
    }

    /// The release velocity of a drag; [`Ui::tick`] carries the list on.
    pub fn fling(&mut self, v: i32) {
        if self.screen != Screen::NowPlaying && self.sheet.is_none() {
            self.fling_v = (v as f32).clamp(-8000.0, 8000.0);
            self.last_tick = None;
        }
    }

    /// A new finger is down: nothing of the last one goes on.
    pub fn stop_fling(&mut self) {
        self.step_end();
        self.fling_v = 0.0;
    }

    /// A title too long for its line slides: whether it is due a frame. What overflowed was said
    /// by the last frame drawn (`widgets::marquee_wait_ms`).
    pub fn title_slides(&mut self) -> bool {
        static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let ms = T0
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis() as u32;
        cinder_ui::widgets::set_marquee_ms(ms);
        if let Some(wait) = cinder_ui::widgets::marquee_wait_ms() {
            self.slides_at = Some(ms.wrapping_add(wait));
        }
        let due = self.slides_at.is_some_and(|at| ms >= at);
        if due {
            self.slides_at = None;
        }
        due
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
        self.trial_tick();
        // The bolt pulses once a second while charging: one repaint per half, none otherwise.
        let pulse =
            (crate::device::charge() == cinder_ui::chrome::Charge::Charging).then(pulse_dim);
        if pulse != self.pulse {
            self.pulse = pulse;
            self.dirty = true;
        }
        // Likewise the ring: a repaint a step, and one to take it down.
        self.dirty |= ring(self.snap.lib == LoadState::Loading) != self.ring;
        let viz_moved = self.viz_tick(dt as u32);
        self.dirty |= self.step_tick();
        self.bars_tick();
        if self.vol_at.is_some_and(|t| t.elapsed() > VOLUME) {
            self.vol_at = None;
            self.dirty = true;
        }
        let timed = self.toast.is_some()
            || self.sure.is_some()
            || self.del.is_some()
            || self.up_drag.is_some();
        let life = if self.toast_undo { TOAST_UNDO } else { TOAST };
        if self.toast.as_ref().is_some_and(|t| t.1.elapsed() > life) {
            self.toast = None;
        }
        if self.sure.is_some_and(|t| t.elapsed() > SURE) {
            self.sure = None;
        }
        if self.del.is_some_and(|t| t.elapsed() > SURE) {
            self.del = None;
        }
        // The frame after the last change still draws, without the message.
        if self.toast.is_none() && self.sure.is_none() && self.del.is_none() && timed {
            self.dirty = true;
        }
        // The line being sung moved on: on Lyrics, and on Now Playing's Lyrics line.
        let sung = self.screen == Screen::NowPlaying && crate::adjust::sung(&self.snap).is_some();
        if self.screen == Screen::Lyrics || sung {
            let l = self.snap.lyrics.as_ref();
            let line = l.and_then(|l| l.current(self.snap.now_ms()));
            self.dirty |= line != self.line;
            self.line = line;
        }
        let fx = self.fx_tick(dt);
        let sliding = self.hide.tick(dt, self.size, self.sbar.is_some()) | fx;
        if self.fling_v == 0.0 {
            // A row held at the list's edge scrolls it on, so every frame draws.
            return self.up_drag.is_some() || viz_moved || sliding;
        }
        let at = |s: &Ui| (s.lib.scroll_px, s.up_scroll, s.page_scroll, s.type_scroll);
        let before = at(self);
        let step = (self.fling_v * dt / 1000.0) as i32;
        self.drag(step);
        self.fling_v *= 0.92f32.powf(dt / 16.7);
        if self.fling_v.abs() < 30.0 || (step != 0 && at(self) == before) {
            self.fling_v = 0.0;
        }
        true
    }

    /// A tap at UI coordinates. Returns a `cinder_action_t` for the shell.
    pub fn tap(&mut self, x: i32, y: i32) -> i32 {
        self.dirty = true;
        if self.locked {
            return ACT_NONE;
        }
        let act = self.tapped(x, y);
        self.leave_scan(act)
    }

    fn tapped(&mut self, x: i32, y: i32) -> i32 {
        // Modal: the computer has the drives, and only Disconnect is live.
        if self.screen == Screen::Usb {
            return self.tap_usb(x, y);
        }
        if self.note_undo(x, y) {
            return ACT_NONE;
        }
        if let Some(act) = self.preview_tap(x, y) {
            return act;
        }
        if self.toast.is_some()
            && self.toast_undo
            && sheet5::toast_action_hit(self.toast_bot(), x, y)
        {
            // Undo: Up Next as it was, the song playing on.
            self.toast = None;
            self.q().undo_kept();
            return ACT_NONE;
        }
        if let Some(act) = self.trial_tap(x, y) {
            return act;
        }
        if let Some(Sheet::Refused(_)) = self.sheet {
            self.sheet = None;
            return ACT_NONE;
        }
        if let Some(sheet) = self.sheet {
            let hit = match sheet {
                Sheet::Actions => sheet5::song_actions_hit(self.size, self.acts_now().len(), y),
                Sheet::Places => sheet5::places_hit(
                    self.size,
                    tiles().len(),
                    places_list().len(),
                    self.places_scroll,
                    x,
                    y,
                ),
                Sheet::Views => {
                    sheet5::sort_hit(self.size, folders_ui::pickable().len(), false, x, y)
                }
                Sheet::Preview => Self::preview_sheet_hit(self.size, x, y),
                Sheet::Sort => {
                    let avail = self.lib.view.sorts_for(&self.snap.library);
                    let hit = sheet5::sort_hit(self.size, avail.len(), true, x, y);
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
                    let lists = self.lib.view == View::Playlists;
                    let n = match self.lib.view {
                        View::Folders => 0,
                        View::Playlists => 2,
                        _ => 3,
                    };
                    match sheet5::filter_hit(n, y) {
                        SheetHit::Item(0) if lists => {
                            self.lib.own = !self.lib.own;
                            self.lib.scroll_px = 0;
                        }
                        SheetHit::Item(1) if lists => {
                            self.lib.smart = !self.lib.smart;
                            self.lib.scroll_px = 0;
                        }
                        SheetHit::Item(0) => {
                            self.lib.liked = !self.lib.liked;
                            self.lib.scroll_px = 0;
                        }
                        SheetHit::Item(1) => {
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
                Sheet::BtPrompt => return self.tap_prompt(x, y),
                Sheet::UsbAsk => return self.tap_usb_ask(x, y),
                Sheet::Refused(_) => return ACT_NONE,
                Sheet::Shelf => return self.tap_shelf(x, y),
                Sheet::Quick | Sheet::Power => return self.tap_rows(sheet, x, y),
                Sheet::Size => {
                    self.tap_size(y);
                    return ACT_NONE;
                }
                Sheet::Layout => {
                    self.tap_layout(x, y);
                    return ACT_NONE;
                }
                Sheet::Cover(id) => {
                    self.tap_cover_sheet(id, y);
                    return ACT_NONE;
                }
                Sheet::Item => return self.tap_item(y),
                Sheet::Glue => return self.tap_glue(y),
                Sheet::Moods => return self.tap_mood_sheet(y),
                Sheet::ShuffleBy => return self.tap_shuffle_by(y),
                Sheet::Tool(i) => {
                    self.tap_tool(i as usize, y);
                    return ACT_NONE;
                }
                Sheet::Viz => {
                    self.tap_viz_sheet(x, y);
                    return ACT_NONE;
                }
                Sheet::Pick => {
                    self.tap_pick(y);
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
                (Sheet::Views, SheetHit::Item(i)) => self.set_view(folders_ui::pickable()[i]),
                (Sheet::Preview, SheetHit::Item(i)) => return self.start_preview(i),
                (Sheet::Actions, SheetHit::Item(i)) => {
                    let act = self.acts_now()[i];
                    if act == Act::Output {
                        self.sheet = None;
                        return self.open_bt(crate::bt::Page::Main);
                    }
                    self.act(act);
                }
                (Sheet::Places, SheetHit::Item(i))
                    if i.checked_sub(tiles().len())
                        .and_then(|j| places_list().get(j).map(|l| l.0))
                        == Some("Moods") =>
                {
                    self.open_moods()
                }
                (Sheet::Places, SheetHit::Item(0)) => self.go(Screen::Library),
                (Sheet::Places, SheetHit::Item(1)) => self.go(Screen::UpNext),
                (Sheet::Places, SheetHit::Item(2)) => {
                    self.go(Screen::Sound(crate::sound::Page::Main));
                }
                (Sheet::Places, SheetHit::Item(3)) => {
                    let act = self.open_bt(crate::bt::Page::Main);
                    self.sheet = None;
                    return act;
                }
                (Sheet::Places, SheetHit::Item(i))
                    if tiles().get(i).map(|t| t.0) == Some("Wi-Fi") =>
                {
                    let act = self.open_wifi(crate::wifi::Page::Main);
                    self.sheet = None;
                    return act;
                }
                (Sheet::Places, SheetHit::Item(i))
                    if i.checked_sub(tiles().len())
                        .and_then(|j| places_list().get(j).map(|l| l.0))
                        == Some("FM radio") =>
                {
                    let act = self.open_fm();
                    self.sheet = None;
                    return act;
                }
                (Sheet::Places, SheetHit::Item(i))
                    if i.checked_sub(tiles().len())
                        .and_then(|j| places_list().get(j).map(|l| l.0))
                        == Some("USB-DAC") =>
                {
                    let act = self.open_usbdac();
                    self.sheet = None;
                    return act;
                }
                (Sheet::Places, SheetHit::Item(i))
                    if i.checked_sub(tiles().len())
                        .and_then(|j| places_list().get(j).map(|l| l.0))
                        == Some("Soundscapes") =>
                {
                    self.go(Screen::Sound(crate::sound::Page::Scapes));
                }
                (Sheet::Places, SheetHit::Item(i))
                    if i.checked_sub(tiles().len())
                        .and_then(|j| places_list().get(j).map(|l| l.0))
                        == Some("Audiobooks") =>
                {
                    let act = self.open_books();
                    self.sheet = None;
                    return act;
                }
                (Sheet::Places, SheetHit::Item(i))
                    if i.checked_sub(tiles().len())
                        .and_then(|j| places_list().get(j).map(|l| l.0))
                        == Some("Preview") =>
                {
                    self.open_preview();
                }
                (Sheet::Places, SheetHit::Item(i))
                    if i.checked_sub(tiles().len())
                        .and_then(|j| places_list().get(j).map(|l| l.0))
                        == Some("Folders") =>
                {
                    let act = self.open_folders();
                    self.sheet = None;
                    return act;
                }
                (Sheet::Places, SheetHit::Item(i))
                    if i.checked_sub(tiles().len())
                        .and_then(|j| places_list().get(j).map(|l| l.0))
                        == Some("Play for…") =>
                {
                    self.open_play_for(None);
                }
                (Sheet::Places, SheetHit::Item(i))
                    if tiles().get(i).map(|t| t.0) == Some("Settings") =>
                {
                    self.go(Screen::Settings(Group::All))
                }
                (Sheet::Places, SheetHit::Item(i))
                    if i.checked_sub(tiles().len())
                        .and_then(|j| places_list().get(j).map(|l| l.0))
                        == Some("Help") =>
                {
                    self.go(Screen::Settings(Group::Help))
                }
                _ => {}
            }
            // ponytail: the other items open screens v0.5 builds in P3-P5; until then they close.
            let sleep = matches!((sheet, hit), (Sheet::Actions, SheetHit::Item(i))
                if self.acts_now().get(i) == Some(&Act::Sleep));
            if hit != SheetHit::Panel && !sleep && self.sheet == Some(sheet) {
                self.sheet = None;
            }
            return ACT_NONE;
        }
        // Look ▸ Top bar: the clock goes to Now Playing, the ☰ opens Places, the bookmark the Shelf.
        if lib5::top_bar() && y < STATUS_H {
            use cinder_ui::chrome::{status_hit, StatusTap};
            match status_hit(x, y) {
                Some(StatusTap::NowPlaying) if self.screen != Screen::NowPlaying => {
                    self.go(Screen::NowPlaying)
                }
                Some(StatusTap::Menu) => self.open_places(),
                Some(StatusTap::Shelf) => {
                    self.open_shelf();
                }
                _ => {}
            }
            return ACT_NONE;
        }
        // The clock goes to Now Playing from anywhere (a gesture v0.4 had and the owner kept).
        let typing = matches!(self.screen, Screen::Search | Screen::Name(_));
        if self.screen != Screen::NowPlaying && !typing && lib5::clock_hit(self.size, x, y) {
            self.go(Screen::NowPlaying);
            return ACT_NONE;
        }
        if self.screen == Screen::Library {
            if self.hide.rail() && self.rail_to(Some(x), y, true) {
                return ACT_NONE;
            }
            let n = self.order.rows.len();
            return match lib5::hit(&self.fonts, &self.theme, self.size, &self.lib, n, x, y) {
                Some(LibHit::View) if self.lib.view == View::Folders && self.folder_up_at(x) => {
                    ACT_NONE
                }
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
                    self.go(Screen::NowPlaying);
                    ACT_NONE
                }
                Some(LibHit::PlayPause) => self.play_pause(),
                Some(LibHit::Row(k)) => match self.lib.view {
                    View::Songs => {
                        let (ids, start) = self.row_songs(k);
                        self.play(&ids, start)
                    }
                    View::Albums => {
                        let a = self.snap.library.albums_flat()[self.order.rows[k]];
                        self.go(Screen::Page(Kind::Album(a.album_id, a.art.clone())));
                        ACT_NONE
                    }
                    View::Artists => {
                        let name = self.snap.library.artists[self.order.rows[k]].name.clone();
                        self.go(Screen::Page(Kind::Artist(name)));
                        ACT_NONE
                    }
                    View::Playlists => {
                        let id = self.snap.playlists[self.order.rows[k]].id;
                        match id {
                            cinder_ui::lib5::NEW_LIST => self.open_rules(None),
                            _ => self.go(Screen::Page(Kind::Playlist(id))),
                        }
                        ACT_NONE
                    }
                    View::Folders => self.tap_folder_row(k),
                },
                Some(LibHit::More(k)) if self.lib.view == View::Folders => {
                    // A subfolder has no •••: its row opens it.
                    match self.lib_song(k) {
                        Some(id) => self.open_actions(id),
                        None => return self.tap_folder_row(k),
                    }
                    ACT_NONE
                }
                Some(LibHit::More(k)) => {
                    let id = self.snap.library.songs[self.order.rows[k]].object_id;
                    self.open_actions(id);
                    ACT_NONE
                }
                Some(LibHit::Shuffle) => {
                    let ids = self.shuffled();
                    self.play(&ids, 0)
                }
                Some(LibHit::New) => {
                    self.name(Naming::New(Vec::new()), "");
                    ACT_NONE
                }
                Some(LibHit::Layout) => {
                    self.sheet = Some(Sheet::Layout);
                    ACT_NONE
                }
                Some(LibHit::Search) if self.search_on => {
                    self.open_search();
                    ACT_NONE
                }
                _ => ACT_NONE,
            };
        }
        if self.screen == Screen::UpNext {
            return self.tap_up_next(x, y);
        }
        match &self.screen {
            Screen::Page(kind) => {
                let kind = kind.clone();
                return self.tap_page(kind, x, y);
            }
            Screen::Settings(g) => {
                let g = *g;
                return self.tap_settings(g, x, y);
            }
            Screen::Sound(p) => {
                let p = *p;
                return self.tap_sound(p, x, y);
            }
            Screen::Rules => return self.tap_rules(x, y),
            Screen::Bt(p) => {
                let p = *p;
                return self.tap_bt(p, x, y);
            }
            Screen::Wifi(p) => {
                let p = *p;
                return self.tap_wifi(p, x, y);
            }
            Screen::Fm => return self.tap_fm(x, y),
            Screen::UsbDac => return self.tap_usbdac(x, y),
            Screen::Books => return self.tap_books(x, y),
            Screen::Lyrics => return self.tap_lyrics(x, y),
            Screen::Search => return self.tap_search(x, y),
            Screen::Name(what) => {
                let what = what.clone();
                return self.tap_name(what, x, y);
            }
            Screen::EditList(id) => {
                let id = *id;
                return self.tap_edit(id, x, y);
            }
            _ => {}
        }
        if self.tap_cover(x, y) {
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
        match np5::layout(
            self.np(),
            LYRICS_CHIP && self.snap.lyrics.is_some(),
            self.tools.len(),
        )
        .hit(x, y)
        {
            Some(Hit::PlayPause) => self.play_pause(),
            // AirPlay and a DLNA controller have no local track. Leave the paused queue and its
            // saved modes intact.
            Some(Hit::Shuffle | Hit::Repeat | Hit::Like)
                if matches!(
                    self.live.0,
                    cinder_ui::live::AIRPLAY | cinder_ui::live::DLNA
                ) =>
            {
                self.say(cinder_ui::i18n::text("Use the sending device"));
                ACT_NONE
            }
            Some(Hit::Shuffle) => {
                let on = {
                    let mut q = self.q();
                    q.toggle_shuffle();
                    q.shuffle
                };
                self.keep("shuffle", on as u8);
                ACT_NONE
            }
            Some(Hit::Repeat) => {
                let now = {
                    let mut q = self.q();
                    q.cycle_repeat();
                    q.repeat
                };
                self.keep("repeat", now);
                ACT_REPEAT
            }
            Some(Hit::Next) => self.skip(1),
            Some(Hit::Prev) => self.skip(-1),
            Some(Hit::Lyrics) => {
                self.go(Screen::Lyrics);
                ACT_NONE
            }
            Some(Hit::Like) => {
                self.cmds.extend(self.snap.now_id.map(Cmd::Like));
                ACT_NONE
            }
            // A live source has no song sheet: the title opens its own screen.
            Some(Hit::Info) if self.live.0 == cinder_ui::live::FM => self.open_fm(),
            Some(Hit::Info) if self.live.0 == cinder_ui::live::USB_DAC => self.open_usbdac(),
            Some(Hit::Info) if self.live.0 == cinder_ui::live::AIRPLAY => {
                self.open_wifi(crate::wifi::Page::AirPlay)
            }
            Some(Hit::Info) if self.live.0 == cinder_ui::live::RADIO => {
                self.open_wifi(crate::wifi::Page::Radio)
            }
            Some(Hit::Info) if self.live.0 == cinder_ui::live::RECEIVER => {
                self.open_bt(crate::bt::Page::Receiver)
            }
            Some(Hit::Info) if crate::servers::on() => self.open_server_folder(),
            Some(Hit::Info) if self.live.0 != 0 => ACT_NONE,
            Some(Hit::Info) => {
                self.open_actions(self.snap.now_id.unwrap_or(0));
                ACT_NONE
            }
            Some(Hit::Toolbar(i)) => {
                match self.tools.get(i as usize) {
                    Some(Tool::Places) => self.open_places(),
                    Some(Tool::Library) => self.go(Screen::Library),
                    Some(Tool::UpNext) => self.go(Screen::UpNext),
                    Some(Tool::Settings) => self.go(Screen::Settings(Group::All)),
                    Some(Tool::Lyrics) => self.go(Screen::Lyrics),
                    Some(Tool::Shelf) => {
                        self.open_shelf();
                    }
                    Some(Tool::Sound) => self.go(Screen::Sound(crate::sound::Page::Main)),
                    Some(Tool::Bluetooth) => return self.open_bt(crate::bt::Page::Main),
                    Some(Tool::Sleep) => {
                        let next = Sleep::get().step();
                        next.set();
                        self.say(&sleep_words(next));
                    }
                    _ => {}
                }
                ACT_NONE
            }
            _ => ACT_NONE,
        }
    }

    /// A finger down on Now Playing's seek bar; a song of unknown length has nowhere to go.
    pub fn scrub_hit(&mut self, x: i32, y: i32) -> bool {
        if self.slide_begin(x, y) {
            return true;
        }
        let layout = np5::layout(
            self.np(),
            LYRICS_CHIP && self.snap.lyrics.is_some(),
            self.tools.len(),
        );
        let on = self.screen == Screen::NowPlaying
            && !self.locked
            && self.sheet.is_none()
            && self.snap.total_ms > 0
            && layout.grabs(x, y);
        if on {
            self.scrub_to(x, y);
        }
        on
    }

    pub fn scrub_to(&mut self, x: i32, y: i32) -> i32 {
        if self.sliding.is_some() {
            self.slide_to(x, y);
            return -1;
        }
        let rail = np5::layout(
            self.np(),
            LYRICS_CHIP && self.snap.lyrics.is_some(),
            self.tools.len(),
        )
        .rail;
        let at = rail.fraction(x);
        self.scrub = Some(at);
        self.dirty = true;
        (at * self.snap.total_ms as f32) as i32
    }

    /// The finger lifted: where to, in ms, or -1.
    pub fn scrub_end(&mut self) -> i32 {
        self.dirty = true;
        if let Some(ms) = self.lyric_seek.take() {
            return ms;
        }
        self.slide_end();
        let total = self.snap.total_ms as f32;
        self.scrub.take().map_or(-1, |at| (at * total) as i32)
    }

    /// The words of the song playing, the line it is on, and the scroll that shows it.
    fn settle_lyrics(&mut self, s: &Snapshot) {
        let key = s.lyrics.as_ref().map(|l| Arc::as_ptr(l) as usize);
        if self.words.as_ref().map(|w| (w.0, w.1)) != key.map(|k| (k, self.size)) {
            self.words = s.lyrics.as_ref().zip(key).map(|(l, k)| {
                let laid = lyr5::lay(&self.fonts, &self.theme, self.size, l);
                (k, self.size, laid)
            });
            (self.page_scroll, self.follow) = (0, true);
        }
        self.line = s.lyrics.as_ref().and_then(|l| l.current(s.now_ms()));
        if let (true, Some(i), Some(w)) = (self.follow, self.line, &self.words) {
            self.page_scroll = w.2.follow(self.size, i);
        }
    }

    fn tap_lyrics(&mut self, x: i32, y: i32) -> i32 {
        let l = self.words.as_ref().map(|w| &w.2);
        match lyr5::hit(self.size, l, self.page_scroll, x, y) {
            Some(LyrHit::Back) => self.back(),
            Some(LyrHit::Return) => self.go(Screen::NowPlaying),
            Some(LyrHit::PlayPause) => return self.play_pause(),
            Some(LyrHit::Line(i)) => {
                self.follow = true;
                let at = self
                    .snap
                    .lyrics
                    .as_ref()
                    .and_then(|l| l.lines.get(i))
                    .and_then(|line| line.at_ms);
                if let Some(ms) =
                    at.filter(|&ms| self.snap.total_ms > 0 && ms < self.snap.total_ms as u32)
                {
                    self.lyric_seek = Some(ms as i32);
                    return ACT_LYRIC_SEEK;
                }
            }
            None => {}
        }
        ACT_NONE
    }

    fn page_hit(&self, x: i32, y: i32) -> Option<PageHit> {
        let p = page_view(self.size, &self.page, self.page_scroll);
        let l = page5::lay(&self.fonts, &self.theme, &p);
        page5::hit(&p, &l, x, y)
    }

    fn tap_page(&mut self, kind: Kind, x: i32, y: i32) -> i32 {
        match self.page_hit(x, y) {
            Some(PageHit::Back) => self.back(),
            Some(PageHit::Return) => self.go(Screen::NowPlaying),
            Some(PageHit::PlayPause) => return self.play_pause(),
            Some(PageHit::Cover) => {
                let info = match &kind {
                    Kind::Album(id, name) => Some(Kind::AlbumInfo(*id, name.clone())),
                    Kind::Artist(name) => Some(Kind::ArtistInfo(name.clone())),
                    Kind::Playlist(id) => Some(Kind::PlaylistInfo(*id)),
                    _ => None,
                };
                if let Some(k) = info {
                    self.go(Screen::Page(k));
                }
            }
            // The same star again clears the rating, as v0.4.
            Some(PageHit::Star(n)) => {
                if let Kind::Info(id) = kind {
                    let n = if self.snap.rating(id) == n { 0 } else { n };
                    self.cmds.push(Cmd::Rate(id, n));
                }
            }
            Some(hit @ (PageHit::Chip(_) | PageHit::Sub)) => {
                let mut songs = self.page.songs.clone();
                let act = match hit {
                    PageHit::Chip(i) => self.page.acts.get(i).copied(),
                    _ => Some(Do::Artist),
                };
                match act {
                    Some(Do::Play) => return self.play(&songs, 0),
                    Some(Do::SaveMix) => self.name(Naming::New(songs), &self.page.title.clone()),
                    Some(Do::Shuffle) => {
                        if let Kind::Mix(m) = kind {
                            return self.start_mix(m, songs);
                        }
                        self.q().deal_ids(&mut songs, self.source().as_ref());
                        return self.play(&songs, 0);
                    }
                    Some(row @ (Do::Next | Do::Later)) => {
                        let label = Some(self.page.title.clone()).filter(|t| !t.is_empty());
                        self.queued(&songs, row == Do::Next, label);
                    }
                    Some(Do::AddTo) => {
                        (self.adding, self.pick_scroll) = (songs, 0);
                        self.sheet = Some(Sheet::Pick);
                    }
                    Some(Do::Like) => self.cmds.extend(songs.first().map(|id| Cmd::Like(*id))),
                    Some(Do::Resume) => return self.resume_book(&kind),
                    Some(Do::Mark) => self.mark_book(&kind),
                    Some(Do::Edit) => match kind {
                        Kind::Playlist(id) | Kind::PlaylistInfo(id) if is_smart_id(id) => {
                            self.open_rules(Some(id))
                        }
                        Kind::Playlist(id) | Kind::PlaylistInfo(id) => {
                            self.go(Screen::EditList(id))
                        }
                        _ => {}
                    },
                    Some(Do::Album | Do::Artist) => {
                        let album = act == Some(Do::Album);
                        let r = songs.first().and_then(|id| self.snap.song(*id));
                        if let Some(r) = r {
                            let kind = match (album, &kind) {
                                (true, _) => pages::album_of(r),
                                // An album's own artist, not its first song's guest.
                                (false, Kind::Album(id, name) | Kind::AlbumInfo(id, name)) => {
                                    Kind::Artist(
                                        pages::find_album(&self.snap, *id, name)
                                            .map_or(r.group_artist(), |a| &a.artist)
                                            .to_string(),
                                    )
                                }
                                _ => Kind::Artist(r.group_artist().into()),
                            };
                            self.go(Screen::Page(kind));
                        }
                    }
                    None => {}
                }
            }
            Some(PageHit::Item(i)) => match self.page.items[i].clone() {
                Item::Song(id, _) => {
                    let songs = self.page.songs.clone();
                    let at = songs.iter().position(|s| *s == id).unwrap_or(0);
                    return self.play(&songs, at);
                }
                Item::Album(id, name, _) => self.go(Screen::Page(Kind::Album(id, name))),
                Item::Tile(..) => return self.open_mood(i),
                Item::Link(..) => match kind {
                    Kind::Info(id) => {
                        self.go(Screen::Page(Kind::Mix(crate::moods::Mix::Similar(id))));
                    }
                    _ => self.go(Screen::Settings(Group::Moods)),
                },
                Item::Delete(_) => return self.tap_delete(),
                Item::Row { .. } | Item::Toggle(..) => return self.tap_book_line(&kind, i, false),
                _ => {}
            },
            Some(PageHit::More(i)) => match self.page.items[i] {
                Item::Song(id, _) => self.open_actions(id),
                Item::Row { .. } => return self.tap_book_line(&kind, i, true),
                _ => {}
            },
            Some(PageHit::Above(hit)) => return self.tap_play_for(hit),
            None => {}
        }
        ACT_NONE
    }

    fn tap_up_next(&mut self, x: i32, y: i32) -> i32 {
        let hit = self.up_hit(x, y);
        if hit != Some(UpHit::Clear) {
            self.sure = None;
        }
        let files = self.snap.files.clone();
        match hit {
            Some(UpHit::Back) => self.back(),
            Some(UpHit::Return | UpHit::Now) => self.go(Screen::NowPlaying),
            Some(UpHit::PlayPause) => return self.play_pause(),
            Some(UpHit::Mix) => {
                self.q().mix();
                self.say(cinder_ui::i18n::text("Mixed"));
            }
            Some(UpHit::Save) => {
                let ids = {
                    let q = self.q();
                    q.list[q.idx..].to_vec()
                };
                self.name(Naming::New(ids), "Up Next");
            }
            // It empties the list, so it asks: the second tap does it.
            Some(UpHit::Clear) if self.sure.take().is_none() => self.sure = Some(Instant::now()),
            Some(UpHit::Clear) => {
                self.q().clear();
                self.say(cinder_ui::i18n::text("Cleared: it is on the Shelf"));
            }
            Some(UpHit::ClearHistory) => {
                self.q().clear_history();
                self.say(cinder_ui::i18n::text("Cleared what you played"));
            }
            Some(UpHit::Remove(k)) => {
                self.q().remove(k);
                self.say(cinder_ui::i18n::text("Removed"));
            }
            Some(UpHit::Row(k)) => {
                let mut q = self.q();
                let i = q.idx + 1 + k;
                if q.jump(i, &files) {
                    return ACT_PLAY_INDEX;
                }
            }
            Some(UpHit::Heard(k)) => {
                let mut q = self.q();
                let id = q.hist.len().checked_sub(k + 1).map(|i| q.hist[i]);
                if let Some(id) = id.filter(|id| q.replay(*id, &files)) {
                    drop(q);
                    let title = self
                        .snap
                        .song(id)
                        .map_or(String::new(), |s| s.title.clone());
                    self.say(&cinder_ui::ui_format!("Playing again — {}", title));
                    return ACT_PLAY_INDEX;
                }
            }
            Some(UpHit::Grip(_) | UpHit::Cover | UpHit::AddSongs) | None => {}
        }
        ACT_NONE
    }

    /// Swapped affects additions only. Off leaves all queue rows still, including at night.
    pub fn swipe(&mut self, dir: i32, x: i32, y: i32) -> i32 {
        if self.sheet.is_some() || self.locked {
            return ACT_NONE;
        }
        if self.screen == Screen::NowPlaying && self.viz_swipe(dir, x, y) {
            return ACT_NONE;
        }
        let swipe = crate::prefs::row_swipe();
        match self.screen {
            Screen::NowPlaying => {
                if let Some((k, _, _)) = self.night_row(y) {
                    if dir < 0 && swipe.is_some() {
                        self.up_swiped(k, false);
                    }
                    return ACT_NONE;
                }
                return self.skip(-dir);
            }
            Screen::Library => {
                let Some(kind) = swipe else { return ACT_NONE };
                let n = self.order.rows.len();
                let hit = lib5::hit(&self.fonts, &self.theme, self.size, &self.lib, n, x, y);
                if let Some(LibHit::Row(k) | LibHit::More(k)) = hit {
                    // A subfolder row does not swipe: it has no songs.
                    let ids = self.lib_swipe_ids(k);
                    self.queued(&ids, kind.plays_next(dir > 0), None);
                }
            }
            Screen::Page(_) => {
                let Some(kind) = swipe else { return ACT_NONE };
                if let Some(PageHit::Item(i) | PageHit::More(i)) = self.page_hit(x, y) {
                    let ids = self.page_swipe_ids(i);
                    self.queued(&ids, kind.plays_next(dir > 0), None);
                }
            }
            Screen::Search
            | Screen::Name(_)
            | Screen::Settings(_)
            | Screen::Rules
            | Screen::Bt(_)
            | Screen::Wifi(_)
            | Screen::Sound(_)
            | Screen::Usb
            | Screen::Fm
            | Screen::UsbDac
            | Screen::Books
            | Screen::Lyrics => {}
            Screen::EditList(_) | Screen::UpNext if swipe.is_none() => {}
            Screen::EditList(id) => {
                if let Some(UpHit::Row(k) | UpHit::Remove(k) | UpHit::Grip(k)) = self.up_hit(x, y) {
                    self.take_out(id, k);
                }
            }
            Screen::UpNext => {
                // Right plays it next, left takes it out (as the canvas).
                if let Some(UpHit::Row(k) | UpHit::Remove(k) | UpHit::Grip(k)) = self.up_hit(x, y) {
                    self.up_swiped(k, dir > 0);
                }
            }
        }
        ACT_NONE
    }

    /// A hardware button.
    pub fn input(&mut self, button: i32) -> i32 {
        match button {
            // Power toggles the screen (cinder.h). Without it a dark screen never came back
            // (51.64 run 3, 11-30): the shell asks, and anything but Sleep does nothing.
            BTN_POWER => ACT_SLEEP,
            // The key can be pressed in a pocket: only the screen's button ends a source.
            BTN_PLAY if self.ends() => ACT_NONE,
            BTN_PLAY => self.play_pause(),
            BTN_NEXT => self.skip(1),
            BTN_PREV => self.skip(-1),
            BTN_VOLUP | BTN_VOLDOWN if crate::speakers::volume(self, button == BTN_VOLUP) => {
                ACT_NONE
            }
            BTN_VOLUP | BTN_VOLDOWN if crate::volume::held() => {
                self.say(cinder_ui::i18n::text("Line out: the volume is fixed"));
                ACT_NONE
            }
            BTN_VOLUP | BTN_VOLDOWN => {
                let moved = crate::volume::step(button == BTN_VOLUP);
                (self.vol_at, self.dirty) = (Some(Instant::now()), true);
                if !moved {
                    // Fine volume: the shell reads the trim by itself.
                    ACT_NONE
                } else if button == BTN_VOLUP {
                    ACT_VOLUP
                } else {
                    ACT_VOLDOWN
                }
            }
            // The computer has the drives: Back (or the shell's unplug) gives them back.
            BTN_BACK if self.screen == Screen::Usb => self.leave_usb_storage(),
            // Hold: the screen answers nothing, the side keys still do.
            _ if self.locked => ACT_NONE,
            BTN_BACK if self.sheet == Some(Sheet::BtPrompt) => {
                // Back is a no: the other device waits for an answer.
                crate::bt::choose(crate::bt::Do::Answer(false), 0).1
            }
            BTN_BACK if self.sheet.is_some() => {
                self.sheet = (self.sheet == Some(Sheet::Genre)).then_some(Sheet::Filter);
                self.dirty = true;
                ACT_NONE
            }
            BTN_BACK if self.screen == Screen::Library && self.folder_up() => ACT_NONE,
            BTN_BACK if self.screen != Screen::NowPlaying => {
                self.back();
                self.leave_scan(ACT_NONE)
            }
            _ => ACT_NONE,
        }
    }
}

fn list_ids(s: &Snapshot, id: i64) -> Vec<i64> {
    let list = s.playlists.iter().find(|p| p.id == id);
    list.map_or(Vec::new(), |p| {
        p.track_list.iter().map(|t| t.object_id).collect()
    })
}

fn list_name(s: &Snapshot, id: i64) -> String {
    let list = s.playlists.iter().find(|p| p.id == id);
    list.map_or(String::new(), |p| p.name.clone())
}

/// "New playlist", then the ones the player can change: (id, name, songs).
fn pick_items(s: &Snapshot) -> Vec<(Option<i64>, String, u32)> {
    let new = cinder_ui::i18n::text("New playlist").to_string();
    let mine = s.playlists.iter().filter(|p| p.user);
    std::iter::once((None, new, 0))
        .chain(mine.map(|p| (Some(p.id), p.name.clone(), p.tracks)))
        .collect()
}

/// A playlist being edited, as `up5` draws it.
fn list_view<'a>(
    size: Size,
    ids: &'a [i64],
    name: &'a str,
    scroll: i32,
    drag: Option<up5::Drag>,
) -> up5::Up<'a> {
    up5::Up {
        size,
        now: None,
        next: ids,
        hist: &[],
        left: "",
        scroll,
        drag,
        sure: false,
        list: Some(name),
        joined: &[],
        now_joined: false,
        again: false,
    }
}

fn group_of(s: Sheet) -> Group {
    match s {
        Sheet::Power => Group::Power2,
        _ => Group::Quick,
    }
}

/// Up Next as `up5` draws it, from the queue.
fn up_view<'a>(
    size: Size,
    q: &'a Queue,
    scroll: i32,
    drag: Option<up5::Drag>,
    left: &'a str,
) -> up5::Up<'a> {
    up5::Up {
        size,
        now: q.now(),
        next: q.next(),
        hist: &q.hist,
        left,
        scroll,
        drag,
        sure: false,
        list: None,
        joined: &[],
        now_joined: false,
        again: q.again(),
    }
}

/// "24 songs, 1:32:10": what is still to come after the playing song.
fn left_text(s: &Snapshot, next: &[i64]) -> String {
    if next.is_empty() {
        return String::new();
    }
    let n = lib5::n_songs(next.len());
    let durs = next.iter().map(|id| s.song(*id).map_or("", |r| &r.dur));
    match cinder_ui::library::total_secs(durs) {
        Some(secs) => format!(
            "{n}  {}",
            cinder_core::library::fmt_time(secs as i64 * 1000)
        ),
        None => n,
    }
}

/// The Sort sheet's direction pair: one wording for every sort, as the live player's. Folders only
/// sort by name.
fn dir_words(view: View) -> [&'static str; 2] {
    match view {
        View::Folders => ["A to Z", "Reversed"],
        _ => ["A to Z, newest, most", "Reversed"],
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

/// `up_scroll` before the first frame: the list opens on the playing song (`Up::home`).
const UP_HOME: i32 = -1;

fn page_view(size: Size, b: &Built, scroll: i32) -> Page<'_> {
    Page {
        size,
        head: &b.head,
        title: &b.title,
        sub: &b.sub,
        facts: &b.facts,
        rail: 0,

        links: matches!(
            b.kind(),
            Some(Kind::Album(..) | Kind::Info(_) | Kind::AlbumInfo(..))
        ),
        bottom: matches!(
            b.kind(),
            Some(Kind::Info(_) | Kind::AlbumInfo(..) | Kind::ArtistInfo(_) | Kind::PlaylistInfo(_))
        ),
        round: matches!(b.kind(), Some(Kind::Artist(_) | Kind::ArtistInfo(_))),
        smart: b.smart,
        bare: matches!(b.kind(), Some(Kind::Moods | Kind::Mix(_))),
        cover: None,
        album: b.album,
        art: &b.art,
        stars: b.stars,
        chips: &b.chips,
        items: &b.items,
        joined: &[],
        above: &b.above,
        scroll,
    }
}

fn sleep_words(s: Sleep) -> String {
    let text = cinder_ui::i18n::text;
    match s {
        Sleep::Off => text("Sleep timer off").to_string(),
        Sleep::SongEnd => text("At the end of this song").to_string(),
        Sleep::At(_) => cinder_ui::ui_format!("{n} min left", n = s.minutes()),
    }
}

/// The Places tiles' second lines: what is there now.
fn tile_subs(s: &Snapshot, queue: &Queue) -> Vec<String> {
    let text = cinder_ui::i18n::text;
    let albums = s.library.albums_flat().len() as u32;
    let mut subs = vec![
        cinder_ui::library::n_albums(albums),
        lib5::n_songs(queue.next().len() + queue.now().is_some() as usize),
        crate::sound::summary(),
        crate::bt::tile_sub(),
    ];
    // In step with `tiles`: Wi-Fi is there only where it is installed.
    if crate::wifi::installed() {
        subs.push(crate::wifi::tile_sub());
    }
    subs.push(text("Look, playback").to_string());
    subs
}

/// The Places tiles: name and icon.
const TILES: [(&str, sheet5::Icon); 6] = [
    ("Library", cinder_ui::icons::books),
    ("Up Next", cinder_ui::icons::queue),
    ("Sound", cinder_ui::icons::eq),
    ("Bluetooth", cinder_ui::icons::bt),
    ("Wi-Fi", cinder_ui::icons::wifi),
    ("Settings", cinder_ui::icons::settings),
];
/// [`TILES`], without Wi-Fi where the shell says it is not installed.
fn tiles() -> Vec<(&'static str, sheet5::Icon)> {
    let on = crate::wifi::installed();
    TILES
        .iter()
        .copied()
        .filter(|t| on || t.0 != "Wi-Fi")
        .collect()
}
/// The places after the tiles: a list row in Cinder's own grid, a tile if a theme asks for more.
const LIST: [(&str, sheet5::Icon); 9] = [
    ("Folders", cinder_ui::icons::folder),
    ("Play for…", cinder_ui::icons::clock),
    ("FM radio", cinder_ui::icons::radio),
    ("Soundscapes", cinder_ui::icons::waves),
    ("USB-DAC", cinder_ui::icons::usb),
    ("Audiobooks", cinder_ui::icons::book),
    ("Moods", cinder_ui::icons::noise),
    ("Preview", cinder_ui::icons::play),
    ("Help", cinder_ui::icons::help),
];

/// [`LIST`], without Folders when Settings ▸ Library ▸ Folders is off, and without Audiobooks when
/// the installer left the component out, and the same for Preview.
fn places_list() -> Vec<(&'static str, sheet5::Icon)> {
    let on = crate::settings::flag("v5_folders", true);
    let books = crate::books::on();
    LIST.iter()
        .copied()
        .filter(|l| {
            (on || l.0 != "Folders")
                && (books || l.0 != "Audiobooks")
                && (crate::moods::enabled() || l.0 != "Moods")
                && (crate::preview::on() || l.0 != "Preview")
        })
        .collect()
}

/// The busy ring's step, eight a second, while something takes seconds and can fail: seen from
/// every screen, not only the one that started it (v0.4's `Nav::busy`).
fn ring(loading: bool) -> Option<u64> {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let busy = loading
        || crate::bt::busy()
        || crate::wifi::busy()
        || crate::fm::scanning()
        || crate::radio::busy()
        || crate::speakers::busy()
        || crate::servers::busy();
    busy.then(|| {
        (T0.get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis()
            / 125) as u64
            % 8
    })
}

/// The radios for the status bar's link icon.
fn set_link() {
    use cinder_ui::chrome::Radio;
    let radio = |on: bool, linked: bool| match (on, linked) {
        (false, _) => Radio::Off,
        (_, false) => Radio::On,
        _ => Radio::Linked,
    };
    let (bt, wifi) = (
        crate::bt::on(),
        crate::wifi::installed() && crate::wifi::on(),
    );
    cinder_ui::chrome::set_link(
        radio(bt, !crate::bt::connected().is_empty()),
        radio(wifi, crate::wifi::connected()),
    );
}

/// The dim half of the charging pulse: odd seconds of a monotonic clock.
fn pulse_dim() -> bool {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_secs() % 2 == 1
}

/// Today as the lock says it ("Saturday 6 December"), in local time as the status bar's clock is.
fn today() -> String {
    let mut now: libc::time_t = 0;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::time(&mut now);
        libc::localtime_r(&now, &mut tm);
    }
    cinder_ui::lock5::date(tm.tm_wday as usize, tm.tm_mday, tm.tm_mon as usize)
}

fn now_playing(s: &Snapshot) -> NowPlaying<'_> {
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

#[cfg(test)]
mod accent_tests;
#[cfg(test)]
mod glue_tests;
#[cfg(test)]
mod play_for_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod touch_tests;
