//! cinder-ffi — C-ABI surface over the Rust Cinder UI, for the C++ easel shell
//! (`cinder-home`). One glibc process: the C++ shell does the appmgr/easel lifecycle
//! and the Sony IPC, then calls these `extern "C"` entry points to paint the panel.
//!
//! Frame model: the C++ pump calls `cinder_render_tick()` once per frame; the shell
//! pushes state via the setters. All state lives behind a Mutex; panics abort (the
//! workspace profile sets panic="abort"), so nothing unwinds across the FFI boundary.

// These are `#[no_mangle] extern "C"` entry points called from C++, so they legitimately take
// raw `*const c_char` args; every deref goes through `cstr()` which null-checks first. The lint
// (which assumes safe-Rust callers) is a false positive for this FFI surface.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

mod actions;
mod airplay;
mod art;
mod artist_photos;
mod audio_settings;
mod bluetooth;
mod dev;
mod device;
mod drive;
mod library_db;
mod liked;
mod media_servers;
mod panic_ctx;
mod play_order;
mod play_state;
mod playback;
mod playlist_ops;
mod profile;
mod remote;
mod resume;
mod saved_state;
#[cfg(test)]
mod settings_example;
mod settings_io;
mod sound;
mod speakers;
mod tape_load;
mod timers;
mod touch;
mod transport;
mod wifi;
mod wsz;
mod zappin;

#[cfg(feature = "dev")]
use cinder_core::display::scroll_timing;
use cinder_core::display::{Framebuffer, Sink, FRAMES_PRESENTED};
use cinder_core::library::{
    auto_playlist_covers, build_library_with, fmt_time, song_row_of, statvfs_mb,
};
#[cfg(test)]
use cinder_core::library::{build_folders, cue_rows, is_real_year};
use cinder_core::viz_feed::VizFeed;
use cinder_core::{
    art_cache, art_load, books, cast, cue, likes, lyrics, mdns, media, mono_flags, net, pcm_tap,
    playlists, present, renderer, scrobble, stats, write_atomic,
};

use cinder_core::settings::{read_settings, settings_mirror};
use media_servers::{media_job, media_np, media_open, media_show_now, media_tick, MediaJob};
pub use settings_io::cinder_settings_load;
use settings_io::save_settings;
#[cfg(test)]
use settings_io::settings_body;
use speakers::{cast_songs, cast_start, casting, speakers_scan, speakers_tick};

// The split-out modules' items, at the crate root as before the 12-15 split: `pub use` where
// they hold public items (cinder-sim names them there), `use` where everything is crate-only.
use actions::*;
pub use art::*;
pub use audio_settings::*;
pub use bluetooth::*;
pub use dev::*;
pub use device::*;
pub use library_db::*;
use liked::*;
use panic_ctx::*;
use play_order::*;
pub use play_state::*;
pub use playback::*;
use playlist_ops::*;
use profile::*;
pub use resume::*;
use saved_state::*;
pub use sound::*;
pub use timers::*;
pub use touch::*;
pub use transport::*;
pub use wifi::*;
pub use zappin::*;

use cinder_ui::now_playing::NowPlaying;
use cinder_ui::opt::Opt;
use cinder_ui::{Canvas, FontSet, H, W};
use std::ffi::c_char;
use std::ffi::CStr;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Owned now-playing state (the FFI setters fill this; render borrows from it).
#[derive(Default)]
struct Np {
    title: String,
    artist: String,
    codec: String,
    badge: String,
    clock: String,
    elapsed: String,
    remaining: String,
    art: String,
    battery: u8,
    progress: f32,
    liked: bool,
    playing: bool,
    shuffle: bool,
    repeat: u8,
}

