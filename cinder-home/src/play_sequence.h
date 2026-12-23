// play_sequence.h: handing Up Next to PlayerService. Part of main.cpp (included once, where its
// statics are in scope).
#pragma once

// Drain Cinder's pending URI sequence into PlayerService. Queue edits use the same proven
// NodeTrackSequence path as a normal play action, but restore the current position afterwards so
// replacing the sequence does not turn a "play next" gesture into a restart.
// True when the sequence was handed over and is playing (or, for a queue edit, was applied in
// place); false when nothing was started — which is when an offset into it must not be applied.
// StartNew       = main's restore_position=false: start at `start` from 0:00.
// RestoreIfSame  = main's restore_position=true, unchanged: edit in place when PlayerService is
//                  on the same song, keep its offset only then, and a refused seek is logged
//                  and ignored. Queue flushes use this.
// Resume         = RestoreIfSame, except that a service on no song (or another one) still gets the
//                  saved offset: the first ▶ after a boot, FM or USB, where the offset is the
//                  saved song's own. As RestoreIfSame it always started at 0:00.
// LoadPaused     = StartNew, left paused on `start`: a skip while paused (◁ from history).
// RestoreAfterPreview = a track preview handing the pre-preview queue back: the bookmark is
//                  applied even to a different URI, and a refused seek pauses and fails, so the
//                  sample offset can never become the restored song's position.
enum class PendingSequenceMode {
    StartNew,
    LoadPaused,
    RestoreAfterPreview,
    RestoreIfSame,
    Resume,
};

