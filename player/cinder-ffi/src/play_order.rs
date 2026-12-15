//! Play order: shuffle, repeat, the play window and the track lists a screen plays from.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// The shared shuffle generator (`cinder_ui::shuffle::Rng`), seeded from the clock.
pub(crate) fn rng() -> cinder_ui::shuffle::Rng {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64 ^ d.as_secs())
        .unwrap_or(0);
    cinder_ui::shuffle::Rng::new(seed)
}

/// STARTING SOMETHING IN ORDER TURNS SHUFFLE OFF. The mirror of the Shuffle bands, which turn it
/// on (see `Action::Shuffle`).
///
/// `np.shuffle` is sticky and persisted (`cinder_settings.conf`, read back at `"shuffle" =>` in
/// `load_settings`), and every ordered-play path used to ask it for permission —
/// `apply_shuffle(r.np.shuffle, …)`. So ONE press of a Shuffle band left every album tapped
/// afterwards shuffled, for the rest of that boot and every boot after it, with nothing on screen
/// to explain it: the album simply did not start on the track that was tapped.
///
/// Tapping an album IS the instruction to play it in order, and an instruction the transport
/// silently reinterprets is a bug, not a preference. Between this and the bands the rule is now
/// symmetric and says itself: the action you pressed decides, and the one you pressed last wins.
///
/// Nothing needs un-shuffling here — the sequence being built has not been permuted yet, and
/// `set_play_context` drops `pre_shuffle` for the new context anyway. This only has to make the
/// indicator tell the truth and stop the NEXT sequence being permuted behind the user's back.
pub(crate) fn play_in_order(r: &mut Render) {
    if !shuffle_off(&mut r.np) {
        return;
    }
    // Written NOW rather than at the next settings change: `cinder_tap` calls `save_settings`
    // BEFORE it carries the action, so without this the new value would survive only until the
    // next power-off — which is the same stickiness this function exists to fix.
    save_settings(r);
}

/// The rule itself, apart from `Render` (which owns the present path and cannot be built in a
/// test): shuffle ends off, and the answer is whether that changed anything worth saving.
pub(crate) fn shuffle_off(np: &mut Np) -> bool {
    std::mem::replace(&mut np.shuffle, false)
}

/// A book plays through once: repeat all or album would start it again and lose its FINISHED mark,
/// so either ends off. Repeat one is left as set: it lives in the audio shim, and the indicator
/// still says so. True when it changed, so it is saved.
pub(crate) fn loop_off(np: &mut Np) -> bool {
    let looped = matches!(np.repeat, 2 | REPEAT_ALBUM);
    if looped {
        np.repeat = 0;
    }
    looped
}

/// The Track information rows for one track — Sony's "Detailed Information", as
/// `(label, value)` pairs. A row is OMITTED when its value is unknown, rather than printed empty:
/// a blank next to "Genre" claims the file has no genre, which is a different statement from the
/// library not having resolved one.
/// Track information and lyrics for `t`, the song on Now Playing. `with_cue`: `r.cue` belongs to
/// `t` (the player's own song); a speaker's song or the resumed one has none loaded.
pub(crate) fn fill_track_info(r: &mut Render, t: &cinder_db::Track, with_cue: bool) {
    let lyr = lyrics::load_for(&t.filename);
    let mut rows = track_info_rows(r, t);
    if let Some(c) = r.cue.as_ref().filter(|_| with_cue) {
        let at = rows
            .iter()
            .position(|(k, _)| k == "Album")
            .map_or(rows.len().min(2), |i| i + 1);
        rows.insert(
            at,
            (
                "CUE sheet".to_string(),
                format!("{} tracks", c.entries.len()),
            ),
        );
    }
    if let Some(l) = &lyr {
        let at = rows
            .iter()
            .position(|(k, _)| k == "Album")
            .map_or(rows.len().min(2), |i| i + 1);
        rows.insert(at, ("Lyrics".to_string(), l.summary()));
    }
    r.app.set_track_info(rows);
    r.app.set_lyrics(lyr);
}

