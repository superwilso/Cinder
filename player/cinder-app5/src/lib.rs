//! Cinder v0.5 (docs/PLAN_v0.5.md). It exports the same `cinder.h` as v0.4's `cinder-ffi`, so the
//! shell does not change. The difference is who waits for whom:
//!
//! - **Shell calls that change something** only queue a command for the backend thread (`backend.rs`).
//! - **The UI** is the shell's render thread. `cinder_render_tick` and input run there. It draws from
//!   the latest snapshot and never takes a lock the backend holds while working.
//! - **Frames** leave through `cinder-core`'s present thread, as in v0.4.
//!
//! Exports land here one by one as screens are built. Until then the shell harness stubs the rest
//! (`cinder-home/harness/gen_stubs.py --no-ffi=`).

mod about;
mod adjust;
mod airplay;
mod alarm;
mod art_choice;
mod artist_photo;
mod backend;
mod books;
mod bt;
mod clock;
mod covers;
mod cue_tracks;
mod database;
mod delete;
mod dev;
mod device;
mod fetch;
mod fm;
mod glue;
mod late;
mod lib_prefs;
mod licence_list;
mod likes_import;
#[cfg(test)]
mod likes_model_test;
mod lists;
mod live;
mod looks;
mod moods;
mod pages;
mod persist;
mod phone;
mod play_for;
mod play_to;
mod playlist_picture;
mod prefs;
mod presets;
mod preview;
mod queue;
mod radio;
mod receiver;
mod reread;
mod resume;
mod rg;
mod servers;
mod settings;
#[cfg(test)]
mod settings_list;
mod share;
mod shelf;
mod sleep;
mod smart;
mod sound;
mod sound_pages;
mod speakers;
mod stubs;
mod ui;
mod unsaved;
mod updates;
mod usb;
mod usbdac;
mod viz;
mod volume;
mod wifi;
mod zone;

use backend::{Backend, Cmd};
use cinder_core::display::{Framebuffer, Sink, FRAMES_PRESENTED};
use cinder_core::present;
use persist::{Keep, KEEP};
use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use ui::Ui;

fn backend() -> &'static Backend {
    static B: OnceLock<Backend> = OnceLock::new();
    B.get_or_init(|| Backend::start(queue_cell().clone()))
}

fn ui() -> &'static Mutex<Option<Ui>> {
    static U: Mutex<Option<Ui>> = Mutex::new(None);
    &U
}

/// Up Next, shared by the shell's calls and the UI (`queue.rs`).
fn queue_cell() -> &'static Arc<Mutex<queue::Queue>> {
    static Q: OnceLock<Arc<Mutex<queue::Queue>>> = OnceLock::new();
    Q.get_or_init(Default::default)
}

fn queue() -> MutexGuard<'static, queue::Queue> {
    queue_cell().lock().unwrap()
}

/// The shell's string; "" for NULL.
///
/// # Safety
/// `p` is a NUL-terminated string or null.
pub(crate) unsafe fn words(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    CStr::from_ptr(p).to_string_lossy().into_owned()
}

/// The library store last opened: the index scan takes the songs' ids from it.
static DB_PATH: Mutex<Option<String>> = Mutex::new(None);

/// Keep Wi-Fi out of power save while a speaker, the phone remote or the shared drive is served.
#[no_mangle]
pub extern "C" fn cinder_wifi_serving() -> libc::c_int {
    (cinder_core::cast::serving()
        || cinder_core::remote::running()
        || cinder_core::drive::running()
        || cinder_core::renderer::running()) as libc::c_int
}

/// Seconds since network activity. A live speaker or phone connection counts as busy.
#[no_mangle]
pub extern "C" fn cinder_wifi_quiet_s() -> libc::c_int {
    if cinder_core::cast::active() || cinder_core::remote::busy() || cinder_core::drive::busy() {
        return 0;
    }
    cinder_core::net::quiet_s()
}

/// Scan the music folders into Cinder's own library index (`cinder_core::library::index_scan`).
#[no_mangle]
pub extern "C" fn cinder_index_scan() -> libc::c_int {
    cinder_core::library::index_scan(DB_PATH.lock().unwrap().clone()) as libc::c_int
}

/// [`with_ui`], for what answers with an action: while a speaker has the music the transport is its.
fn act_ui(f: impl FnOnce(&mut Ui) -> i32) -> i32 {
    with_ui(|u| {
        let act = servers::carry(receiver::carry(f(u)));
        speakers::carry(u, act)
    })
}

/// Copy `text` into the shell's buffer, cut to fit; its length, -1 for no buffer.
pub(crate) unsafe fn put(text: &str, buf: *mut c_char, cap: libc::c_int) -> libc::c_int {
    if buf.is_null() || cap <= 0 {
        return -1;
    }
    let n = text.len().min(cap as usize - 1);
    std::ptr::copy_nonoverlapping(text.as_ptr(), buf.cast(), n);
    *buf.add(n) = 0;
    n as libc::c_int
}

/// Run an input on the UI and send the backend what it asked for.
fn with_ui(f: impl FnOnce(&mut Ui) -> i32) -> i32 {
    // The words in the chosen language: rows are built (and tapped) in it.
    let _language = cinder_ui::i18n::enter(prefs::language());
    let mut g = ui().lock().unwrap();
    let Some(u) = g.as_mut() else { return 0 };
    let act = f(u);
    for c in u.cmds.drain(..) {
        backend().send(c);
    }
    act
}

static PANICKED: AtomicBool = AtomicBool::new(false);

/// Note a Rust panic for the shell's fault handler. A panic aborts, and the handler takes an
/// abort for a broken heap, which puts the player on Sony's player at once.
fn note_panics() {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            PANICKED.store(true, Ordering::SeqCst);
            prev(info);
        }));
    });
}

/// 1 once Rust has panicked. Only reads a flag: the shell calls this from a signal handler.
#[no_mangle]
pub extern "C" fn cinder_panicked() -> libc::c_int {
    PANICKED.load(Ordering::SeqCst) as libc::c_int
}

/// Open the panel and start the backend. 0 = ok, < 0 = error.
#[no_mangle]
pub extern "C" fn cinder_render_init() -> libc::c_int {
    note_panics();
    backend();
    let sink = if std::env::var_os("CINDER_FFI_HEADLESS").is_some() {
        None
    } else {
        match present::PresentThread::start(Framebuffer::open) {
            Ok(t) => Some(Sink::Threaded(t)),
            Err(e) => {
                eprintln!("cinder-app5: no panel: {e}");
                return -1;
            }
        }
    };
    *ui().lock().unwrap() = Some(Ui::new(sink, queue_cell().clone()));
    0
}

