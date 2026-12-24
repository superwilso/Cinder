//! Liked songs: save and toggle.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

// ── Liked songs: load / save / toggle ─────────────────────────────────────────────────────────
// The files are `cinder_core::liked`'s.
pub(crate) fn liked_save(r: &Render) {
    let (songs, paths) = (&r.app.library().songs, uri_index(r));
    // v0.4 has nowhere to say it but the log; the next like writes the whole list.
    let done = cinder_core::liked::save(cinder_core::liked::PATHS, &r.liked, |id| {
        let s = songs.iter().find(|s| s.object_id == id)?;
        Some(cinder_core::liked::Song {
            id,
            path: paths.get(&id)?,
            artist: &s.artist,
            title: &s.title,
        })
    });
    if let Err(e) = done {
        eprintln!("cinder: likes not written to {e}");
    }
}

/// Toggle the current track's liked state. Takes `&mut Render` because the action mapper already
/// holds the lock — calling the FFI wrapper from there would deadlock.
pub(crate) fn liked_toggle_current(r: &mut Render) -> libc::c_int {
    // During a cast the heart is the speaker's song's, as Now Playing shows it.
    let speaker = casting(r)
        .then(|| r.cast_ids.get(cast::status().index).copied())
        .flatten();
    let Some(id) = speaker.or(r.last_track.as_ref().map(|t| t.object_id)) else {
        return -1;
    };
    let now_liked = if r.liked.remove(&id) {
        false
    } else {
        r.liked.insert(id);
        true
    };
    r.np.liked = now_liked;
    r.dirty = true;
    let n = r.liked.len();
    r.app.set_liked_count(n);
    liked_save(r);
    now_liked as libc::c_int
}