pub(crate) fn track_info_rows(r: &Render, t: &cinder_db::Track) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = Vec::with_capacity(13);
    // The Rating row leads: it is the one row here that is a control (`track_info::is_rating`),
    // and the stars are drawn from the library's stats, not from this placeholder value.
    rows.push(("Rating".to_string(), "-".to_string()));
    let mut put = |k: &str, v: String| {
        if !v.trim().is_empty() {
            rows.push((k.to_string(), v));
        }
    };
    put(
        "Title",
        if t.title.is_empty() {
            t.filename.rsplit('/').next().unwrap_or("").to_string()
        } else {
            t.title.clone()
        },
    );
    put("Artist", t.artist.clone());
    // Only when it differs — on most files it repeats the artist, and a row that says the same
    // thing twice is noise on a screen whose whole job is the details that are NOT obvious.
    if t.album_artist.trim() != t.artist.trim() {
        put("Album artist", t.album_artist.clone());
    }
    put("Album", t.album.clone());
    // Genre and year come from the already-built library rather than fresh queries: the row is in
    // memory, the maps behind it were resolved once at build, and this runs on the render thread.
    let lib = r.app.library();
    if let Some(g) = t
        .genre_id
        .and_then(|id| lib.genres.iter().find(|g| g.id == id))
    {
        put("Genre", g.name.clone());
    }
    if let Some(row) = lib.songs.iter().find(|s| s.object_id == t.object_id) {
        if row.year > 0 {
            put("Year", row.year.to_string());
        }
    }
    if t.track_no > 0 {
        put(
            "Track",
            if t.disc_no > 1 {
                format!("{} (disc {})", t.track_no, t.disc_no)
            } else {
                t.track_no.to_string()
            },
        );
    }
    if let Some(ms) = t.duration_raw.filter(|m| *m > 0) {
        put("Duration", fmt_time(ms));
    }
    let (codec, _) = codec_label(&t.filename, t.is_hires);
    put("Format", codec);
    // Byte size is not in the DB — it is a stat() on a path we already have, and the one number a
    // user checking "did the right file copy over" actually wants. Silently skipped if the file is
    // gone, which is itself worth not claiming a size for.
    if let Ok(md) = std::fs::metadata(&t.filename) {
        let bytes = md.len();
        put(
            "Size",
            if bytes >= 1 << 20 {
                format!("{:.1} MB", bytes as f64 / (1u64 << 20) as f64)
            } else {
                format!("{} KB", bytes.div_ceil(1024))
            },
        );
    }
    put("File", t.filename.clone());
    rows
}

/// Hand a resolved play sequence to BOTH consumers: the shell gets the file URIs it feeds to
/// PlayerService, and the UI gets the same tracks as its Up Next queue.
///
/// Filling the queue here is the point. Up Next used to show ONLY the tracks the user had
/// hand-swiped in, and fell back to a guess at the current album when that was empty — so playing
/// an album or hitting a Shuffle band produced a real 200-track sequence that the queue screen
/// knew nothing about. One resolution, one order, both surfaces.
pub(crate) const MAX_PLAY_SEQUENCE: usize = 512;

/// The `lo..hi` slice of a `len`-track sequence to keep so it fits `MAX_PLAY_SEQUENCE` AND still
/// contains `start`. It used to keep the first 512, so tapping track 600 of a long playlist or
/// SensMe channel clamped the start to 511 and played a song nobody chose. A quarter of the window
/// is kept BEFORE the tapped track (what ◁ and a shuffle can reach), the rest after it.
pub(crate) fn play_window(len: usize, start: usize) -> (usize, usize) {
    if len <= MAX_PLAY_SEQUENCE {
        return (0, len);
    }
    let lo = start
        .saturating_sub(MAX_PLAY_SEQUENCE / 4)
        .min(len - MAX_PLAY_SEQUENCE);
    (lo, lo + MAX_PLAY_SEQUENCE)
}

