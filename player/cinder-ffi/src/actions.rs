//! `carry_action`: what each UI action does.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

pub(crate) fn carry_action(r: &mut Render, a: &cinder_ui::nav::Action) -> Option<libc::c_int> {
    use cinder_ui::nav::Action;
    match a {
        Action::RadioFind => {
            radio_find(r.app.radio_query().to_string());
            return None;
        }
        Action::RadioAdd(i) => return radio_add(r, *i),
        Action::SpeakersScan => {
            speakers_scan();
            return None;
        }
        Action::UndoPickup => {
            undo_pickup(r);
            return None;
        }
        Action::MediaSearch => {
            media_job(MediaJob::Search);
            return None;
        }
        Action::MediaOpen { depth, index } => {
            media_open(r, *depth, *index);
            return None;
        }
        Action::MediaFind { depth } => {
            if let Some(server) = r.media_server.clone().filter(|_| *depth >= 1) {
                r.media_levels.truncate(*depth);
                media_job(MediaJob::Find {
                    server,
                    query: r.app.media_query().to_string(),
                    depth: depth + 1,
                });
            } else {
                r.app.media_fail("Open a server first");
            }
            return None;
        }
        // The radio's own play or stop ends a server's song list (the shell stops the stream).
        Action::RadioStop | Action::RadioPlay => {
            media::stop();
            r.app.media_set_playing("");
        }
        Action::SpeakerPlay(i) => {
            let sp = r.speakers.get(*i)?.clone();
            let st = cast::status();
            let (pos, pause) = if casting(r) {
                (st.pos_ms, None)
            } else {
                // The player pauses: the speaker has the music now.
                (r.play_pos_ms, r.np.playing.then_some(1))
            };
            cast_start(r, sp, pos);
            return pause;
        }
        Action::SpeakerStop => {
            let st = cast::status();
            cast::stop();
            r.cast_was_on = false;
            r.cast_shown = None;
            r.app.set_cast(None, String::new());
            let oid = *r.cast_ids.get(st.index)?;
            let row = r.app.context().iter().position(|s| s.object_id == oid)?;
            let code = carry_action_now(r, &Action::PlayContextAt(row));
            r.book_seek_ms = st.pos_ms;
            return code;
        }
        _ => {}
    }
    if casting(r) {
        let cmd = match a {
            Action::PlayPause => Some(cast::Cmd::Toggle),
            Action::Next => Some(cast::Cmd::Next),
            Action::Prev => Some(cast::Cmd::Prev),
            Action::VolUp => Some(cast::Cmd::Vol(2)),
            Action::VolDown => Some(cast::Cmd::Vol(-2)),
            _ => None,
        };
        if let Some(cmd) = cmd {
            cast::send(cmd);
            r.dirty = true;
            return None;
        }
        if matches!(
            a,
            Action::PlayBook(..) | Action::PlaySensMe { .. } | Action::ZappinStart(_)
        ) {
            cast::stop();
            r.cast_was_on = false;
            r.app.set_cast(None, String::new());
        }
    }
    // A server's songs (Settings ▸ Wi-Fi ▸ Media servers): the transport keys are theirs.
    if media::active() {
        let done = match a {
            Action::PlayPause => {
                media::toggle();
                true
            }
            Action::Next => media::skip(1) || true,
            Action::Prev => media::skip(-1) || true,
            _ => false,
        };
        if done {
            media_np(r);
            return None;
        }
    }
    // The speaker a pick goes to: the one casting, or one that played to the end a moment ago.
    let speaker_av = if casting(r) {
        Some(cast::status().av)
    } else {
        cast::linger()
    };
    let was = pickup_candidate(r, a);
    let before = was.clone().map(|file| PickupUndo {
        rows: r.app.context().to_vec(),
        idx: r.app.context_idx(),
        state: r.app.list_state(),
        glue: r.app.glue_pairs(),
        shuffle: r.np.shuffle,
        file,
    });
    let code = carry_action_now(r, a);
    // A press saves the settings before its action runs. These two change what is saved.
    if matches!(a, Action::RepeatCycle | Action::ShuffleToggle) {
        save_settings(r);
    }
    let starts = r.pending_play.get(r.pending_play_start).cloned();
    if was.is_some() {
        eprintln!("cinder-ffi: pick up? code {code:?}, starts {starts:?}");
    }
    if code == Some(8) && was.is_some() && was == starts {
        // THE PLAYING SONG, TAPPED in an album, a playlist or a list (owner 12-07): that list is
        // now Up Next from it, and the song plays on. The edit goes out at the song's end, as
        // `QueueChanged` does; a paused song plays, as a tap on it asks.
        r.pending_play.clear();
        r.pending_play_start = 0;
        mark_queue_pending(r);
        let n = r
            .app
            .context()
            .len()
            .saturating_sub(r.app.context_idx() + 1);
        r.app
            .notify_format("Playing next — {} songs", vec![("0", n.to_string())]);
        r.app.toast_with_undo();
        r.pickup_undo = before;
        return (!r.np.playing).then_some(1);
    }
    let picked = matches!(
        a,
        Action::PlayIndex(_)
            | Action::PlayIndexAt(..)
            | Action::PlayContextAt(_)
            | Action::PlayListAt(..)
            | Action::PlayPlaylist(..)
            | Action::PlayPlaylistAt(..)
            | Action::Shuffle(..)
            | Action::ShuffleArtist(..)
            | Action::ShuffleList
            | Action::ShufflePlaylist(..)
    );
    if picked && code.is_some() {
        let sp = speaker_av.and_then(|av| r.speakers.iter().find(|s| s.av == av).cloned());
        if let Some(sp) = sp {
            let at = std::mem::take(&mut r.book_seek_ms);
            cast_start(r, sp, at);
            return None;
        }
    }
    code
}

