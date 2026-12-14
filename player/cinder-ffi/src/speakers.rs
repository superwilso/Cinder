//! Settings ▸ Wi-Fi ▸ Speakers: casting to a speaker on the network (`cinder_core::cast`).
//!
//! While a cast is on, the transport keys go to the speaker, and a song, album, playlist or shuffle
//! chosen in the library is cast too (the player's own sequence is built as usual and the speaker is
//! given it). An audiobook, SensMe or a Zappin preview is the player's own: it ends the cast first.
//! "Play here" ends it and the player carries on from the speaker's song and position.

use super::*;

static SPEAKERS_FOUND: Mutex<Option<Result<Vec<cast::Speaker>, String>>> = Mutex::new(None);
static SPEAKERS_SCANNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn speakers_scan() {
    use std::sync::atomic::Ordering;
    if SPEAKERS_SCANNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("cinder-ssdp".into())
        .stack_size(192 * 1024)
        .spawn(|| {
            let r = cast::discover(std::time::Duration::from_millis(3000));
            match &r {
                Ok(v) => eprintln!(
                    "cinder-ffi: speakers: {} found{}",
                    v.len(),
                    v.iter()
                        .map(|s| format!(" · {} ({})", s.name, s.model))
                        .collect::<String>()
                ),
                Err(e) => eprintln!("cinder-ffi: speakers: search failed: {e}"),
            }
            *SPEAKERS_FOUND.lock().unwrap() = Some(r);
            SPEAKERS_SCANNING.store(false, Ordering::SeqCst);
        });
    if spawned.is_err() {
        SPEAKERS_SCANNING.store(false, Ordering::SeqCst);
        *SPEAKERS_FOUND.lock().unwrap() = Some(Err("could not start the search".into()));
    }
}

/// A cast this renderer started is on (`cast.rs` keeps one cast for the process; the flag keeps a
/// renderer from acting on one it did not start, as host tests running side by side would).
pub(crate) fn casting(r: &Render) -> bool {
    r.cast_was_on && cast::active()
}

/// Up Next as songs for a speaker, and where the song playing is in it. Rows whose file is gone
/// are left out (and counted, so the start still points at the right song).
pub(crate) fn cast_songs(r: &Render) -> (Vec<cast::Song>, usize) {
    let ctx = r.app.context();
    let ids: Vec<i64> = if ctx.is_empty() {
        r.last_track.iter().map(|t| t.object_id).collect()
    } else {
        ctx.iter().map(|s| s.object_id).collect()
    };
    let cur = if ctx.is_empty() {
        0
    } else {
        r.app.context_idx()
    };
    r.db.as_ref()
        .map(|db| cast::songs_of(db, &ids, cur))
        .unwrap_or_default()
}

/// Cast Up Next to `sp` from the song playing, `start_ms` into it.
pub(crate) fn cast_start(r: &mut Render, sp: cast::Speaker, start_ms: i64) {
    let (songs, start) = cast_songs(r);
    let name = sp.name.clone();
    r.cast_ids = songs.iter().map(|s| s.object_id).collect();
    r.cast_shown = None;
    match cast::start(sp, songs, start, start_ms) {
        Ok(()) => {
            r.cast_was_on = true;
            r.app.set_cast(
                Some(name.clone()),
                cinder_ui::ui_format!("CONNECTING · {}", name),
            );
        }
        Err(e) => {
            eprintln!("cinder-ffi: cast: could not start on {name}: {e}");
            r.app.set_cast(None, e);
        }
    }
    r.dirty = true;
}