/// Take the tracks PlayerService cannot decode out of a sequence, before anything sees it.
/// Returns the start re-aimed at the same song, or — when that song was one of them — at the song
/// that followed it (the first, past the end), as the shell's own backstop does; and whether the
/// chosen song was taken out.
///
/// WHY HERE AND NOT ONLY IN THE SHELL. `play_pending_sequence` filters too, but by then
/// `set_play_context` has already put the song in Up Next. Tapping one on its own replaced Up
/// Next with a single song that never plays, while PlayerService went on holding the old album —
/// the next ▶ resumed a list the screen no longer showed. Seen on the device 2026-09-29.
pub(crate) fn drop_undecodable(
    seq: Vec<cinder_db::Track>,
    start: usize,
    bad: &std::collections::HashSet<String>,
) -> (Vec<cinder_db::Track>, usize, bool) {
    if bad.is_empty() {
        return (seq, start, false);
    }
    let mut kept = Vec::with_capacity(seq.len());
    let (mut new_start, mut chosen_dropped) = (None, false);
    for (i, t) in seq.into_iter().enumerate() {
        if bad.contains(&t.filename) {
            chosen_dropped |= i == start;
            continue;
        }
        if i >= start && new_start.is_none() {
            new_start = Some(kept.len());
        }
        kept.push(t);
    }
    (kept, new_start.unwrap_or(0), chosen_dropped)
}

pub(crate) fn set_pending(r: &mut Render, seq: Vec<cinder_db::Track>, start: usize) {
    // A new sequence forgets the last playlist's glue; a playlist play sets its own after this.
    r.app.set_glue_pairs(Default::default());
    let before = seq.len();
    let (mut seq, start, chosen_dropped) = drop_undecodable(seq, start, &r.undecodable);
    if seq.len() < before {
        eprintln!(
            "cinder-ffi: {} FLAC(s) wider than 24 bits left out of the sequence and Up Next",
            before - seq.len()
        );
    }
    if seq.is_empty() {
        // Nothing playable: leave Up Next and what is playing exactly as they were. Emptying the
        // pending list is what stops the shell — it replays whatever is left here otherwise.
        r.pending_play.clear();
        r.pending_play_start = 0;
        if chosen_dropped {
            r.app
                .notify("Can't play a 32-bit FLAC: this player's decoder stops at 24-bit");
        }
        return;
    }
    if chosen_dropped {
        r.app
            .notify("Skipped a 32-bit FLAC: this player can't decode above 24-bit");
    }
    let (lo, hi) = play_window(seq.len(), start);
    if lo > 0 || hi < seq.len() {
        eprintln!(
            "cinder-ffi: play sequence has {} tracks; limiting playback and Up Next to {} ({}..{})",
            seq.len(),
            hi - lo,
            lo,
            hi
        );
        seq.truncate(hi);
        seq.drain(..lo);
    }
    let start = start.saturating_sub(lo).min(seq.len().saturating_sub(1));
    r.app
        .set_play_context(seq.iter().map(song_row_of).collect(), start);
    let files: Vec<String> = seq.into_iter().map(|t| t.filename).collect();
    // "KEEP UP NEXT" HAS TO KEEP IT IN THE SEQUENCE, not just on the screen.
    //
    // With that answer `set_play_context` appends what was still to come after the new rows, so
    // the list is longer than `seq`. Handing PlayerService `seq` alone — and then saying nothing
    // is owed, as the end of this function does — left the kept rows on screen and out of the
    // sequence for ever. So a longer list is rebuilt through the same assembly every other path
    // uses: the tapped track, the rest of the new sequence, then the kept rows.
    if r.app.context().len() == files.len() {
        r.pending_play = files;
        r.pending_play_start = start;
    } else {
        let lead = files.get(start).cloned();
        r.pending_play = play_order_uris(r, lead.as_deref());
        r.pending_play_start = 0;
    }
    r.play_history.clear();
    r.rewind_from = None;
    // A QUEUE EDIT OWED AGAINST THE OLD SEQUENCE IS NOT OWED AGAINST THIS ONE. The "Clear the
    // queue?" answer emits `QueueChanged` and THEN the play action, and `cinder_tap` carries both
    // — so `queue_pending` was left standing over a context that had just been replaced. It then
    // fired 2.5 s before the end of the first track of whatever the user had started: a
    // SetTrackSequence + seek (the measured 360-450 ms round trip) to install a sequence identical
    // to the one already playing. `set_play_context` has just rebuilt everything the flush would
    // have rebuilt, so there is nothing left to owe.
    r.queue_pending = false;
    r.resume_stale = false;
}