/// Draw a frame if the snapshot moved on. The backend can be busy for any length of time; this
/// never waits for it.
#[no_mangle]
pub extern "C" fn cinder_render_tick() {
    speakers::tick();
    let _language = cinder_ui::i18n::enter(prefs::language());
    let s = backend().snapshot();
    let mut g = ui().lock().unwrap();
    let Some(u) = g.as_mut() else { return };
    u.lit = true;
    // While the library builds the busy ring turns, so every tick draws.
    let moving = u.tick() || u.title_slides();
    let spinning = s.lib == backend::LoadState::Loading || moving;
    let still = !u.dirty && !spinning && !u.moved() && u.drawn == s.version;
    // Only a theme's reels or its visualiser moved: their rows alone are drawn, a tenth of the page
    // or so.
    let rows = if still { u.take_due() } else { None };
    if still && rows.is_none() {
        return;
    }
    if !still {
        u.drop_due();
    }
    u.canvas.set_band(rows);
    u.draw(&s);
    for c in u.cmds.drain(..) {
        backend().send(c);
    }
    u.drawn = s.version;
    u.dirty = false;
    let Ui { sink, canvas, .. } = u;
    if let Some(sink) = sink {
        sink.present(canvas);
    } else {
        FRAMES_PRESENTED.fetch_add(1, Ordering::SeqCst);
    }
    canvas.set_band(None);
}

#[no_mangle]
pub extern "C" fn cinder_frames_presented() -> u64 {
    FRAMES_PRESENTED.load(Ordering::SeqCst)
}

#[no_mangle]
pub extern "C" fn cinder_force_dirty() {
    if let Some(u) = ui().lock().unwrap().as_mut() {
        u.dirty = true;
    }
}

#[no_mangle]
pub extern "C" fn cinder_render_shutdown() {
    *ui().lock().unwrap() = None;
}

/// The shell's position report. It only queues; the title follows on the next frame after the
/// backend has applied it.
///
/// # Safety
/// `uri` is NULL or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_now_playing_uri(
    uri: *const c_char,
    progress: f32,
    playing: libc::c_int,
    battery: libc::c_int,
) -> libc::c_int {
    if speakers::muted(playing != 0) {
        return 1;
    }
    let uri = words(uri);
    rg::sync(Some(&uri));
    // A Preview clip is named on screen but is not Up Next's song (`preview.rs`).
    if !preview::holding() {
        let files = backend().snapshot().files.clone();
        queue().service_track(&uri, &files);
    }
    backend().send(Cmd::NowPlaying {
        uri,
        progress,
        playing: playing != 0,
        battery: battery.clamp(0, 100) as u8,
    });
    // cinder.h: 0 = resolved. The shell confirms a Preview handoff only on 0.
    0
}

/// Play or pause, the moment the shell decides it. The position report below confirms it, but waits
/// while the player thread is busy: a pause right after a skip showed up to 3 s late (12-20).
#[no_mangle]
pub extern "C" fn cinder_set_playing(playing: libc::c_int) {
    if speakers::playing().is_none() {
        backend().send(Cmd::Playing(playing != 0));
    }
}

/// The shell's once-a-second position report; `playing` is what the service says, so it is how a
/// pause reaches the button.
#[no_mangle]
pub extern "C" fn cinder_set_play_position(
    cur_ms: libc::c_int,
    total_ms: libc::c_int,
    playing: libc::c_int,
) -> libc::c_int {
    if speakers::muted(playing != 0) {
        return 0;
    }
    // A Preview clip's clock is not the queue's song's: Up Next keeps the place it was left at,
    // which is where going back starts.
    if preview::holding() {
        backend().send(Cmd::Position {
            cur_ms,
            total_ms,
            playing: playing != 0,
        });
        return 0;
    }
    let s = backend().snapshot();
    {
        let mut q = queue();
        // The playing song's album: only repeat-album asks.
        let album = match q.now().and_then(|id| s.song(id)) {
            Some(r) if q.repeat == queue::REPEAT_ALBUM => album_of(&s.library, r),
            _ => Vec::new(),
        };
        if !q.position(cur_ms, total_ms, playing != 0, &s.files, &album) {
            // A total of 0 leaves the restored or skipped-to song's place alone
            // (`Snapshot::place`). Only the play state changes.
            drop(q);
            backend().send(Cmd::Position {
                cur_ms: 0,
                total_ms: 0,
                playing: playing != 0,
            });
            resume_save(playing == 0);
            return 0;
        }
    }
    resume_save(playing == 0);
    // An audiobook chapter keeps the listener's place (a pause writes it at once).
    let file = queue().now().and_then(|id| s.files.path.get(&id).cloned());
    if let Some(f) = file {
        books::position(&s.library, &f, cur_ms as i64, total_ms as i64, playing != 0);
        if playing == 0 {
            books::flush_now();
        }
    }
    // Once a second: a change of mode reaches the files here.
    rg::sync(None);
    sound_pages::sync();
    backend().send(Cmd::Position {
        cur_ms,
        total_ms,
        playing: playing != 0,
    });
    0
}

#[no_mangle]
pub extern "C" fn cinder_clock_tick() {
    // No frame since the last second: the screen went off by itself.
    with_ui(|u| {
        u.dark_check();
        0
    });
    speakers::tick();
    servers::tick();
    fetch::tick();
    backend().send(Cmd::Clock(cinder_core::current_hhmm()));
    // Settings ▸ Clock and alarm shows and sets from this (v0.4 pushes it the same way).
    if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        device::cinder_set_clock_epoch(d.as_secs() as i64);
    }
    // Up Next too: before anything has played no position report comes.
    resume_save(false);
    for c in volume::due() {
        backend().send(c);
    }
    for w in fm::due() {
        backend().send(Cmd::Save(w));
    }
    if settings::again_due() || unsaved::again_due() {
        backend().send(Cmd::SaveAgain);
    }
}

#[no_mangle]
pub extern "C" fn cinder_set_battery(pct: libc::c_int) {
    backend().send(Cmd::Battery(pct.clamp(0, 100) as u8));
}

