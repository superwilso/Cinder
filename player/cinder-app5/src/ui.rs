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
#[cfg(test)]
use cinder_ui::now_playing::Hit;
use cinder_ui::np5::{self, Size, Tool};
use cinder_ui::page5::{self, Item, Page, PageHit};
use cinder_ui::sheet5::{self, SheetHit, Tile};
use cinder_ui::theme::Theme;
use cinder_ui::up5::{self, UpHit};
use cinder_ui::views::is_smart_id;
use cinder_ui::{Canvas, FontSet};
use library_ui::{draw_library, LibraryUi};
use lyrics_ui::draw_lyrics;
use motion_ui::{pulse_dim, ring};
use now_ui::{draw_lock, draw_now, now_playing, np_fill, np_place, np_viz};
use page_ui::{draw_page, page_view};
use pick_ui::{draw_pick, pick_items};
#[cfg(test)]
use places_ui::{places_list, tiles, Go};
use song_ui::{act_icon, act_sub, act_word, acts, Act};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use toast_ui::toast_bot;
use typing::{draw_name, draw_search};
#[cfg(test)]
use up_ui::up_view;
use up_ui::{draw_edit_list, draw_up_next, list_ids, list_name, UP_HOME};

#[cfg(test)]
mod back_tests;
mod bars_ui;
mod books_ui;
mod bt_ui;
mod cover_ui;
mod cue_ui;
mod delete_ui;
mod fm_ui;
mod folder_pick;
mod folders_ui;
mod glue_ui;
mod hold;
mod item_ui;
mod layout_ui;
pub(crate) mod lib_page_ui;
mod library_ui;
mod lyrics_ui;
mod mood_ui;
mod motion_ui;
mod now_ui;
mod page_ui;
mod pick_ui;
mod place_ui;
mod places_ui;
mod play_for_ui;
mod prefs_ui;
mod preview_ui;
mod queue_fx;
mod receiver_ui;
mod rules_ui;
mod scene_ui;
mod servers_ui;
mod set_page;
mod sheets_ui;
mod shelf_ui;
mod song_ui;
mod sound_ui;
mod step_ui;
mod theme_ui;
mod toast_ui;
mod trim_ui;
mod typing;
mod up_ui;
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

/// `CINDER_SCRUB_LET_GO`: the finger on a slider is scrolling the page, so the shell takes it back.
pub const SCRUB_LET_GO: i32 = -2;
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
/// Pause, then 0:00.
pub const ACT_STOP: i32 = 61;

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
    /// Slim's three dots: Filter, or how the list is laid out.
    Menu,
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
    /// The variations of the theme page's tile `i`.
    Family(u8),
    /// The Library's List / Compact / Grid choice.
    Layout,
    /// A held album, artist or playlist: what to do with its songs.
    Item,
    /// A held Shuffle: what to deal by.
    ShuffleBy,
    /// Shuffle by ▸ Mood.
    Moods,
    /// Play for… ▸ Mood: which one the songs come from.
    PlayForMood,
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

/// How long the volume's readout stays.
const VOLUME: Duration = Duration::from_millis(1600);
/// How long Clear waits for its second tap.
const SURE: Duration = Duration::from_secs(3);

/// A screen left: its scroll, and the sheet it was opened from with the song that sheet was about.
type Left = (Screen, i32, Option<(Sheet, i64)>);