struct Render {
    /// Which album's cover is currently handed to the UI, so the 96x96 is loaded on change only.
    album_cover_id: Option<i64>,
    /// Library grid covers the art cache did not have. Not asked for again until the cache builder
    /// delivers a new cover, so an album with no artwork cannot keep the frame loop awake.
    grid_miss: std::collections::HashSet<i64>,
    /// The grid still wants covers this frame did not get to (see `GRID_LOADS_PER_FRAME`).
    grid_more: bool,
    present: Sink,
    /// The frame buffer, allocated ONCE and reused every frame. Re-allocating it per frame
    /// is 1.5 MB of churn that fragmented the heap until an allocation failed outright on
    /// device (SIGABRT, 2026-07-26).
    canvas: Canvas,
    fonts: FontSet,
    night: bool,
    np: Np,
    db: Option<cinder_db::Db>,
    app: cinder_ui::nav::App,
    scrob: Option<scrobble::Scrobbler>,
    last_track: Option<cinder_db::Track>, // last resolved track (for scrobble metadata)
    /// Repeat album: the lap for the playing song has been staged. Cleared at every track start,
    /// so each lap stages once rather than on every tick of the last 2.5 s.
    album_lap_staged: bool,
    /// The shell's in-place queue edit was refused during this song, so the edit waits for the
    /// end of the song instead (`cinder_queue_edit_refused`). Cleared when a track starts.
    queue_edit_refused: bool,
    /// Tracks that Cinder, rather than PlayerService, has already played. PlayerService loses
    /// its own previous-track state whenever a queue edit replaces its sequence.
    play_history: Vec<cinder_db::Track>,
    /// Do not add this outgoing track when a Cinder-managed rewind starts it again.
    rewind_from: Option<i64>,
    // Now-playing position. Two sources, in priority order:
    //  1. REAL position from PlayerService's PlayEventListener::onPlayTimeUpdated, pushed in via
    //     cinder_set_play_position. It arrives about once a second, so `real_pos_at` records when,
    //     and clock_tick interpolates forward from it — drift-free, and it follows seeks and
    //     mid-track starts, which the estimate below cannot.
    //  2. The local play-clock ESTIMATE (duration from the DB, advance by wall-clock delta while
    //     playing). Used only until the first real update arrives, or if the listener goes quiet.
    play_pos_ms: i64,
    cur_duration_ms: i64,
    last_pos: std::time::Instant, // wall-clock anchor for the position estimate (rate-independent)
    real_pos_ms: i64,             // last position from the service; -1 = none seen yet
    real_pos_at: std::time::Instant, // when it arrived (interpolation anchor)
    // Drag-to-seek: Some(target_ms) while a finger is dragging the progress rail. While set, the
    // bar/labels show this pending target and incoming position updates are ignored, so the bar
    // does not fight the finger. The shell issues the actual SeekTime on release.
    /// Direction of the seek the UI last asked for (-1 / +1) and whether FM was switched on.
    /// Parked here because an action code is one int and these ride alongside it.
    fm_seek_dir: i32,
    fm_power: bool,
    fm_bt: bool,
    /// What the last CINDER_ACT_FM_RECORD asked for.
    fm_rec: bool,
    scrub_ms: Option<i64>,
    /// Action produced by a settings-slider drag, waiting for the shell to collect it.
    scrub_act: Option<libc::c_int>,
    // Screenshot request: Some(path) => the next rendered frame is also written to `path` as a PNG.
    // Captured from the Canvas BEFORE presentation.
    pending_screenshot: Option<String>,
    // Sleep timer: counts DOWN in wall-clock ms (regardless of play/pause); 0 = inactive. When it
    // reaches 0 we raise sleep_fire, which the shell polls (cinder_sleep_should_pause) to pause.
    sleep_remaining_ms: i64,
    /// Deadline for the Settings ▸ Database "Rescanning…" label, counted down with the same dt as
    /// the sleep timer. See the RescanLibrary arm for why the label needs a deadline at all.
    rescan_left_ms: i64,
    sleep_fire: bool,
    // Persisted UI preferences (theme night + visualiser type/on) so choices survive a reboot. The
    // shell points us at a file via cinder_settings_load; we re-save (best-effort) whenever one of
    // them changes. last_saved is the fingerprint we last wrote, to avoid redundant writes.
    settings_path: Option<String>,
    last_saved_body: String, // the file body we last wrote (compare to skip redundant writes)
    /// The palette folder (`cinder_palettes/`, next to the settings file). Known once
    /// cinder_settings_load has run; read then, and again whenever Settings opens.
    palette_dir: Option<std::path::PathBuf>,
    // ── Resume across a reboot ─────────────────────────────────────────────────────────────
    // Two files, not one, because the two halves change at completely different rates. The
    // SEQUENCE (context + queue + un-shuffle order) is tens of kilobytes and changes when the
    // user starts something or a track boundary passes; the POSITION is 30 bytes and moves every
    // second. Putting them together would mean rewriting ~25 KB of flash once a second for the
    // sake of a number, which is the kind of write amplification that wears an eMMC out.
    //
    // Neither lives in /contents: that is the USB-MSC volume, it disappears from under us while
    // the PC holds it, and a machine-written queue file has nothing a user would want to edit.
    resume_path: Option<String>, // sequence file; written only when the body changes
    resume_last_body: String,
    resume_pos_path: Option<String>, // position file; written at most every RESUME_POS_EVERY
    resume_pos_last: String,
    resume_pos_at: std::time::Instant,
    /// A restored sequence that PlayerService has NOT been told about. Cinder does not hand it
    /// over at boot: `cinder_audio_play_tracks` starts playback, and a player that begins playing
    /// on its own the moment it powers up is a worse bug than the one being fixed. It is handed
    /// over on the first ▶ instead, which is also when the ~400 ms SetTrackSequence is expected.
    resume_pending: Option<(Vec<String>, usize, i64)>, // (uris, start index, position ms)
    // Dirty-flag rendering (battery, goal #1): the pump ticks ~30-60x/s, but re-rendering +
    // blitting the whole framebuffer (~4.6 MB copy) when nothing changed is pure waste. We only
    // repaint when `dirty` is set — by input, a now-playing/theme change, or an active overlay
    // animation. Idle = near-zero CPU.
    dirty: bool,
    // Visualiser animation phase (advanced only while playing AND Now Playing is showing AND the
    // nav's viz is enabled — bounds the repaint cost). The viz TYPE + on/off live in nav (UI state,
    // settable from the Settings screen); cinder-ffi only owns the animation timing.
    viz_phase: f32,
    last_viz: std::time::Instant, // throttle the visualiser repaint to ~20fps (battery)
    marquee_due: Option<u32>,     // when a scrolling title next changes, ms on `boot`'s clock
    /// The visualiser's levels, markers, sample views and PCM tap (shared with v0.5).
    feed: VizFeed,
    /// Up Next was edited and PlayerService has not been told yet. Flushed at a track
    /// boundary — see `Action::QueueChanged` for why it cannot be flushed immediately.
    queue_pending: bool,
    /// The song the shell last started, and when: ReplayGain's "playing" until Sony reports it.
    rg_started: Option<(String, std::time::Instant)>,
    /// A queue edit landed while a boot-time resume was still armed, so the sequence snapshot
    /// `cinder_resume_load` took no longer describes what the user wants. Rebuilt at the first ▶
    /// rather than at the edit, because rebuilding costs a library query and an edit made before
    /// the first press is exactly the case where nothing is audible to be late for.
    resume_stale: bool,
    /// A queue flush is sitting in `pending_play` waiting for the shell to collect it. Reported
    /// through `cinder_take_queue_flush` so the shell knows to hand it to PlayerService.
    queue_flush: bool,
    // Pending play request (Action::PlayIndex resolved through the DB): the chosen track's album
    // context — file URIs in play order + the start index. The shell drains it via
    // cinder_pending_play_* after a CINDER_ACT_PLAY_INDEX action and hands it to PlayerService
    // (NodeTrackSequence). Replaced wholesale on every new PlayIndex.
    pending_play: Vec<String>,
    /// FLACs PlayerService cannot decode (wider than 24 bits — `Db::undecodable_paths`), by the
    /// same path `pending_play` carries. The shell asks `cinder_uri_undecodable` and leaves them out
    /// of every sequence: handing one over stalls PlayerService and costs the boot its audio.
    undecodable: std::collections::HashSet<String>,
    /// `object_id → file path` for the open database, built on first use (`uri_index`). Reset
    /// wherever `db` is replaced: ids belong to one database.
    paths: std::cell::OnceCell<std::collections::HashMap<i64, String>>,
    /// Row index carried by the last CINDER_ACT_BT_CONNECT_DEVICE / _BT_FORGET_DEVICE action. The
    /// shell drains it with `cinder_pending_bt_device()`; -1 there means "no request", so a stale
    /// index can never be mistaken for row 0.
    pending_bt_device: Option<usize>,
    // ── Liked songs ────────────────────────────────────────────────────────────────────────
    // Track object_ids the user has hearted. Kept as a set so the Now Playing heart is an O(log n)
    // lookup per track change, and persisted to its own file rather than the settings blob — it
    // grows with the library, and losing every preference because one liked-list line is corrupt
    // would be a bad trade. `liked_path` is None until cinder_db_open supplies it.
    duration_checked: bool, // have we compared the DB duration against the service's yet?
    last_tick: std::time::Instant, // real-time anchor for fling/HUD animation
    /// Monotonic anchor for animations that need an ABSOLUTE phase rather than a delta — currently
    /// the title marquee, whose position is a function of elapsed time, not of accumulated frames.
    /// Deriving it from `last_tick` would tie the animation to how often the screen happened to be
    /// dirty, which is exactly what it must not depend on.
    boot: std::time::Instant,
    last_scrob: std::time::Instant, // real-time anchor for the scrobble play clock
    liked: std::collections::BTreeSet<i64>,
    liked_path: Option<String>,
    /// Playlists the user made ON the device, as .m3u8 files (see `playlists.rs`). Separate from
    /// the Sony ones below because they are the only ones this app may write.
    plists: playlists::Store,
    /// Ratings and play counts, by file path (`stats.rs`). The UI's copy, by object id, is
    /// `Library::stats`; this is the one that is written to `/contents/cinder_stats.tsv`.
    stats: stats::Store,
    /// The play counter's own listen clock, fed beside the scrobbler's.
    listen: stats::Listen,
    /// Where the listener is in each audiobook (`books.rs`), by book folder.
    books: books::Store,
    /// When the books store last changed, so a burst of saves is one write.
    books_changed: std::time::Instant,
    /// One-shot: how far into the chapter to seek once the sequence a `PlayBook` queued is playing.
    /// The shell takes it with `cinder_take_play_seek_ms`.
    book_seek_ms: i64,
    /// Settings ▸ Wi-Fi ▸ Speakers (`cast.rs`): the speakers the last search found (the page's rows
    /// index into it), the object ids of the songs a cast was given (its `Status::index` indexes
    /// into them), the song last shown for it, and whether a cast was on at the last tick.
    speakers: Vec<cast::Speaker>,
    /// Settings ▸ Wi-Fi ▸ Media servers: the servers found, the one being browsed, and the levels
    /// opened in it (the app's levels after its first, the server list).
    media_servers: Vec<media::Server>,
    media_server: Option<media::Server>,
    media_levels: Vec<Vec<media::Entry>>,
    /// Now Playing shows a server's song: which one (its place and cover address).
    media_np: Option<(usize, String)>,
    /// Now Playing shows a live source (`cinder_set_live_source`): which, and since when.
    live: Option<(u8, std::time::Instant)>,
    cast_ids: Vec<i64>,
    cast_shown: Option<usize>,
    cast_was_on: bool,
    /// The cast song the listen clocks are timing; `None` while they time the player's own.
    cast_listen: Option<i64>,
    /// The playing file's CUE sheet, when one sits beside it (`cue.rs`).
    cue: Option<cue::Sheet>,
    /// The Winamp style's skin (`wsz.rs`), read the first time that style draws.
    skin: Option<cinder_ui::skin::Skin>,
    skin_tried: bool,
    /// The user font (`USER_FONT`) has been looked for, once the drive was readable.
    font_tried: bool,
    /// The Cassette style's tape (`tape_load.rs`), read the first time that style draws, and
    /// again when the playing folder's `cassette.txt` names another.
    tape: Option<cinder_ui::tape::Tape>,
    tape_tried: bool,
    /// The tape chosen with the Cassette chip (`tape=`); empty is the first by name.
    tape_pref: String,
    /// The skin chosen with the Winamp chip (`wsz=`), by file name; empty is the first by name.
    skin_pref: String,
    /// Sound ▸ Advanced ▸ Headphone EQ: the profile chosen (its file name without `.txt`), and
    /// the folder the profiles are in (`cinder_eq` beside the settings file).
    hpeq_pref: String,
    hpeq_dir: Option<std::path::PathBuf>,
    /// The chapter (path, position ms, when) a `PlayBook` just started. Until playback reaches that
    /// position, a saved position EARLIER than it is the chapter's first moments before the seek
    /// lands, not the listener going back, and must not overwrite the place being resumed.
    book_hold: Option<(String, i64, std::time::Instant)>,
    /// When the stats were last changed, so a burst of edits is written once.
    stats_changed: std::time::Instant,
    /// Where the saved views live (`/contents/cinder_views.conf`); None until the library opens.
    views_path: Option<String>,
    /// The views file as this side last read or wrote it. A save happens when the UI's views
    /// differ from this — the same compare `save_settings` makes.
    views_saved: String,
    /// Sony's playlist rows, kept from the last library build so a playlist edit can rebuild the
    /// merged list without re-querying the database — one edit is a keypress away from the next,
    /// and the DB half of the list cannot have changed in between.
    db_playlists: Vec<cinder_ui::model::PlaylistRow>,
    pending_play_start: usize,
    /// Snapshot of the current ordinary music context for one opt-in preview pass. It is cleared
    /// on every exit and rebuilt only on an explicit start, never restored at boot.
    zappin_candidates: Vec<ZappinCandidate>,
    zappin_session: Option<cinder_ui::zappin::Session>,
    zappin_generation: u64,
    zappin_confirmed: Option<(u64, usize)>,
    zappin_active: bool,
    /// Up Next before the last pick-up, for its toast's Undo (`undo_pickup`).
    pickup_undo: Option<PickupUndo>,
    zappin_preview_ms: u32,
    zappin_resume_hold: bool,
    /// URIs in the explicitly prepared ordinary-play sequence. Resume/scrobble state stays held
    /// until PlayerService confirms one of these at the beginning of a full play.
    zappin_handoff_uris: Vec<String>,
    zappin_handoff_restore: bool,
    zappin_handoff_restore_uri: Option<String>,
    zappin_internal_handoff_ready: bool,
    zappin_handoff_confirmed: bool,
    zappin_origin_uris: Vec<String>,
    zappin_origin_start: usize,
    zappin_origin_pos_ms: i64,
    /// The track the origin bookmark belongs to. Any abandon puts it back into `last_track`, so a
    /// resume rebuilt after the preview (FM/USB exit, power off) never names a sampled track.
    zappin_origin_track: Option<cinder_db::Track>,
    // Decoded album cover for the CURRENT track, pre-scaled to the two draw sizes (480 full-bleed,
    // 92 thumb). art_key = the object_id we last decoded for (skip re-decode on same-track polls);
    // None images = no art found → the UI draws its gradient fallback.
    art_full: Option<cinder_ui::art::Image>,
    art_thumb: Option<cinder_ui::art::Image>,
    art_key: Option<i64>,
    /// This database's `album_id` -> the art cache's stable filename key. Built once by
    /// `start_art_cache`. Needed because the album drill-in reads the 96 px cover straight off
    /// disk, and disk is addressed by cover source, not by a row number that changes every rescan.
    art_cache_keys: std::collections::HashMap<i64, u64>,
    /// Path the library DB was opened from, so the cover decoder can open its own read-only
    /// handle instead of borrowing this one across a thread (same reasoning as start_art_cache).
    db_path: Option<String>,
}