/// The song playing, when `a` is a tap that could pick it up instead of starting it over: a song
/// in an album, a playlist or a list. Not a CUE track (one file, the tap seeks), a shuffle, a
/// live source, a list not handed over since a restart, or a preview pass.
/// What a pick-up replaced: the list, the row, its list state, glue and shuffle, and the file
/// that was playing (Undo is only good while it still is).
pub(crate) struct PickupUndo {
    pub(crate) rows: Vec<cinder_ui::model::SongRow>,
    pub(crate) idx: usize,
    pub(crate) state: (Option<Vec<i64>>, bool, Vec<i64>),
    pub(crate) glue: std::collections::HashSet<(i64, i64)>,
    pub(crate) shuffle: bool,
    pub(crate) file: String,
}

/// The pick-up toast's Undo: Up Next as it was, the song playing on. The edit goes out at the
/// song's end, as `QueueChanged` does.
pub(crate) fn undo_pickup(r: &mut Render) {
    let Some(u) = r.pickup_undo.take() else {
        return;
    };
    if r.last_track.as_ref().map(|t| &t.filename) != Some(&u.file) {
        eprintln!("cinder-ffi: undo pick-up: the song changed since, nothing to undo");
        return;
    }
    r.app.set_play_context(u.rows, u.idx);
    r.app.restore_list_state(u.state);
    r.app.set_glue_pairs(u.glue);
    if r.np.shuffle != u.shuffle {
        r.np.shuffle = u.shuffle;
        save_settings(r);
    }
    mark_queue_pending(r);
    r.dirty = true;
}

pub(crate) fn pickup_candidate(r: &Render, a: &cinder_ui::nav::Action) -> Option<String> {
    use cinder_ui::nav::Action;
    let tap = matches!(
        a,
        Action::PlayIndex(_)
            | Action::PlayListAt(_)
            | Action::PlayPlaylist(_)
            | Action::PlayPlaylistAt(..)
    );
    if !tap {
        return None;
    }
    let file = r.last_track.as_ref().map(|t| t.filename.clone());
    eprintln!(
        "cinder-ffi: pick up? {a:?}: playing {file:?}, live {}, resume {}, zappin {}",
        r.live.is_some(),
        r.resume_pending.is_some(),
        r.zappin_active
    );
    // The SAME FILE, not the same object id: a song can have one id in a playlist and another in
    // its album (12-07, playlist → album restarted it).
    file.filter(|_| r.live.is_none() && r.resume_pending.is_none() && !r.zappin_active)
}

