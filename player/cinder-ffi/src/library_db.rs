//! Opening the library database and its error log.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// Fingerprint of the library store's CONTENT at `path` (see `cinder_db::content_signature`), or
/// 0 for "cannot tell" — the writer holds it, or it is damaged. Opens its own read-only connection
/// and touches no render state, so the shell can ask from any thread.
#[no_mangle]
pub extern "C" fn cinder_db_content_signature(path: *const c_char) -> u64 {
    if path.is_null() {
        return 0;
    }
    let p = unsafe { cstr(path) };
    cinder_db::content_signature(&p).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn cinder_db_open(path: *const c_char) -> libc::c_int {
    let p = unsafe { cstr(path) };

    // THE EXPENSIVE PART RUNS WITHOUT THE LOCK. This function used to take `cell()` on its first
    // line and hold it across the SQLite open, build_library, the playlist store and the likes
    // import — about 4.8 s on a 3,456-track library (measured 2026-09-04: cinder_db_open at t=2.165
    // to "restore playback context" at t=6.966). Every frame takes that same lock, so the whole of
    // it was time nothing could paint and nothing could read input, which is the ~5 s after boot
    // where the device shows a Cinder screen that ignores you.
    //
    // Nothing below needs the render state until there is something to install, so the build now
    // happens against local values and the lock is taken once, at the end, to swap them in. That
    // is what makes it safe to call this from a worker thread (cinder-home does) instead of from
    // the render thread.
    // PHASE TIMING FOR THE BOOT DEAD TIME. `build_library`'s own breakdown (printed inside it)
    // accounts for only ~417 ms of a ~4.6 s window on device, so the rest is here — and the host
    // profile cannot see it, because on the host `/contents` and `/contents_ext` do not exist and
    // the playlist and likes phases return instantly. One line per open, i.e. once per boot.
    let t_open = std::time::Instant::now();
    let t_phase = std::time::Instant::now();
    let db = match cinder_db::Db::open(&p) {
        Ok(db) => db,
        Err(e) => {
            // THROTTLED, because this sits inside a RETRY LOOP. Measured on device 2026-08-26
            // (checklist 2D.2): with /db/MTPDB.dat renamed away, the shell's own "DB unavailable —
            // will retry" line is rate-limited by retry_log and printed exactly once, but THIS one
            // was not, so the retry printed it about 1.3 times a second forever — 61 KB of log in
            // ten minutes, every line an fflush to vfat. That is the same "work on a timer that
            // never stops" class section 2D of the checklist exists to catch, hiding one layer
            // below the throttle that was supposed to cover it.
            //
            // Print the FIRST failure and then stay silent until the message changes or an open
            // succeeds — a different error is news, the same error repeated is not.
            db_open_err_log(&p, &format!("{e}"));
            let mut guard = cell().lock().unwrap();
            let Some(r) = guard.as_mut() else { return -2 };
            // Don't leave the demo sample library showing on device — that would look like the
            // user's music when the DB didn't actually load. Show an empty library instead so
            // it's honest (Menu shows "Empty", the Library tabs are blank).
            r.app.set_library(cinder_ui::Library::default());
            r.dirty = true;
            r.art_key = None;
            r.last_track = None;
            return -1;
        }
    };

    let ms_dbopen = t_phase.elapsed().as_millis();

    // IS THERE A LIBRARY IN IT? `Db::open` succeeding only means SQLite read the header; a store
    // whose track b-tree is damaged opens cleanly and then answers every track query with
    // "database disk image is malformed". `build_library` does `tracks(..).unwrap_or_default()`,
    // so that damage arrives as an EMPTY LIBRARY and nothing anywhere says why — which is exactly
    // how a corrupted store spent an evening looking like "the scan found no music"
    // (device, 2026-09-09: 2,520 tracks one boot, 0 the next, `albums` and `artists` intact).
    //
    // Answered BEFORE the build, and reported as its own return code, because the shell can do
    // something about this one: it keeps a known-good copy and can put it back. Distinguishing
    // "corrupt" from "genuinely empty" is the whole point — restoring a backup over a library
    // that is merely empty would throw away a real scan.
    if let Err(e) = db.health() {
        let busy = cinder_db::busy(&e);
        let what = if busy { "busy" } else { "CORRUPT" };
        eprintln!("cinder-ffi: library store is {what} — {e}");
        let mut guard = cell().lock().unwrap();
        let Some(r) = guard.as_mut() else { return -2 };
        r.app.set_library(cinder_ui::Library::default());
        r.dirty = true;
        r.art_key = None;
        r.last_track = None;
        // Busy: Sony is writing it, and the backup must not go over it.
        return if busy { -1 } else { -3 };
    }

    // Build the browsable library now so the Library screen shows real music.
    // The stats file, read before the build so the build can key it by object id. Anything this
    // side has not written yet goes out first, so the read cannot be older than the memory.
    write(|r| flush_stats(r, true));
    let track_stats = stats::Store::open(stats::PATH);
    let t_phase = std::time::Instant::now();
    let audiobooks = books::enabled();
    let mut lib = build_library_with(&db, Some(&track_stats), audiobooks);
    // Where the listener is in each audiobook. Anything this side has not written yet goes out
    // first, for the reason the stats file does.
    write(|r| flush_books(r, true));
    let book_places = books::Store::open(books::PATH);
    book_places.apply(&mut lib.books);
    let ms_build = t_phase.elapsed().as_millis();
    eprintln!(
        "cinder-ffi: track stats: {} rated or played",
        track_stats.len()
    );
    eprintln!(
        "cinder-ffi: library loaded — {} tracks, {} albums, {} artists",
        lib.songs.len(),
        lib.album_count(),
        lib.artists.len()
    );
    let t_phase = std::time::Instant::now();
    let mut plists = open_playlists();
    plists.relink(|| db.tracks(cinder_db::Sort::Title).unwrap_or_default());
    let ms_plists = t_phase.elapsed().as_millis();
    eprintln!("cinder-ffi: playlists: {} of your own", plists.lists.len());
    // Liked list lives beside the user's music on both internal storage and SD card:
    // /contents and /contents_ext are reachable over USB-MSC.
    let t_phase = std::time::Instant::now();
    let paths: std::collections::HashMap<i64, String> = db
        .tracks(cinder_db::Sort::Artist)
        .map(|v| v.into_iter().map(|t| (t.object_id, t.filename)).collect())
        .unwrap_or_default();
    let (liked, liked_stale) = {
        let songs = lib.songs.iter().filter_map(|s| {
            Some(cinder_core::liked::Song {
                id: s.object_id,
                path: paths.get(&s.object_id)?,
                artist: &s.artist,
                title: &s.title,
            })
        });
        cinder_core::liked::load(cinder_core::liked::PATHS, &songs.collect::<Vec<_>>())
    };
    let ms_liked = t_phase.elapsed().as_millis();
    eprintln!(
        "cinder-ffi: liked songs: {} loaded from internal and SD card",
        liked.len()
    );

    // A liked list pushed from the PC (likesync) lands here as artist/title rows and is resolved
    // against the library that was just built — object ids are rebuilt whenever the database is, so
    // they can only be matched on this side. See `likes.rs` for why the import replaces rather than
    // merges, and what it refuses to act on. Resolved against the local `lib` rather than
    // `r.app.library()`, which is the only reason this can happen before the install.
    let t_phase = std::time::Instant::now();
    let songs: Vec<(i64, String, String, String)> = {
        // album_id -> the artist the album is filed under, so a featured-artist track can be found
        // by the name the PC knows it by (see likes::resolve). Scoped so the borrow of `lib` ends
        // before `lib` is moved into the render state below.
        let album_artist: std::collections::HashMap<i64, &str> = lib
            .album_groups
            .iter()
            .flat_map(|group| {
                group
                    .albums
                    .iter()
                    .map(move |album| (album.album_id, group.artist.as_str()))
            })
            .collect();
        lib.songs
            .iter()
            .map(|s| {
                let filed_under = album_artist.get(&s.album_id).copied().unwrap_or("");
                (
                    s.object_id,
                    s.artist.clone(),
                    s.title.clone(),
                    filed_under.to_string(),
                )
            })
            .collect()
    };
    let names = songs
        .iter()
        .map(|(id, artist, title, filed)| (*id, artist.as_str(), title.as_str(), filed.as_str()));
    let likes::Applied {
        outcome,
        named: imported,
        from,
    } = likes::apply_import_in(cinder_core::liked::PATHS, names);
    let ms_import = t_phase.elapsed().as_millis();
    match outcome {
        likes::Outcome::None => {}
        likes::Outcome::Ignored(why) => {
            eprintln!("cinder-ffi: liked import ignored: {why}");
        }
        likes::Outcome::Unresolved(rows) => {
            eprintln!(
                "cinder-ffi: liked import: {rows} row(s) matched nothing in the library \
                 — left in place for the next boot"
            );
        }
        likes::Outcome::Applied(liked_n, missing) => {
            from.iter().for_each(|p| likes::consume(p));
            eprintln!(
                "cinder-ffi: liked import applied — {liked_n} liked, {missing} not on this device"
            );
        }
    }

    let t_parts = std::time::Instant::now();
    let parts = playlist_parts(&plists, Some(&db), &lib.playlists);
    // Boot defers the cover cache to post_up (ART_DEFER); a reload plans it here, off the lock.
    let art_plan = (!ART_DEFER.load(std::sync::atomic::Ordering::Relaxed))
        .then(|| art_cache::plan(&db))
        .flatten();
    // A full read of the track table (~50 ms on 4,900 songs): done here, not under the lock.
    let undecodable: std::collections::HashSet<String> =
        db.undecodable_paths().into_iter().collect();
    let ms_parts = t_parts.elapsed().as_millis();

    // ── INSTALL. Everything above was local; this is the only part that needs the render state,
    // and it is all moves and assignments. ───────────────────────────────────────────────────────
    let t_phase = std::time::Instant::now();
    let mut guard = cell().lock().unwrap();
    let ms_lock = t_phase.elapsed().as_millis();
    let t_phase = std::time::Instant::now();
    let Some(r) = guard.as_mut() else { return -2 };
    r.dirty = true; // the library (or its absence) changed -> repaint
                    // FORGET WHAT WE DECIDED ABOUT THE CURRENT COVER. `art_key` exists to stop us re-decoding the
                    // same track on every poll, and that is exactly wrong across a reopen: if the cover was read
                    // while the music volume was missing, the decode failed, the gradient went up, and art_key
                    // pinned that answer for the rest of the boot. Nothing ever asked again, so an album stayed
                    // grey after /contents came back.
                    //
                    // That is not hypothetical — it is the "anything by Sprain is just showing as a gradient"
                    // report. Sony's own stack unmounts /contents when a cable appears (see the reclaim in
                    // cinder-home), and any cover read inside that window logs `magic=unreadable` and is cached as
                    // a failure. Clearing the key here means the next paint re-requests it through the normal
                    // path; the worker installs the real cover a moment later.
                    //
                    // Cleared at INSTALL time rather than on entry (where it used to be): with the build outside
                    // the lock, frames keep running while it happens, and clearing the key early would just let
                    // those frames re-cache an answer derived from the library we are about to replace.
    r.art_key = None;
    // Sony's playlist rows are kept so a later edit can re-merge the two lists without re-querying;
    // ours come from the .m3u8 folder beside the liked list.
    r.db_playlists = lib.playlists.clone();
    let t_sub = std::time::Instant::now();
    r.app.set_library(lib);
    let ms_set = t_sub.elapsed().as_millis();
    let t_sub = std::time::Instant::now();
    // Ids are this database's; a rebuilt one may give a missed id to an album with a cover.
    r.grid_miss.clear();
    r.undecodable = undecodable;
    if !r.undecodable.is_empty() {
        eprintln!(
            "cinder-ffi: {} FLAC(s) wider than 24 bits will be skipped (the player's decoder stops \
             at 24): {:?}",
            r.undecodable.len(),
            r.undecodable.iter().take(5).collect::<Vec<_>>()
        );
    }
    let ms_undec = t_sub.elapsed().as_millis();
    r.db = Some(db);
    find_song_again(r);
    r.paths = paths.into();
    r.plists = plists;
    // Keep the memory if the flush above could not write it: it is newer than the file.
    if !r.stats.is_dirty() {
        r.stats = track_stats;
    }
    if !r.books.is_dirty() {
        r.books = book_places;
    }
    let t_sub = std::time::Instant::now();
    load_views(r, VIEWS_PATH);
    let ms_views = t_sub.elapsed().as_millis();
    let t_sub = std::time::Instant::now();
    // WAS 3,802 ms OF THE BOOT — 83% of the whole dead time, in this one call. See
    // `playlists::rows`, which now batches its filename resolution. Built above, outside the
    // lock (`ms_parts`); only the moves are here.
    install_playlist_parts(r, parts);
    let ms_refresh = t_sub.elapsed().as_millis();
    r.liked = liked;
    r.liked_path = Some(likes::INTERNAL_LIKED_PATH.to_string());
    if liked_stale || imported.is_some() {
        r.liked.extend(imported.unwrap_or_default());
        liked_save(r); // rewrites cinder_liked.conf AND the cinder_loved.tsv export
    }
    r.app.set_liked_count(r.liked.len());
    r.db_path = Some(p.clone());
    let ms_install = t_phase.elapsed().as_millis();
    let t_phase = std::time::Instant::now();
    if ART_DEFER.swap(false, std::sync::atomic::Ordering::Relaxed) {
        *ART_PENDING.lock().unwrap() = Some(p.clone());
    } else if let Some(plan) = art_plan {
        art_cache_install(r, plan, &p);
    } else {
        start_art_cache(r, &p);
    }
    let ms_art = t_phase.elapsed().as_millis();
    eprintln!(
        "cinder-ffi: cinder_db_open {} ms = db_open {ms_dbopen} + build {ms_build} + playlists \
         {ms_plists} + likes {ms_liked} + import {ms_import} + playlist rows {ms_parts} + lock \
         {ms_lock} + install \
         {ms_install} (set_library {ms_set}, undecodable {ms_undec}, views {ms_views}, playlists \
         {ms_refresh}) + artcache {ms_art}",
        t_open.elapsed().as_millis()
    );
    db_open_err_reset();
    0
}

/// The last DB-open error we printed, so a retry loop cannot become the log.
pub(crate) static DB_OPEN_LAST_ERR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Print a DB-open failure ONCE, then stay silent until the message changes.
///
/// A different error is news; the same error repeated 1.3 times a second is not. Reset by
/// `db_open_err_reset` on a successful open, so a failure that comes back later is reported again.
pub(crate) fn db_open_err_log(path: &str, msg: &str) {
    let mut last = DB_OPEN_LAST_ERR.lock().unwrap();
    if last.as_deref() != Some(msg) {
        eprintln!("cinder-ffi: db open {path}: {msg} (further identical failures stay silent)");
        *last = Some(msg.to_string());
    }
}

pub(crate) fn db_open_err_reset() {
    *DB_OPEN_LAST_ERR.lock().unwrap() = None;
}

/// Would a touch at (`x`,`y`) start a drag-to-seek? True only on Now Playing, inside the progress
/// rail's grab band, and only when a track with a known duration is loaded (there is nothing to
/// seek within otherwise). The shell calls this on finger-DOWN and, if it returns 1, routes the
/// whole contact to the scrub instead of the usual tap / list-drag / swipe classification.
#[no_mangle]
pub extern "C" fn cinder_scrub_hit(x: libc::c_int, y: libc::c_int) -> libc::c_int {
    let mut guard = cell().lock().unwrap();
    let Some(r) = guard.as_mut() else { return 0 };
    // The CLAIM lives in nav (`App::scrub_begin`) — one place that knows which horizontal
    // controls exist and where they are drawn, shared with the host sim. What stays here is the
    // millisecond math for the rail, which needs the track duration the UI doesn't carry.
    if !r.app.scrub_begin(x, y) {
        return 0;
    }
    // Anything that is NOT the progress rail is a settings slider: it applies to the UI, has no
    // track duration to care about, and must never produce a seek. Asked this way round so a new
    // slider is handled correctly by default — see `App::scrub_is_rail`.
    if !r.app.scrub_is_rail() {
        r.dirty = true;
        return 1;
    }
    // Progress rail: a track with no known duration has nothing to seek within, so decline the
    // gesture and let it classify as a normal tap/drag instead of dead-ending in a scrub.
    if seek_length(r) <= 0 {
        r.app.scrub_end();
        return 0;
    }
    1
}

/// The playing song as the library just opened has it; its ids are new. The shell reports a song
/// only when it changes, so one dropped here stayed unknown until the next song, and its place was
/// not saved: a restart after a rescan went back to where the rescan began (12-24).
pub(crate) fn find_song_again(r: &mut Render) {
    r.last_track = r
        .last_track
        .take()
        .and_then(|t| r.db.as_ref()?.track_by_filename(&t.filename).ok().flatten());
    if let Some(id) = r
        .last_track
        .as_ref()
        .map(|t| t.object_id)
        .filter(|_| r.live.is_none())
    {
        if r.art_full.is_some() {
            r.art_key = Some(id); // already drawn: no flash of the gradient
        } else {
            show_cover(r, id);
        }
    }
}