/// A cast that ended by itself (Wi-Fi off, the speaker gone, the list played out): the next ▶ plays
/// the speaker's song here from its place, as a restored queue does. The player's own sequence is
/// still on the song the cast began with, so that is what ▶ played, under the other one's title
/// (12-14: Gimme Shelter played as "Live With Me"). A list played out starts its last song again.
fn hand_back(r: &mut Render, st: &cast::Status) {
    let track = r.cast_ids.get(st.index).and_then(|oid| {
        r.db.as_ref()
            .and_then(|db| db.track_by_object_id(*oid).ok().flatten())
    });
    let Some(t) = track else { return };
    let pos = if st.note == cast::PLAYED_TO_THE_END {
        0
    } else {
        st.pos_ms
    };
    r.cur_duration_ms = t.duration_raw.unwrap_or(st.dur_ms).max(0);
    r.play_pos_ms = pos.clamp(0, r.cur_duration_ms);
    r.real_pos_ms = -1;
    set_progress(&mut r.np, r.play_pos_ms, r.cur_duration_ms);
    r.resume_pending = Some((play_order_uris(r, Some(&t.filename)), 0, r.play_pos_ms));
    r.resume_stale = false;
    r.last_track = Some(t);
}

/// The cast's state into the UI, once a tick: the Speakers page, and Now Playing (the song, its
/// cover, play/pause and the position all come from the speaker while it has the music).
pub(crate) fn speakers_tick(r: &mut Render) {
    if let Some(found) = SPEAKERS_FOUND.lock().unwrap().take() {
        let list = found.unwrap_or_default();
        r.app.set_speakers(
            list.iter()
                .map(|s| (s.name.clone(), s.model.clone()))
                .collect(),
        );
        r.speakers = list;
        r.dirty = true;
    }
    let st = cast::status();
    if st.on && r.cast_was_on {
        if r.cast_shown != Some(st.index) {
            r.cast_shown = Some(st.index);
            let track = r.cast_ids.get(st.index).and_then(|oid| {
                r.db.as_ref()
                    .and_then(|db| db.track_by_object_id(*oid).ok().flatten())
            });
            // The speaker's song, all of it: its cover (claimed, or the decoder drops it), its
            // heart, and Up Next's place, which the speaker moves through on its own.
            if let Some(t) = track {
                apply_track(&mut r.np, &t);
                r.np.liked = r.liked.contains(&t.object_id);
                show_cover(r, t.object_id);
                r.app.track_started(t.object_id, false);
                fill_track_info(r, &t, false);
            }
        }
        r.np.playing = st.playing;
        // A finger on the bar owns it until it lifts.
        if r.scrub_ms.is_none() {
            set_progress(&mut r.np, st.pos_ms, st.dur_ms);
        }
        let state = if st.playing { "PLAYING" } else { "PAUSED" };
        let line = match st.volume {
            Some(v) => cinder_ui::ui_format!("{} · {} · VOLUME {}", state, st.speaker, v),
            None => cinder_ui::ui_format!("{} · {}", state, st.speaker),
        };
        r.app.set_cast(Some(st.speaker.clone()), line);
        r.dirty = true;
    } else if r.cast_was_on {
        r.cast_was_on = false;
        r.cast_shown = None;
        r.np.playing = false;
        r.app.set_cast(None, st.note.clone());
        hand_back(r, &st);
        if st.note == cast::PLAYED_TO_THE_END {
            r.app.notify_format(
                "Played to the end · songs you play in the next 10 minutes go to {name}",
                vec![("name", st.speaker.clone())],
            );
        } else if !st.note.is_empty() {
            r.app.notify(&st.note);
        }
        r.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{fixture_db, zappin_render};

    /// 2026-11-11, casting to a Sonos: the 1 Hz tick moved the bar on from the PAUSED player's
    /// last position and length, so Now Playing jumped between that and the speaker's every second.
    #[test]
    fn a_cast_keeps_the_speakers_position_on_now_playing() {
        let _cast = cast::test_support::E2E
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        cast::test_support::set_status_for_test(Some(cast::Status {
            on: true,
            playing: true,
            pos_ms: 58_000,
            dur_ms: 60_000,
            ..Default::default()
        }));
        let mut r = zappin_render();
        r.cast_was_on = true;
        r.np.playing = true;
        set_progress(&mut r.np, 58_000, 60_000);
        // The player's own, paused song: a stale anchor 114 s into five minutes.
        (r.cur_duration_ms, r.play_pos_ms, r.real_pos_ms) = (300_000, 114_000, 114_000);
        let now = std::time::Instant::now();
        r.real_pos_at = now - std::time::Duration::from_secs(5);
        advance_position(&mut r, now, 1_000);
        let shown = (r.np.elapsed.clone(), r.np.remaining.clone());
        let drag_over = seek_length(&r);
        cast::test_support::set_status_for_test(None);
        assert_eq!(
            shown,
            ("0:58".to_string(), "-0:02".to_string()),
            "the speaker's place stays"
        );
        assert_eq!(
            drag_over, 60_000,
            "a drag on the bar spans the speaker's song"
        );
        // With no cast the same tick moves the player's own bar, as before.
        advance_position(&mut r, now, 1_000);
        assert_eq!(r.np.elapsed, "1:59");
    }

    /// 2026-12-14: Wi-Fi went off during a cast that had moved on from its first song. Now Playing kept
    /// the speaker's song and the player its own, so Play played one under the other's title.
    #[test]
    fn a_cast_that_ends_by_itself_hands_its_song_to_the_player() {
        let _cast = cast::test_support::E2E
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let end_with = |note: &str| {
            let mut r = zappin_render();
            r.db = Some(fixture_db());
            let db = r.db.as_ref().unwrap();
            // The player began the cast on song 1, two minutes in.
            r.last_track = db.track_by_object_id(1).unwrap();
            r.play_pos_ms = 120_000;
            r.cast_ids = vec![1, 3];
            r.cast_was_on = true;
            cast::test_support::set_status_for_test(Some(cast::Status {
                on: false,
                index: 1,
                pos_ms: 44_000,
                dur_ms: 200_000,
                note: note.into(),
                ..Default::default()
            }));
            speakers_tick(&mut r);
            cast::test_support::set_status_for_test(None);
            r
        };
        let r = end_with("Lost Kitchen");
        let want = r.last_track.as_ref().unwrap();
        assert_eq!(want.object_id, 3, "the song on Now Playing is the player's");
        let (uris, start, pos) = r.resume_pending.clone().unwrap();
        assert_eq!((&uris[start], pos), (&want.filename, 44_000));
        assert!(!r.np.playing, "nothing starts by itself");
        let (_, _, pos) = end_with(cast::PLAYED_TO_THE_END).resume_pending.unwrap();
        assert_eq!(pos, 0, "a list played out starts its last song again");
    }

    /// 2026-12-09, an evening on a Sonos: not one of the songs was scrobbled or counted.
    #[test]
    fn a_cast_song_is_scrobbled() {
        let _cast = cast::test_support::E2E
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let path = std::env::temp_dir().join(format!("cinder_cast_scrob_{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut r = zappin_render();
        r.db = Some(fixture_db());
        r.scrob = Some(scrobble::Scrobbler::new(path.clone(), "test"));
        r.cast_ids = vec![1, 3];
        r.cast_was_on = true;
        let at = |index, playing| {
            cast::test_support::set_status_for_test(Some(cast::Status {
                on: true,
                index,
                playing,
                ..Default::default()
            }))
        };
        let lines = || {
            let log = std::fs::read_to_string(&path).unwrap_or_default();
            log.lines().filter(|l| !l.starts_with('#')).count()
        };
        at(0, false);
        (0..60).for_each(|_| scrobble_tick(&mut r, false, 5_000));
        assert_eq!(lines(), 0, "paused on the speaker");
        at(0, true);
        // The player itself is paused all along.
        (0..60).for_each(|_| scrobble_tick(&mut r, false, 5_000));
        assert_eq!(lines(), 1);
        at(1, true);
        (0..60).for_each(|_| scrobble_tick(&mut r, false, 5_000));
        cast::test_support::set_status_for_test(None);
        let log = std::fs::read_to_string(&path).unwrap();
        assert_eq!(lines(), 2);
        assert!(log.contains("Atlas Hands") && log.contains("Harvest Moon"));
        let _ = std::fs::remove_file(&path);
    }
}