/// The order to hand PlayerService: `lead` (the track playing now), then everything the list has
/// after the playing row.
///
/// Returns file paths. The current track leads so re-issuing the sequence at a boundary does not
/// change what is playing (see `Action::QueueChanged`: a mid-track SetTrackSequence restarts).
pub(crate) fn play_order_uris(r: &Render, lead: Option<&str>) -> Vec<String> {
    // ONE query for the whole map, not one per row.
    //
    // This used to call `db.track_by_object_id(row.object_id)` for EVERY row — and that is a full
    // join-and-filter query each time. With the play context set to All Songs the context IS the
    // library, so a single shuffle press issued one database round-trip per track in the
    // collection, and it did so while holding the renderer mutex that every other FFI entry point
    // needs. Input, rendering and housekeeping all queue up behind it.
    //
    // Reported 2026-08-18: "toggling shuffle can crash the device when there is a lot queued" —
    // shuffled All Songs, pressed shuffle a couple of times, and the device stopped responding to
    // any input at all and had to be force-rebooted (the launcher's bad-boot counter then reverted
    // it to stock). Not a crash: a freeze, which is what a long hold of that lock looks like from
    // the outside.
    //
    // MEASURED FIRST, because the obvious suspect was wrong: `cinder-probe --seqtime` showed
    // SetTrackSequence is FLAT at ~0.25 s from 1 to 512 tracks, so the IPC was never the cost and
    // the queue flush never came near its 10 s guard. The cost was here, in Rust, and it scales
    // with library size rather than with the 512-track cap the shell applies afterwards.
    //
    // `tracks()` is a single query; the map makes each row a hash lookup. The allocation is one
    // String per track either way.
    let index = uri_index(r);
    let ctx = r.app.context();
    let from = r.app.context_idx() + 1;
    let tail = if from < ctx.len() {
        &ctx[from..]
    } else {
        &[][..]
    };
    play_order(
        lead,
        tail.iter().map(|row| index.get(&row.object_id).cloned()),
    )
}

/// `object_id → file path` for the whole library: ONE query per opened database (see
/// `play_order_uris`), kept for every later queue edit, shuffle and lap.
pub(crate) fn uri_index(r: &Render) -> &std::collections::HashMap<i64, String> {
    r.paths.get_or_init(|| {
        r.db.as_ref()
            .and_then(|db| db.tracks(cinder_db::Sort::Artist).ok())
            .map(|v| v.into_iter().map(|t| (t.object_id, t.filename)).collect())
            .unwrap_or_default()
    })
}

/// The list from row `from` to the end, as file paths. For the two places that start playback at a
/// row of the list rather than continuing the audible track: the first ▶ of a list built by
/// queueing, and a boundary where PlayerService went ahead of an edit.
pub(crate) fn context_uris(r: &Render, from: usize) -> Vec<String> {
    let index = uri_index(r);
    let ctx = r.app.context();
    let rows = if from < ctx.len() {
        &ctx[from..]
    } else {
        &[][..]
    };
    play_order(
        None,
        rows.iter().map(|row| index.get(&row.object_id).cloned()),
    )
}

/// NOTHING HAS PLAYED YET, and the user has built a list by queueing. Make the first ▶ play it,
/// from its top, through the same one-shot channel a resumed session uses. Without this, queueing
/// on a fresh boot and pressing ▶ asked PlayerService to play a sequence it had never been given.
///
/// Only while nothing has played: once a track has, the list is live and edits go through the
/// ordinary boundary flush.
pub(crate) fn arm_first_play(r: &mut Render) {
    if r.last_track.is_some() || r.app.context().is_empty() {
        return;
    }
    let uris = context_uris(r, r.app.context_idx());
    if !uris.is_empty() {
        r.resume_pending = Some((uris, 0, 0));
        r.resume_stale = false;
    }
}

pub(crate) fn next_repeat(was: u8) -> u8 {
    match was {
        0 => 2,
        2 => REPEAT_ALBUM,
        REPEAT_ALBUM => 1,
        _ => 0,
    }
}

pub(crate) fn play_order(
    lead: Option<&str>,
    rest: impl IntoIterator<Item = Option<String>>,
) -> Vec<String> {
    let mut uris: Vec<String> = Vec::new();
    if let Some(l) = lead {
        uris.push(l.to_string());
    }
    for u in rest.into_iter().flatten() {
        if uris.last() != Some(&u) {
            uris.push(u);
        }
    }
    // AND THE CAP IS APPLIED HERE, WHERE IT CAN SAY SO. `set_pending` truncates a new context to
    // MAX_PLAY_SEQUENCE and logs it, but a flush rebuilds `[current] + queue + tail`, which can be
    // longer than the context it came from — and the shell's own `play_pending_sequence` then cut
    // it back to 512 in silence, from a fixed-size buffer, with nothing anywhere saying that the
    // last tracks in Up Next were not going to play.
    if uris.len() > MAX_PLAY_SEQUENCE {
        eprintln!(
            "cinder-ffi: play order is {} tracks; PlayerService is given the first {} — Up Next \
             shows more than will play",
            uris.len(),
            MAX_PLAY_SEQUENCE
        );
        uris.truncate(MAX_PLAY_SEQUENCE);
    }
    uris
}

