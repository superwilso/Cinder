//! Liked songs: save and toggle.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

// ── Liked songs: load / save / toggle ─────────────────────────────────────────────────────────
// One decimal object_id per line. A plain-text list survives partial writes gracefully (a torn
// line is skipped, not fatal) and is trivially inspectable over USB-MSC, which matters for
// something the user has curated by hand and cannot otherwise back up.
pub(crate) fn liked_save(r: &Render) {
    let songs = &r.app.library().songs;
    likes::save_all(&r.liked, |id| {
        songs
            .iter()
            .find(|s| s.object_id == id)
            .map(|s| (s.artist.as_str(), s.title.as_str()))
    });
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
