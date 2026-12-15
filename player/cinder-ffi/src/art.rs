//! Cover art: the fetch worker, the cache build, and the now-playing cover decode.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

// Album art from the Cover Art Archive (net::fetch_cover), the same way: the cover decoder found
// none for the song playing (COVER_NONE = its object id; no embedded art and no image in its
// folder), so cinder_clock_tick asks, once a boot per folder. The cover is saved as cover.jpg in the
// song's folder, where `art_load::folder_cover` (and every other player) finds it, so only a folder
// that holds this album alone gets one. ART_DONE names the song to decode again.
pub(crate) static ART_BUSY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) static ART_DONE: Mutex<Option<i64>> = Mutex::new(None);

pub(crate) static ART_ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(crate) static COVER_NONE: Mutex<Option<i64>> = Mutex::new(None);

/// True when every audio file in `dir` is one of `album` (full paths, as the database has them).
pub(crate) fn folder_is_only(dir: &str, album: &std::collections::HashSet<String>) -> bool {
    const AUDIO: [&str; 12] = [
        "flac", "mp3", "m4a", "aac", "wav", "aif", "aiff", "dsf", "dff", "ogg", "opus", "wma",
    ];
    let Ok(rd) = std::fs::read_dir(dir) else {
        return false;
    };
    rd.filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, e)| AUDIO.contains(&e.to_ascii_lowercase().as_str()))
        })
        .all(|n| album.contains(&format!("{dir}/{n}")))
}

pub(crate) fn art_fetch(db: &cinder_db::Db, t: &cinder_db::Track) {
    use std::sync::atomic::Ordering;
    let Some(dir) = std::path::Path::new(&t.filename)
        .parent()
        .and_then(|d| d.to_str())
        .map(str::to_string)
    else {
        return;
    };
    if t.album.trim().is_empty() || ART_BUSY.load(Ordering::SeqCst) {
        return;
    }
    {
        let mut asked = ART_ASKED.lock().unwrap();
        if asked.contains(&dir) {
            return;
        }
        asked.push(dir.clone());
    }
    let album: std::collections::HashSet<String> = t
        .album_id
        .and_then(|id| db.album_tracks(id).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|x| x.filename)
        .collect();
    if album.is_empty() || ART_BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let artist = if t.album_artist.trim().is_empty() {
        t.artist.clone()
    } else {
        t.album_artist.clone()
    };
    let (title, oid) = (t.album.clone(), t.object_id);
    let spawned = std::thread::Builder::new()
        .name("cinder-art".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let r = if folder_is_only(&dir, &album) {
                net::fetch_cover(&dir, &artist, &title, cinder_ui::cinder_version!())
            } else {
                Err("its folder holds other songs too; not guessing".into())
            };
            eprintln!(
                "cinder-ffi: art: {artist} - {title} -> {}",
                match &r {
                    Ok(true) => "saved cover".to_string(),
                    Ok(false) => "none found".to_string(),
                    Err(e) => e.clone(),
                }
            );
            if let Ok(true) = r {
                *ART_DONE.lock().unwrap() = Some(oid);
            }
            ART_BUSY.store(false, Ordering::SeqCst);
        });
    if spawned.is_err() {
        ART_BUSY.store(false, Ordering::SeqCst);
    }
}

/// Set by [`cinder_art_cache_defer`]: the next [`cinder_db_open`] leaves the cover cache for
/// [`cinder_art_cache_start`]. Reading 431 cached thumbnails took 457 ms of start-up, before the
/// touchscreen opened (11-10); the covers can arrive a moment after the first tap instead.
pub(crate) static ART_DEFER: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) static ART_PENDING: Mutex<Option<String>> = Mutex::new(None);