pub(crate) fn carry_action_now(r: &mut Render, a: &cinder_ui::nav::Action) -> Option<libc::c_int> {
    use cinder_ui::nav::Action;
    // These actions mutate the UI queue entirely inside FFI; the shell cannot cancel the preview
    // first. Invalidate its occurrence identity before the mutation, preserving the persistence
    // hold until an ordinary queue is explicitly prepared and confirmed.
    let cancelled_candidate = (matches!(a, Action::ShuffleToggle | Action::QueueChanged)
        && r.zappin_active)
        .then(|| {
            let index = r.zappin_session?.index();
            r.zappin_candidates
                .get(index)
                .map(|candidate| (candidate.object_id, candidate.occurrence))
        })
        .flatten();
    let cancelled_zappin =
        matches!(a, Action::ShuffleToggle | Action::QueueChanged) && r.zappin_active;
    if cancelled_zappin {
        zappin_abandon_session(r);
    }
    Some(match a {
        Action::PlayPause => 1,
        Action::ZappinStart(ms) => {
            zappin_start(r, *ms);
            52
        }
        Action::ZappinEnd => {
            zappin_stop(r, true);
            53
        }
        Action::ZappinFull => {
            let ready = zappin_prepare_queue(r);
            zappin_stop(r, false);
            if ready {
                zappin_arm_handoff(r, false);
            }
            if ready {
                54
            } else {
                53
            }
        }
        Action::ZappinNext => 55,
        Action::ZappinPrev => 56,
        Action::ZappinLength(ms) => {
            r.zappin_preview_ms = if *ms == 15_000 { 15_000 } else { 4_000 };
            // A setting changed mid-pass takes effect on the next candidate. Keep the sample
            // already playing at its original bound, but update every not-yet-started plan.
            let preview_ms = u64::from(r.zappin_preview_ms);
            for candidate in &mut r.zappin_candidates {
                candidate.plan =
                    cinder_ui::zappin::plan(candidate.duration_ms, candidate.sabi_ms, preview_ms);
            }
            if let Some(session) = r.zappin_session.as_mut() {
                session.set_preview_ms(preview_ms);
            }
            57
        }
        Action::Next => 2,
        Action::Prev => 3,
        Action::NextAlbum => 4,
        Action::PrevAlbum => 5,
        Action::VolUp => 6,
        Action::VolDown => 7,
        Action::PlayIndex(object_id) => play_index(r, *object_id)?,
        // A CUE track: its file, then the seek the shell already makes for an audiobook
        // (`cinder_take_play_seek_ms`, taken straight after the sequence starts).
        Action::PlayIndexAt(object_id, ms) => {
            let code = play_index(r, *object_id)?;
            r.book_seek_ms = *ms as i64;
            code
        }
        Action::PlayListAt(n) => {
            // The list the user tapped in — the Songs tab as sorted and filtered, a folder, an
            // artist's tracks — handed over as ids because an `Action` is `Copy`. Resolved in ONE
            // query, walking the ids in order and counting the survivors ahead of the tapped row,
            // for the same reason `PlayContextAt` does: a file that has gone must not slide the
            // start onto the wrong song.
            let ids = r.app.take_play_list();
            let (seq, start) = tracks_in_order(r, &ids, *n);
            if seq.is_empty() {
                eprintln!("cinder-ffi: PlayListAt({n}): nothing in the list resolved — ignored");
                return None;
            }
            let start = start.min(seq.len() - 1);
            // Tapping a row is an instruction to play the list in its order. See `play_in_order`.
            play_in_order(r);
            set_pending(r, seq, start);
            8
        }
        Action::PlayContextAt(n) => {
            // Jump within the sequence that is ALREADY PLAYING, keeping its order.
            //
            // The row tapped in Up Next is an index into the context, and `PlayIndex` cannot carry
            // that: it resolves an object id to the track's album, so after "Shuffle all songs" a
            // tap four rows down replaced the shuffled library with that track's album. Same
            // pending-play channel as the queue and the playlist variants — the only difference is
            // where the sequence comes from.
            //
            // AND IT DOES NOT TOUCH `np.shuffle` EITHER WAY. The ordered-play paths call
            // `play_in_order` because tapping an album is an instruction about how to play it;
            // this one is not starting anything, it is moving within a sequence that already
            // exists. Turning shuffle off here would claim the user had asked to un-shuffle the
            // list they are looking at, and re-shuffling it would scramble that list out from
            // under the row they just tapped.
            let ids: Vec<i64> = r.app.context().iter().map(|s| s.object_id).collect();
            // ONE pass, resolving and locating the tapped row together. Resolution can DROP rows —
            // a file deleted since the context was built — and every drop before the tapped row
            // slides it up by one, so a start index carried over from the unresolved list starts
            // the wrong track. Counting the survivors as we go is the same walk, and it cannot
            // disagree with itself the way two separate passes can.
            //
            // THE RESOLUTION IS NOW ONE QUERY, the walk is unchanged. This loop used to issue a
            // full scan per id while holding the renderer mutex, over a list that IS the whole
            // library after "Shuffle all songs" — the exact configuration behind the 2026-08-18
            // freeze report described above `play_order_uris`, which was fixed there and left
            // standing here. `tracks_by_object_ids` resolves the lot in one scan; the loop below
            // still walks `ids` in order and still counts survivors as it goes, so the start-index
            // reasoning in the paragraph above is untouched.
            let (seq, start) = tracks_in_order(r, &ids, *n);
            if seq.is_empty() {
                eprintln!("cinder-ffi: PlayContextAt({n}): context did not resolve — ignored");
                return None;
            }
            if seq.len() != ids.len() {
                eprintln!(
                    "cinder-ffi: PlayContextAt({n}): {} of {} context tracks resolved",
                    seq.len(),
                    ids.len()
                );
            }
            // Clamped, for the case where every surviving track sits BEFORE the tapped row: `start`
            // counts survivors ahead of it, so it can land exactly one past the end.
            let start = start.min(seq.len() - 1);
            // The SAME list, from another row: keep what starting a new one would forget — the
            // order shuffle-off goes back to, and whether the list was built by hand.
            let kept = r.app.list_state();
            let glue = r.app.glue_pairs();
            set_pending(r, seq, start);
            r.app.restore_list_state(kept);
            r.app.set_glue_pairs(glue);
            8
        }
        Action::Seek(permille) => {
            // Only reachable from the HOST sim, which drives `nav::App` directly. On device the
            // rail is routed through cinder_scrub_hit/_to/_end, which owns the millisecond math
            // and the "ignore incoming positions mid-drag" rule; that path never produces this
            // action. Preview the position so the sim's bar still tracks the gesture.
            if r.cur_duration_ms > 0 {
                let target = r.cur_duration_ms * (*permille).min(1000) as i64 / 1000;
                r.play_pos_ms = target;
                let dur = r.cur_duration_ms;
                set_progress(&mut r.np, target, dur);
                r.dirty = true;
            }
            return None;
        }
        Action::UiScaleChanged => {
            // Pure UI: the text scale is a global already applied by measure+draw. Repaint and
            // persist. (A scrub-driven change is saved by cinder_scrub_end instead.)
            r.dirty = true;
            save_settings(r);
            return None;
        }
        Action::PlayPlaylist(playlist_id) => {
            // Same channel as PlayIndex — the members become the pending sequence, starting at
            // the top — so the shell keeps handling exactly one "play these URIs" action and
            // needs no new code or FFI symbol for playlists.
            match any_playlist_tracks(r, *playlist_id) {
                Some(seq) => {
                    // The PLAY band. The SHUFFLE band beside it is `Action::ShufflePlaylist` and
                    // turns shuffle on; this one is its mirror. See `play_in_order`.
                    play_in_order(r);
                    set_pending(r, seq, 0);
                    let glue = playlist_glue(r, *playlist_id);
                    r.app.set_glue_pairs(glue);
                    8
                }
                None => {
                    eprintln!(
                        "cinder-ffi: PlayPlaylist({playlist_id}): empty or unknown — ignored"
                    );
                    return None;
                }
            }
        }
        Action::PlayPlaylistAt(playlist_id, index) => {
            // The playlist IS the context. `PlayIndex` cannot express this: an object id only
            // knows its album, so a tap on a playlist member played that member's album and
            // stopped — one song, on a playlist of singles. Same pending-play channel as
            // `PlayPlaylist`, just starting at the tapped row instead of the top.
            match any_playlist_tracks(r, *playlist_id) {
                Some(seq) => {
                    let start = (*index as usize).min(seq.len().saturating_sub(1));
                    // Tapping a member plays the playlist from there, in playlist order.
                    play_in_order(r);
                    set_pending(r, seq, start);
                    let glue = playlist_glue(r, *playlist_id);
                    r.app.set_glue_pairs(glue);
                    8
                }
                None => {
                    eprintln!(
                        "cinder-ffi: PlayPlaylistAt({playlist_id}, {index}): empty or unknown — ignored"
                    );
                    return None;
                }
            }
        }
        Action::PlayBook(i) => {
            // The book IS the context, as a playlist is: its chapters in order, from the saved
            // chapter, and the shell seeks to the saved position once the sequence is playing.
            let Some(book) = r.app.library().books.get(*i).cloned() else {
                eprintln!("cinder-ffi: PlayBook({i}): no such book — ignored");
                return None;
            };
            match book_tracks(r.db.as_ref(), &book) {
                Some(seq) => {
                    let files: Vec<String> = seq.iter().map(|t| t.filename.clone()).collect();
                    let (start, pos) = books::start_point(&r.books, &book, &files);
                    r.book_seek_ms = pos;
                    r.book_hold =
                        (pos > 0).then(|| (files[start].clone(), pos, std::time::Instant::now()));
                    if loop_off(&mut r.np) {
                        r.album_lap_staged = false;
                        save_settings(r);
                    }
                    play_in_order(r);
                    set_pending(r, seq, start);
                    eprintln!(
                        "cinder-ffi: PlayBook({}): chapter {} of {} at {} ms",
                        book.title,
                        start + 1,
                        book.paths.len(),
                        pos
                    );
                    8
                }
                None => {
                    eprintln!(
                        "cinder-ffi: PlayBook({}): nothing playable in it",
                        book.title
                    );
                    return None;
                }
            }
        }
        Action::PlaySensMe {
            chan,
            from,
            shuffle,
        } => {
            // THE CHANNEL IS THE CONTEXT, exactly as a playlist is: an object id only knows its
            // album, so playing a member through `PlayIndex` would play that track's album and
            // drop the channel after one song.
            match sensme_tracks(r.db.as_ref(), r.app.library(), *chan) {
                Some(seq) => {
                    let start = (*from as usize).min(seq.len().saturating_sub(1));
                    if *shuffle {
                        // Asking for a shuffled play turns the transport's shuffle ON and records
                        // the order it replaced, so the toggle is not a one-way door — the rule
                        // every other shuffle entry point here follows.
                        let pre: Vec<i64> = seq.iter().map(|t| t.object_id).collect();
                        let mut seq = seq;
                        rng().shuffle(&mut seq);
                        r.np.shuffle = true;
                        set_pending(r, seq, 0);
                        r.app.note_pre_shuffle(pre);
                    } else {
                        // Asked for in CHANNEL order, so the same rule as an album applies.
                        play_in_order(r);
                        set_pending(r, seq, start);
                    }
                    8
                }
                None => {
                    eprintln!("cinder-ffi: PlaySensMe(chan {chan}): nothing playable in it");
                    return None;
                }
            }
        }
        Action::Shuffle(scope) => {
            // Same pending-play channel again: we pre-shuffle the URI list ourselves, so the
            // order is genuinely random regardless of what PlayerService's own shuffle does.
            //
            // HONOUR THE FILTER — BOTH AXES. The band's caption reads "Shuffle Rock", or
            // "Shuffle Rock · Hi-Res", and says how many tracks that is; `shuffle_tracks` resolves
            // straight out of the DB and knows nothing about the filter, so the button promised a
            // filtered shuffle and played the whole library. Genre was fixed for exactly that
            // reason and Hi-Res — added later as an independent second axis — was never wired in,
            // which on the reference library is the difference between 1 track and 3,463. The fix
            // is the library's OWN predicate: `Library::passes` is what every filtered list asks,
            // so the band and the list can no longer disagree about what the filter means.
            let keep = {
                let lib = r.app.library();
                let filtered = lib.filtered();
                let genre = lib.filter_genre;
                let hires = lib.filter_hires;
                move |t: &cinder_db::Track| {
                    !filtered
                        || cinder_ui::model::Library {
                            filter_genre: genre,
                            filter_hires: hires,
                            ..Default::default()
                        }
                        .passes(&cinder_ui::model::SongRow {
                            genre_id: t.genre_id.unwrap_or(0),
                            is_hires: t.is_hires,
                            ..Default::default()
                        })
                }
            };
            let books_on = !r.app.library().books.is_empty();
            let picked = if matches!(scope, cinder_ui::nav::ShuffleScope::Playlist) {
                shuffle_a_playlist(r, &keep)
            } else {
                shuffle_tracks(r.db.as_ref(), *scope, &keep, books_on)
            };
            match picked {
                Some((seq, pre)) => {
                    // ASKING FOR A SHUFFLED PLAY TURNS SHUFFLE ON. Reported 2026-08-18: pressing
                    // the shuffle band on Albums / All Songs started a shuffled sequence but left
                    // the transport's shuffle indicator OFF, so the control said one thing and the
                    // player said another — and the moment the sequence ran out, playback carried
                    // on in plain order without anything having changed on screen.
                    r.np.shuffle = true;
                    set_pending(r, seq, 0);
                    // AND RECORD THE ORDER IT REPLACED, so the toggle can be turned back off.
                    // Every other shuffle entry point does this (`ShufflePlaylist`,
                    // `ShuffleArtist`, `PlaySensMe{shuffle:true}`); the four Library bands did not, which
                    // left shuffle a one-way door on the path most likely to be taken — press
                    // "Shuffle all songs", then press the shuffle icon to turn it off, and the
                    // icon went dark while the sequence stayed permuted for the rest of the
                    // session. `note_pre_shuffle` refuses an order that does not describe the
                    // context it was just handed, so a scope that resolved to nothing is safe.
                    r.app.note_pre_shuffle(pre);
                    8
                }
                None => {
                    eprintln!(
                        "cinder-ffi: Shuffle({scope:?}): nothing to play under the active \
                               filter — ignored"
                    );
                    return None;
                }
            }
        }
        Action::ShufflePlaylist(playlist_id) => {
            // One NAMED playlist, shuffled — the band on the playlist page. Distinct from
            // `ShuffleScope::Playlist`, which picks a random playlist and shuffles that.
            match any_playlist_tracks(r, *playlist_id) {
                Some(mut seq) => {
                    // Keep the playlist's real running order so shuffle-off can restore it. The
                    // toggle promises "play the rest of this in order from here", and it has to
                    // mean that however the shuffle started — via the toggle, or via this band.
                    let pre: Vec<i64> = seq.iter().map(|t| t.object_id).collect();
                    // Dealt the way Settings ▸ Shuffle says (songs, albums or artists), as the
                    // transport's shuffle and a saved view's band are. This band shuffled songs
                    // whatever the setting said (#53, plaquette, 2026-11-05).
                    let by = cinder_ui::shuffle::ShuffleBy::from_token(r.app.shuffle_by());
                    // Glued runs stay whole (plan 1c): the pairs, as a mask over the list in
                    // playlist order, before the deal moves anything.
                    let glue_pairs = playlist_glue(r, *playlist_id);
                    r.app.set_glue_pairs(glue_pairs.clone());
                    let glue = r.app.glue_mask(&pre);
                    seq = deal_tracks_glued(seq, &glue, by, &mut rng());
                    // ASKING FOR A SHUFFLED PLAY TURNS SHUFFLE ON. Reported 2026-08-18: pressing
                    // the shuffle band on Albums / All Songs started a shuffled sequence but left
                    // the transport's shuffle indicator OFF, so the control said one thing and the
                    // player said another — and the moment the sequence ran out, playback carried
                    // on in plain order without anything having changed on screen.
                    r.np.shuffle = true;
                    set_pending(r, seq, 0);
                    r.app.set_glue_pairs(glue_pairs);
                    r.app.note_pre_shuffle(pre);
                    8
                }
                None => {
                    eprintln!("cinder-ffi: ShufflePlaylist({playlist_id}): nothing playable in it");
                    return None;
                }
            }
        }
        // ── playlists the user made on the device ───────────────────────────────────────
        // All five are INTERNAL: they change files and the UI's rows, and there is nothing for
        // the C++ shell to do, so they return None rather than an action code.
        Action::PlaylistCreate | Action::PlaylistCreateWith(_) => {
            let name = r.app.text_input().to_string();
            match r.plists.create(&name) {
                Ok(id) => {
                    if let Action::PlaylistCreateWith(object_id) = a {
                        add_track_to_playlist(r, id, *object_id);
                    }
                    refresh_playlists(r);
                    // Land inside the new playlist: naming one and being dropped back at the list
                    // to find it again is a step nobody wants.
                    r.app.open_playlist_by_id(id);
                    eprintln!("cinder-ffi: playlist created: {name:?}");
                }
                Err(e) => eprintln!("cinder-ffi: playlist create {name:?}: {e}"),
            }
            return None;
        }
        Action::PlaylistCreateFromQueue => {
            let name = r.app.text_input().to_string();
            let tracks: Vec<(String, String)> = match r.db.as_ref() {
                Some(db) => r
                    .app
                    .queue_to_save()
                    .into_iter()
                    .filter_map(|id| db.track_by_object_id(id).ok().flatten())
                    .map(|t| (t.filename.clone(), format!("{} - {}", t.artist, t.title)))
                    .collect(),
                None => Vec::new(),
            };
            match r.plists.create(&name) {
                Ok(id) => {
                    let n = match r.plists.add_many(id, &tracks) {
                        Ok(n) => n,
                        Err(e) => {
                            eprintln!("cinder-ffi: save Up Next: {e}");
                            0
                        }
                    };
                    refresh_playlists(r);
                    // Stay on Up Next: the list you saved is the one on screen, and the toast says
                    // where it went.
                    if n == 1 {
                        r.app.notify_format("Saved to Playlists · 1 song", vec![]);
                    } else {
                        r.app.notify_format(
                            "Saved to Playlists · {n} songs",
                            vec![("n", n.to_string())],
                        );
                    }
                    eprintln!(
                        "cinder-ffi: Up Next saved as {name:?}: {n} of {} tracks",
                        tracks.len()
                    );
                }
                Err(e) => eprintln!("cinder-ffi: save Up Next {name:?}: {e}"),
            }
            return None;
        }
        Action::PlaylistRename(id) => {
            let name = r.app.text_input().to_string();
            if let Err(e) = r.plists.rename(*id, &name) {
                eprintln!("cinder-ffi: playlist rename: {e}");
            }
            refresh_playlists(r);
            return None;
        }
        Action::DeleteMusic => {
            let ids = r.app.take_delete();
            let index = uri_index(r);
            let paths: Vec<String> = ids.iter().filter_map(|id| index.get(id).cloned()).collect();
            let (ok, failed) = cinder_ui::delete::delete(&paths, &cinder_ui::delete::ROOTS);
            eprintln!("cinder-ffi: delete music — {ok} deleted, {failed} kept");
            if ok > 0 {
                // The library lists them until it rescans; the upload path does that once writes
                // have stopped for a moment, so several deletes in a row cost one scan.
                remote::note_uploaded(ok);
            }
            let said = cinder_ui::delete::failed_words(ok, failed).unwrap_or_else(|| {
                cinder_ui::i18n::text("Deleted. The library updates in a moment.").to_string()
            });
            r.app.notify_raw(&said);
            r.dirty = true;
            return None;
        }
        Action::PlaylistDelete(id) => {
            if let Err(e) = r.plists.delete(*id) {
                eprintln!("cinder-ffi: playlist delete: {e}");
            }
            refresh_playlists(r);
            return None;
        }
        Action::PlaylistAddPicked(playlist_id) => {
            let tracks = picked_tracks(r);
            match r.plists.add_many(*playlist_id, &tracks) {
                Ok(n) => eprintln!("cinder-ffi: folder added to a playlist — {n} songs"),
                Err(e) => eprintln!("cinder-ffi: folder to playlist: {e}"),
            }
            refresh_playlists(r);
            return None;
        }
        Action::PlaylistCreateWithPicked => {
            let name = r.app.text_input().to_string();
            let tracks = picked_tracks(r);
            match r.plists.create(&name) {
                Ok(id) => {
                    if let Err(e) = r.plists.add_many(id, &tracks) {
                        eprintln!("cinder-ffi: folder to new playlist: {e}");
                    }
                    refresh_playlists(r);
                    r.app.open_playlist_by_id(id);
                    eprintln!("cinder-ffi: playlist created from a folder: {name:?}");
                }
                Err(e) => eprintln!("cinder-ffi: playlist create {name:?}: {e}"),
            }
            return None;
        }
        Action::PlaylistAddTrack(playlist_id, object_id) => {
            add_track_to_playlist(r, *playlist_id, *object_id);
            refresh_playlists(r);
            return None;
        }
        Action::PlaylistSaveEdit(playlist_id) => {
            // The editor's DONE. The order is in ids of what the page showed; the store works in
            // file entries, some of which the page never showed (their files are not in the
            // library right now) — `Store::reorder` keeps those where they were.
            let (id, order, glued) = r
                .app
                .take_playlist_edit()
                .filter(|(id, _, _)| id == playlist_id)?;
            let resolved = playlist_entry_ids(r, id);
            match r.plists.reorder(id, &resolved, &order, &glued) {
                Ok(true) => eprintln!(
                    "cinder-ffi: playlist edit saved — {} members kept",
                    order.len()
                ),
                Ok(false) => {}
                Err(e) => eprintln!("cinder-ffi: playlist edit: {e}"),
            }
            // Refresh either way: the page is then what the file says, whatever happened.
            refresh_playlists(r);
            return None;
        }
        Action::RateTrack(object_id, stars) => {
            // The UI has already changed its copy. This is the write — keyed by PATH, because the
            // object id will not survive the next rescan.
            let path =
                r.db.as_ref()
                    .and_then(|db| db.track_by_object_id(*object_id).ok().flatten())
                    .map(|t| t.filename);
            match path {
                Some(path) => {
                    r.stats.rate(&path, *stars);
                    r.stats_changed = std::time::Instant::now();
                }
                None => eprintln!("cinder-ffi: rate: object {object_id} is not in the library"),
            }
            return None;
        }
        Action::ShuffleList => {
            // `PlayListAt`'s shuffled twin: the ids on screen (a smart playlist), dealt at random,
            // with the order they had kept so the shuffle toggle can put it back.
            let ids = r.app.take_play_list();
            let (seq, _) = tracks_in_order(r, &ids, 0);
            if seq.is_empty() {
                eprintln!("cinder-ffi: ShuffleList: nothing in the list resolved — ignored");
                return None;
            }
            let pre: Vec<i64> = seq.iter().map(|t| t.object_id).collect();
            let seq = deal_tracks(seq, r.app.list_shuffle_by(), &mut rng());
            r.np.shuffle = true;
            set_pending(r, seq, 0);
            r.app.note_pre_shuffle(pre);
            8
        }
        Action::PlaylistSetCover(playlist_id, object_id) => {
            // Object id 0 is "back to automatic". Otherwise the track's PATH is what gets stored,
            // for the same reason a member is: object ids are re-issued whenever Sony's database
            // is rebuilt, and a cover that forgot which track it came from on a rescan would be a
            // cover that quietly reverted.
            let path = (*object_id != 0)
                .then(|| {
                    r.db.as_ref()
                        .and_then(|db| db.track_by_object_id(*object_id).ok().flatten())
                })
                .flatten()
                .map(|t| t.filename);
            if *object_id != 0 && path.is_none() {
                eprintln!("cinder-ffi: playlist cover: object {object_id} is not in the library");
                return None;
            }
            match r.plists.set_cover(*playlist_id, path.as_deref()) {
                Ok(true) => refresh_playlists(r),
                Ok(false) => {}
                Err(e) => eprintln!("cinder-ffi: playlist cover: {e}"),
            }
            return None;
        }
        Action::PlaylistSetPicture(playlist_id, idx) => {
            let path = r
                .app
                .library()
                .cover_pictures
                .get(*idx as usize)
                .map(|p| p.path.clone())?;
            match r.plists.set_cover(*playlist_id, Some(&path)) {
                Ok(true) => refresh_playlists(r),
                Ok(false) => {}
                Err(e) => eprintln!("cinder-ffi: playlist picture: {e}"),
            }
            return None;
        }
        Action::ShuffleArtist(idx) => {
            // One named artist, their tracks shuffled — the Artists-row button and the band on the
            // artist page. Same pending-play channel as every other "play these URIs" action.
            //
            // Grouped by ALBUM ARTIST (falling back to the track artist), which is what the
            // Artists tab itself is built from. `ShuffleScope::ByArtist` groups by TRACK artist
            // instead, so on a compilation it would shuffle a different set of tracks than the row
            // you pressed claims to contain.
            let name = match r.app.artist_name_at(*idx) {
                Some(n) => n.to_string(),
                None => {
                    eprintln!("cinder-ffi: ShuffleArtist({idx}): no such artist — ignored");
                    return None;
                }
            };
            let books_on = !r.app.library().books.is_empty();
            match artist_tracks(r.db.as_ref(), &name, books_on) {
                Some(mut seq) => {
                    // Same as the playlist band: remember the catalogue order before permuting it.
                    let pre: Vec<i64> = seq.iter().map(|t| t.object_id).collect();
                    rng().shuffle(&mut seq);
                    // ASKING FOR A SHUFFLED PLAY TURNS SHUFFLE ON. Reported 2026-08-18: pressing
                    // the shuffle band on Albums / All Songs started a shuffled sequence but left
                    // the transport's shuffle indicator OFF, so the control said one thing and the
                    // player said another — and the moment the sequence ran out, playback carried
                    // on in plain order without anything having changed on screen.
                    r.np.shuffle = true;
                    set_pending(r, seq, 0);
                    r.app.note_pre_shuffle(pre);
                    8
                }
                None => {
                    eprintln!("cinder-ffi: ShuffleArtist({name}): nothing to play — ignored");
                    return None;
                }
            }
        }
        // FM. The frequency/direction the shell needs is fetched with cinder_fm_* rather than
        // packed into the return code, which is a single int.
        Action::FmPower(on) => {
            r.fm_power = *on;
            40
        }
        Action::FmTune(khz) => {
            r.app.fm_report_khz(*khz);
            41
        }
        Action::FmSeek(dir) => {
            r.fm_seek_dir = *dir;
            42
        }
        Action::FmScan => 43,
        Action::FmBtOut(on) => {
            r.fm_bt = *on;
            44
        }
        Action::FmRecord(on) => {
            r.fm_rec = *on;
            59
        }
        Action::ThemeChanged(_) => 16, // shell also drives the backlight (night = minimal light)
        Action::Sleep => 10,
        Action::EnterUsbMsc => {
            // The volume is about to go to the PC: write what is pending while it is still ours.
            flush_stats(r, true);
            flush_books(r, true);
            11
        }
        Action::ExitUsbMsc => 19,
        Action::EqChanged(_) => 12,
        Action::BtToggle(_) => 26, // shell drives SetRfOnOff + reconnects the last device
        Action::BtDisconnect => 27, // shell calls RequestDisconnection; radio stays on
        // The row index travels in `pending_bt_device`, not in the action code — same one-value
        // side-channel the play-by-index path uses. The shell reads it with
        // cinder_pending_bt_device() and looks up the BD address in its own copy of the list.
        Action::BtConnectDevice(i) => {
            r.pending_bt_device = Some(*i);
            28
        }
        Action::BtForgetDevice(i) => {
            r.pending_bt_device = Some(*i);
            29
        }
        Action::BtPairedRefresh => 30, // shell re-reads GetPairedDeviceInfo + pushes the list back
        Action::BtScanToggle(_) => {
            // The shell reads cinder_get_bt_scanning() and calls SetSearchMode. It may also push the
            // state back (the radio's search window expires on its own), which is why the UI does not
            // treat its own tap as the last word.
            31
        }
        Action::BtPairDevice(i) => {
            r.pending_bt_device = Some(*i);
            32
        }
        Action::BtPromptConfirm => 33,
        Action::BtPromptCancel => 34,
        Action::SleepTimer(m) => {
            // internal: arm/cancel the countdown (no Sony service to start it)
            r.sleep_remaining_ms = *m as i64 * 60_000;
            r.sleep_fire = false;
            return None;
        }
        Action::BatteryCareChanged(_) => 13,
        Action::SoundChanged => 14,
        Action::BalanceChanged => 38,
        Action::MonoChanged => 46,
        Action::AmbientChanged => 51,
        Action::DacEqChanged => 48,
        Action::VolCurveChanged => 60,
        Action::Stop => 61,
        Action::NextHpEq => {
            let names = mono_flags::hpeq_names(r.hpeq_dir.as_deref());
            let Some(next) = cinder_ui::hp_eq::next(&names, &r.hpeq_pref).cloned() else {
                let _ = hpeq_play(r, "");
                r.hpeq_pref.clear();
                if names.is_empty() {
                    r.app.notify("Copy AutoEQ profiles to cinder_eq");
                } else {
                    r.app.notify("Headphone EQ off");
                }
                save_settings(r);
                return None;
            };
            r.hpeq_pref = next.clone();
            let label = cinder_ui::hp_eq::label(&next).to_string();
            match hpeq_play(r, &next) {
                Ok(()) => {
                    let i = names.iter().position(|n| *n == next).unwrap_or(0) + 1;
                    r.app.notify_raw(&format!("{label} ({i}/{})", names.len()));
                }
                Err(e) => r.app.notify_raw(&format!("{label}: {e}")),
            }
            save_settings(r);
            return None;
        }
        Action::NextSkin => {
            // The one after the skin on screen, so the first tap moves even with no choice saved.
            let (names, cur) = skin_names_now(r);
            let next = wsz::next_name(&names, &cur).cloned();
            pick_skin(r, &names, next);
            return None;
        }
        // Display ▸ Style ▸ the Winamp or Cassette chip again: the list to pick from.
        Action::ListSkins => {
            let (names, cur) = skin_names_now(r);
            r.app.set_skin_list(names, &cur);
            r.dirty = true;
            return None;
        }
        Action::PickSkin(i) => {
            let (names, _) = skin_names_now(r);
            let want = r.app.skin_name(*i).map(str::to_string);
            pick_skin(r, &names, want);
            return None;
        }
        Action::RxChanged => 49,
        Action::RxCodecChanged => 58,
        Action::BootToSonyReceiver => 50, // shell stores stock's resume function, then boots to stock
        Action::BtDebugLog => 47,
        Action::ClockSet => 39,
        Action::WifiPower(true) => 62,
        Action::WifiPower(false) => 63,
        Action::WifiScan => 64,
        Action::WifiJoin => 65,
        Action::WifiTimeSync => 66,
        Action::WifiForget => 67,
        Action::WifiListenBrainz => 68,
        Action::WifiUpdateCheck => 69,
        Action::RadioOpen => 70,
        Action::RadioPlay => 71,
        Action::RadioStop => 72,
        Action::WifiAirPlay => 73,
        Action::WifiUpdateInstall => 74,
        Action::WifiWps => 75,
        // Handled by `carry_action` before this point.
        Action::SpeakersScan | Action::SpeakerPlay(_) | Action::SpeakerStop => return None,
        Action::UndoPickup => return None,
        Action::MediaSearch | Action::MediaOpen { .. } | Action::MediaFind { .. } => return None,
        Action::RadioFind | Action::RadioAdd(_) => return None,
        // The phone remote is cinder-ffi's own. On: the frame loop starts it whenever Wi-Fi is
        // connected (`remote_tick`). Off: stop it now.
        Action::Remote(on) => {
            remote::retry();
            if !*on {
                remote::stop();
                r.app.set_remote(false, "", 0);
            }
            return None;
        }
        Action::RemoteForget => {
            remote::forget_phones();
            r.app.set_remote_phones(0);
            return None;
        }
        Action::SoundBypass(_) => 15,
        Action::ShuffleToggle => {
            r.np.shuffle = !r.np.shuffle;
            // The transport control must affect the sequence already playing, not merely the next
            // album the user starts. App::queue_shuffle keeps the playing track playing and deals
            // EVERY other track in the list behind it — including the ones before it, so an album
            // started part-way through still plays all of its tracks.
            // OFF has to do something too. It used to do nothing at all, which made shuffle a
            // one-way door: the context stayed permuted for the rest of the session and the only
            // route back to album order was to re-tap the album. App::unshuffle_context puts the
            // recorded order back and keeps the audible track playing.
            let changed = if r.np.shuffle {
                !r.app.queue_shuffle().is_empty()
            } else {
                !r.app.unshuffle_context().is_empty()
            };
            if changed {
                arm_first_play(r);
            }
            if changed && r.last_track.is_some() {
                // DO NOT REPLACE THE SEQUENCE MID-TRACK WHILE AUDIO IS RUNNING.
                //
                // This used to flush immediately, and PlayerService has no reorder operation — the
                // only way to change a sequence is to replace the whole thing, which costs the
                // measured 360-450 ms pause/seek/play cycle `Action::QueueChanged` below already
                // refuses to pay at gesture time. Doing it under a playing track is audible:
                // reported as playback stuttering when shuffle is pressed during playback.
                //
                // Deferring costs nothing the user can hear the other way, because `queue_shuffle`
                // and `unshuffle_context` both leave the CURRENT song playing — they only change
                // what comes after it. So the audible track is identical whether the sequence is
                // rebuilt now or at the boundary; the only difference is the gap.
                //
                // NOT PLAYING = NOTHING TO INTERRUPT, AND NOTHING TO START EITHER.
                //
                // This used to take an "immediate path" here: build the sequence, set
                // `queue_flush`, and return 36 — which the shell answers with
                // `play_pending_sequence`, and that ends in `ChangePlayState(Play)` plus
                // `set_transport(true)`. So pressing SHUFFLE on a paused player STARTED THE MUSIC.
                // It is not a transport control, and on a device you carry in a pocket a control
                // that begins playing when you did not ask it to is the worst kind of surprise.
                //
                // Deferring costs nothing here either: `queue_shuffle` and `unshuffle_context`
                // leave the current track alone by construction, so the reordered tail only has to
                // be in place before PlayerService reaches it — and the next ▶ hands over a fresh
                // sequence anyway (the resume path, or the boundary flush below).
                mark_queue_pending(r);
                if cancelled_zappin {
                    zappin_prepare_mutated_queue(r, cancelled_candidate);
                    return Some(36);
                }
                return None;
            }
            return None;
        }
        Action::RepeatCycle => {
            // Two states, both of which do something. It used to cycle off → all → one and tell
            // PlayerService nothing at all; "all" has no known primitive, so a third position would
            // still be decorative. The shell reads cinder_get_repeat_one() and applies it.
            // off -> ALL -> ONE -> off, the order every other player uses.
            //
            // There used to be no repeat-all because no primitive for it had been found. One has:
            // measured 2026-08-26 (DEVICE_TESTS.md 3f), the queue boundary is unmistakable — the
            // position pins at the duration and `playing` goes 1 -> 0 with the URI unchanged. That
            // is a signal the shell can watch for and re-issue the queue on, which is all
            // repeat-all needs. 1 = repeat-one (OneTrackMode), 2 = repeat-all (shell-driven).
            //
            // 3 = repeat ALBUM, between all and one: off → all → album → one → off. Not a Sony
            // mode either — the tick stages `[current] + the album's run` shortly before the run's
            // last song ends (see REPEAT ALBUM there). Leaving it re-derives the sequence, because
            // a lap may be what PlayerService is holding: the rest of the list is not in it.
            let was = r.np.repeat;
            r.np.repeat = next_repeat(was);
            if was == REPEAT_ALBUM {
                r.queue_pending = true;
            }
            r.album_lap_staged = false;
            23
        }
        Action::BtEnhancedChanged => 35, // shell reads cinder_get_bt_enhanced + SetControlAbsoluteVolume
        Action::BtCodecChanged => 17, // shell reads cinder_get_bt_codec/quality + applies via BtTransmitter
        Action::UsbDacToggle(_) => 18, // shell reads cinder_get_usb_dac() + starts/stops the LDAC bridge
        Action::BrightnessChanged(_) => 20, // shell reads cinder_get_brightness() + writes the backlight
        Action::ScreenOffTimer(_) => 21,    // shell reads cinder_get_screen_off_s() + counts idle
        Action::BootToStock => 22,          // shell arms the one-shot flag + restarts into stock
        Action::RescanLibrary => {
            // Give the label a deadline as well as its normal exit. `set_library` clears the
            // "Rescanning…" state when a reloaded library arrives, but a scan that finds nothing
            // changed writes nothing, so db_signature never fires and no library ever comes back —
            // the row would sit on "Rescanning…" for the rest of the session in exactly the case
            // where the honest answer is "already up to date". 60 s is well past the ~25 s a full
            // 3,400-track scan took on device.
            r.rescan_left_ms = 60_000;
            45
        }
        Action::QueueChanged => {
            // PlayerService has no insert operation. Replacing its sequence at gesture time costs
            // a measured 360–450 ms pause/seek/play cycle, which made adding a song visibly lag.
            // Hold the edit until the last couple of seconds of the current song instead: the new
            // sequence is then in place before PlayerService selects the next track.
            mark_queue_pending(r);
            arm_first_play(r);
            if cancelled_zappin {
                zappin_prepare_mutated_queue(r, cancelled_candidate);
                return Some(36);
            }
            return None;
        }
        Action::Restart => 24, // PowerMgrServiceClient::Reboot — back into Cinder
        Action::PowerOff => 25, // PowerMgrServiceClient::SetStatus(PowerOff)
        Action::ToggleLiked => {
            // Handled entirely in-process: the set and its file live here, so there is nothing for
            // the shell to carry out. A live source is not a library song: nothing to like.
            if r.live.is_none() {
                liked_toggle_current(r);
            }
            return None;
        }
        Action::SettingsReset => {
            // The UI has already put every preference back to its default. What is left is the
            // half that lives OUT here: the hardware volume the shell restores at boot, and the
            // settings file itself, which must be rewritten immediately rather than at the next
            // change — otherwise a power-off straight after a reset would come back to the old
            // file. The shell then re-applies the chain (EQ / sound / balance / backlight) from
            // the fresh state.
            r.np.shuffle = false;
            r.np.repeat = 0;
            save_settings(r);
            37
        }
    })
}