pub struct Ui {
    pub sink: Option<Sink>,
    pub canvas: Canvas,
    pub fonts: FontSet,
    pub theme: Theme,
    /// The snapshot version last drawn; a newer one means repaint.
    pub drawn: u64,
    pub dirty: bool,
    motion: motion_ui::Motion,
    pub size: Size,
    /// Look ▸ Cover.
    np_cover: np5::Cover,
    pub tools: Vec<Tool>,
    pub sheet: Option<Sheet>,
    pub screen: Screen,
    /// Where Back goes.
    trail: Vec<Left>,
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
    typing: typing::TypingUi,
    pub search_on: bool,
    /// The playlist sheet's scroll.
    pick_scroll: i32,
    /// The Cover sheet's second list: the pictures it can use (`None` = the first list).
    cover_pictures: Option<Vec<std::path::PathBuf>>,
    /// The second list is waiting for a listing newer than this number.
    cover_listing: Option<u64>,
    lyr: lyrics_ui::LyricsUi,
    /// The settings change last put to use, and what it set. None: a test that does without.
    prefs_rev: Option<u64>,
    night: bool,
    the: bool,
    /// The books' folders, as last asked for.
    book_folders: bool,
    moods: bool,
    started: bool,
    /// The settings row that was tapped once and asks (while `sure` runs).
    asking: Option<usize>,
    /// What a tap asked the backend for; `lib.rs` sends them.
    pub cmds: Vec<Cmd>,
    /// Up Next's list, shared with the shell's calls.
    queue: Arc<Mutex<Queue>>,
    /// Up Next and the playlist editor (`up_ui.rs`).
    up: up_ui::UpNextUi,
    /// A list held on Settings ▸ Look ▸ Library ▸ Lists.
    list_drag: Option<lib_page_ui::ListDrag>,
    /// A − or + of the Clock page held down (`step_ui.rs`).
    stepping: Option<step_ui::Held>,
    sure: Option<Instant>,
    /// Delete on Song info or Album info was tapped once and asks (for [`SURE`]).
    del: Option<Instant>,
    toast: toast_ui::Toast,
    /// The queue card, the row following the finger and the Up Next count.
    fx: queue_fx::Fx,
    pub lib: lib5::State,
    /// A theme's own parts on Now Playing.
    scene: scene_ui::SceneUi,
    /// What the Library keeps beside the view on show (`library_ui.rs`).
    lists: LibraryUi,
    /// A frame was asked for since the clock last looked: the screen is lit.
    pub(crate) lit: bool,
    /// How far the Places sheet is scrolled, px; opening it resets this.
    places_scroll: i32,
    /// The folders picked for a playlist (`folder_pick`).
    folder_sel: Vec<usize>,
    /// The bars and the A–Z rail that go and come with a scroll.
    hide: cinder_ui::hide5::Hide,
    /// The snapshot last drawn: what a tap acts on.
    pub(crate) snap: std::sync::Arc<Snapshot>,
    /// Hold is on: the lock screen, and no touch.
    locked: bool,
    slide: sound_ui::Slide,
    /// The Bluetooth change last drawn.
    bt_rev: u64,
    wifi_rev: u64,
    /// FM's, USB-DAC's and Internet radio's revs, summed: either moving repaints.
    live_rev: u64,
    /// What makes the sound when it is not the library (`live.rs`).
    live: crate::live::Source,
    /// The list page on screen (`set_page.rs`): its rows and their layout.
    kept: Option<set_page::Kept>,
    /// Its search was opened here, and ends when its page is left.
    searching: bool,
    /// When the volume last moved: its readout shows for a moment.
    vol_at: Option<Instant>,
    /// The seek bar in the finger's hand, 0..1.
    scrub: Option<f32>,
    /// A side key held (`hold_seek`): the song it moves in, and where to, once it has moved.
    held_seek: Option<(i64, Option<i32>)>,
    /// The covers asked for, so each is asked for once.
    asked: [Option<Want>; SLOTS],
    /// The Shelf is being edited.
    shelf_edit: bool,
    trial: theme_ui::Trial,
    /// The cover placeholder for (song, px), baked once: at 432 px it is past `art`'s cache and
    /// cost ~30 ms a frame drawn fresh. None while the song's own cover is there.
    cover: Option<(String, i32, cinder_ui::art::Image)>,
    viz: viz_ui::VizUi,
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
            motion: Default::default(),
            size: Size::default(),
            np_cover: Default::default(),
            tools: Tool::DEFAULT.to_vec(),
            sheet: None,
            screen: Screen::NowPlaying,
            trail: Vec::new(),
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
            typing: Default::default(),
            search_on: false,
            pick_scroll: 0,
            cover_pictures: None,
            cover_listing: None,
            lyr: Default::default(),
            prefs_rev: Some(0),
            night: false,
            the: false,
            book_folders: true,
            moods: true,
            started: false,
            asking: None,
            cmds: Vec::new(),
            queue,
            up: Default::default(),
            list_drag: None,
            stepping: None,
            sure: None,
            del: None,
            toast: Default::default(),
            fx: Default::default(),
            lib: {
                let mut st = lib5::State::default();
                st.set_view(View::ALL[0]);
                st
            },
            lists: Default::default(),
            lit: false,
            places_scroll: 0,
            folder_sel: Vec::new(),
            hide: Default::default(),
            snap: Default::default(),
            locked: false,
            slide: Default::default(),
            bt_rev: 0,
            wifi_rev: 0,
            live_rev: 0,
            live: (0, false),
            searching: false,
            vol_at: None,
            scrub: None,
            held_seek: None,
            asked: [None; SLOTS],
            shelf_edit: false,
            trial: Default::default(),
            cover: None,
            kept: None,
            viz: Default::default(),
            scene: Default::default(),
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
        // Before anything here changes: the rows are still the ones that were on screen.
        self.place_when_left();
        self.follow_library(s);
        // The Library's rows and the open page are kept by address, which a later list can take
        // over. The last snapshot is still held here, so a change cannot go unseen.
        let was = &self.snap;
        let lists = Arc::ptr_eq(&was.library, &s.library)
            && Arc::ptr_eq(&was.liked, &s.liked)
            && Arc::ptr_eq(&was.playlists, &s.playlists);
        if !lists {
            self.lists.order = Default::default();
        }
        let facts = Arc::ptr_eq(&was.rated, &s.rated)
            && was.info.as_ref().map(Arc::as_ptr) == s.info.as_ref().map(Arc::as_ptr)
            && was.extra.as_ref().map(Arc::as_ptr) == s.extra.as_ref().map(Arc::as_ptr);
        if !(lists && facts) {
            self.page.outdate();
        }
        self.snap = s.clone();
        let v = self.settle(s);
        // The visualiser's frame, held while Now Playing is drawn from it.
        let vz = self.viz_shown().then(crate::viz::lock);
        let vsig = vz.as_ref().map(|g| g.sig.view());
        let mut np = now_playing(s);
        np_viz(&mut np, vz.as_deref(), vsig.as_ref());
        let vfade = vz.as_ref().and_then(|_| self.viz_label_fade());
        let real = self.real_cover(s);
        let here = (self.sheet == Some(Sheet::Shelf))
            .then(|| self.here())
            .flatten();
        let now_album = s.now_id.and_then(|id| s.row(id)).map_or(0, |r| r.album_id);
        self.sync_lib();
        let icons_there = self.icons_there();
        let q = self.queue.lock().unwrap();
        self.up.drawn_rev = q.rev;
        let text = self.np_text(s);
        let art = (real.map(|c| &*c.1)).or(self.cover.as_ref().map(|c| &c.2));
        np_fill(&mut np, s, &q, &text, now_album, art);
        // Ids under zero are no album's: a sent cover for the return bar and lock screen.
        let sent = (self.cover.as_ref())
            .filter(|c| {
                crate::servers::has_cover(&c.0)
                    || (self.live.0 == cinder_ui::live::AIRPLAY && c.0.starts_with("airplay "))
            })
            .map(|c| (crate::servers::cover_id(&c.0), &c.2));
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
        // Look ▸ Top bar: every screen but the lock screen moves down under the status bar.
        lib5::set_top_bar(crate::settings::flag("v5_top_bar", false) && !self.locked);
        // Adjust ▸ Cover tint: Now Playing only, status bar included, so the rest of the player keeps
        // its palette (v0.4's rule).
        let np_here = self.screen == Screen::NowPlaying && !self.locked;
        let tint = real
            .and_then(|r| r.1.tint())
            .filter(|_| np_here && on(Key::Tint));
        let tinted = tint.map(|col| self.theme.tinted(col));
        // A list page's rows, laid out before the canvas is borrowed. Its title is what says
        // below that there is one.
        let mut title = None;
        if !self.locked {
            let page = self.set_page(s);
            self.kept = page.map(|p| {
                title = Some(p.title);
                self.keep_page(p.rows, p.settings)
            });
        }
        let np_page = !self.locked && self.screen == Screen::NowPlaying;
        if np_page {
            self.scene_live(s, &q, v);
        }
        let (c, t, f) = (
            &mut self.canvas,
            tinted.as_ref().unwrap_or(&self.theme),
            &self.fonts,
        );
        // A theme's picture over the whole page needs no page under it.
        if !(np_page && cinder_ui::scene::covers_page(t, v)) {
            // `skin.page` is for every page but Now Playing.
            let clear = match np_page {
                true => cinder_ui::look::clear_np,
                false => cinder_ui::look::clear_page,
            };
            clear(c, t, 0, cinder_ui::canvas::H as i32);
        }
        // The return bar is in its place, but for the lists that `fit` it below.
        cinder_ui::hide5::set_bar(0);
        cinder_ui::scale::set_big_bar(self.size == Size::Huge);
        self.motion.ring = ring(s.lib == LoadState::Loading);
        let busy = self.motion.ring.map(|step| step as f32 / 8.0);
        cinder_ui::chrome::set_ring(busy.is_some());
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
        if !(np_page && cinder_ui::scene::bar_hidden()) {
            bar(c);
        }
        cinder_ui::scale::set_big_bar(false);
        let place = np_place(s, &q);
        if self.locked {
            draw_lock(c, t, f, s, self.size, &np, place, now_album, real, sent);
        } else if self.screen == Screen::Library {
            draw_library(
                c,
                t,
                f,
                s,
                self.size,
                &mut self.lib,
                &mut self.lists.order,
                &mut self.hide,
                &self.joins,
                &mut self.cmds,
                &self.lists.data,
                &now,
                &self.folder_sel,
            );
        } else if self.screen == Screen::UpNext {
            let sure = self.sure.is_some();
            let (z, up, joins) = (self.size, &self.up, &self.joins);
            draw_up_next(c, t, f, s, z, &q, up, sure, joins, &now);
        } else if let Screen::Page(_) = self.screen {
            let album = matches!(self.screen, Screen::Page(Kind::Album(..)));
            let (z, page, at) = (self.size, &self.page, self.page_scroll);
            let (asked, joins, hide) = (self.asked[1], &self.joins, &mut self.hide);
            draw_page(c, t, f, s, z, page, at, album, asked, joins, hide, &now);
        } else if let Screen::EditList(id) = self.screen {
            let sure = self.sure.is_some();
            let (z, up, joins) = (self.size, &self.up, &self.joins);
            draw_edit_list(c, t, f, s, z, id, up, sure, joins, &now);
        } else if self.screen == Screen::Lyrics {
            draw_lyrics(c, t, f, s, self.size, &self.lyr, self.page_scroll, &now);
        } else if let (Some(title), Some(k)) = (&title, &self.kept) {
            // USB storage's screen is modal and never scrolls.
            let mut at = 0;
            if self.screen != Screen::Usb {
                let max = k.laid.max_scroll(self.size);
                self.page_scroll = self.page_scroll.clamp(0, max);
                self.hide.fit(self.page_scroll, max, self.size);
                at = self.page_scroll;
            }
            let (z, rows) = (self.size, &k.rows);
            cinder_ui::set5::render(c, t, f, &s.thumbs, z, title, rows, &k.laid, at, &now);
        } else if self.screen == Screen::Search {
            draw_search(c, t, f, s, self.size, &self.typing, &now);
        } else if let Screen::Name(what) = &self.screen {
            draw_name(c, t, f, self.size, &self.typing.typed, what);
        } else {
            let viz = vz.is_some();
            draw_now(c, t, f, s, &np, v, &self.tools, &q, place, viz, vfade, &bar);
        }
        drop(q);
        self.fx.paint(c, t, f);
        // Every other screen's header has the clock and battery at its right end, or, under
        // Look ▸ Top bar, the status bar above it.
        let typing = matches!(self.screen, Screen::Search | Screen::Name(_));
        if lib5::top_bar() && self.screen != Screen::NowPlaying {
            let strip = (0, 0, cinder_ui::canvas::W as i32, STATUS_H);
            if !cinder_ui::look::skin::page(c, t, strip) {
                cinder_ui::widgets::fill_rect(c, 0, 0, strip.2, STATUS_H, t.bg);
            }
            bar(c);
        } else if !self.locked && !typing && self.screen != Screen::NowPlaying && !icons_there {
            let st = lib5::Status {
                clock: np.clock,
                battery: np.battery,
                busy,
            };
            lib5::status(c, t, f, self.size, &st);
        }
        // The tinted theme's own copy: the sheets take the whole of `self`.
        let theme = *t;
        let sheet = cinder_ui::look::skin::words(&theme, cinder_ui::look::skin::Part::Sheet);
        self.draw_sheet(s, &sheet, here);
        self.draw_over(&theme, v);
        self.draw_trial();
    }

    /// Everything on screen brought up to date with the snapshot, before any of it is drawn, and the
    /// covers it shows asked for. What Now Playing shows.
    fn settle(&mut self, s: &Arc<Snapshot>) -> np5::Shown {
        self.apply_prefs();
        self.q().sync_keys(&s.library.songs);
        self.refresh_joins();
        self.settle_bt();
        self.settle_page(s);
        self.settle_cover(s);
        if s.say.0 != self.toast.said {
            self.toast.said = s.say.0;
            self.say(&s.say.1);
        }
        // The + in Playlists: its new list opens, empty, where Add songs is.
        if self.typing.making.is_some_and(|n| n != s.made.0) {
            self.typing.making = None;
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
        self.restore_place();
        let v = self.np();
        let edge = np5::cover_edge(v);
        self.want(Slot::Now, s.now_id, edge);
        let page = matches!(self.screen, Screen::Page(_));
        let song = self.page.cover_want().filter(|_| page);
        self.want(Slot::Page, song, page5::hero(self.size));
        self.bake_cover(s, edge);
        v
    }

    /// What shows over everything for a moment: the volume, a queued song's card, a toast.
    fn draw_over(&mut self, t: &Theme, v: np5::Shown) {
        let (c, f) = (&mut self.canvas, &self.fonts);
        if self.vol_at.is_some() {
            let level = crate::volume::shown();
            if crate::adjust::on(crate::adjust::Key::Hud) {
                cinder_ui::overlay::volume_minimal(c, t, level)
            } else {
                cinder_ui::overlay::volume5(c, t, f, level, crate::volume::trim_shown())
            }
        }
        let bot = toast_bot(&self.screen, v, self.trial.at.is_some());
        let carded = self.fx.draw_note(c, t, f, bot);
        Self::draw_preview_card(c, t, f, bot, !carded && self.toast.on.is_none());
        if !carded {
            self.toast.draw(c, t, f, bot);
        }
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

    /// A tap on row `at` of a list. The playing song, tapped where it plays from, only plays on.
    fn play_row(&mut self, ids: &[i64], at: usize) -> i32 {
        let here = self.source();
        if !self.q().plays_here(here.as_ref(), ids, at) {
            return self.play(ids, at);
        }
        self.dirty = true;
        if self.live.0 != 0 {
            self.q().restart_here(&self.snap.files);
            return ACT_PLAY_INDEX;
        }
        if self.snap.playing {
            ACT_NONE
        } else {
            ACT_PLAYPAUSE
        }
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
        let changed;
        let (ok, aside, kept) = {
            let mut q = self.q();
            let was = q.undo_pushes();
            let (ok, aside) = q.play_from(place, ids, start, &s.files);
            changed = q.undo_pushes() != was;
            let kept = q.take_kept();
            // A live source has the output, so the paused song is started again, at its place.
            let restart = ok && kept && self.live.0 != 0;
            if restart {
                q.restart_here(&s.files);
            }
            (ok, aside, kept && !restart)
        };
        self.up.scroll = UP_HOME;
        self.say_aside(aside);
        if ok && kept {
            let n = self.q().next().len();
            let said = match n {
                1 => cinder_ui::i18n::text("Playing next — 1 song").into(),
                n => cinder_ui::ui_format!(
                    "Playing next — {} songs",
                    cinder_ui::song_lists::group_thousands(n)
                ),
            };
            self.say(&said);
            self.toast.undo = changed;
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

    fn go(&mut self, to: Screen) {
        if to == self.screen {
            return;
        }
        let opens = to == Screen::NowPlaying;
        // Search keeps its place for Back from Now Playing.
        if !opens {
            self.typing.scroll = 0;
        }
        let from = std::mem::replace(&mut self.screen, to);
        self.end_picking();
        // Opening Now Playing keeps the way back, as v0.4 did; each visit away from it starts a new
        // one, so going back and forth piles nothing up.
        if from == Screen::NowPlaying {
            self.trail.clear();
        }
        // Back must not lead to a screen that is only passed through (v0.4's rule).
        let passing = matches!(
            from,
            Screen::Usb | Screen::Name(_) | Screen::Settings(Group::Welcome)
        );
        if !(opens && passing) {
            // Back reopens the sheet this was opened from (owner 12-01: Places ▸ Settings ▸ Back
            // shows Places again); a question or a refusal is not reopened, nor one over Now
            // Playing.
            let sheet = self.sheet.filter(|s| {
                !opens && !matches!(s, Sheet::BtPrompt | Sheet::UsbAsk | Sheet::Refused(_))
            });
            self.trail
                .push((from, self.page_scroll, sheet.map(|s| (s, self.about))));
        }
        // Folders turned off while the Library was on it: Songs, not a view Show no longer lists.
        if self.screen == Screen::Library {
            // Coming to the Library opens its front page, not the list, genre or folder left: that is
            // where Back leads.
            let inside = self.lib.genre.is_some() || self.lib.folder.is_some();
            if std::mem::take(&mut self.lib.opened) || (inside && lib_page_ui::has_front()) {
                if self.lib.genre.is_some() {
                    self.lib.close_genre();
                }
                (self.lib.folder, self.lib.scroll_px) = (None, 0);
            }
            self.sync_lib();
        }
        match &self.screen {
            Screen::UpNext | Screen::EditList(_) => {
                self.up.scroll = UP_HOME;
                if self.screen == Screen::UpNext {
                    self.fx.badge = 0;
                }
            }
            Screen::Lyrics => self.lyr.follow = true,
            Screen::Settings(Group::About) => crate::about::opened(),
            Screen::Page(Kind::Info(id)) => self.cmds.push(Cmd::Info(*id)),
            Screen::Page(k) if pages::wants_extra(k) => self.cmds.push(Cmd::Extra(k.clone())),
            _ => {}
        }
        self.page_scroll = 0;
        self.hide = Default::default();
        (self.motion.fling_v, self.up.drag, self.sure, self.del) = (0.0, None, None, None);
    }

    /// Open Places from the top.
    fn open_places(&mut self) {
        (self.sheet, self.places_scroll) = (Some(Sheet::Places), 0);
    }

    /// One screen back; with nothing left, Now Playing.
    fn back(&mut self) {
        self.end_picking();
        let sheet;
        (self.screen, self.page_scroll, sheet) =
            self.trail.pop().unwrap_or((Screen::NowPlaying, 0, None));
        self.sheet = sheet.map(|(s, _)| s);
        // Another song's sheet may have been open since.
        if let Some((Sheet::Actions, song)) = sheet {
            self.open_actions(song);
        }
        // The Shelf comes up again as it opens, not with its crosses still on.
        self.shelf_edit = false;
        match &self.screen {
            Screen::Page(Kind::Info(id)) => self.cmds.push(Cmd::Info(*id)),
            Screen::Page(k) if pages::wants_extra(k) => self.cmds.push(Cmd::Extra(k.clone())),
            _ => {}
        }
        self.hide = Default::default();
        (self.motion.fling_v, self.up.drag, self.sure, self.del) = (0.0, None, None, None);
        self.dirty = true;
    }

    /// FM's, USB-DAC's and Internet radio's revs, the SD card's, and on the USB-DAC screen its running time's second.
    fn live_rev(&self) -> u64 {
        let secs = (self.screen == Screen::UsbDac).then(crate::usbdac::secs);
        crate::fm::rev()
            + crate::usbdac::rev()
            + crate::receiver::rev()
            + crate::radio::rev()
            + crate::speakers::rev()
            + cinder_core::card::rev()
            + crate::servers::rev(self.screen == Screen::NowPlaying)
            + if self.live.0 == cinder_ui::live::AIRPLAY {
                crate::airplay::second()
            } else {
                0
            }
            + secs.unwrap_or(0)
    }

    /// A vertical drag: the list on screen follows the finger, and what hides with it does.
    pub fn drag(&mut self, dy: i32) {
        // A theme's button lets go of a finger that moves; its list keeps it, and scrolls.
        if self.scene.press == Some(cinder_ui::scene::Control::List) {
            self.drag_list(dy);
            return;
        }
        self.dirty |= self.scene.press.take().is_some();
        let at = |s: &Ui| s.lib.scroll_px + s.page_scroll;
        let before = at(self);
        self.drag_by(dy);
        self.hide.scrolled(at(self) - before, self.size);
    }

    fn drag_by(&mut self, dy: i32) {
        if self.locked {
            return;
        }
        if self.drag_sheet(dy) {
            return;
        }
        if self.screen == Screen::Search && self.sheet.is_none() {
            self.drag_search(dy);
            return;
        }
        if self.on_list() && self.sheet.is_none() {
            self.drag_up(dy);
            return;
        }
        if (&self.screen, self.sheet) == (&Screen::Lyrics, None) {
            self.drag_lyrics(dy);
            return;
        }
        if self.sheet.is_none() && self.screen != Screen::Usb {
            if let Some(max) = self.set_max() {
                self.page_scroll = (self.page_scroll + dy).clamp(0, max);
                self.dirty = true;
                return;
            }
        }
        if matches!(self.screen, Screen::Page(_)) && self.sheet.is_none() {
            self.page_scroll = (self.page_scroll + dy).clamp(0, self.page_max());
            self.dirty = true;
            return;
        }
        if self.screen == Screen::Library && self.sheet.is_none() {
            self.drag_library(dy);
        }
    }

    /// A tap at UI coordinates. Returns a `cinder_action_t` for the shell.
    pub fn tap(&mut self, x: i32, y: i32) -> i32 {
        self.dirty = true;
        if self.locked {
            return ACT_NONE;
        }
        // It may change the rows.
        if let Some(k) = &mut self.kept {
            k.current = false;
        }
        self.scene.press = None;
        let asked = (self.sure, self.del);
        let act = self.tapped(x, y);
        if (self.sure, self.del) != asked {
            self.show_question();
        }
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
        if self.toast_tap(x, y) {
            return ACT_NONE;
        }
        if let Some(act) = self.trial_tap(x, y) {
            return act;
        }
        if let Some(sheet) = self.sheet {
            return self.tap_sheet(sheet, x, y);
        }
        // Look ▸ Top bar: the clock goes to Now Playing, the ☰ opens Places, the bookmark the Shelf.
        let no_bar = self.screen == Screen::NowPlaying && cinder_ui::scene::bar_hidden();
        if lib5::top_bar() && !no_bar && y < STATUS_H {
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
        if self.screen != Screen::NowPlaying
            && !typing
            && !self.icons_there()
            && lib5::clock_hit(self.size, x, y)
        {
            self.go(Screen::NowPlaying);
            return ACT_NONE;
        }
        if self.screen == Screen::Library {
            return self.tap_library(x, y);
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
        self.tap_now(x, y)
    }

    /// A finger down on a slider, the FM dial or Now Playing's seek bar; a song of unknown length has nowhere to go.
    pub fn scrub_hit(&mut self, x: i32, y: i32) -> bool {
        if let Some(taken) = self.scene_grab(x, y) {
            return taken;
        }
        // The outermost strip is the shell's Back swipe's, never a bar's: a swipe that began level
        // with Balance pushed it to the right. Bars start at 24, so their ends are still in reach.
        if x < 16 {
            return false;
        }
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
        if self.scene.slider.is_some() {
            self.scene_slide(x, y);
            return -1;
        }
        if self.slide.held.is_some() {
            if !self.slide_is_meant(x, y) {
                return SCRUB_LET_GO;
            }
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
        if let Some(ms) = self.lyr.seek.take() {
            return ms;
        }
        self.slide_end();
        self.scene.press = None;
        if self.scene.slider.take().is_some() {
            self.slide_done();
        }
        let total = self.snap.total_ms as f32;
        self.scrub.take().map_or(-1, |at| (at * total) as i32)
    }

    /// A side key held: 0 asks whether this song can be moved about in, and remembers it; after
    /// that the ms to move the bar by. False: it cannot, or the song changed.
    pub fn hold_seek(&mut self, s: &Snapshot, delta: i32) -> bool {
        let song = s.now_id.filter(|_| s.total_ms > 0);
        if delta == 0 {
            self.held_seek = song.map(|id| (id, None));
            return song.is_some();
        }
        let Some((id, at)) = self.held_seek.filter(|h| Some(h.0) == song) else {
            return false;
        };
        // Short of the end: seeking onto it would skip.
        let last = (s.total_ms - 2000).max(0);
        let to = (at.unwrap_or(s.now_ms() as i32) + delta).clamp(0, last);
        self.held_seek = Some((id, Some(to)));
        self.scrub = Some(to as f32 / s.total_ms as f32);
        self.dirty = true;
        true
    }

    /// The key let go (`seek`), or the hold given up: where to, in ms, or -1.
    pub fn hold_seek_end(&mut self, s: &Snapshot, seek: bool) -> i32 {
        let Some((id, Some(to))) = self.held_seek.take() else {
            return -1;
        };
        (self.scrub, self.dirty) = (None, true);
        if seek && s.now_id == Some(id) {
            to
        } else {
            -1
        }
    }

    /// Swapped affects additions only. Off leaves all queue rows still, including at night.
    pub fn swipe(&mut self, dir: i32, x: i32, y: i32) -> i32 {
        let on_list = self.scene.press.take() == Some(cinder_ui::scene::Control::List);
        if self.sheet.is_some() || self.locked {
            return ACT_NONE;
        }
        // On a turned page the list's own drag comes as a sideways swipe.
        if on_list && cinder_ui::scene::bar_hidden() && cinder_ui::scene::here(self.np()).1 {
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
            Screen::Library => self.swipe_library(swipe, dir, x, y),
            Screen::Page(_) => {
                let Some(kind) = swipe else { return ACT_NONE };
                if let Some(PageHit::Item(i) | PageHit::More(i)) = self.page_hit(x, y) {
                    let ids = self.page_swipe_ids(i);
                    self.queued(&ids, kind.plays_next(dir > 0), None);
                }
            }
            Screen::Search => self.swipe_found(swipe, dir, y),
            Screen::Name(_)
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
            Screen::EditList(_) | Screen::UpNext => {
                if swipe.is_some() {
                    self.swipe_list(dir, x, y);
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
            BTN_POWER => {
                self.keep_place();
                ACT_SLEEP
            }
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
            BTN_BACK if self.end_picking() => ACT_NONE,
            BTN_BACK if self.screen == Screen::Library && self.lib_back() => ACT_NONE,
            BTN_BACK if self.screen != Screen::NowPlaying || !self.trail.is_empty() => {
                self.back();
                self.leave_scan(ACT_NONE)
            }
            _ => ACT_NONE,
        }
    }
}

fn group_of(s: Sheet) -> Group {
    match s {
        Sheet::Power => Group::Power2,
        _ => Group::Quick,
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

#[cfg(test)]
mod accent_tests;
#[cfg(test)]
mod carry_tests;
#[cfg(test)]
mod family_tests;
#[cfg(test)]
mod glue_tests;
#[cfg(test)]
mod night_tests;
#[cfg(test)]
mod now_tests;
#[cfg(test)]
mod perf_tests;
#[cfg(test)]
mod play_for_tests;
#[cfg(test)]
mod scene_tests;
#[cfg(test)]
mod scene_ui_tests;
#[cfg(test)]
mod stress_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod theme_font_tests;
#[cfg(test)]
mod touch_tests;