// Set when play_pending_sequence kept the service's own (paused) song and only edited the list.
static bool g_pending_edited_in_place = false;
static bool play_pending_sequence(const char* label, PendingSequenceMode mode) {
    g_pending_edited_in_place = false;
    bool restore_position = mode == PendingSequenceMode::RestoreAfterPreview
        || mode == PendingSequenceMode::RestoreIfSame || mode == PendingSequenceMode::Resume;
    int n = cinder_pending_play_count();
    if (n <= 0) return false;
    ambient_yield_for_music();   // the output is about to be PlayerService's (see set_transport)
    if (n > 512) n = 512;
    static char bufs[512][512];
    static const char* ptrs[512];
    int start = cinder_pending_play_start();
    int kept = 0;
    // A FLAC wider than 24 bits never reaches PlayerService. Its FLAC demuxer accepts one and the
    // libFLAC 1.3.2 behind it cannot decode a single frame, so the track "plays" silence while
    // PlayerService stalls, and the next call into it times out: AUDIO STOPPED — RESTART for the
    // whole boot. Reported 2026-09-29 with the one 32-bit file on the reference player;
    // analysis/RE_32bit_flac.md. Left out exactly like a truncated URI, so `start` stays aligned.
    int wide = 0;
    bool tapped_wide = false;
    for (int i = 0; i < n; ++i) {
        int len = cinder_pending_play_uri(i, bufs[kept], sizeof bufs[kept]);
        if (len > 0 && len < (int)sizeof bufs[kept] && cinder_uri_undecodable(bufs[kept])) {
            if (wide++ < 3)
                std::fprintf(stderr, "[cinder] %s: URI %d is a FLAC wider than 24 bits — skipped "
                                     "(PlayerService cannot decode it): %s\n", label, i, bufs[kept]);
            if (i == start) tapped_wide = true;
            if (i < start) --start;
        } else if (len > 0 && len < (int)sizeof bufs[kept]) {
            ptrs[kept] = bufs[kept];
            ++kept;
        } else {
            if (len >= (int)sizeof bufs[kept])
                std::fprintf(stderr, "[cinder] %s: URI %d truncated (%d B) — skipped\n", label, i, len);
            if (i < start) --start;
        }
    }
    if (wide > 0) {
        char m[160];
        std::snprintf(m, sizeof m, "%s: %d FLAC(s) wider than 24 bits left out of the sequence "
                                   "(the player's decoder stops at 24)", label, wide);
        clog_(m);
    }
    // Only when the song the user CHOSE is the one held back: a shuffle that quietly passes over
    // one file should not raise a toast every time it is dealt.
    if (tapped_wide)
        cinder_toast(kept ? "Skipped a 32-bit FLAC: this player can't decode above 24-bit"
                          : "Can't play a 32-bit FLAC: this player's decoder stops at 24-bit");
    if (kept == 0) return false;
    if (start < 0 || start >= kept) start = 0;
    // While a preview holds persistence, cinder_play_position_ms() is the pre-preview bookmark.
    int resume_ms = restore_position ? cinder_play_position_ms() : 0;
    bool edited_in_place = false;
    // A queue edit around the PLAYING track goes in place: Sony's service asks our sequence for the
    // next track when it needs one, so nothing has to be reopened and the music does not break.
    // Anything else (a different track at `start`, or the edit refused) takes the full hand-over.
    if (restore_position) {
        char cur[512];
        int cn = cinder_audio_current_uri(cur, sizeof cur);
        bool same = cn > 0 && cn < (int)sizeof cur && std::strcmp(cur, ptrs[start]) == 0;
        if (same && cinder_audio_edit_sequence(ptrs, kept, start) == 0) {
            edited_in_place = true;
        }
        // Refused mid-song: never reopen the player under a song that is playing. cinder-ffi
        // holds the edit for the end of the song and sends it round again then.
        if (same && !edited_in_place && cinder_queue_edit_refused()) {
            std::fprintf(stderr, "[cinder] %s: in-place edit refused — held to the end of the song\n", label);
            return false;
        }
        // A seamless edit's offset belongs to the song that was playing; another leading URI
        // starts from zero. A preview restore instead carries the saved song's own checkpoint,
        // which must be applied even when reopening a different URI.
        if (!same && mode == PendingSequenceMode::RestoreIfSame) restore_position = false;
    }
    if (!edited_in_place) {
        int rc = mode == PendingSequenceMode::LoadPaused ? cinder_audio_load_tracks(ptrs, kept, start)
                                                         : cinder_audio_play_tracks(ptrs, kept, start);
        if (rc != 0) {
            std::fprintf(stderr, "[cinder] %s: play_tracks(%d tracks, start %d) failed rc=%d\n",
                         label, kept, start, rc);
            return false;
        }
        std::strncpy(g_last_play_started_uri, ptrs[start], sizeof g_last_play_started_uri - 1);
        g_last_play_started_uri[sizeof g_last_play_started_uri - 1] = 0;
        // Its gain before its first samples, and not over the end of the last song.
        const std::string uri = ptrs[start];
        worker::after_start([uri] { cinder_replaygain_started(uri.c_str()); });
    } else {
        if (mode != PendingSequenceMode::RestoreAfterPreview) {
            // PlayerService keeps decoding the same track and consults the edited sequence at the
            // next boundary. Preserve the current position and pause intent; do not seek or Play.
            // (The ▶ that took a pending resume plays it itself: see g_pending_edited_in_place.)
            g_pending_edited_in_place = true;
            g_np_poll_now = true;
            return true;
        }
        std::strncpy(g_last_play_started_uri, ptrs[start], sizeof g_last_play_started_uri - 1);
        g_last_play_started_uri[sizeof g_last_play_started_uri - 1] = 0;
    }
    if (restore_position && (resume_ms > 0 || mode == PendingSequenceMode::RestoreAfterPreview)) {
        // A preview restore acts on the answer (it never runs handed over). The others go after
        // their start, which may not be known to have worked yet.
        int seek_rc = 0;
        if (mode == PendingSequenceMode::RestoreAfterPreview) seek_rc = cinder_audio_seek_ms(resume_ms);
        else worker::after_start([label, resume_ms] {
            const int rc = cinder_audio_seek_ms(resume_ms);
            if (rc != 0) std::fprintf(stderr, "[cinder] %s: restoring saved position %d ms failed rc=%d\n", label, resume_ms, rc);
        });
        // Outside a preview restore this is main's unconditional pair: the bar follows the
        // requested offset whatever the controller answered.
        if (seek_rc == 0 || mode != PendingSequenceMode::RestoreAfterPreview)
            cinder_notify_seek_ms(resume_ms);
        if (seek_rc != 0) {
            std::fprintf(stderr, "[cinder] %s: restoring saved position %d ms failed rc=%d\n", label, resume_ms, seek_rc);
            if (mode == PendingSequenceMode::RestoreAfterPreview) {
                cinder_audio_pause();
                set_transport(false);
                return false;
            }
        }
    }
    if (edited_in_place && mode == PendingSequenceMode::RestoreAfterPreview) {
        if (cinder_audio_play() != 0) {
            cinder_audio_pause();
            set_transport(false);
            return false;
        }
    }
    set_transport(mode != PendingSequenceMode::LoadPaused);
    g_np_poll_now = true;
    g_house_due = true;
    return true;
}

// The first ▶ with a list waiting: after a boot, after FM or USB storage closed the player, or after
// a speaker stopped by itself. PlayerService does not hold that list, so a plain Play() would start
// whatever it has. Handed over on this press, where a ~400 ms SetTrackSequence is expected and the
// user has asked for sound. The place is in cinder_play_position_ms(). False when none waits.
static bool resume_pending_sequence() {
    if (!cinder_resume_take_pending()) return false;
    play_pending_sequence("resume", PendingSequenceMode::Resume);
    // The service was paused on this same song: the list was edited in place and nothing told it to
    // play, so ▶ was silent (seen 2026-11-19 after a live restore)…
    if (g_pending_edited_in_place) {
        // …at its own place, which is not the one asked for when a speaker has played the song on.
        const int want = cinder_play_position_ms();
        int cur = -1;
        if (cinder_audio_position(&cur, nullptr) && std::abs(cur - want) > 2500) {
            cinder_audio_seek_ms(want);
            cinder_notify_seek_ms(want);
        }
        cinder_audio_play();
    }
    return true;
}