#[derive(Clone)]
struct ZappinCandidate {
    object_id: i64,
    context_index: usize,
    occurrence: usize,
    uri: String,
    plan: cinder_ui::zappin::PreviewPlan,
    duration_ms: Option<u64>,
    sabi_ms: Option<i64>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

static R: OnceLock<Mutex<Option<Render>>> = OnceLock::new();

/// Maximum EQ band gain, in the DSP's half-dB units (±20 = ±10 dB). Mirrors
/// `cinder_ui::eq::BAND_MAX`, which is what the EQ screen clamps to; kept here because the
/// settings loader has to clamp values that never went through the screen at all.
const EQ_BAND_MAX: i8 = 20;

fn cell() -> &'static Mutex<Option<Render>> {
    R.get_or_init(|| Mutex::new(None))
}

/// `ids` as tracks in their order, resolved in ONE query, skipping any the library no longer has;
/// and how many of those sit before index `n`, so a tap on row `n` starts on that row's song even
/// when a file ahead of it has gone.
fn tracks_in_order(r: &Render, ids: &[i64], n: usize) -> (Vec<cinder_db::Track>, usize) {
    let by_id =
        r.db.as_ref()
            .map(|db| db.tracks_by_object_ids(ids).unwrap_or_default())
            .unwrap_or_default();
    let mut start = 0;
    let seq = ids
        .iter()
        .enumerate()
        .filter_map(|(i, id)| {
            let t = by_id.get(id)?;
            start += usize::from(i < n);
            Some(t.clone())
        })
        .collect();
    (seq, start)
}

/// A value from the live renderer, or the type's default (0, false) before it exists.
fn read<T: Default>(f: impl FnOnce(&Render) -> T) -> T {
    cell().lock().unwrap().as_ref().map_or_else(T::default, f)
}

/// Change the renderer, if there is one.
fn write(f: impl FnOnce(&mut Render)) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        f(r);
    }
}

/// [`write`], then draw the next frame.
fn repaint(f: impl FnOnce(&mut Render)) {
    write(|r| {
        f(r);
        r.dirty = true;
    });
}

/// Read a C string into an owned String (empty on null/invalid).
unsafe fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

fn open_render_present(no_thread: bool) -> Result<Sink, String> {
    if no_thread {
        println!("cinder-ffi: synchronous present (present thread disabled by flag)");
        Framebuffer::open().map(Sink::Sync)
    } else {
        let thread = present::PresentThread::start(Framebuffer::open)?;
        println!("cinder-ffi: present thread active (raster overlaps present)");
        Ok(Sink::Threaded(thread))
    }
}

/// Where frames go instead of fb0: the virtual player (`cinder-sim --bin player`) sets this before
/// `cinder_render_init`. Nothing on the device sets it.
pub type FrameSink = Box<dyn FnMut(&[u32]) + Send>;
static VIRTUAL_SINK: Mutex<Option<FrameSink>> = Mutex::new(None);

/// Send every presented frame (480x800, 0x00RRGGBB) to `sink` instead of the panel.
pub fn set_virtual_present(sink: FrameSink) {
    *VIRTUAL_SINK.lock().unwrap() = Some(sink);
}

struct VirtualPresent(FrameSink);

impl present::PresentTarget for VirtualPresent {
    fn present(&mut self, buf: &[u32]) {
        (self.0)(buf)
    }
}

/// Open the framebuffer and initialise the renderer. Returns 0 on success, <0 on error.
#[no_mangle]
pub extern "C" fn cinder_render_init() -> libc::c_int {
    // First thing, before anything can panic: a hook that says WHERE in the UI it happened.
    // Idempotent in practice — render_init runs once per process.
    install_panic_hook();
    // The present runs on its own thread by default (raster and present overlap — see present.rs,
    // incl. why the watchdog contract survives the move). /contents/cinder_nothread or
    // CINDER_NOTHREAD=1 keeps the original in-line present: the escape depends on strictly less.
    let no_thread = std::path::Path::new("/contents/cinder_nothread").exists()
        || std::env::var("CINDER_NOTHREAD")
            .map(|v| v == "1")
            .unwrap_or(false);
    // Off the device only: a frame sink the virtual player set, or CINDER_FFI_HEADLESS (the tests,
    // and the shell harness's real-FFI build), where frames are presented to nothing.
    let sink = VIRTUAL_SINK.lock().unwrap().take().or_else(|| {
        std::env::var_os("CINDER_FFI_HEADLESS").map(|_| Box::new(|_: &[u32]| {}) as FrameSink)
    });
    let present_result = match sink {
        Some(sink) => {
            present::PresentThread::start(move || Ok(VirtualPresent(sink))).map(Sink::Threaded)
        }
        None => open_render_present(no_thread),
    };
    let present = match present_result {
        Ok(p) => p,
        Err(e) => {
            eprintln!("cinder-ffi: {e}");
            return -1;
        }
    };
    let np = Np {
        codec: "—".into(),
        battery: 100,
        ..Default::default()
    };
    *cell().lock().unwrap() = Some(Render {
        album_cover_id: None,
        grid_miss: Default::default(),
        grid_more: false,
        present,
        canvas: Canvas::new(),
        fonts: FontSet::load(),
        night: false,
        np,
        db: None,
        app: {
            // MIX / the shuffle toggle permute inside cinder-ui, which has no clock (its 300-odd
            // host tests depend on it having none). Hand it a per-session seed here, or the same
            // album shuffles into the same order after every boot.
            let mut a = cinder_ui::nav::App::unlocked();
            a.seed_shuffle(rng().next());
            a
        },
        scrob: None,
        last_track: None,
        album_lap_staged: false,
        queue_edit_refused: false,
        play_history: Vec::new(),
        rewind_from: None,
        play_pos_ms: 0,
        cur_duration_ms: 0,
        last_pos: std::time::Instant::now(),
        real_pos_ms: -1,
        real_pos_at: std::time::Instant::now(),
        feed: VizFeed::new(pcm_tap::SHM_DIR),
        fm_seek_dir: 1,
        fm_power: false,
        fm_bt: false,
        fm_rec: false,
        scrub_ms: None,
        scrub_act: None,
        pending_screenshot: None,
        sleep_remaining_ms: 0,
        rescan_left_ms: 0,
        sleep_fire: false,
        settings_path: None,
        last_saved_body: String::new(),
        palette_dir: None,
        resume_path: None,
        resume_last_body: String::new(),
        resume_pos_path: None,
        resume_pos_last: String::new(),
        resume_pos_at: std::time::Instant::now(),
        resume_pending: None,
        dirty: true, // paint the first frame
        viz_phase: 2.0,
        last_viz: std::time::Instant::now(),
        marquee_due: None,
        queue_pending: false,
        rg_started: None,
        resume_stale: false,
        queue_flush: false,
        pending_play: Vec::new(),
        undecodable: std::collections::HashSet::new(),
        paths: Default::default(),
        pending_bt_device: None,
        duration_checked: false,
        last_tick: std::time::Instant::now(),
        boot: std::time::Instant::now(),
        last_scrob: std::time::Instant::now(),
        liked: std::collections::BTreeSet::new(),
        liked_path: None,
        plists: playlists::Store::default(),
        stats: stats::Store::default(),
        listen: stats::Listen::default(),
        books: books::Store::default(),
        books_changed: std::time::Instant::now(),
        book_seek_ms: 0,
        speakers: Vec::new(),
        media_servers: Vec::new(),
        media_server: None,
        media_levels: Vec::new(),
        media_np: None,
        live: None,
        cast_ids: Vec::new(),
        cast_shown: None,
        cast_was_on: false,
        cast_listen: None,
        cue: None,
        skin: None,
        tape: None,
        skin_tried: false,
        font_tried: false,
        tape_tried: false,
        tape_pref: String::new(),
        skin_pref: String::new(),
        hpeq_pref: String::new(),
        hpeq_dir: None,
        book_hold: None,
        stats_changed: std::time::Instant::now(),
        views_path: None,
        views_saved: String::new(),
        db_playlists: Vec::new(),
        pending_play_start: 0,
        zappin_candidates: Vec::new(),
        zappin_session: None,
        zappin_generation: 0,
        zappin_confirmed: None,
        zappin_active: false,
        pickup_undo: None,
        zappin_preview_ms: 4_000,
        zappin_resume_hold: false,
        zappin_handoff_uris: Vec::new(),
        zappin_handoff_restore: false,
        zappin_handoff_restore_uri: None,
        zappin_internal_handoff_ready: false,
        zappin_handoff_confirmed: false,
        zappin_origin_uris: Vec::new(),
        zappin_origin_start: 0,
        zappin_origin_pos_ms: 0,
        zappin_origin_track: None,
        art_full: None,
        art_thumb: None,
        art_cache_keys: std::collections::HashMap::new(),
        art_key: None,
        db_path: None,
    });
    0
}