/// Resolve a Library shuffle band into the URIs to play, in the order to play them. `None` when
/// there is no DB or the scope is empty — the caller then emits no action rather than handing the
/// shell an empty sequence.
///
/// Each arm matches the sub-label the band draws, so what the button promises is what it does.
/// Every track by one named artist, in the library's own artist order. It used to shuffle here,
/// which left the caller with no way to say what order it had replaced — see `note_pre_shuffle`.
/// Matches on ALBUM ARTIST with the track artist as the
/// fallback — the same `group_artist` rule the Artists tab is built with, so the row's track count
/// and what this plays are the same set.
pub(crate) fn artist_tracks(
    db: Option<&cinder_db::Db>,
    name: &str,
    books_on: bool,
) -> Option<Vec<cinder_db::Track>> {
    let db = db?;
    let v: Vec<cinder_db::Track> = db
        .tracks(cinder_db::Sort::Artist)
        .ok()?
        .into_iter()
        .filter(|t| {
            if books_on && books::is_audiobook(&t.filename) {
                return false;
            }
            let group = if t.album_artist.trim().is_empty() {
                &t.artist
            } else {
                &t.album_artist
            };
            group == name
        })
        .collect();
    if v.is_empty() {
        return None;
    }
    Some(v)
}

/// Deal `seq` the way `by` says: every song at random, or whole albums / whole artists at random
/// with each kept in its own order (`cinder_ui::shuffle::deal`, the same rule the transport's
/// shuffle button uses). A list with one album or one artist in it falls back to songs there.
pub(crate) fn deal_tracks(
    seq: Vec<cinder_db::Track>,
    by: cinder_ui::shuffle::ShuffleBy,
    rng: &mut cinder_ui::shuffle::Rng,
) -> Vec<cinder_db::Track> {
    deal_tracks_glued(seq, &[], by, rng)
}

/// [`deal_tracks`] keeping glued runs whole (`glue[i]`: glued to the track before; plan 1c).
pub(crate) fn deal_tracks_glued(
    seq: Vec<cinder_db::Track>,
    glue: &[bool],
    by: cinder_ui::shuffle::ShuffleBy,
    rng: &mut cinder_ui::shuffle::Rng,
) -> Vec<cinder_db::Track> {
    use cinder_ui::shuffle;
    let rows: Vec<shuffle::Row> = seq
        .iter()
        .map(|t| shuffle::Row {
            album: shuffle::album_key(t.album_id.unwrap_or(0), t.object_id),
            artist: shuffle::artist_key(filed_artist(t)),
            disc: t.disc_no as i32,
            track: t.track_no as i32,
        })
        .collect();
    let (order, _) = shuffle::deal_glued(&rows, glue, by, None, rng);
    shuffle::apply(seq, &order)
}

/// The artist a track is filed under: its album artist, or its own artist when it has none
/// (`SongRow::group_artist` for DB rows).
pub(crate) fn filed_artist(t: &cinder_db::Track) -> &str {
    if t.album_artist.trim().is_empty() {
        &t.artist
    } else {
        &t.album_artist
    }
}

