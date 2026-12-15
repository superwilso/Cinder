//! Playlists: building, editing and gluing the track lists.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// Decode the playlists whose cover is a PICTURE FILE — an `#EXTIMG:` naming an image, or a JPEG
/// dropped beside the `.m3u8` from a PC.
///
/// This is the only case that needs a decode of its own: every other cover is some album's, and
/// that art is already in the cache. So the map this returns is normally EMPTY, and the work here
/// is bounded by how many pictures the owner has actually placed — not by the library.
///
/// Cached on disk like album art, keyed by the picture's path, so it survives a reboot and costs
/// one decode ever. Any failure is silent and leaves the playlist on its automatic cover: a cover
/// is decoration, and a missing one must never be the reason a list does not draw.
pub(crate) fn playlist_cover_images(
    store: &playlists::Store,
) -> std::collections::HashMap<i64, cinder_ui::art::Image> {
    let mut out = std::collections::HashMap::new();
    for list in &store.lists {
        let Some(src) = list.cover_source() else {
            continue;
        };
        if !playlists::Playlist::cover_is_image(&src) {
            continue;
        }
        match picture_t96(&src) {
            Some(img) => {
                out.insert(list.id, img);
            }
            None => eprintln!("cinder-ffi: playlist cover: {src:?} would not decode"),
        }
    }
    out
}

/// A picture file's 96 px cover, for the Playlists grid: from the art cache, or decoded once and
/// cached (both sizes).
pub(crate) fn picture_t96(src: &str) -> Option<cinder_ui::art::Image> {
    let key = art_cache::key_of(src);
    art_cache::load(key, art_cache::T96).or_else(|| {
        let full = art_load::decode(&std::fs::read(src).ok()?)?;
        art_cache::store_image(key, &full);
        Some(full.scaled_to(art_cache::T96, art_cache::T96))
    })
}

/// A picture file's 48 px thumbnail: from the art cache, or decoded once and cached.
pub(crate) fn picture_thumb(src: &str) -> Option<cinder_ui::art::Image> {
    let key = art_cache::key_of(src);
    art_cache::load(key, art_cache::T48).or_else(|| {
        let bytes = std::fs::read(src).ok()?;
        let full = art_load::decode(&bytes)?;
        art_cache::store_image(key, &full)
    })
}

/// The pictures in the playlists folders, for the cover picker, and which one each playlist wears.
/// ponytail: capped at 64 pictures (one decode each, cached); a picker with folders if anyone
/// keeps more there.
pub(crate) fn cover_pictures(
    store: &playlists::Store,
) -> (
    Vec<cinder_ui::model::CoverPicture>,
    std::collections::HashMap<i64, usize>,
) {
    let mut paths: Vec<std::path::PathBuf> = [playlists::DIR, playlists::EXT_DIR]
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|rd| rd.flatten().map(|e| e.path()))
        .filter(|p| p.to_str().is_some_and(playlists::Playlist::cover_is_image))
        .collect();
    paths.sort();
    paths.truncate(64);
    let pics: Vec<cinder_ui::model::CoverPicture> = paths
        .iter()
        .filter_map(|p| {
            let path = p.to_str()?.to_string();
            Some(cinder_ui::model::CoverPicture {
                name: p.file_stem()?.to_string_lossy().into_owned(),
                thumb: picture_thumb(&path)?,
                path,
            })
        })
        .collect();
    let worn = store
        .lists
        .iter()
        .filter_map(|l| {
            let src = l.cover_source()?;
            Some((l.id, pics.iter().position(|p| p.path == src)?))
        })
        .collect();
    (pics, worn)
}

/// The songs a folder hold picked (#56), as (path, label) for `Store::add_many`.
pub(crate) fn picked_tracks(r: &mut Render) -> Vec<(String, String)> {
    let ids = r.app.take_pick_many();
    let Some(db) = r.db.as_ref() else {
        return Vec::new();
    };
    ids.into_iter()
        .filter_map(|id| db.track_by_object_id(id).ok().flatten())
        .map(|t| (t.filename.clone(), format!("{} - {}", t.artist, t.title)))
        .collect()
}