/// Derive (codec line, status-bar badge) from the file extension + hi-res flag.
/// Bit-depth/sample-rate aren't in cinder-db yet (they're extra MediaStore ext props) —
/// extend here once those props are read; until then we show the container + a Hi-Res mark.
fn codec_label(filename: &str, is_hires: bool) -> (String, String) {
    let ext = filename
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    let ext = if ext.is_empty() || ext.len() > 4 {
        "PCM".to_string()
    } else {
        ext
    };
    if is_hires {
        (format!("{ext} · Hi-Res"), format!("{ext} HR"))
    } else {
        (ext.clone(), ext)
    }
}

/// Fill the now-playing string fields from a resolved library Track + playback progress.
// Track metadata only (title/artist/codec/badge). Position is set separately by set_progress so the
// local play-clock can advance it each second.
// Lyrics fetched from LRCLIB (net::fetch_lyrics), one song at a time, off the render thread, asked
// by cinder_clock_tick for the song playing when it has none (so a song already playing when Wi-Fi
// connects is looked up too). A song is asked once a boot, whatever the answer. LYRICS_DONE names a
// song whose .lrc was just written, for the tick to reload while it is still the one playing.
static LYRICS_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LYRICS_DONE: Mutex<Option<String>> = Mutex::new(None);
static LYRICS_MISSED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn lyrics_fetch(path: &str, artist: &str, title: &str, album: &str, length_s: u32) {
    use std::sync::atomic::Ordering;
    if title.is_empty() || LYRICS_BUSY.load(Ordering::SeqCst) {
        return;
    }
    {
        let mut asked = LYRICS_MISSED.lock().unwrap();
        if asked.iter().any(|p| p == path) {
            return;
        }
        asked.push(path.to_string());
    }
    if LYRICS_BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let (p, a, t, al) = (
        path.to_string(),
        artist.to_string(),
        title.to_string(),
        album.to_string(),
    );
    let spawned = std::thread::Builder::new()
        .name("cinder-lyrics".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let r = net::fetch_lyrics(&p, &a, &t, &al, length_s, cinder_ui::cinder_version!());
            eprintln!(
                "cinder-ffi: lyrics: {a} - {t} ({length_s} s) -> {}",
                match &r {
                    Ok(true) => "saved".to_string(),
                    Ok(false) => "LRCLIB has none".to_string(),
                    Err(e) => e.clone(),
                }
            );
            if let Ok(true) = r {
                *LYRICS_DONE.lock().unwrap() = Some(p);
            }
            LYRICS_BUSY.store(false, Ordering::SeqCst);
        });
    if spawned.is_err() {
        LYRICS_BUSY.store(false, Ordering::SeqCst);
    }
}

fn apply_track(np: &mut Np, t: &cinder_db::Track) {
    np.title = if t.title.is_empty() {
        t.filename.rsplit('/').next().unwrap_or("").to_string()
    } else {
        t.title.clone()
    };
    np.artist = t.artist.clone();
    let (codec, badge) = codec_label(&t.filename, t.is_hires);
    np.codec = codec;
    np.badge = badge;
}

// Parse `k=v` lines into (key, value) pairs, skipping blanks and comments. Shared by every
// config reader here; a malformed line is dropped rather than failing the whole file, because a
// hand-edited or half-written config must never keep the player from booting.
fn conf_lines(body: &str) -> impl Iterator<Item = (&str, &str)> {
    body.lines().filter_map(|l| {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') {
            return None;
        }
        l.split_once('=').map(|(k, v)| (k.trim(), v.trim()))
    })
}

// Decode a comma-separated id list. Junk entries are skipped, not fatal.
fn id_list(v: &str) -> Vec<i64> {
    v.split(',')
        .filter_map(|s| s.trim().parse::<i64>().ok())
        .collect()
}

// Set the progress bar + elapsed/remaining from a position (ms) and duration (ms). Duration 0
// (unknown) → an empty/zero bar rather than a misleading one.
fn set_progress(np: &mut Np, pos_ms: i64, dur_ms: i64) {
    let pos = pos_ms.clamp(0, dur_ms.max(0));
    np.elapsed = fmt_time(pos);
    if dur_ms > 0 {
        np.remaining = format!("-{}", fmt_time(dur_ms - pos));
        np.progress = (pos as f32 / dur_ms as f32).clamp(0.0, 1.0);
    } else {
        np.remaining = String::new();
        np.progress = 0.0;
    }
}

#[cfg(test)]
fn build_library(db: &cinder_db::Db) -> cinder_ui::Library {
    build_library_with(db, None, true)
}

/// Sentinel `art_key` meaning "the current URI resolved to no library track". Distinct from every
/// real object_id, so the baked fallback below is built once for that state rather than on every
/// poll of the same unresolved URI.
const ART_KEY_UNRESOLVED: i64 = i64::MIN;

/// Bake the gradient fallback into `art_full`/`art_thumb` when there is no decoded cover, so the
/// render blits it instead of recomputing it.
///
/// The gradient costs real per-pixel work — a ramp lookup, a squared-distance test, and a `sqrt`
/// inside the highlight disc. At 480×480 that measured ~3.3 ms a frame on the host even after
/// being optimised (~8 ms before), and it was paid on EVERY frame, which while the visualiser
/// animates means 20 times a second, for a picture that only changes when the track does.
///
/// NEITHER bake depends on the live theme, so a Day/Night switch never has to rebuild them: the
/// full-bleed one is drawn at opacity 1.0, where the gradient maths never reads `t.bg` at all, and
/// the 92px thumb — which is blended toward the background — is only ever drawn by the night
/// layout, so it is baked against the night palette by construction.
fn bake_gradient_art(r: &mut Render) {
    if r.art_full.is_some() {
        return;
    }
    let day = cinder_ui::Theme::day();
    let night = cinder_ui::Theme::night();
    r.art_full = Some(cinder_ui::art::gradient_image(
        &day, 480, 480, &r.np.art, 1.0,
    ));
    r.art_thumb = Some(cinder_ui::art::gradient_image(
        &night, 92, 92, &r.np.art, 0.32,
    ));
}

/// Where playback is now, in ms: the service's last report carried forward by the clock. The
/// once-a-second `play_pos_ms` is too coarse to pick a 46 ms packet with.
fn live_pos_ms(r: &Render) -> i64 {
    if r.real_pos_ms >= 0 && r.np.playing {
        let since = r.real_pos_at.elapsed().as_millis() as i64;
        let pos = r.real_pos_ms + since;
        if r.cur_duration_ms > 0 {
            pos.min(r.cur_duration_ms)
        } else {
            pos
        }
    } else {
        r.play_pos_ms
    }
}

/// One visualiser frame from the decoded audio. False when the queue does not hold the playing
/// moment in a form the tap reads, which leaves the frame to the analyzer.
fn viz_tap(r: &mut Render) -> bool {
    let pos_ms = live_pos_ms(r);
    let cfg = r.app.viz_cfg();
    r.feed.from_tap(pos_ms, r.np.playing, &cfg)
}

/// Render the current state to the panel (call once per frame from the pump). No-op when
/// nothing has changed (dirty-flag rendering) — that keeps the device idle at near-zero CPU
/// instead of re-blitting ~4.6 MB every tick (battery, goal #1).
/// Latch the on-screen "Sony IPC is dead for this boot" banner (see `chrome::set_ipc_dead`).
///
/// LOCK-FREE, and that is the whole contract. This is called from `run_guarded_ex`'s recovery
/// path in cinder-home — i.e. immediately after a `siglongjmp` out of a faulted Sony call — and
/// anything that took `cell().lock()` there could deadlock against whatever the abandoned call
/// was holding, or block on a mutex whose owner no longer exists. An atomic store cannot.
/// Only a restart takes the banner down: 1 says one is coming, 2 asks the owner for it.
#[no_mangle]
pub extern "C" fn cinder_set_ipc_dead(dead: libc::c_int) {
    cinder_ui::chrome::set_ipc_dead(dead.clamp(0, 2) as u8);
}

/// How many grid covers one worker pass reads. Each is a 27 KB file; a screen of the grid is 12 to
/// 16 of them, so a fresh screen fills in over two or three passes.
const GRID_LOADS_PER_FRAME: usize = 6;