/// Open the library store and build the library. The shell calls this on its worker thread for a
/// reload, but on the render loop at boot (`deferred_up`), where the build still costs the loop 1-2 s
/// (51.64 run 4, 2,186 ms): open. It reads the code (0 ok, -1 cannot open, -3 damaged: it then restores its known-good copy and calls
/// again), so the build runs here, in the caller. No UI or backend lock is held meanwhile: the
/// result goes to the backend as one `Arc`, and frames keep drawing throughout.
///
/// # Safety
/// `path` is NULL or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_db_open(path: *const c_char) -> libc::c_int {
    let reopened = DB_PATH.lock().unwrap().replace(words(path)).is_some();
    backend().send(Cmd::LibLoading);
    // A reopen follows USB storage, where themes and palettes may have been copied: Flint reads the
    // verdicts next time.
    if let Some(dir) = settings::dir() {
        backend().send(Cmd::Looks(dir.clone()));
        if reopened {
            std::thread::spawn(move || looks::write_verdicts(&dir, &looks::read(&dir)));
        }
    }
    let rc = match cinder_db::Db::open(&words(path)) {
        Err(e) => {
            eprintln!("cinder-app5: library store won't open: {e}");
            Err(-1)
        }
        Ok(db) => match db.health() {
            // Held by Sony's writer: not damage, and the backup must not go over it. The store's
            // change brings the next open.
            Err(e) if cinder_db::busy(&e) => {
                eprintln!("cinder-app5: library store is busy: {e}");
                Err(-1)
            }
            Err(e) => {
                eprintln!("cinder-app5: library store is damaged: {e}");
                Err(-3)
            }
            // Play counts are read, not counted, so far: v0.4's history drives the played sorts.
            Ok(_) => {
                let stats = cinder_core::stats::Store::open(cinder_core::stats::PATH);
                let mut lib =
                    cinder_core::library::build_library_with(&db, Some(&stats), books::on());
                lib.ignore_the = settings::flag("ignore_the", false);
                // Each book's saved place goes on its row, as v0.4 does.
                cinder_core::books::Store::open(cinder_core::books::PATH).apply(&mut lib.books);
                lib.show_book_folders(books::in_folders().0);
                // The collation ranks every Library order reads (v0.4's `set_library` does the same).
                lib.prepare_order();
                let files = backend::Files::read(&db, &lib);
                // The player's own playlists in front of Sony's copies of them.
                use cinder_core::playlists;
                let mut store = playlists::Store::open(playlists::DIR);
                store.relink(|| db.tracks(cinder_db::Sort::Title).unwrap_or_default());
                let mut lists =
                    playlists::merge(playlists::rows(&store, Some(&db)), &lib.playlists);
                playlist_picture::mark(&store, &mut lists);
                cinder_core::library::auto_playlist_covers(&mut lists);
                // The PC's liked list lands here, as v0.4 applies it, off the render loop.
                let (liked, likes_saved) =
                    likes_import::open(&lib, &files, cinder_core::liked::PATHS);
                Ok(backend::Built {
                    path: words(path),
                    playlists: lists,
                    store,
                    liked,
                    likes_saved,
                    library: std::sync::Arc::new(lib),
                    files: std::sync::Arc::new(files),
                })
            }
        },
    };
    let code = rc.as_ref().map_or_else(|c| *c, |_| 0);
    backend().send(Cmd::Library(rc));
    code
}

/// The card was mounted: its playlists are read on the backend thread. -1 = no count to report yet.
#[no_mangle]
pub extern "C" fn cinder_playlists_reload() -> libc::c_int {
    backend().send(Cmd::Playlists);
    -1
}

/// What the library is built from, as one number (0 = cannot tell). Read-only, any thread.
///
/// # Safety
/// `path` is NULL or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_db_content_signature(path: *const c_char) -> u64 {
    if path.is_null() {
        return 0;
    }
    cinder_db::content_signature(&words(path)).unwrap_or(0)
}

/// The songs of `r`'s album: by its id, or by its name where the id is unknown (v0.4's rule).
fn album_of(lib: &cinder_ui::Library, r: &cinder_ui::model::SongRow) -> Vec<i64> {
    let same = |s: &&cinder_ui::model::SongRow| match (r.album_id, s.album_id) {
        (0, _) | (_, 0) => !r.art.is_empty() && s.art == r.art,
        (a, b) => a == b,
    };
    lib.songs.iter().filter(same).map(|s| s.object_id).collect()
}

/// What the last tap asked to play (`CINDER_ACT_PLAY_INDEX`), or a queue edit: how many files.
#[no_mangle]
pub extern "C" fn cinder_pending_play_count() -> libc::c_int {
    queue().pending.len() as libc::c_int
}

/// Copy file `i` of the pending list into `buf`; returns its full length (snprintf rules: a
/// result >= `cap` was cut and must not be used), or -1.
///
/// # Safety
/// `buf` is NULL or valid for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cinder_pending_play_uri(
    i: libc::c_int,
    buf: *mut c_char,
    cap: libc::c_int,
) -> libc::c_int {
    if buf.is_null() || cap <= 0 {
        return -1;
    }
    let q = queue();
    let Some(p) = q.pending.get(i as usize) else {
        return -1;
    };
    put(p, buf, cap);
    p.len() as libc::c_int
}

/// Where in the pending list to start: the song tapped.
#[no_mangle]
pub extern "C" fn cinder_pending_play_start() -> libc::c_int {
    queue().start as libc::c_int
}

/// A queue edit is ready for PlayerService (reads once).
#[no_mangle]
pub extern "C" fn cinder_take_queue_flush() -> libc::c_int {
    queue().take_flush() as libc::c_int
}