pub(crate) fn shuffle_tracks(
    db: Option<&cinder_db::Db>,
    scope: cinder_ui::nav::ShuffleScope,
    keep: &dyn Fn(&cinder_db::Track) -> bool,
    books_on: bool,
) -> Option<(Vec<cinder_db::Track>, Vec<i64>)> {
    use cinder_ui::nav::ShuffleScope as S;
    let db = db?;
    let mut rng = rng();
    // A shuffle of "everything", of albums or of artists is a shuffle of the MUSIC: a book's
    // chapters dealt among songs would be unlistenable. (A playlist is the user's own choice.)
    let keep_music =
        |t: &cinder_db::Track| keep(t) && !(books_on && books::is_audiobook(&t.filename));

    // THE FILTER IS APPLIED BEFORE THE SCOPE IS PICKED, not after it is shuffled. Two reasons:
    // a random artist or playlist has to be picked from what SURVIVES the filter, or the band
    // silently does nothing whenever it lands on one the filter empties; and the returned
    // pre-shuffle order must describe exactly the sequence handed back, which it cannot if rows
    // are dropped afterwards.
    match scope {
        // "N TRACKS · RANDOM ORDER"
        S::AllSongs => {
            let mut v: Vec<cinder_db::Track> = db
                .tracks(cinder_db::Sort::Title)
                .ok()?
                .into_iter()
                .filter(|t| keep_music(t))
                .collect();
            let pre = v.iter().map(|t| t.object_id).collect();
            rng.shuffle(&mut v);
            (!v.is_empty()).then_some((v, pre))
        }
        // "RANDOM ALBUMS · TRACKS IN ORDER" — shuffle the albums, keep each album's
        // tracks in their disc/track order.
        S::ByAlbum => {
            let tracks: Vec<cinder_db::Track> = db
                .tracks_album_order()
                .ok()?
                .into_iter()
                .filter(|t| keep_music(t))
                .collect();
            let pre: Vec<i64> = tracks.iter().map(|t| t.object_id).collect();
            let v = deal_tracks(tracks, cinder_ui::shuffle::ShuffleBy::Albums, &mut rng);
            (!v.is_empty()).then_some((v, pre))
        }
        // "RANDOM ARTIST · SONGS SHUFFLED" — one artist, their tracks shuffled. The artist a
        // track is FILED under, case-blind, as every other grouping does: a guest on one song is
        // not an artist to land on, and "The Cure" and "the cure" are one.
        S::ByArtist => {
            let tracks = db.tracks(cinder_db::Sort::Artist).ok()?;
            let mut by_artist: std::collections::BTreeMap<u64, Vec<cinder_db::Track>> =
                Default::default();
            for t in tracks {
                if !filed_artist(&t).trim().is_empty() && keep_music(&t) {
                    let k = cinder_ui::shuffle::artist_key(filed_artist(&t));
                    by_artist.entry(k).or_default().push(t);
                }
            }
            let keys: Vec<u64> = by_artist.keys().copied().collect();
            if keys.is_empty() {
                return None;
            }
            let pick = keys[rng.below(keys.len())];
            let mut v = by_artist.remove(&pick).unwrap_or_default();
            let pre = v.iter().map(|t| t.object_id).collect();
            rng.shuffle(&mut v);
            (!v.is_empty()).then_some((v, pre))
        }
        // "RANDOM PLAYLIST · SHUFFLED"
        S::Playlist => {
            let pls = db.playlists().ok()?;
            if pls.is_empty() {
                return None;
            }
            let pick = &pls[rng.below(pls.len())];
            let mut v: Vec<cinder_db::Track> = playlist_tracks(Some(db), pick.id)?
                .into_iter()
                .filter(|t| keep(t))
                .collect();
            let pre = v.iter().map(|t| t.object_id).collect();
            rng.shuffle(&mut v);
            (!v.is_empty()).then_some((v, pre))
        }
    }
}