/// Grid covers read off the art cache and scaled to the tile on a worker: at large text each is a
/// 96 -> 132 px scale, ~5 ms on the player, and a fling brings a row of them in at once — the
/// first-pass stutter of 11-22. The render thread only collects what the worker finished.
static GRID_DONE: Mutex<Vec<(i64, Option<cinder_ui::art::Image>)>> = Mutex::new(Vec::new());
static GRID_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Keep `Library::covers` holding what the grid on screen wants, and nothing else: load the missing
/// ones nearest the screen first, drop the ones that scrolled away (all of them when the Library is
/// not a grid, which is what gives the memory back). Polled like the drill-in cover — the cache
/// lives on this side, and the UI only says which ids it would draw.
fn load_grid_covers(r: &mut Render) {
    use std::sync::atomic::Ordering::SeqCst;
    let wants = r.app.grid_cover_wants();
    for (id, img) in GRID_DONE.lock().unwrap().drain(..) {
        match img {
            Some(img) => r.app.put_grid_cover(id, img),
            None => {
                r.grid_miss.insert(id);
            }
        }
    }
    // No key is not a miss. The keys arrive at post_up, seconds after the library: a player that
    // starts on the album grid asked for every cover before then, filed each one as a miss, and
    // never asked again, so the whole grid stayed gradients (2026-11-15).
    let jobs: Vec<(i64, u64)> = wants
        .iter()
        .filter(|id| !r.app.has_grid_cover(**id) && !r.grid_miss.contains(id))
        .filter_map(|id| r.art_cache_keys.get(id).map(|k| (*id, *k)))
        .take(GRID_LOADS_PER_FRAME)
        .collect();
    if !jobs.is_empty() && !GRID_BUSY.swap(true, SeqCst) {
        let px = cinder_ui::library::grid_tile_px() as usize;
        let work = move || {
            for (id, key) in jobs {
                let img =
                    art_cache::load_cover(key)
                        .map(|i| if i.w == px { i } else { i.scaled_to(px, px) });
                GRID_DONE.lock().unwrap().push((id, img));
            }
            GRID_BUSY.store(false, SeqCst);
        };
        if std::thread::Builder::new()
            .name("cinder-grid-art".into())
            .stack_size(256 * 1024)
            .spawn(work)
            .is_err()
        {
            GRID_BUSY.store(false, SeqCst);
        }
    }
    // The grid is still filling in: keep painting until it has every cover it can get.
    if !grid_complete(r, &wants) || GRID_BUSY.load(SeqCst) {
        r.grid_more = true;
    }
    r.app.keep_grid_covers(&wants);
}

/// True when every cover the grid wants is loaded, known missing, or has no key yet.
fn grid_complete(r: &Render, wants: &[i64]) -> bool {
    !wants.iter().any(|id| {
        !r.app.has_grid_cover(*id) && !r.grid_miss.contains(id) && r.art_cache_keys.contains_key(id)
    })
}

#[no_mangle]
pub extern "C" fn cinder_render_tick() {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return };
    // An active overlay (volume HUD) animates, so it keeps us dirty until it fades.
    // Real elapsed time since the last tick, so the fling and the HUD countdowns run at the same
    // wall-clock speed whatever the frame rate happens to be (a scrolling frame measures ~31 ms on
    // device, not the 16.7 ms the constants were written against).
    let now = std::time::Instant::now();
    let dt_ms = now.saturating_duration_since(r.last_tick).as_millis() as u32;
    r.last_tick = now;
    if r.app.tick_dt(dt_ms) {
        r.dirty = true;
    }
    // The Library grid is still filling in: keep painting until it has every cover it can get.
    if std::mem::take(&mut r.grid_more) {
        r.dirty = true;
    }
    // Settings was just opened: read the palette folder again, so a palette copied over USB shows
    // up without a reboot. Once per visit — the flag clears — and a handful of small files.
    if r.app.take_palettes_stale() {
        scan_palettes(r);
    }
    {
        // Panic context, refreshed once a frame. Three relaxed stores — no ordering is needed
        // because nothing reads them except a hook that is already past the point of no return.
        use std::sync::atomic::Ordering::Relaxed;
        PANIC_SCREEN.store(screen_ord(r.app.current()), Relaxed);
        PANIC_PAGE.store(r.app.np_page(), Relaxed);
        PANIC_TRACK.store(
            r.last_track.as_ref().map_or(0, |t| t.object_id as u64),
            Relaxed,
        );
    }
    if r.feed.decay(dt_ms) {
        r.dirty = true;
    }
    // Visualiser: advance + force a repaint ONLY while playing on the Now Playing screen (and
    // enabled), and at most ~20 fps (the pump may tick at 60) — that bounds the battery cost.
    let animate = r.app.viz_visible() && r.np.playing;
    // A cassette tape's reel turns while the song plays, on the same clock as the visualiser.
    let reel_turns =
        r.app.tape_view() && r.app.current() == cinder_ui::nav::Screen::NowPlaying && r.np.playing;
    if animate || reel_turns {
        let since = r.last_viz.elapsed().as_millis() as f32;
        if since >= 50.0 {
            // Advance by the REAL time that passed, not a flat step. The 50 ms gate caps the repaint
            // rate at ~20 fps, but ticks arrive whenever the frame loop gets round to it — 50 ms on
            // an idle screen, ~31 ms-aligned to 62 ms while a list is scrolling — so a fixed +0.18
            // made the visualiser drift slower exactly when the device was busy. Clamped so a stall
            // can't fast-forward the animation on the frame after it.
            r.viz_phase += 0.18 * (since.min(250.0) / 50.0);
            r.last_viz = std::time::Instant::now();
            r.dirty = true;
            // The visualiser's own FFT, at the same ~20 fps: a pread of one queue slot and a
            // 2048-point transform. When it has nothing, the analyzer's frames draw instead.
            if animate {
                viz_tap(r);
            }
        }
    }
    // MARQUEE CLOCK. Advanced before the dirty gate so the phase a painted frame reads is the
    // real elapsed time, not the time of the last frame that happened to be dirty. A long title
    // asks for the next frame itself (see below), so this and that together are what make it move;
    // a title that fits sets nothing and Now Playing stays exactly as cheap as it was.
    cinder_ui::widgets::set_marquee_ms(r.boot.elapsed().as_millis() as u32);
    // A line that scrolls says when it next looks different (the end of a dwell, or one pixel on),
    // and the repaint waits for that: not every frame, which cost 73% of a core (11-09).
    let now_ms = r.boot.elapsed().as_millis() as u32;
    if let Some(wait) = cinder_ui::widgets::marquee_wait_ms() {
        r.marquee_due = Some(now_ms.wrapping_add(wait));
    }
    if r.marquee_due
        .is_some_and(|due| now_ms.wrapping_sub(due) < u32::MAX / 2)
    {
        r.marquee_due = None;
        r.dirty = true;
    }
    // An open album's cover found in its songs (album_cover_fallback): into the grid's thumbnails,
    // and the page reloads its cover.
    if let Some((id, t48)) = ALBUM_COVER_READY.lock().unwrap().take() {
        r.app.library_mut().thumbs.insert(id, t48);
        r.grid_miss.remove(&id);
        if r.album_cover_id == Some(id) {
            r.album_cover_id = None;
        }
        r.dirty = true;
    }
    if !r.dirty {
        return; // nothing changed — skip the render + framebuffer blit entirely
    }
    // Reuse the frame buffer. This used to be a fresh `Canvas::new()` EVERY painted frame — a
    // 480×800×4 = 1,536,000-byte allocation at up to 60 fps. On device that eventually failed
    // outright ("memory allocation of 1536000 bytes failed" → Rust's allocator aborts → SIGABRT
    // → reboot), because the churn fragments a heap that also holds the 3350-track library and
    // the decoded cover art. Every screen's render begins with
    // `c.fill(theme.bg)`, so the previous frame's pixels are always fully overwritten; only the
    // clip band has to be reset.
    // Album drill-in cover: load the 96x96 out of the art cache when the open album changes.
    // Polled here rather than pushed from nav because the cache lives on this side; it is one
    // 27 KB read off ext4, only on a change, so it costs nothing per frame.
    let open_album = r.app.open_album_id();
    if open_album != r.album_cover_id {
        r.album_cover_id = open_album;
        let key = open_album.and_then(|id| r.art_cache_keys.get(&id).copied());
        let cover = key.and_then(art_cache::load_cover);
        if let (None, Some(id), Some(key), Some(path)) =
            (&cover, open_album, key, r.db_path.clone())
        {
            album_cover_fallback(id, key, path);
        }
        r.app.set_album_cover(cover);
    }
    #[cfg(feature = "dev")]
    let t_covers = std::time::Instant::now();
    load_grid_covers(r);
    #[cfg(feature = "dev")]
    scroll_timing::covers(t_covers.elapsed().as_micros() as u64);
    // Wampy's user font: a TTF/OTF at the top of the drive replaces Cinder's Sans. Looked for once
    // the drive is readable (it is not for the first seconds of a boot; the launcher's log there is
    // the sign), and only up to USER_FONT_MAX: fontdue parses every outline at load, and a CJK
    // font's worth of them is an out-of-memory kill, which here is a restart.
    if !r.font_tried && std::path::Path::new("/contents/cinderhome.log").exists() {
        r.font_tried = true;
        if let Ok(b) = std::fs::read(USER_FONT) {
            let ok = b.len() <= USER_FONT_MAX && r.fonts.set_user_font(b);
            eprintln!(
                "cinder-ffi: {USER_FONT}: {}",
                if ok {
                    "in use for the UI's text"
                } else {
                    "not used (not a font, or over 2 MB)"
                }
            );
            r.dirty |= ok;
        }
    }
    // The Winamp style's skin, read the first time that style is chosen (one zip off the drive).
    if !r.skin_tried && r.app.style() == cinder_ui::style::Style::Winamp {
        r.skin_tried = true;
        r.skin = wsz::find_in(&wsz::DIRS, &r.skin_pref);
        r.app.set_winamp_skin(r.skin.is_some());
    }
    // The Cassette style's tape, likewise: the playing folder's `cassette.txt`, else the chosen one.
    if !r.tape_tried && r.app.style() == cinder_ui::style::Style::Cassette {
        r.tape_tried = true;
        let path = r.last_track.as_ref().map(|t| t.filename.clone());
        tape_follow(r, path.as_deref());
    }
    r.canvas.clear_clip();
    let sig = r.feed.sig.view();
    let np = NowPlaying {
        date: "",
        album: "",
        skin: r.skin.as_ref(),
        tape: r.tape.as_ref(),
        title: &r.np.title,
        artist: &r.np.artist,
        codec: &r.np.codec,
        badge: &r.np.badge,
        clock: &r.np.clock,
        battery: r.np.battery,
        elapsed: &r.np.elapsed,
        remaining: &r.np.remaining,
        progress: r.np.progress,
        art: &r.np.art,
        art_full: r.art_full.as_ref(),
        art_thumb: r.art_thumb.as_ref(),
        liked: r.np.liked,
        playing: r.np.playing,
        shuffle: r.np.shuffle,
        repeat: r.np.repeat,
        viz_seed: if animate || reel_turns {
            r.viz_phase
        } else {
            2.0
        },
        viz_kind: 0, // nav injects the real viz type on the NowPlaying render
        viz_size: r.app.viz_size(), // nav re-injects this too; kept honest here
        page: r.app.np_page(),
        // real FFT spectrum if the shell is feeding PCM AND we're animating; else None (synthetic)
        viz_levels: if animate && !r.feed.levels.is_empty() {
            Some(&r.feed.levels)
        } else {
            None
        },
        // Markers only exist while they are switched on AND there are bars to mark: `hold_peaks`
        // empties the buffer when the setting is off, so this needs no second look at the config.
        viz_peaks: if animate && !r.feed.peaks.is_empty() {
            Some(&r.feed.peaks)
        } else {
            None
        },
        // The decoded audio for the sample styles; its parts are empty unless the tap is live.
        viz_sig: if animate { Some(&sig) } else { None },
        scrubbing: r.scrub_ms.is_some(),
        lyrics: false,
    };
    // The navigator decides which screen is showing; it draws Now Playing from `np` and
    // the list/menu screens from their own state.
    // ONE-SHOT RASTER COST SAMPLE. With the blit down to ~0.7% of a full transfer, the raster is
    // what a painted frame now costs, and the forced repaint that runs every 5 s for the life of
    // the process pays it in full to produce a byte-identical screen. Whether that is worth
    // changing depends on a number nobody had, so measure it once and say so.
    // AND IT STOPS WHEN IT IS DONE. The previous version left two `Instant::now()` calls and two
    // atomic RMWs on the per-frame path for the life of the process, to feed a report that had
    // already been printed for the last time — permanent cost for a one-off diagnostic. Past the
    // cap this is a single relaxed atomic load (no barrier on ARM) and no clock reads at all.
    static RASTER_N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static WIN_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    const RASTER_LAST: u32 = 30_000;
    let sampling = RASTER_N.load(std::sync::atomic::Ordering::Relaxed) < RASTER_LAST;
    let raster_t0 = if sampling {
        Some(std::time::Instant::now())
    } else {
        None
    };
    #[cfg(feature = "dev")]
    let t_draw = std::time::Instant::now();
    r.app.render(&mut r.canvas, &r.fonts, &np);
    #[cfg(feature = "dev")]
    scroll_timing::raster(t_draw.elapsed().as_micros() as u64);
    if let Some(raster_t0) = raster_t0 {
        use std::sync::atomic::Ordering::Relaxed;
        // One clock read, not two — `elapsed()` was being called twice per frame purely to avoid
        // naming the value.
        let dt = raster_t0.elapsed().as_micros() as u64;
        let n = RASTER_N.fetch_add(1, Relaxed) + 1;
        let us = WIN_US.fetch_add(dt, Relaxed) + dt;
        // WINDOWED, NOT CUMULATIVE, AND NOT ONLY AT BOOT. The first version of this printed one
        // cumulative mean at frame 300 and that number was worthless: on device those 300 frames
        // span first-paint (t=1.2 s) to about t=14.7 s, which is the near-empty boot screen with
        // the render thread starved by the synchronous library build. It measured the boot, not
        // the UI — and it did so consistently enough to look trustworthy. It reported 6.21 ms
        // before the opt-level change and 6.23 ms after, while the host bench for the same code
        // moved 2-3x, and the reason was simply that neither sample was of the real workload.
        //
        // So: each window is reported on its own (the accumulator resets), and later windows keep
        // coming, so a sample exists from a boot screen, from a settled idle screen, and from
        // whatever the user is actually looking at. Capped so this cannot become a log leak — the
        // last report is at RASTER_LAST frames, a few minutes of real use, after which the whole
        // sampler switches off — see the `sampling` gate above, which is the point of the cap.
        const WINDOW: u32 = 300;
        if n.is_multiple_of(WINDOW) {
            let win = n / WINDOW;
            // Every window early on (boot is where the interesting change is), then thin out.
            if win <= 4 || win.is_multiple_of(10) {
                println!(
                    "cinder-ffi: raster — frames {}..{}, mean {:.2} ms/frame",
                    n - WINDOW + 1,
                    n,
                    us as f64 / WINDOW as f64 / 1000.0
                );
            }
            WIN_US.store(0, Relaxed);
        }
    }
    if let Some(path) = r.pending_screenshot.take() {
        match write_png(&path, &r.canvas) {
            Ok(()) => println!("cinder-ffi: screenshot written to {path}"),
            Err(e) => eprintln!("cinder-ffi: screenshot failed ({path}): {e}"),
        }
    }
    r.present.present(&mut r.canvas);
    r.dirty = false;
}