/// Put one library track into one of our playlists. The PATH is what gets stored — object ids are
/// re-issued whenever the database is rebuilt, and a playlist that forgets its tracks on a rescan
/// would be worse than no playlist at all.
pub(crate) fn add_track_to_playlist(r: &mut Render, playlist_id: i64, object_id: i64) {
    let track =
        r.db.as_ref()
            .and_then(|db| db.track_by_object_id(object_id).ok().flatten());
    let Some(track) = track else {
        eprintln!("cinder-ffi: playlist add: object {object_id} is not in the library");
        return;
    };
    let label = format!("{} - {}", track.artist, track.title);
    match r.plists.add(playlist_id, &track.filename, &label) {
        Ok(true) => {}
        Ok(false) => eprintln!("cinder-ffi: playlist add: already there (or full)"),
        Err(e) => eprintln!("cinder-ffi: playlist add: {e}"),
    }
}

/// The playlist files, and Sony's bookmark lists when `sony_bookmarks` is switched on in
/// `cinder_advanced.conf` (read-only rows; `playlists::sony_bookmarks`).
pub(crate) fn open_playlists() -> playlists::Store {
    let mut store = playlists::Store::open(playlists::DIR);
    if adv_on("sony_bookmarks") {
        store
            .lists
            .extend(playlists::sony_bookmarks(playlists::BOOKMARK_DIR));
    }
    store
}

/// A switch in `/contents/cinder_advanced.conf` (or its old form, an empty `/contents/cinder_<key>`),
/// read the way the shell's `adv_on` reads it: `key` or `key=on|1|yes` is on, the last line wins.
pub(crate) fn adv_on(key: &str) -> bool {
    std::path::Path::new(&format!("/contents/cinder_{key}")).exists()
        || std::fs::read_to_string("/contents/cinder_advanced.conf")
            .is_ok_and(|text| adv_on_in(&text, key))
}

pub(crate) fn adv_on_in(text: &str, key: &str) -> bool {
    let mut on = false;
    for line in text.lines() {
        let Some(rest) = line.trim_start().strip_prefix(key) else {
            continue;
        };
        let rest = rest.trim();
        if rest.is_empty() {
            on = true;
        } else if let Some(v) = rest.strip_prefix('=') {
            let v = v.trim_start();
            on = v.starts_with("on") || v.starts_with('1') || v.starts_with("yes");
        }
    }
    on
}

/// Re-merge Sony's playlists with ours and hand the result to the UI. Called after every edit.
///
/// `set_playlists` rather than a full `build_library`: rebuilding the library is one query per
/// album plus one per playlist, and it would also throw away the scroll position of the screen
/// the user is editing on.
pub(crate) fn refresh_playlists(r: &mut Render) {
    let parts = playlist_parts(&r.plists, r.db.as_ref(), &r.db_playlists);
    install_playlist_parts(r, parts);
}

/// The playlist rows and their pictures, built from values alone — no render state — so a library
/// reload can build them BEFORE it takes the lock (they were ~0.7 s of a background reload's
/// swap-in, a frozen screen at its end; #57).
pub(crate) struct PlaylistParts {
    rows: Vec<cinder_ui::model::PlaylistRow>,
    thumbs: std::collections::HashMap<i64, cinder_ui::art::Image>,
    pics: Vec<cinder_ui::model::CoverPicture>,
    worn: std::collections::HashMap<i64, usize>,
}

pub(crate) fn playlist_parts(
    plists: &playlists::Store,
    db: Option<&cinder_db::Db>,
    db_playlists: &[cinder_ui::model::PlaylistRow],
) -> PlaylistParts {
    let mut rows = playlists::merge(playlists::rows(plists, db), db_playlists);
    // The two cover passes, in the order they depend on each other: the automatic cover needs the
    // finished rows (it reads the first member that actually resolved), and the picture covers are
    // independent of them.
    auto_playlist_covers(&mut rows);
    let (pics, worn) = cover_pictures(plists);
    PlaylistParts {
        rows,
        thumbs: playlist_cover_images(plists),
        pics,
        worn,
    }
}