#[no_mangle]
pub extern "C" fn cinder_art_cache_defer() {
    ART_DEFER.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Load the cover cache a deferred open left behind. Returns how long it took in ms, or -1 when
/// nothing was waiting.
#[no_mangle]
pub extern "C" fn cinder_art_cache_start() -> libc::c_int {
    let Some(p) = ART_PENDING.lock().unwrap().take() else {
        return -1;
    };
    let t = std::time::Instant::now();
    repaint(|r| {
        if r.db_path.as_deref() == Some(p.as_str()) {
            start_art_cache(r, &p);
        }
    });
    t.elapsed().as_millis().min(i32::MAX as u128) as libc::c_int
}

/// Push the currently-playing track. Strings are copied; NULL = empty.
/// `progress` is 0..1; `playing`/`battery` as shown in the status/transport.
/// Open the library DB (read-only). Call after `cinder_render_init`. Returns 0 on success,
/// -1 on open failure, -2 if the renderer isn't initialised. Path is e.g. "/db/MTPDB.dat".
/// Load whatever cover thumbnails are already cached into the live library, then start the
/// background builder for the rest.
///
/// Called with the renderer lock held (from `cinder_db_open`), so it must not block: the disk load
/// is a few MB of sequential reads off ext4, and the decoding — 365 ms per album — happens on the
/// spawned thread, which takes the lock only to hand over each finished thumbnail.
pub(crate) fn start_art_cache(r: &mut Render, db_path: &str) {
    let Some(plan) = r.db.as_ref().and_then(art_cache::plan) else {
        return;
    };
    art_cache_install(r, plan, db_path);
}

pub(crate) fn art_cache_install(r: &mut Render, plan: art_cache::ArtPlan, db_path: &str) {
    let art_cache::ArtPlan {
        sources,
        cached,
        todo,
        mut missing_48,
    } = plan;
    r.art_cache_keys = sources.iter().map(|(aid, _, k)| (*aid, *k)).collect();
    // A cover that missed before these keys existed gets its chance now.
    r.grid_miss.clear();
    art_cache::set_live_keys(sources.iter().map(|(_, _, k)| *k));
    let have = cached.len();
    r.app.library_mut().thumbs = cached;
    spawn_artist_photos();
    eprintln!(
        "cinder-ffi: art cache: {have} cached, {} to decode (~{} s of background work)",
        todo.len(),
        todo.len() * 2 / 5,
    );
    if todo.is_empty() {
        return;
    }
    if ART_BUILDER_RUNNING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return; // a rebuild is already in flight (cinder_db_open can be called again)
    }
    let path = db_path.to_string();
    std::thread::spawn(move || {
        cinder_core::lower_thread_priority();
        // The thread opens its OWN read-only DB handle rather than sharing the renderer's: no
        // lifetime plumbing, no lock held across a 365 ms decode, and a read-only SQLite handle
        // per thread is exactly what rusqlite wants.
        let db = match cinder_db::Db::open(&path) {
            Ok(db) => db,
            Err(e) => {
                eprintln!("cinder-ffi: art cache: builder can't open {path}: {e}");
                ART_BUILDER_RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
                return;
            }
        };
        let total = todo.len();
        let mut done = 0usize;
        // RETRY THE FAILURES, because the commonest reason for one is that this ran too early.
        //
        // The builder starts from `cinder_db_open`, which happens during boot — and the music
        // itself lives on `/data/mnt/internal` and `/data/mnt/external`, which are not mounted yet
        // at that point. Every decode then fails instantly with `magic=unreadable`, the single pass
        // finishes in a few seconds having built almost nothing, and nothing ever tries again.
        // Measured on device 2026-08-19: `builder finished — 7/317 covers decoded`, done by 15 s of
        // uptime; the same code run from cinder-probe a few minutes later built 180 without a miss.
        //
        // This was invisible for as long as a full cache existed, because `todo` was then empty. It
        // only surfaced when the cache was discarded for a scaler change and had to rebuild from
        // nothing — which is also exactly when a user notices, since every cover is a gradient.
        //
        // So: sweep, keep what failed, wait, sweep again. The delay grows because a mount that is
        // not there after a minute is unlikely to appear in the next second, and each round is
        // silent when there is nothing left to do.
        let mut queue = todo;
        let mut round = 0u32;
        while !queue.is_empty() && round <= ART_BUILD_ROUNDS {
            if round > 0 {
                let wait = std::time::Duration::from_secs(10 * round as u64);
                eprintln!(
                    "cinder-ffi: art cache: {} covers unreadable (media not mounted yet?) — \
                     retrying in {} s",
                    queue.len(),
                    wait.as_secs()
                );
                std::thread::sleep(wait);
            }
            let mut failed = Vec::new();
            let mut stop = false;
            for (album_id, object_id, key) in std::mem::take(&mut queue) {
                // /data reached the reserve (#46): every further cover would be decoded for
                // nothing, so the rest stay gradients until the next start.
                if art_cache::full() {
                    stop = true;
                    break;
                }
                // Only the 96 is missing and it would not be kept: skip the 365 ms decode.
                let had_48 = art_cache::has_thumb(key);
                if had_48 && !art_cache::cover_fits(missing_48) {
                    continue;
                }
                // Decode OUTSIDE the lock. This is the expensive part and the UI must keep painting
                // through it.
                let others = missing_48.saturating_sub(usize::from(!had_48));
                let Some(t48) = art_cache::build_for_album(&db, key, album_id, object_id, others)
                else {
                    failed.push((album_id, object_id, key));
                    continue;
                };
                if !had_48 {
                    missing_48 = missing_48.saturating_sub(1);
                }
                done += 1;
                if let Ok(mut g) = cell().lock() {
                    let Some(r) = g.as_mut() else {
                        stop = true;
                        break;
                    }; // renderer gone — stop
                    r.app.library_mut().thumbs.insert(album_id, t48);
                    r.grid_miss.remove(&album_id);
                    // ONLY IF THE SCREEN CAN SHOW ARTWORK AT ALL. This was unconditional, and the
                    // comment said "may be on screen right now" — on a first boot that is ~340
                    // forced full-screen rasters and blits over the ~2.7 minutes the builder runs,
                    // most of them repainting a byte-identical Settings or Bluetooth screen
                    // (audit B11). The renderer forces a full repaint every 5 s anyway, so the
                    // worst case here is a cover that lands up to five seconds later on a screen
                    // that was not showing it.
                    r.dirty = r.dirty || r.app.shows_album_art();
                }
                // Yield between albums. The builder is strictly background work: a cover that shows
                // up a minute later costs the user nothing, whereas competing with the render
                // thread for this single core would be visible immediately as scroll stutter.
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
            if stop {
                break;
            }
            queue = failed;
            round += 1;
        }
        if !queue.is_empty() {
            eprintln!(
                "cinder-ffi: art cache: giving up on {} covers after {ART_BUILD_ROUNDS} retries — \
                 they are missing, not late",
                queue.len()
            );
        }
        eprintln!("cinder-ffi: art cache: builder finished — {done}/{total} covers decoded");
        ART_BUILDER_RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

/// How many times the builder re-sweeps the covers it could not read. Waits grow 10 s, 20 s, 30 s …
/// so the last attempt is around three minutes in — comfortably past the point where `/data/mnt`
/// appears, without leaving a thread sweeping a library of genuinely artless albums forever.
pub(crate) const ART_BUILD_ROUNDS: u32 = 6;

/// Load the Artists tab's photos (`artist_photos`) in the background and install them in one go.
/// Runs on every library install: after the first time each photo is a 48 px cache read. Waits
/// for the drive the way the cover builder does, since at boot it is not mounted yet.
pub(crate) fn spawn_artist_photos() {
    std::thread::spawn(|| {
        cinder_core::lower_thread_priority();
        let mut round = 0u32;
        let found = loop {
            if let Some(f) = artist_photos::scan() {
                break f;
            }
            if round == ART_BUILD_ROUNDS {
                return;
            }
            round += 1;
            std::thread::sleep(std::time::Duration::from_secs(10 * round as u64));
        };
        let mut photos = std::collections::HashMap::new();
        for (name, path) in found {
            match artist_photos::load(&path) {
                Some(img) => {
                    photos.insert(name, img);
                }
                None => eprintln!("cinder-ffi: artist photo: {path:?} would not decode"),
            }
            std::thread::sleep(std::time::Duration::from_millis(20)); // background work: yield
        }
        let n = photos.len();
        if let Ok(mut g) = cell().lock() {
            if let Some(r) = g.as_mut() {
                r.app.library_mut().artist_photos = photos;
                r.dirty = r.dirty || r.app.shows_album_art();
            }
        }
        if n > 0 {
            eprintln!("cinder-ffi: artist photos: {n} loaded");
        }
    });
}

pub(crate) static ART_BUILDER_RUNNING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

// An album opened with no cover in the cache (the builder has not reached it, or the source it was
// given would not decode): its songs are tried once a boot, off the render thread (#53).
pub(crate) static ALBUM_COVER_ASKED: Mutex<Vec<i64>> = Mutex::new(Vec::new());

pub(crate) static ALBUM_COVER_READY: Mutex<Option<(i64, cinder_ui::art::Image)>> = Mutex::new(None);

pub(crate) fn album_cover_fallback(album_id: i64, key: u64, db_path: String) {
    {
        let mut asked = ALBUM_COVER_ASKED.lock().unwrap();
        if asked.contains(&album_id) {
            return;
        }
        asked.push(album_id);
    }
    let _ = std::thread::Builder::new()
        .name("cinder-album-art".into())
        .stack_size(512 * 1024)
        .spawn(move || {
            cinder_core::lower_thread_priority();
            let Ok(db) = cinder_db::Db::open(&db_path) else {
                return;
            };
            let Some(first) = db
                .album_tracks(album_id)
                .ok()
                .and_then(|t| t.first().map(|t| t.object_id))
            else {
                return;
            };
            let got = art_cache::build_for_album(&db, key, album_id, first, 0);
            eprintln!(
                "cinder-ffi: art: album {album_id} opened without a cover — {}",
                if got.is_some() {
                    "found one in its songs"
                } else {
                    "none in its songs either"
                }
            );
            if let Some(t48) = got {
                *ALBUM_COVER_READY.lock().unwrap() = Some((album_id, t48));
            }
        });
}

pub(crate) static COVER_REQ: std::sync::Mutex<Option<i64>> = std::sync::Mutex::new(None);

pub(crate) static COVER_WAKE: std::sync::Condvar = std::sync::Condvar::new();

pub(crate) static COVER_THREAD: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Ask for `object_id`'s cover. Returns immediately; the worker installs it when it is ready.
/// Move Now Playing's position on by real time: the service's last position, interpolated, or the
/// local estimate. Called from the ~1 Hz clock tick with the time since the last one.
pub(crate) fn advance_position(r: &mut Render, now: std::time::Instant, dt: i64) {
    // Not during a cast: the speaker's position is the one shown (speakers_tick), and this clock
    // runs on the paused player's, so it dragged the bar back every second.
    if r.scrub_ms.is_none()
        && !casting(r)
        && r.np.playing
        && r.cur_duration_ms > 0
        && r.play_pos_ms < r.cur_duration_ms
    {
        // Prefer the real service position, interpolated forward from when it arrived (it
        // lands ~1x/sec, which would otherwise make the bar step visibly). Falling back to
        // the local estimate keeps the bar alive if the listener goes quiet.
        r.play_pos_ms = if r.real_pos_ms >= 0 {
            let since = now.saturating_duration_since(r.real_pos_at).as_millis() as i64;
            (r.real_pos_ms + since).min(r.cur_duration_ms)
        } else {
            (r.play_pos_ms + dt).min(r.cur_duration_ms)
        };
        let (pos, dur) = (r.play_pos_ms, r.cur_duration_ms);
        set_progress(&mut r.np, pos, dur);
        // Repaint only when Now Playing is on screen (the bar/labels are only visible there); the
        // position still advances off-screen so it's correct when you return.
        if r.app.is_now_playing() {
            r.dirty = true;
        }
        // The Lyrics page repaints only when the sung line changes. This tick is ~1 s, so the
        // highlight can trail a line's start by up to that much.
        if r.app
            .set_lyrics_position(pos.clamp(0, u32::MAX as i64) as u32)
        {
            r.dirty = true;
        }
    }
}

/// Show `object_id`'s cover: the gradient now, the decoded cover when the decoder thread lands it.
/// Claims `art_key` first, which the decoder checks before installing — a cover nobody claimed is
/// thrown away. Nothing to do when it is the one already shown.
pub(crate) fn show_cover(r: &mut Render, object_id: i64) {
    if r.art_key != Some(object_id) {
        r.art_full = None;
        r.art_thumb = None;
        bake_gradient_art(r);
        r.art_key = Some(object_id);
        request_cover(r, object_id);
    }
}

pub(crate) fn request_cover(r: &Render, object_id: i64) {
    let Some(path) = r.db_path.clone() else {
        return;
    };
    *COVER_REQ.lock().unwrap() = Some(object_id);
    COVER_WAKE.notify_one();
    if COVER_THREAD.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return; // already running
    }
    std::thread::spawn(move || {
        cinder_core::lower_thread_priority();
        // Own read-only handle, exactly as the thumbnail builder does: no lifetime plumbing, and
        // no chance of holding the renderer's DB across a long decode.
        let db = match cinder_db::Db::open(&path) {
            Ok(db) => db,
            Err(e) => {
                eprintln!("cinder-ffi: cover decoder can't open {path}: {e}");
                COVER_THREAD.store(false, std::sync::atomic::Ordering::SeqCst);
                return;
            }
        };
        let mut retries = 0u32;
        loop {
            let want = {
                let mut slot = COVER_REQ.lock().unwrap();
                while slot.is_none() {
                    slot = COVER_WAKE.wait(slot).unwrap();
                }
                slot.take().unwrap()
            };
            // Decode with NO lock held — the whole reason this thread exists.
            let native = art_load::load(&db, want);
            let full = native.as_ref().map(|img| img.scaled_to(480, 480));
            let thumb = native.as_ref().map(|img| img.scaled_to(92, 92));
            if full.is_none() {
                // The song's file is not there YET: the track restored at boot is asked for ~4 s
                // in, before the SD card mounts, and its cover stayed a gradient until the next
                // track change (owner, 10-25: "the album art cache hasn't started to build" — it
                // had; Now Playing decodes from the file, not the cache). Try again every 2 s for
                // up to 40 s, unless another song is asked for first.
                let missing = db
                    .track_by_object_id(want)
                    .ok()
                    .flatten()
                    .is_some_and(|t| std::fs::metadata(&t.filename).is_err());
                if missing && retries < 20 {
                    retries += 1;
                    let slot = COVER_REQ.lock().unwrap();
                    let (mut slot, _) = COVER_WAKE
                        .wait_timeout_while(slot, std::time::Duration::from_secs(2), |s| {
                            s.is_none()
                        })
                        .unwrap();
                    if slot.is_none() {
                        *slot = Some(want);
                    } else {
                        retries = 0;
                    }
                    continue;
                }
                retries = 0;
                // No cover at all; the gradient already on screen is the right answer — unless
                // Fetch missing album art can find one (cinder_clock_tick).
                *COVER_NONE.lock().unwrap() = Some(want);
                continue;
            }
            retries = 0;
            let Ok(mut g) = cell().lock() else { break };
            let Some(r) = g.as_mut() else { break }; // renderer gone (shutdown)
                                                     // STILL WANTED? The track may have changed while we decoded. Installing anyway would
                                                     // paint the previous song's cover over the current one and leave it there until the
                                                     // next change — worse than the gradient it replaced.
            if r.art_key == Some(want) {
                r.art_full = full;
                r.art_thumb = thumb;
                r.dirty = true;
            }
        }
        COVER_THREAD.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}