/// Frames whose presentation has COMPLETED — pixels pushed to the panel, not merely submitted to
/// the present thread. The shell gates "first frame painted" (the bad-boot health signal) on this
/// going nonzero; see FRAMES_PRESENTED for why submission alone must not count.
#[no_mangle]
pub extern "C" fn cinder_frames_presented() -> libc::c_ulonglong {
    FRAMES_PRESENTED.load(std::sync::atomic::Ordering::SeqCst) as libc::c_ulonglong
}

/// Frame-time bench: render `frames` frames and report where the time goes, split into the
/// software rasterize (cinder-ui drawing the whole 480×800 canvas) and the present (memcpy to the
/// framebuffer pages + flip).
///
/// Exists because "scrolling is choppy" has at least three unrelated candidate causes — a slow
/// rasterizer, a slow present, or a render loop that isn't repainting often enough — and they
/// need completely different fixes. Called from `cinder-probe --bench`, which runs standalone: no
/// easel lifecycle, no boot risk, no flash needed to measure.
///
/// `scroll != 0` drives the library list past `frames` pixels while it measures, so the numbers
/// describe the case the user is actually complaining about rather than a static screen.
#[no_mangle]
pub extern "C" fn cinder_render_bench(frames: libc::c_int, scroll: libc::c_int) {
    let frames = frames.max(1) as usize;
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else {
        eprintln!("cinder-ffi: bench: renderer not initialised");
        return;
    };
    // Bench the LIBRARY, not whatever screen happened to be up: that's the screen the choppiness
    // report is about, and it's the most expensive one to rasterize (rows of text + art blocks).
    // Driven through the same taps a finger would use, so no diagnostic-only nav API is needed.
    r.app.tap(344, 22); // status strip → Menu
    r.app.tap(200, cinder_ui::chrome::HEADER_BOTTOM + 63 + 8); // the Library row
    let np = Np::default();
    let mut raster = Vec::with_capacity(frames);
    let mut present = Vec::with_capacity(frames);
    for i in 0..frames {
        if scroll != 0 {
            // One list row every few frames, wrapping — a realistic drag, not a teleport.
            r.app.scroll_px(scroll);
            if i % 120 == 119 {
                r.app.scroll_px(-scroll * 120); // wrap back so a long run stays on real rows
            }
        }
        let np2 = NowPlaying {
            date: "",
            album: "",
            skin: None,
            tape: None,
            title: &np.title,
            artist: &np.artist,
            codec: &np.codec,
            badge: &np.badge,
            clock: &np.clock,
            battery: np.battery,
            elapsed: &np.elapsed,
            remaining: &np.remaining,
            progress: np.progress,
            art: &np.art,
            art_full: None,
            art_thumb: None,
            liked: np.liked,
            playing: np.playing,
            shuffle: np.shuffle,
            repeat: np.repeat,
            viz_seed: 2.0,
            viz_kind: 0,
            viz_size: 0,
            page: 0,
            viz_levels: None,
            viz_peaks: None,
            viz_sig: None,
            scrubbing: false,
            lyrics: false,
        };
        r.canvas.clear_clip();
        let t0 = std::time::Instant::now();
        r.app.render(&mut r.canvas, &r.fonts, &np2);
        let t1 = std::time::Instant::now();
        // Submit AND wait for completion, so "present" is the true cost through the present
        // thread (submit alone returns in microseconds and would time nothing).
        let target = FRAMES_PRESENTED.load(std::sync::atomic::Ordering::SeqCst) + 1;
        r.present.present(&mut r.canvas);
        r.present.wait_presented(target);
        let t2 = std::time::Instant::now();
        raster.push(t1.duration_since(t0).as_micros() as u64);
        present.push(t2.duration_since(t1).as_micros() as u64);
    }
    // What the pump actually achieves with the present thread: raster and present overlap, so a
    // frame costs max(raster, present), not their sum. (Measured serially above on purpose — the
    // split still says WHERE time goes; this line says what it adds up to in production.)
    let pipelined: u64 = raster
        .iter()
        .zip(present.iter())
        .map(|(a, b)| *a.max(b))
        .sum();
    let threaded = matches!(r.present, Sink::Threaded(_));
    let report = |name: &str, v: &mut Vec<u64>| {
        // A zero-frame bench would index an empty vector three times below. This runs only from
        // cinder-probe (no easel lifecycle, so it cannot cost a boot), but an aborted diagnostic
        // is still a diagnostic you don't get.
        if v.is_empty() {
            println!("cinder-ffi: bench {name:8} no samples");
            return;
        }
        v.sort_unstable();
        let sum: u64 = v.iter().sum();
        println!(
            "cinder-ffi: bench {name:8} avg {:6.2} ms   median {:6.2}   p95 {:6.2}   max {:6.2}",
            sum as f64 / v.len() as f64 / 1000.0,
            v[v.len() / 2] as f64 / 1000.0,
            v[v.len() * 95 / 100] as f64 / 1000.0,
            v[v.len() - 1] as f64 / 1000.0,
        );
    };
    let total: u64 = raster.iter().sum::<u64>() + present.iter().sum::<u64>();
    report("raster", &mut raster);
    report("present", &mut present);
    println!(
        "cinder-ffi: bench serial  avg {:6.2} ms/frame  =>  {:5.1} fps ceiling",
        total as f64 / frames as f64 / 1000.0,
        1e6 * frames as f64 / total as f64,
    );
    if threaded {
        println!(
            "cinder-ffi: bench PIPELINED avg {:6.2} ms/frame  =>  {:5.1} fps (present thread)",
            pipelined as f64 / frames as f64 / 1000.0,
            1e6 * frames as f64 / pipelined as f64,
        );
    }
}