pub(crate) fn install_playlist_parts(r: &mut Render, p: PlaylistParts) {
    r.app.set_playlists(p.rows);
    r.app.library_mut().playlist_thumbs = p.thumbs;
    r.app.library_mut().cover_pictures = p.pics;
    r.app.library_mut().playlist_pictures = p.worn;
    r.dirty = true;
}

/// For each entry of one of OUR playlists, the object id the library resolves it to, or None when
/// the file is not in the library right now. The same batch resolve `playlists::rows` builds
/// the page from, so "the n-th resolved entry" here is the n-th row there.
pub(crate) fn playlist_entry_ids(r: &Render, id: i64) -> Vec<Option<i64>> {
    let (Some(db), Some(list)) = (r.db.as_ref(), r.plists.get(id)) else {
        return Vec::new();
    };
    let names: Vec<&str> = list.entries.iter().map(|e| e.uri.as_str()).collect();
    let resolved = db.tracks_by_filenames(&names).unwrap_or_default();
    list.entries
        .iter()
        .map(|e| resolved.get(e.uri.as_str()).map(|t| t.object_id))
        .collect()
}

/// The tracks of one of OUR playlists, in saved order, resolved to DB rows for playback.
/// One of OUR playlists' glue as `(song above, glued song)` object-id pairs, for `App::glue_pairs`
/// (plan 1c). "Above" skips members whose file is missing, as the page does. Empty for Sony's.
pub(crate) fn playlist_glue(r: &Render, id: i64) -> std::collections::HashSet<(i64, i64)> {
    let mut pairs = std::collections::HashSet::new();
    let (Some(db), Some(list)) = (r.db.as_ref(), r.plists.get(id)) else {
        return pairs;
    };
    if !list.entries.iter().any(|e| e.glued) {
        return pairs;
    }
    let names: Vec<&str> = list.entries.iter().map(|e| e.uri.as_str()).collect();
    let resolved = db.tracks_by_filenames(&names).unwrap_or_default();
    let mut above: Option<i64> = None;
    for e in &list.entries {
        let Some(t) = resolved.get(e.uri.as_str()) else {
            continue;
        };
        if let (true, Some(a)) = (e.glued, above) {
            pairs.insert((a, t.object_id));
        }
        above = Some(t.object_id);
    }
    pairs
}

pub(crate) fn user_playlist_tracks(r: &Render, id: i64) -> Option<Vec<cinder_db::Track>> {
    let db = r.db.as_ref()?;
    let list = r.plists.get(id)?;
    // Same batch resolve as `playlists::rows` — one scan for the whole playlist instead of one
    // per entry. Saved order is preserved because the entries drive the iteration; the map only
    // answers lookups.
    let names: Vec<&str> = list.entries.iter().map(|e| e.uri.as_str()).collect();
    let resolved = db.tracks_by_filenames(&names).unwrap_or_default();
    let tracks: Vec<cinder_db::Track> = list
        .entries
        .iter()
        .filter_map(|entry| resolved.get(entry.uri.as_str()).cloned())
        .collect();
    (!tracks.is_empty()).then_some(tracks)
}

/// Map a navigator `Action` to the `cinder_action_t` the shell carries out (Some = return this
/// code), applying the internal-only ones in place and returning None for them (theme is applied by
/// the caller; the sleep timer arms here; BtToggle is UI-only). Shared by cinder_input + cinder_tap.
/// Record that the sequence PlayerService holds is out of date. One place, because there are two
/// callers and they used to disagree about the second half of it: a resume armed at boot holds a
/// URI list snapshotted before the user touched anything, so an edit made before the first ▶ was
/// silently dropped — the resumed sequence played, and the edit only appeared at the boundary
/// after it.
pub(crate) fn mark_queue_pending(r: &mut Render) {
    r.queue_pending = true;
    if r.resume_pending.is_some() {
        r.resume_stale = true;
    }
    // Up Next changed during a cast: the speaker plays on with the new list after its song (owner
    // 12-07: songs queued while casting never reached it).
    if casting(r) {
        let (songs, start) = cast_songs(r);
        r.cast_ids = songs.iter().map(|s| s.object_id).collect();
        r.cast_shown = None;
        cast::replace(songs, start);
    }
}