/// Sony's list could not be edited in place: 1 = held to the song's end, 0 = issue it now.
#[no_mangle]
pub extern "C" fn cinder_queue_edit_refused() -> libc::c_int {
    queue().edit_refused() as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_prepare_skip_play() -> libc::c_int {
    let s = backend().snapshot();
    let mut q = queue();
    if q.skip(&s.files) {
        return 1;
    }
    // The service steps itself. Paused, it sends no callback, so name the song now.
    if !s.playing {
        if let Some(uri) = q.step_paused(&s.files) {
            backend().send(Cmd::NowPlaying {
                uri,
                progress: 0.0,
                playing: false,
                battery: s.battery,
            });
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn cinder_prepare_previous_play() -> libc::c_int {
    let files = backend().snapshot().files.clone();
    queue().previous(&files) as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_prev_means_restart() -> libc::c_int {
    queue().prev_restarts() as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_play_position_ms() -> libc::c_int {
    queue().position_ms()
}

#[no_mangle]
pub extern "C" fn cinder_on_last_track() -> libc::c_int {
    queue().on_last() as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_repeat_all_prepare() -> libc::c_int {
    let files = backend().snapshot().files.clone();
    queue().lap_all(&files) as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_get_repeat_one() -> libc::c_int {
    (queue().repeat == queue::REPEAT_ONE) as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_get_repeat_all() -> libc::c_int {
    (queue().repeat == queue::REPEAT_ALL) as libc::c_int
}

/// The Hold switch: the lock screen, until it goes off.
#[no_mangle]
pub extern "C" fn cinder_set_hold(held: libc::c_int) {
    if let Some(u) = ui().lock().unwrap().as_mut() {
        u.set_hold(held != 0);
    }
}

/// Power was held: 1 = its menu opened, so letting go must not darken the screen.
#[no_mangle]
pub extern "C" fn cinder_power_held() -> libc::c_int {
    let mut g = ui().lock().unwrap();
    g.as_mut().is_some_and(|u| u.power_held()) as libc::c_int
}

/// The menu a person is about to answer: the screen must not go dark under it.
#[no_mangle]
pub extern "C" fn cinder_modal_open() -> libc::c_int {
    let g = ui().lock().unwrap();
    g.as_ref().is_some_and(|u| u.power_menu()) as libc::c_int
}

/// A pull down from the top edge: 1 = the panel's, while its setting is on.
#[no_mangle]
pub extern "C" fn cinder_quick_pull_begin(_x: libc::c_int, y: libc::c_int) -> libc::c_int {
    let g = ui().lock().unwrap();
    g.as_ref().is_some_and(|u| u.pull_begin(y)) as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_quick_pull_open() -> libc::c_int {
    let mut g = ui().lock().unwrap();
    g.as_mut().is_some_and(|u| u.pull_open()) as libc::c_int
}

/// The shell's own message.
///
/// # Safety
/// `s` is NULL or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_toast(s: *const c_char) {
    let words = words(s);
    if let Some(u) = ui().lock().unwrap().as_mut() {
        u.say(&words);
    }
}

/// One of the app's own messages, shown in the chosen language.
///
/// # Safety
/// `s` is a NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_toast_key(s: *const c_char) {
    let words = words(s);
    with_ui(|u| {
        u.say(cinder_ui::i18n::text(&words));
        0
    });
}

/// The library is being read again (1), or that is over (0): Settings ▸ Library ▸ Database says so.
#[no_mangle]
pub extern "C" fn cinder_set_rescan(on: libc::c_int) {
    backend().send(Cmd::Rescan(on != 0));
}

/// The shell did not start the rescan (the card is not mounted) and says why in a toast of its own.
#[no_mangle]
pub extern "C" fn cinder_rescan_refused() {}

/// A finger on an Up Next row's handle (or anywhere on the row after a hold): 1 = the row moves
/// with it until it lifts.
#[no_mangle]
pub extern "C" fn cinder_reorder_begin(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    with_ui(|u| u.reorder_begin(x, y, false) as i32)
}

#[no_mangle]
pub extern "C" fn cinder_reorder_begin_hold(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    with_ui(|u| u.reorder_begin(x, y, true) as i32)
}

/// A still hold the reorder did not take: a song row opens its actions (0, drawn); -1 = no hold here.
#[no_mangle]
pub extern "C" fn cinder_hold(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    let _language = cinder_ui::i18n::enter(prefs::language());
    let mut g = ui().lock().unwrap();
    g.as_mut().and_then(|u| u.hold(x, y)).unwrap_or(-1)
}

#[no_mangle]
pub extern "C" fn cinder_reorder_track(dy_px: libc::c_int) {
    if let Some(u) = ui().lock().unwrap().as_mut() {
        u.reorder_track(dy_px);
    }
}

#[no_mangle]
pub extern "C" fn cinder_reorder_release() {
    with_ui(|u| {
        u.reorder_release();
        0
    });
}

/// The shell's boot work is done: read the cached covers and build the missing ones, in the
/// background. The shell logs the ms this took: none here.
#[no_mangle]
pub extern "C" fn cinder_art_cache_start() -> libc::c_int {
    backend().send(Cmd::StartCovers);
    -1
}

/// The shell reports position once a second. Coalesce changes while the backend is busy.
/// A failed write stays dirty for the next report, including when playback is paused.
fn resume_save(paused: bool) {
    if preview::holding() {
        return;
    }
    if let Some(k) = KEEP.lock().unwrap().as_mut() {
        k.update(&queue(), paused);
        if k.schedule() {
            backend().send(Cmd::Persist);
        }
    }
}

/// Bring back what was playing, and keep both files current from here on. 1 = there is a list.
/// Nothing starts.
///
/// # Safety
/// The paths are NULL or NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn cinder_resume_load(seq: *const c_char, pos: *const c_char) -> libc::c_int {
    let (seq, pos) = (words(seq), words(pos));
    if seq.is_empty() || pos.is_empty() {
        return -2;
    }
    let _writer = persist::WRITER.lock().unwrap();
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let (a, b) = (read(&seq), read(&pos));
    let some = !resume::parse(&a, "").list.is_empty();
    let shelf = match seq.rfind('/') {
        Some(i) => format!("{}/shelf5.conf", &seq[..i]),
        None => "shelf5.conf".into(),
    };
    let shelf_body = read(&shelf);
    let (shelf_rev, rev) = {
        let q = queue();
        (q.shelf_rev, q.rev)
    };
    *KEEP.lock().unwrap() = Some(Keep::new(
        [
            (seq, a.clone()),
            (pos, b.clone()),
            (shelf, shelf_body.clone()),
        ],
        rev,
        shelf_rev,
    ));
    // The library open may still be waiting for the backend. Restore the Shelf
    // there too, so both lists use the same file ids even on the very first boot.
    backend().send(Cmd::Resume(a, b, shelf_body));
    some as libc::c_int
}

/// The first ▶ after a start: the list that came back is in the pending list.
#[no_mangle]
pub extern "C" fn cinder_resume_take_pending() -> libc::c_int {
    let files = backend().snapshot().files.clone();
    queue().take_resume(&files) as libc::c_int
}

/// Where in its song the list just taken starts, ms.
#[no_mangle]
pub extern "C" fn cinder_take_play_seek_ms() -> libc::c_int {
    queue().take_seek()
}

#[no_mangle]
pub extern "C" fn cinder_resume_rearm() {
    queue().rearm();
}

#[no_mangle]
pub extern "C" fn cinder_resume_cancel() {
    queue().cancel_resume();
}

/// Before a restart or power off: written here and now, not queued.
#[no_mangle]
pub extern "C" fn cinder_resume_flush() {
    if let Some(k) = KEEP.lock().unwrap().as_mut() {
        k.update(&queue(), true);
    }
    persist::write_pending();
    // Before the backend's flush below, which writes it.
    with_ui(|u| {
        u.keep_place();
        0
    });
    // The rest waits for its moment or its turn on the backend, and neither comes after this.
    books::flush_now();
    for c in volume::flush() {
        backend().send(c);
    }
    for w in fm::due() {
        backend().send(Cmd::Save(w));
    }
    let (done, wait) = std::sync::mpsc::channel();
    backend().send(Cmd::Flush(done));
    // A drive that hangs must not hold the power-off.
    let _ = wait.recv_timeout(std::time::Duration::from_secs(2));
}

/// Keep a scrobble log at `path`.
///
/// # Safety
/// The arguments are NULL or NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn cinder_scrobble_open(
    path: *const c_char,
    client: *const c_char,
) -> libc::c_int {
    let client = match words(client) {
        c if c.is_empty() => "Cinder NW-A55".to_string(),
        c => c,
    };
    backend().send(Cmd::Scrobble(words(path), client));
    0
}

/// The listen clock, once a second while the storage is the player's. The real gap is measured:
/// the shell's loop is slower with the screen off. A long stall credits five seconds at most.
#[no_mangle]
pub extern "C" fn cinder_scrobble_tick(playing: libc::c_int) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let now = std::time::Instant::now();
    let was = LAST.lock().unwrap().replace(now);
    let ms = was.map_or(0, |w| (now - w).as_millis().min(5_000) as u64);
    let playing = speakers::playing().unwrap_or(playing != 0);
    backend().send(Cmd::Listen(playing, ms));
}

/// The sleep timer's minutes are over: 1 once, and the shell pauses.
#[no_mangle]
pub extern "C" fn cinder_sleep_should_pause() -> libc::c_int {
    sleep::due() as libc::c_int
}

/// "At the end of this song" is set.
#[no_mangle]
pub extern "C" fn cinder_get_stop_after() -> libc::c_int {
    (sleep::Sleep::get() == sleep::Sleep::SongEnd || chapter_stops()) as libc::c_int
}

/// Sleep at chapter end rides the same poll: the shell pauses just before a track ends, and a
/// chapter is a track. The setting only applies while a book plays.
fn chapter_stops() -> bool {
    let s = backend().snapshot();
    queue()
        .now()
        .and_then(|id| s.files.path.get(&id))
        .is_some_and(|f| books::stops_after(&s.library, f))
}

#[no_mangle]
pub extern "C" fn cinder_stop_after_done() {
    sleep::Sleep::Off.set();
    // Like the song-end timer, the chapter-end sleep is used up when a chapter's end fires it.
    if chapter_stops() {
        if let Some(w) = settings::set(books::SLEEP_KEY, "0") {
            backend().send(Cmd::Save(w));
        }
    }
}

/// A finger down on the seek bar takes the whole contact.
#[no_mangle]
pub extern "C" fn cinder_scrub_hit(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    with_ui(|u| u.scrub_hit(x, y) as i32)
}

#[no_mangle]
pub extern "C" fn cinder_scrub_to(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    let _language = cinder_ui::i18n::enter(prefs::language());
    let mut g = ui().lock().unwrap();
    g.as_mut().map_or(-1, |u| u.scrub_to(x, y))
}

/// The "audio stopped" banner (`cinder.h`). One atomic store: the shell calls this straight after
/// abandoning a hung Sony call, where a lock could never come back.
#[no_mangle]
pub extern "C" fn cinder_set_ipc_dead(dead: libc::c_int) {
    cinder_ui::chrome::set_ipc_dead(dead.clamp(0, 2) as u8);
}

/// What a slider's move asks for, once.
#[no_mangle]
pub extern "C" fn cinder_scrub_action() -> libc::c_int {
    ui::take_slid()
}

/// The finger lifted: the ms to seek to, or -1. The bar stays there until the next report.
#[no_mangle]
pub extern "C" fn cinder_scrub_end() -> libc::c_int {
    seek_to(with_ui(|u| u.scrub_end()))
}

/// A side key held: see `cinder.h`.
#[no_mangle]
pub extern "C" fn cinder_hold_seek(delta_ms: libc::c_int) -> libc::c_int {
    // A speaker's music and a preview's clip are not moved about in from the keys.
    if speakers::on() || preview::holding() {
        return 0;
    }
    let s = backend().snapshot();
    with_ui(|u| u.hold_seek(&s, delta_ms) as i32)
}

#[no_mangle]
pub extern "C" fn cinder_hold_seek_end(seek: libc::c_int) -> libc::c_int {
    let s = backend().snapshot();
    seek_to(with_ui(|u| u.hold_seek_end(&s, seek != 0)))
}

/// The seek bar let go at `ms` (-1: nowhere): what the shell should seek to.
fn seek_to(ms: libc::c_int) -> libc::c_int {
    if ms >= 0 {
        cinder_notify_seek_ms(ms);
        if speakers::seek(ms) {
            return -1;
        }
    }
    ms
}

/// The shell moved playback to `ms`: the bar goes there now, not at the next report.
#[no_mangle]
pub extern "C" fn cinder_notify_seek_ms(ms: libc::c_int) {
    // Not a clip's seek to its chorus: that is not where the queue's song was left.
    if !preview::holding() {
        queue().moved_to(ms);
    }
    backend().send(Cmd::Seek(ms));
}

/// Search is an install option: its button shows only when the shell says so.
#[no_mangle]
pub extern "C" fn cinder_set_search_enabled(on: libc::c_int) {
    if let Some(u) = ui().lock().unwrap().as_mut() {
        u.search_on = on != 0;
        u.dirty = true;
    }
}

/// 1 if PlayerService cannot decode this file (a FLAC wider than 24 bits), else 0.
///
/// # Safety
/// `uri` is NULL or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_uri_undecodable(uri: *const c_char) -> libc::c_int {
    backend().snapshot().files.undecodable.contains(&words(uri)) as libc::c_int
}

/// A vertical drag in progress, px (positive shows later rows).
#[no_mangle]
pub extern "C" fn cinder_touch_drag(dy_px: libc::c_int) {
    with_ui(|u| {
        u.drag(dy_px);
        0
    });
}

/// The drag's release velocity, px/s, for momentum.
#[no_mangle]
pub extern "C" fn cinder_touch_fling(velocity_px_s: libc::c_int) {
    if let Some(u) = ui().lock().unwrap().as_mut() {
        u.fling(velocity_px_s);
    }
}

/// A new contact stops a fling.
#[no_mangle]
pub extern "C" fn cinder_touch_down() {
    if let Some(u) = ui().lock().unwrap().as_mut() {
        u.stop_fling();
    }
}

/// A tap at UI coordinates; returns a `cinder_action_t`.
#[no_mangle]
pub extern "C" fn cinder_tap(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    act_ui(|u| u.tap(x, y))
}

/// A drag that starts on the Library's A–Z rail or scroll bar scrolls by it. 1: it is the rail's.
#[no_mangle]
pub extern "C" fn cinder_sbar_begin(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    with_ui(|u| u.sbar_begin(x, y) as i32)
}

/// The rail drag moved `dy` px from where it began.
#[no_mangle]
pub extern "C" fn cinder_sbar_track(dy: libc::c_int) {
    with_ui(|u| {
        u.sbar_track(dy);
        0
    });
}

#[no_mangle]
pub extern "C" fn cinder_sbar_release() {
    with_ui(|u| {
        u.sbar_release();
        0
    });
}

/// A horizontal swipe (`dir` < 0 = leftward) starting at `(x, y)`.
#[no_mangle]
pub extern "C" fn cinder_swipe(dir: libc::c_int, x: libc::c_int, y: libc::c_int) -> libc::c_int {
    act_ui(|u| u.swipe(dir, x, y))
}

/// A horizontal drag moved `dx_px` from where it began at `y`: 1 = a row takes it and follows.
#[no_mangle]
pub extern "C" fn cinder_swipe_track(dx_px: libc::c_int, y: libc::c_int) -> libc::c_int {
    with_ui(|u| u.swipe_track(dx_px, y) as i32)
}

/// The finger lifted from a row that followed it: the row eases home.
#[no_mangle]
pub extern "C" fn cinder_swipe_release() {
    with_ui(|u| {
        u.swipe_release();
        0
    });
}

/// A vertical drag ended `dy` px down on Now Playing: what Controls picked. 1: it took it;
/// another value but 0: it took it, and that is an action to carry out.
#[no_mangle]
pub extern "C" fn cinder_np_swipe(dy: libc::c_int) -> libc::c_int {
    with_ui(|u| u.np_swipe(dy).map_or(0, |act| act.max(1)))
}

/// A swipe up from the bottom edge: the Shelf. 0: not here.
#[no_mangle]
pub extern "C" fn cinder_shelf_swipe() -> libc::c_int {
    with_ui(|u| u.open_shelf() as i32)
}

/// A hardware button (`cinder_button_t`).
#[no_mangle]
pub extern "C" fn cinder_input(button: libc::c_int) -> libc::c_int {
    act_ui(|u| u.input(button))
}

/// For tests: the latest snapshot.
#[cfg(test)]
fn latest() -> std::sync::Arc<backend::Snapshot> {
    backend().snapshot()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// The backend is one per process: tests that send it the playing file take turns.
    pub(crate) static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The plan's stall test: while the backend is busy for 500 ms, the UI keeps drawing (no frame
    /// over 20 ms) and a shell call returns at once (under 1 ms).
    #[test]
    fn a_busy_backend_never_stalls_a_frame_or_a_call() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // Its frames run the settings pass: without the lock it marks another test's first start seen.
        let _turn = crate::settings::fresh();
        std::env::set_var("CINDER_FFI_HEADLESS", "1");
        assert_eq!(cinder_render_init(), 0);
        backend().send(Cmd::Sleep(500));
        let t = Instant::now();
        unsafe { cinder_set_now_playing_uri(c"/music/Atlas Hands.flac".as_ptr(), 0.4, 1, 78) };
        assert!(
            t.elapsed() < Duration::from_millis(1),
            "a call waited on the backend"
        );
        // A frame that waited on the backend would take its 500 ms; the limit sits well under that
        // and well over a raster (~5 ms release, ~50 ms unoptimised), so a busy test machine cannot
        // fail it. The 16 ms raster budget is measured on the player (`devctl.sh stalls`).
        let budget = Duration::from_millis(if cfg!(debug_assertions) { 200 } else { 100 });
        for _ in 0..30 {
            cinder_force_dirty();
            let t = Instant::now();
            cinder_render_tick();
            assert!(t.elapsed() < budget, "frame took {:?}", t.elapsed());
        }
        // The title arrives once the backend is free.
        let t = Instant::now();
        while latest().title != "Atlas Hands" {
            assert!(t.elapsed() < Duration::from_secs(2), "the command was lost");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    /// A panic is told apart from a broken heap: the shell counts it as one crash.
    #[test]
    fn a_panic_is_noted_for_the_fault_handler() {
        note_panics();
        let _ = std::panic::catch_unwind(|| panic!("on purpose"));
        assert_eq!(cinder_panicked(), 1);
    }

    /// Power off: what the backend still had queued, and a volume step just made, are on the drive
    /// when the flush returns.
    #[test]
    fn the_flush_before_power_off_writes_what_was_still_waiting() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let _turn = crate::settings::fresh();
        let d = std::env::temp_dir().join(format!("app5-flush-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let conf = d.join("cinder_settings.conf");
        std::fs::write(&conf, "volume=40\n").unwrap();
        let c = std::ffi::CString::new(conf.to_str().unwrap()).unwrap();
        unsafe { settings::cinder_settings_load(c.as_ptr()) };
        assert!(volume::step(false));
        let marks = d.join("marks.tsv");
        backend().send(Cmd::Sleep(300));
        backend().send(Cmd::Write(
            marks.to_str().unwrap().into(),
            "kept".into(),
            None,
        ));
        cinder_resume_flush();
        let kept = std::fs::read_to_string(&marks).unwrap_or_default();
        let saved = std::fs::read_to_string(&conf).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(kept, "kept", "a queued write");
        assert!(saved.contains("volume=39"), "the level: {saved}");
    }

    /// Up Next made before anything has played is saved: until then no position report comes.
    #[test]
    fn up_next_edited_before_the_first_play_is_saved() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let _turn = crate::settings::fresh();
        let old = std::mem::take(&mut *queue());
        let d = std::env::temp_dir().join(format!("app5-tick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let path = |n: &str| std::ffi::CString::new(d.join(n).to_str().unwrap()).unwrap();
        let (seq, pos) = (path("queue.conf"), path("resume.conf"));
        unsafe { cinder_resume_load(seq.as_ptr(), pos.as_ptr()) };
        let files = backend::Files {
            path: (1..=3).map(|i| (i, format!("/m/{i}"))).collect(),
            ..Default::default()
        };
        queue().play(&[1, 2, 3], 0, &files);
        cinder_clock_tick();
        let t = Instant::now();
        let mut got = String::new();
        while !got.starts_with("ctx=1,2,3") && t.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
            got = std::fs::read_to_string(d.join("queue.conf")).unwrap_or_default();
        }
        *persist::KEEP.lock().unwrap() = None;
        *queue() = old;
        std::fs::remove_dir_all(&d).unwrap();
        assert!(got.starts_with("ctx=1,2,3"), "not saved: {got:?}");
    }
    /// A pause reaches the button and the times through the shell's position report (51.64 run 4:
    /// it did not), and a paused player's repeated report publishes nothing to redraw.
    #[test]
    fn the_position_report_drives_play_state_and_times() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        cinder_set_play_position(107_000, 272_000, 1);
        let s = wait_for(|s| s.playing && s.elapsed == "1:47");
        assert_eq!(s.remaining, "-2:45");
        cinder_set_play_position(107_000, 272_000, 0);
        wait_for(|s| !s.playing);
        cinder_set_play_position(107_000, 272_000, 0);
        // A command that does publish marks the end of the queue: one version on, no more.
        let v = latest().version;
        cinder_set_battery(i32::from(latest().battery) ^ 1);
        wait_for(|s| s.version > v);
        assert_eq!(latest().version, v + 1, "the repeat published nothing");
    }

    #[test]
    fn a_pause_shows_before_the_next_position_report() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        cinder_set_play_position(107_000, 272_000, 1);
        wait_for(|s| s.playing && s.pos_ms == 107_000);
        cinder_set_playing(0);
        let s = wait_for(|s| !s.playing);
        // It stops where the song had got to since the report, and stays there.
        assert!((107_000..109_000).contains(&s.pos_ms), "{}", s.pos_ms);
        assert_eq!(s.now_ms() as i32, s.pos_ms);
        cinder_set_playing(1);
        wait_for(|s| s.playing);
        cinder_set_play_position(107_000, 272_000, 0);
        wait_for(|s| !s.playing);
    }

    #[test]
    fn paused_service_cannot_replace_the_restored_clock() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let old = std::mem::take(&mut *queue());
        cinder_set_play_position(3_000, 291_000, 1);
        wait_for(|s| s.playing && s.pos_ms == 3_000);
        queue().restore(resume::parse("ctx=1", "track=1\npos=3000"));
        // On the player the previous service track kept reporting 0:26 every second.
        cinder_set_play_position(26_370, 339_600, 0);
        let s = wait_for(|s| !s.playing);
        *queue() = old;
        assert_eq!((s.pos_ms, s.total_ms), (3_000, 291_000));
    }

    #[test]
    fn pausing_just_after_a_skip_never_replays_the_previous_time() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // A cast test can leave its own list waiting for the first Play. This player
        // already owns its list and must accept the new track's first paused sample.
        *queue() = Default::default();
        unsafe { cinder_set_now_playing_uri(c"/music/first.flac".as_ptr(), 0.0, 1, 78) };
        cinder_set_play_position(32_000, 185_000, 1);
        wait_for(|s| s.elapsed == "0:32");
        unsafe { cinder_set_now_playing_uri(c"/music/second.flac".as_ptr(), 0.0, 1, 78) };
        cinder_set_play_position(32_000, 185_000, 1);
        cinder_set_play_position(32_000, 185_000, 0);
        let s = wait_for(|s| s.uri.ends_with("second.flac") && !s.playing);
        assert_eq!((s.pos_ms, s.total_ms), (0, 0));
        assert!(s.elapsed.is_empty() && s.remaining.is_empty());
        cinder_set_play_position(500, 185_000, 0);
        let s = wait_for(|s| s.pos_ms == 500);
        assert_eq!(s.total_ms, 185_000);
        assert!(!s.playing);
    }

    /// The shell reads the sensors only while Settings ▸ System ▸ Device is the screen.
    #[test]
    fn the_shell_reads_sensors_only_on_the_device_page() {
        use prefs::Group;
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let old = ui().lock().unwrap().take();
        *ui().lock().unwrap() = Some(Ui::new(None, queue_cell().clone()));
        assert_eq!(device::cinder_device_wants_detail(), 0);
        ui().lock().unwrap().as_mut().unwrap().screen = ui::Screen::Settings(Group::Device);
        assert_eq!(device::cinder_device_wants_detail(), 1);
        *ui().lock().unwrap() = old;
    }

    /// The boot's own call. It once held Up Next's lock twice in one statement and never returned
    /// (12-01, the first player start with the Shelf in it).
    #[test]
    fn bringing_the_list_back_returns() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("app5-resume-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("queue.conf"), "ctx=1,2\nidx=1\n").unwrap();
        std::fs::write(dir.join("resume.conf"), "track=2\npos=9000\n").unwrap();
        let c = |n: &str| std::ffi::CString::new(dir.join(n).to_str().unwrap()).unwrap();
        let (q, r) = (c("queue.conf"), c("resume.conf"));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(unsafe { cinder_resume_load(q.as_ptr(), r.as_ptr()) }));
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok(1));
        // The load only queues Resume. Let it finish before another test uses this player.
        let mark = u8::from(latest().battery == 0);
        cinder_set_battery(i32::from(mark));
        wait_for(|s| s.battery == mark);
        *queue() = Default::default();
        *KEEP.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Wait for the backend to publish a snapshot that passes `ok`.
    fn wait_for(ok: impl Fn(&backend::Snapshot) -> bool) -> std::sync::Arc<backend::Snapshot> {
        let t = Instant::now();
        loop {
            let s = latest();
            if ok(&s) {
                return s;
            }
            assert!(
                t.elapsed() < Duration::from_secs(10),
                "the backend never got there"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A store file built from SQL, the way Sony's scanner lays out the tables the build reads.
    fn store(name: &str, sql: &str) -> std::ffi::CString {
        let path = std::env::temp_dir().join(format!("app5-{}-{name}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = cinder_db::Db::open_in_memory_with(|c| c.execute_batch(sql)).unwrap();
        let p = path.to_str().unwrap();
        db.conn()
            .execute_batch(&format!("VACUUM INTO '{p}'"))
            .unwrap();
        std::ffi::CString::new(p).unwrap()
    }

    fn two_tracks(name: &str) -> std::ffi::CString {
        two_tracks_in(name, "/music")
    }

    /// Two songs of one album, in folder `dir`.
    pub(crate) fn two_tracks_in(name: &str, dir: &str) -> std::ffi::CString {
        store(
            name,
            &r#"
            CREATE TABLE albums  (id INTEGER PRIMARY KEY, initial INTEGER, sort_str TEXT, search_str TEXT, value TEXT);
            CREATE TABLE artists (id INTEGER PRIMARY KEY, initial INTEGER, sort_str TEXT, search_str TEXT, value TEXT, imagefile TEXT, face_x INTEGER, face_y INTEGER, face_w INTEGER, face_h INTEGER);
            CREATE TABLE schema  (prop_type INTEGER, akey INTEGER, data_type INTEGER, prop_name TEXT, PRIMARY KEY(prop_type,akey));
            CREATE TABLE object_ext_int (object_id INTEGER, akey INTEGER, value INTEGER DEFAULT 0, PRIMARY KEY(object_id,akey));
            CREATE TABLE images  (id INTEGER PRIMARY KEY, dataform INTEGER, dataoffset INTEGER, datasize INTEGER, value TEXT, digest TEXT, bmpfile TEXT, bmpwidth INTEGER, bmpheight INTEGER);
            CREATE TABLE releaseyears (id INTEGER PRIMARY KEY, initial INTEGER, sort_str TEXT, search_str TEXT, value TEXT);
            CREATE TABLE object_body (
                object_id INTEGER PRIMARY KEY AUTOINCREMENT, object_type INTEGER NOT NULL,
                parent_id INTEGER, reference_id INTEGER,
                child_index INTEGER, media_type INTEGER DEFAULT 0, format INTEGER DEFAULT 0,
                initial INTEGER, sort_str TEXT, search_str TEXT, title TEXT DEFAULT "",
                addedtime INTEGER DEFAULT 0, filename TEXT, filesize INTEGER,
                series_no INTEGER, disc_no INTEGER, is_high_resolution INTEGER,
                album_id INTEGER, artist_id INTEGER, albumartist_id INTEGER, releaseyear_id INTEGER, othumb_id INTEGER, mthumb_id INTEGER);
            INSERT INTO albums  VALUES (10,0,'last smoke','last smoke','Last Smoke');
            INSERT INTO artists VALUES (20,0,'leftwich','leftwich','Benjamin Francis Leftwich',NULL,0,0,0,0);
            INSERT INTO object_body (object_id,object_type,media_type,title,filename,series_no,disc_no,album_id,artist_id,albumartist_id)
              VALUES (1,1,1,'Atlas Hands','/music/atlas.flac',1,1,10,20,20);
            INSERT INTO object_body (object_id,object_type,media_type,title,filename,series_no,disc_no,album_id,artist_id,albumartist_id)
              VALUES (2,1,1,'Box of Stones','/music/box.flac',2,1,10,20,20);
            "#
            .replace("/music", dir),
        )
    }

    // Start with two internal tracks and a queue whose songs are all on an absent card, then one
    // where only some are. A shutdown without any new playback leaves the old list and time alone.
    #[test]
    fn a_boot_without_the_card_keeps_the_list_until_another_is_played() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let good = two_tracks("no-card");
        let rev = latest().library_rev;
        assert_eq!(unsafe { cinder_db_open(good.as_ptr()) }, 0);
        let s = wait_for(|s| s.library_rev != rev && s.lib == backend::LoadState::Ready);
        assert_eq!(s.files.path.len(), 2);
        assert!(!s.files.path.contains_key(&9001) && !s.files.path.contains_key(&9002));
        let dir = std::env::temp_dir().join(format!("app5-no-card-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (seq, pos) = (dir.join("queue.conf"), dir.join("resume.conf"));
        let shelf = dir.join("shelf5.conf");
        let bookmark = "track=9002\npos=61000\n";
        let c = |p: &std::path::Path| std::ffi::CString::new(p.to_str().unwrap()).unwrap();
        for list in ["ctx=9001,9002\nidx=1\n", "ctx=9001,1,9002,2\nidx=2\n"] {
            let parked = format!("now=search\n\nplace=upnext\n{list}{bookmark}");
            std::fs::write(&shelf, &parked).unwrap();
            std::fs::write(&seq, list).unwrap();
            std::fs::write(&pos, bookmark).unwrap();
            assert!(unsafe { cinder_resume_load(c(&seq).as_ptr(), c(&pos).as_ptr()) } >= 0);
            // Wait for the queued restore to complete before the shell flushes on power-off.
            let mark = u8::from(latest().battery == 0);
            cinder_set_battery(i32::from(mark));
            wait_for(|s| s.battery == mark);
            cinder_resume_flush();
            assert_eq!(std::fs::read_to_string(&shelf).unwrap(), parked);
            assert_eq!(std::fs::read_to_string(&seq).unwrap(), list);
            assert_eq!(std::fs::read_to_string(&pos).unwrap(), bookmark);
        }
        assert!(queue().play(&[2, 1], 0, &s.files));
        cinder_resume_flush();
        let replacement = resume::parse(
            &std::fs::read_to_string(seq).unwrap(),
            &std::fs::read_to_string(pos).unwrap(),
        );
        *queue() = Default::default();
        *KEEP.lock().unwrap() = None;
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_file(good.to_str().unwrap()).unwrap();
        assert_eq!(replacement.list, [2, 1]);
        assert_eq!((replacement.song, replacement.pos_ms), (2, 0));
    }

    /// The shell reads the code (0 / -1 / -3: it restores its known-good copy on -3), and the
    /// library reaches the snapshot as one piece. A failed reopen keeps what is already shown.
    #[test]
    fn opening_the_store_publishes_the_library_and_answers_the_shells_codes() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let good = two_tracks("good");
        let rev = latest().library_rev;
        assert_eq!(unsafe { cinder_db_open(good.as_ptr()) }, 0);
        let s = wait_for(|s| s.library_rev != rev && s.lib == backend::LoadState::Ready);
        assert_eq!(s.library.songs.len(), 2);
        assert_eq!(s.library.album_count(), 1);
        assert_eq!(
            s.files.path.get(&2).map(String::as_str),
            Some("/music/box.flac")
        );
        // The playing file is named from the library, not its file name.
        unsafe { cinder_set_now_playing_uri(c"/music/box.flac".as_ptr(), 0.5, 1, 80) };
        let s = wait_for(|s| s.title == "Box of Stones");
        assert_eq!(
            (s.now_id, s.artist.as_str()),
            (Some(2), "Benjamin Francis Leftwich")
        );

        assert_eq!(
            unsafe { cinder_db_open(c"/nonexistent/MTPDB.dat".as_ptr()) },
            -1
        );
        let s = wait_for(|s| s.lib == backend::LoadState::Failed(-1));
        assert_eq!(
            s.library.songs.len(),
            2,
            "a failed reopen blanked the library"
        );

        let damaged = store("damaged", "CREATE TABLE albums (id INTEGER PRIMARY KEY);");
        assert_eq!(unsafe { cinder_db_open(damaged.as_ptr()) }, -3);
        wait_for(|s| s.lib == backend::LoadState::Failed(-3));
        assert_ne!(unsafe { cinder_db_content_signature(good.as_ptr()) }, 0);
        for f in [good, damaged] {
            let _ = std::fs::remove_file(f.to_str().unwrap());
        }
    }
}