/// Diagnostic: resolve + decode album art for `object_id` and report what happened. Prints the
/// `images`-row shape and the decoded size, or the reason it stopped. `cinder-probe --art`.
///
/// Worth its own entry point because the art path is otherwise only exercised on a track change,
/// so on a device that has not played anything the log says nothing at all about it.
#[no_mangle]
pub extern "C" fn cinder_art_probe(object_id: libc::c_longlong) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return -1 };
    let Some(db) = r.db.as_ref() else {
        eprintln!("cinder-ffi: art probe: no DB open");
        return -1;
    };
    let t0 = std::time::Instant::now();
    match art_load::load(db, object_id) {
        Some(img) => {
            let ms = t0.elapsed().as_millis();
            println!(
                "cinder-ffi: art probe obj={object_id}: decoded {}x{} in {ms} ms",
                img.w, img.h
            );
            let t1 = std::time::Instant::now();
            let _ = img.scaled_to(92, 92);
            println!(
                "cinder-ffi: art probe: scale to 92x92 took {} ms",
                t1.elapsed().as_millis()
            );
            0
        }
        None => {
            println!("cinder-ffi: art probe obj={object_id}: NO IMAGE (see the art: line above)");
            1
        }
    }
}

/// Encode the Canvas to a PNG. Canvas is `0x00RRGGBB`; `to_rgb_bytes()` already unpacks it to
/// packed RGB triples, which is exactly PNG's RGB8 layout. Uses the `png` crate already vendored
/// for album-art decode — no new dependency, stays glibc-2.23-clean.
fn write_png(path: &str, canvas: &Canvas) -> Result<(), String> {
    // Write to a temp file then rename, so a host puller can never read a half-written PNG.
    let tmp = format!("{path}.part");
    let file = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), W as u32, H as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .map_err(|e| e.to_string())?
        .write_image_data(&canvas.to_rgb_bytes())
        .map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(())
}

/// Request that the next rendered frame be saved as a PNG at `path` (NUL-terminated C string).
/// Also marks the UI dirty, because the dirty-flag renderer skips identical frames — without this
/// an idle UI would never repaint and the screenshot would never be produced. Returns 0 on accept.
///
/// This is the agent-facing "show me what's on screen" primitive: it captures the Canvas before
/// presentation.
#[no_mangle]
pub extern "C" fn cinder_request_screenshot(path: *const libc::c_char) -> libc::c_int {
    if path.is_null() {
        return -1;
    }
    let p = unsafe { std::ffi::CStr::from_ptr(path) };
    let p = match p.to_str() {
        Ok(s) if !s.is_empty() => s.to_string(),
        _ => return -1,
    };
    match cell().lock().unwrap().as_mut() {
        Some(r) => {
            r.pending_screenshot = Some(p);
            r.dirty = true; // guarantee a repaint even if the UI is otherwise idle
            0
        }
        None => -1,
    }
}

/// Deliver a logical button press to the navigator. `button` is a `cinder_button_t`
/// (see cinder.h). Theme changes are applied internally; the return value is a
/// `cinder_action_t` the shell should carry out via cinder-audio (0 = nothing).
#[no_mangle]
pub extern "C" fn cinder_input(button: libc::c_int) -> libc::c_int {
    use cinder_ui::nav::Button;
    let b = match button {
        0 => Button::Up,
        1 => Button::Down,
        2 => Button::Left,
        3 => Button::Right,
        4 => Button::Select,
        5 => Button::Back,
        6 => Button::Option,
        7 => Button::Play,
        8 => Button::Home,
        9 => Button::VolUp,
        10 => Button::VolDown,
        11 => Button::Power,
        13 => Button::Next,
        14 => Button::Prev,
        _ => return 0,
    };
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    let actions = r.app.press(b);
    r.dirty = true; // a press changes cursor/screen/HUD — repaint next tick
                    // Keep the renderer's theme in sync with navigator-driven theme changes.
    r.night = r.app.night;
    // Persist UI preferences (theme/visualiser) if this press changed one (no-op otherwise).
    save_settings(r);
    // Report the first actionable result to the shell (audio/USB are the shell's job).
    for a in &actions {
        if let Some(code) = carry_action(r, a) {
            return code;
        }
    }
    0
}

/// The Hold/lock SWITCH changed state (held != 0 = locked). The navigator disables the touchscreen
/// while locked and shows the Lock screen; only held=0 unlocks. Power never unlocks.
#[no_mangle]
pub extern "C" fn cinder_set_hold(held: libc::c_int) {
    if let Some(r) = cell().lock().unwrap().as_mut() {
        r.app.set_hold(held != 0);
        r.night = r.app.night;
        r.dirty = true;
    }
}

/// The Power button has been held down past the long-press threshold: open the Power menu
/// (Power off / Restart / Cancel), Sony's own gesture. Returns 1 if the menu opened, 0 if it was
/// refused (Hold engaged, or a modal is already up). The shell uses the answer to decide whether
/// the eventual RELEASE should still toggle the screen — it must not, if the menu is now showing.
#[no_mangle]
pub extern "C" fn cinder_power_held() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    if r.app.power_held() {
        r.dirty = true;
        1
    } else {
        0
    }
}

/// Is a modal dialog up? The shell asks so the idle screen-blank timer does not blank a
/// "Power off?" prompt out from under the finger that is about to answer it.
#[no_mangle]
pub extern "C" fn cinder_modal_open() -> libc::c_int {
    read(|r| r.app.modal_open() as libc::c_int)
}

/// Force the next `cinder_render_tick` to repaint + blit even if nothing changed. The shell calls
/// this to overwrite anything an external process drew on the framebuffer (e.g. the boot
/// animation's last frame, which survives its kill and would otherwise sit on screen forever
/// because the dirty-flag renderer skips identical frames).
/// This build's version, NUL-terminated, for the shell's `cinder_running.txt` (the installer reads
/// it to say what the player actually runs, not what was last staged).
#[no_mangle]
pub extern "C" fn cinder_version() -> *const c_char {
    concat!(cinder_ui::cinder_version!(), "\0").as_ptr().cast()
}

#[no_mangle]
pub extern "C" fn cinder_force_dirty() {
    write(|r| r.dirty = true);
}

/// Raise the USB mass-storage modal from the shell. Called when the shell auto-detects a PC host
/// (before it flips the gadget to MSC) so the UI shows the same modal a manual settings-row tap
/// would. Idempotent — safe to call every auto-detect poll. Returns 1 if the modal is up.
#[no_mangle]
pub extern "C" fn cinder_show_usb_storage() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    r.app.show_usb_storage();
    r.dirty = true;
    r.app.is_usb_storage() as libc::c_int
}

/// v0.4 has no "When a cable is in": a computer always gets the storage (0).
#[no_mangle]
pub extern "C" fn cinder_usb_cable_mode() -> libc::c_int {
    0
}