/// "RANDOM PLAYLIST · SHUFFLED", the Playlists tab's band: one of the playlists that tab LISTS —
/// Cinder's own `.m3u8` ones as well as Sony's — shuffled. `shuffle_tracks`' Playlist arm sees
/// Sony's database alone, and on a player whose playlists are all Cinder's that holds none, so the
/// band did nothing (owner, 2026-11-02, 10 playlists of their own). Playlists are tried in random
/// order and the first with a track left under the filter wins, so one the filter empties is
/// skipped rather than ending the press.
pub(crate) fn shuffle_a_playlist(
    r: &Render,
    keep: &dyn Fn(&cinder_db::Track) -> bool,
) -> Option<(Vec<cinder_db::Track>, Vec<i64>)> {
    let mut rng = rng();
    let mut ids: Vec<i64> = r.app.library().playlists.iter().map(|p| p.id).collect();
    rng.shuffle(&mut ids);
    let mut v = ids.into_iter().find_map(|id| {
        let v: Vec<cinder_db::Track> = any_playlist_tracks(r, id)?
            .into_iter()
            .filter(|t| keep(t))
            .collect();
        (!v.is_empty()).then_some(v)
    })?;
    let pre = v.iter().map(|t| t.object_id).collect();
    // The playlist is dealt as Settings ▸ Shuffle says, like the playlist page's own band (#53).
    let by = cinder_ui::shuffle::ShuffleBy::from_token(r.app.shuffle_by());
    v = deal_tracks(v, by, &mut rng);
    Some((v, pre))
}

/// Member file URIs of a playlist, in the user's saved order. `None` when there's no DB, the id
/// isn't a live playlist, or nothing in it still resolves to a playable track — the caller then
/// emits no action rather than handing the shell an empty sequence.
pub(crate) fn playlist_tracks(
    db: Option<&cinder_db::Db>,
    playlist_id: i64,
) -> Option<Vec<cinder_db::Track>> {
    let tracks = db?.playlist_tracks(playlist_id).ok()?;
    (!tracks.is_empty()).then_some(tracks)
}

/// Members of whichever playlist `id` names — Sony's (positive object id) or ours (negative, the
/// sign is the discriminator; see `playlists::id_for`).
pub(crate) fn any_playlist_tracks(r: &Render, id: i64) -> Option<Vec<cinder_db::Track>> {
    if id < 0 {
        user_playlist_tracks(r, id)
    } else {
        playlist_tracks(r.db.as_ref(), id)
    }
}

/// The tracks of one SensMe channel, in library order — or every analysed track for
/// [`cinder_ui::sensme::ALL`].
///
/// Resolved from the LIBRARY, not from the database: the channel membership is already in the song
/// rows (`Library::channels`, built once at library open from `Db::sensme`), so this is a lookup
/// rather than a second query, and the list can never disagree with the one on screen. The object
/// ids are then resolved to real tracks in ONE batch, the way a playlist's are.
pub(crate) fn sensme_tracks(
    db: Option<&cinder_db::Db>,
    lib: &cinder_ui::Library,
    chan: u8,
) -> Option<Vec<cinder_db::Track>> {
    let db = db?;
    let idx: Vec<u32> = if chan == cinder_ui::sensme::ALL {
        lib.sensme_all()
    } else {
        lib.channels.iter().find(|c| c.id == chan)?.tracks.clone()
    };
    let ids: Vec<i64> = idx
        .iter()
        .filter_map(|&i| lib.songs.get(i as usize))
        .map(|s| s.object_id)
        .collect();
    let resolved = db.tracks_by_object_ids(&ids).ok()?;
    // Driven by the ids, so the order on screen is the order that plays; a member whose file has
    // gone is skipped rather than failing the whole channel.
    let tracks: Vec<cinder_db::Track> = ids
        .iter()
        .filter_map(|id| resolved.get(id).cloned())
        .collect();
    (!tracks.is_empty()).then_some(tracks)
}

/// The chapters of one audiobook as playable tracks, in the book's order. A chapter whose file has
/// gone is skipped rather than failing the whole book.
pub(crate) fn book_tracks(
    db: Option<&cinder_db::Db>,
    book: &cinder_ui::model::BookRow,
) -> Option<Vec<cinder_db::Track>> {
    let db = db?;
    let ids: Vec<i64> = book.chapters.iter().map(|c| c.object_id).collect();
    let resolved = db.tracks_by_object_ids(&ids).ok()?;
    let tracks: Vec<cinder_db::Track> = ids
        .iter()
        .filter_map(|id| resolved.get(id).cloned())
        .collect();
    (!tracks.is_empty()).then_some(tracks)
}