/// v0.4 never asks (`cinder_usb_cable_mode` is always 0).
#[no_mangle]
pub extern "C" fn cinder_ask_usb_storage() {}

#[no_mangle]
pub extern "C" fn cinder_render_shutdown() {
    *cell().lock().unwrap() = None; // Framebuffer::drop unmaps
}

// ── The now-playing cover, decoded off the render thread ──────────────────────────────────────
//
// The library-wide art cache above builds 48 px thumbnails in the background. Now Playing needs a
// 480 px cover, which is not cached, so it used to be decoded INLINE at every track change — on the
// render thread, holding the global lock, for ~365 ms. That is a visible freeze on every skip and
// on every track that ends, and it is the larger half of the "playing a song is laggy" report.
//
// One long-lived worker, woken by a slot holding only the LATEST request. A slot rather than a
// queue is the point: while a decode is in flight the user may skip five times, and every cover
// but the last is already garbage by the time it would be drawn. The worker overwrites, so a run
// of skips costs one decode, not five.
/// DIAGNOSTIC: resolve one codepoint through the real font chain and rasterise it, exactly as the
/// renderer does, so `cinder-probe --fontchain` can watch what a single character costs ON DEVICE.
///
/// Why this exists: `text::resolve` walks the Sony fallback chain for any codepoint the bundled
/// fonts lack, and *loads* each font in the chain until one has the glyph. For a codepoint NOTHING
/// has, that means loading all five — including `DFPGothicPW5` (10 MB on disk) — on a device with
/// 467 MB of RAM. Host-side tests can never see that cost. Returns the font id that answered
/// (0..6 = bundled, 16.. = fallback, matching `text::resolve`), or -1 for an invalid codepoint.
#[no_mangle]
pub extern "C" fn cinder_font_probe(cp: u32) -> libc::c_int {
    let Some(ch) = char::from_u32(cp) else {
        return -1;
    };
    // FontSet holds RefCells (single-threaded by design — render runs under the cinder-ffi mutex),
    // so it lives in a thread-local rather than a static: same object across calls, which is what
    // makes the per-character memory delta mean anything.
    thread_local! {
        static FONTS: cinder_ui::text::FontSet = cinder_ui::text::FontSet::load();
    }
    FONTS.with(|f| cinder_ui::text::probe_glyph(f, ch) as libc::c_int)
}

/// The skins on the drive for the style in use (tapes for Cassette, `.wsz` for Winamp), and the
/// name of the one loaded.
fn skin_names_now(r: &Render) -> (Vec<String>, String) {
    if r.app.style() == cinder_ui::style::Style::Cassette {
        let cur = r.tape.as_ref().map(|t| t.name.clone()).unwrap_or_default();
        (tape_load::names_in(&tape_load::ROOTS), cur)
    } else {
        let cur = r.skin.as_ref().map(|s| s.name.clone()).unwrap_or_default();
        (wsz::names_in(&wsz::DIRS), cur)
    }
}

/// Load skin (or tape) `name`, one of `names`, say which it is, and remember it.
fn pick_skin(r: &mut Render, names: &[String], name: Option<String>) {
    let tapes = r.app.style() == cinder_ui::style::Style::Cassette;
    match name {
        None if tapes => r
            .app
            .notify("No tape: copy a tape folder to cinder_cassette/tape"),
        None => r.app.notify("No skin: copy a .wsz to the top of the drive"),
        Some(n) => {
            if tapes {
                r.tape = tape_load::load(&tape_load::ROOTS, &n, None);
                r.tape_tried = true;
                r.app.set_tape_loaded(r.tape.is_some());
                r.tape_pref = n.clone();
            } else {
                r.skin = wsz::find_in(&wsz::DIRS, &n);
                r.skin_tried = true;
                r.app.set_winamp_skin(r.skin.is_some());
                r.skin_pref = n.clone();
            }
            let i = names.iter().position(|x| *x == n).unwrap_or(0) + 1;
            r.app.notify_raw(&format!("{n} ({i}/{})", names.len()));
            save_settings(r);
        }
    }
    r.dirty = true;
}

/// Wampy's user font, and the largest one Cinder will load (see where it is read).
const USER_FONT: &str = "/contents/cinder_font.ttf";
const USER_FONT_MAX: usize = 2 * 1024 * 1024;

/// Park the first shell-visible action from a slider drag. One slot is enough: the moves are
/// idempotent (each carries the slider's current value, not a delta), so if the shell is late and a
/// second arrives first, applying only the newest is not merely acceptable — it is what you want.
fn stash_scrub_action(r: &mut Render, acts: &[cinder_ui::nav::Action]) {
    for a in acts {
        if let Some(code) = carry_action(r, a) {
            r.scrub_act = Some(code);
            return;
        }
    }
}

/// Take the action a slider drag produced (0 = none). The shell calls this after every
/// `cinder_scrub_to` and after `cinder_scrub_end`, and carries out whatever it gets.
#[no_mangle]
pub extern "C" fn cinder_scrub_action() -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    match guard.as_mut() {
        Some(r) => r.scrub_act.take().unwrap_or(0),
        None => 0,
    }
}

/// Push the REAL play position/duration from PlayerService's PlayEventListener
/// (`onPlayTimeUpdated(cur_ms, total_ms)`), plus the real play/pause state. This is what makes the
/// progress bar truthful: it follows seeks and mid-track starts, which the local play-clock
/// estimate cannot, and `total_ms` from the service beats the DB duration for files whose tag
/// metadata is wrong.
///
/// `cur_ms` < 0 means "no update yet" and is ignored (the estimate keeps running). Marking the
/// arrival time rather than resetting `last_pos` is deliberate: `last_pos` is the shared anchor
/// the sleep-timer countdown also uses, so re-anchoring it here would make the sleep timer lose
/// time on every position update.
///
/// Returns 0 on success, -2 if the renderer isn't initialised.
/// Scan the music folders into Cinder's own library index (`cinder_core::library::index_scan`).
#[no_mangle]
pub extern "C" fn cinder_index_scan() -> libc::c_int {
    let db = {
        let guard = cell().lock().unwrap();
        guard.as_ref().and_then(|r| r.db_path.clone())
    };
    cinder_core::library::index_scan(db) as libc::c_int
}

/// One line for the shell's memory log: what the UI's own caches and model hold, in KB. Writes
/// at most `cap` bytes (NUL-terminated); returns the length, or -1 before init.
#[no_mangle]
pub extern "C" fn cinder_mem_report(buf: *mut c_char, cap: libc::c_int) -> libc::c_int {
    if buf.is_null() || cap <= 0 {
        return -1;
    }
    let line = {
        let guard = cell().lock().unwrap();
        let Some(r) = guard.as_ref() else { return -1 };
        let img = |m: &std::collections::HashMap<i64, cinder_ui::art::Image>| {
            m.values().map(|i| i.rgb.len()).sum::<usize>()
        };
        let lib = r.app.library();
        // The library model's rows: each song's strings plus the row itself. Albums keep their own
        // copy of every track (`AlbumRow::track_list`), so that is counted separately.
        let row = |s: &cinder_ui::model::SongRow| {
            std::mem::size_of::<cinder_ui::model::SongRow>()
                + s.title.capacity()
                + s.artist.capacity()
                + s.dur.capacity()
                + s.art.capacity()
        };
        let songs_b: usize = lib.songs.iter().map(row).sum();
        let album_b: usize = lib
            .album_groups
            .iter()
            .flat_map(|g| g.albums.iter())
            .flat_map(|a| a.track_list.iter())
            .map(row)
            .sum();
        let (glyph, glyphs, chain) = r.fonts.mem_report();
        let np_art = r.art_full.as_ref().map_or(0, |i| i.rgb.len())
            + r.art_thumb.as_ref().map_or(0, |i| i.rgb.len());
        format!(
            "thumbs={}KB/{} covers={}KB/{} pl_thumbs={}KB np_art={}KB scaled+grad={}KB glyphs={}KB/{} chain_fonts={} songs={}/{}KB album_tracks={}KB albums={} artists={}",
            img(&lib.thumbs) / 1024,
            lib.thumbs.len(),
            img(&lib.covers) / 1024,
            lib.covers.len(),
            img(&lib.playlist_thumbs) / 1024,
            np_art / 1024,
            cinder_ui::art::cache_bytes() / 1024,
            glyph / 1024,
            glyphs,
            chain,
            lib.songs.len(),
            songs_b / 1024,
            album_b / 1024,
            lib.album_groups.iter().map(|g| g.albums.len()).sum::<usize>(),
            lib.artists.len(),
        )
    };
    let n = line.len().min(cap as usize - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(line.as_ptr(), buf.cast(), n);
        *buf.add(n) = 0;
    }
    n as libc::c_int
}

#[cfg(test)]
mod repeat_tests {
    use super::*;

    /// Four states, each reached once per lap of the button, and a stale value from a file lands
    /// on off.
    #[test]
    fn the_repeat_button_cycles_off_all_album_one() {
        let mut seen = vec![0u8];
        let mut r = 0u8;
        for _ in 0..4 {
            r = next_repeat(r);
            seen.push(r);
        }
        assert_eq!(seen, vec![0, 2, REPEAT_ALBUM, 1, 0]);
        assert_eq!(next_repeat(9), 0);
    }
}

#[cfg(test)]
mod tests;
