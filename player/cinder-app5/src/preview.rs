//! Preview (opt-in): a finite pass of short clips through Up Next, one song after another, over a
//! second source. Holding a clip keeps it, as the queue; stopping goes back to the queue you had.
//!
//! The shell runs it (`cinder-home/src/main.cpp`, "ZAPPIN") and talks to this through the 18
//! `cinder_zappin_*` calls in `preview/ffi.rs`; v0.4's `cinder-ffi/src/zappin.rs` is the same
//! contract. The timing is `cinder_ui::zappin`. What differs from v0.4 is where the old queue
//! lives: nothing here edits Up Next while clips play. The shell's reports are kept out of it
//! (see [`holding`]), so Up Next, its place in the song and the resume files stay exactly what they
//! were, and "back" is a plain re-issue of the queue. A clip is never a play: while held, the
//! listen clock, the scrobbler and the preset follower are idle too (`backend.rs`).

mod ffi;

use cinder_ui::zappin::{plan, PreviewPlan, Session, StartSource};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// The install option (`/data/cinder/preview_on`, via `cinder_set_preview_enabled`).
static ON: AtomicBool = AtomicBool::new(false);
/// Preview owns playback reporting. Mirrored out of [`State`] so the backend thread and the
/// shell's report calls can read it without taking the engine's lock.
static HOLD: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<Engine> = Mutex::new(Engine::new());

/// What the navigator returns (`cinder_action_t`).
pub const ACT_START: i32 = 52;
pub const ACT_END: i32 = 53;
pub const ACT_FULL: i32 = 54;

/// Is Preview installed? Places shows its row only then.
pub fn on() -> bool {
    ON.load(Ordering::SeqCst)
}

pub(crate) fn set_on(on: bool) {
    ON.store(on, Ordering::SeqCst);
}

/// A clip, or the wait for a handoff, has the player: reports from it are not the listener's
/// music, so they must not move Up Next, resume saves, the listen clock or the scrobbler.
pub fn holding() -> bool {
    HOLD.load(Ordering::SeqCst)
}

pub(crate) fn with<T>(f: impl FnOnce(&mut Engine) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let out = f(&mut g);
    HOLD.store(g.hold, Ordering::SeqCst);
    out
}

/// One song of the pass.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: i64,
    /// Which time this song comes up in Up Next (0 = the first): it may be listed twice.
    pub occurrence: usize,
    pub uri: String,
    pub plan: PreviewPlan,
    pub duration_ms: Option<u64>,
}

/// What a released hold leaves: the kept song's play starts from zero, or the old song carries on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    Fresh,
    Origin,
}

/// Which URIs may confirm the handoff that was armed.
#[derive(Default)]
struct Handoff {
    uris: Vec<String>,
    /// Back to the queue you had (its song must be at the bookmark) rather than a new play.
    restore: bool,
    restore_uri: Option<String>,
}

/// What the card shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub elapsed_ms: u32,
    pub length_ms: u32,
    pub current: u32,
    pub total: u32,
}

pub struct Engine {
    pub preview_ms: u32,
    generation: u64,
    candidates: Vec<Candidate>,
    session: Option<Session>,
    confirmed: Option<(u64, usize)>,
    pub source: Option<StartSource>,
    pub start_ms: Option<u64>,
    pub progress: Progress,
    hold: bool,
    handoff: Handoff,
    handoff_confirmed: bool,
}

impl Engine {
    const fn new() -> Engine {
        Engine {
            preview_ms: cinder_ui::zappin::SHORT_MS,
            generation: 0,
            candidates: Vec::new(),
            session: None,
            confirmed: None,
            source: None,
            start_ms: None,
            progress: Progress {
                elapsed_ms: 0,
                length_ms: 0,
                current: 0,
                total: 0,
            },
            hold: false,
            handoff: Handoff {
                uris: Vec::new(),
                restore: false,
                restore_uri: None,
            },
            handoff_confirmed: false,
        }
    }

    /// A pass over `candidates` begins: a hold still on from an earlier pass is simply taken over
    /// (the queue was never touched, so there is nothing to put back).
    pub fn start(&mut self, preview_ms: u32, candidates: Vec<Candidate>) -> bool {
        self.preview_ms = preview_ms;
        self.generation = self.generation.wrapping_add(1).max(1);
        self.source = None;
        self.start_ms = None;
        self.confirmed = None;
        self.handoff = Handoff::default();
        self.handoff_confirmed = false;
        self.progress = Progress {
            total: candidates.len() as u32,
            ..Default::default()
        };
        self.session = Session::start(self.generation, candidates.len(), 0, u64::from(preview_ms));
        self.candidates = candidates;
        self.hold = self.active();
        self.hold
    }

    /// The pass is running (a clip is playing or waited for).
    pub fn active(&self) -> bool {
        self.session.is_some_and(|s| s.active())
    }

    pub fn held(&self) -> bool {
        self.hold
    }

    /// Which clip this is, from 1. The shell's progress says 0 between clips; the session does not.
    pub fn number(&self) -> usize {
        self.session.map_or(1, |s| s.index() + 1)
    }

    pub fn current(&self) -> Option<&Candidate> {
        self.candidates.get(self.session?.index())
    }

    /// The pass ends, because it ran out (`completed`) or because it was cut off.
    pub fn stop(&mut self, completed: bool) {
        if let Some(s) = self.session.as_mut() {
            s.cancel();
        }
        if !completed {
            self.source = None;
        }
        self.confirmed = None;
    }

    /// Generic abandonment: the pass is gone. It never releases the hold, which may only mean the
    /// source is changing or a pass is being replaced; a handoff is armed separately.
    pub fn abandon_session(&mut self) {
        self.stop(false);
        self.candidates.clear();
        self.session = None;
        self.handoff = Handoff::default();
        self.handoff_confirmed = false;
    }

    /// Persistence resumes. Every abandon, cancel and timeout ends here, so no path can leave
    /// resume saves, play counts and scrobbles suppressed.
    pub fn release_hold(&mut self) -> Option<Release> {
        if !std::mem::replace(&mut self.hold, false) {
            return None;
        }
        let fresh = !self.handoff.restore && !self.handoff.uris.is_empty();
        self.handoff = Handoff::default();
        self.handoff_confirmed = false;
        Some(if fresh {
            Release::Fresh
        } else {
            Release::Origin
        })
    }

    /// Expect `pending` (the shell's next ordinary play) to start: a restore accepts any of its
    /// songs (Next may come before the first poll), a new play only its first.
    pub fn arm_handoff(&mut self, pending: &[String], start: usize, restore: bool) {
        self.handoff = Handoff {
            restore,
            ..Default::default()
        };
        self.handoff_confirmed = false;
        if !self.hold {
            return;
        }
        if restore {
            self.handoff.uris = pending.to_vec();
            self.handoff.restore_uri = pending.get(start).cloned();
        } else if let Some(u) = pending.get(start) {
            self.handoff.uris.push(u.clone());
        }
    }

    pub fn advance(&mut self, forward: bool) -> Option<usize> {
        let s = self.session.as_mut()?;
        if !s.advance(forward) {
            return None;
        }
        self.confirmed = None;
        Some(s.index())
    }

    /// A delayed URI callback is for this pass and clip, and not seen before.
    pub fn confirm_candidate(&mut self, generation: u64, index: usize, id: i64, uri: &str) -> bool {
        let fits = self.session.is_some_and(|s| s.accepts(generation, index))
            && self
                .candidates
                .get(index)
                .is_some_and(|c| c.id == id && c.uri == uri)
            && self.confirmed != Some((generation, index));
        if fits {
            self.confirmed = Some((generation, index));
        }
        fits
    }

    /// The service reports `uri` playing at `progress` (0..1) of a song `duration_ms` long: is it
    /// the handoff? `bookmark_ms` is the place the old queue was left. True once, releasing the
    /// hold; the caller starts the song's listen.
    pub fn confirm_handoff(
        &mut self,
        uri: &str,
        progress: f32,
        playing: bool,
        duration_ms: u64,
        bookmark_ms: i64,
    ) -> Option<Release> {
        if self.active()
            || !self.hold
            || !playing
            || !(0.0..=1.0).contains(&progress)
            || duration_ms == 0
            || !self.handoff.uris.iter().any(|u| u == uri)
        {
            return None;
        }
        let same_restore = self.handoff.restore && self.handoff.restore_uri.as_deref() == Some(uri);
        let at = duration_ms as f64 * f64::from(progress);
        let origin = same_restore.then_some(bookmark_ms);
        if !cinder_ui::zappin::handoff_position_ready(at, origin) {
            return None;
        }
        let released = self.release_hold();
        self.handoff_confirmed = true;
        released
    }

    pub fn take_handoff_confirmed(&mut self) -> bool {
        std::mem::take(&mut self.handoff_confirmed)
    }
}

/// The songs a pass visits: Up Next from the playing one on, minus audiobooks and adjacent repeats
/// (PlayerService's sequence collapses those too), at most as many as it can be handed.
/// `sabi` is where each song's chorus starts, where the library knows it.
pub fn candidates(
    q: &crate::queue::Queue,
    s: &crate::backend::Snapshot,
    sabi: &HashMap<i64, i64>,
    preview_ms: u32,
) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    let mut seen: HashMap<i64, usize> = HashMap::new();
    for &id in q.list.iter().skip(q.idx) {
        let n = seen.entry(id).or_default();
        let occurrence = *n;
        *n += 1;
        let Some(uri) = s.files.path.get(&id) else {
            continue;
        };
        if cinder_core::books::is_audiobook(uri) || out.last().is_some_and(|c| &c.uri == uri) {
            continue;
        }
        let duration_ms = s
            .song(id)
            .and_then(|r| cinder_ui::song_lists::dur_secs(&r.dur))
            .map(|d| u64::from(d) * 1000);
        out.push(Candidate {
            id,
            occurrence,
            uri: uri.clone(),
            plan: plan(duration_ms, sabi.get(&id).copied(), u64::from(preview_ms)),
            duration_ms,
        });
        if out.len() == crate::queue::MAX {
            break;
        }
    }
    out
}

/// Chorus starts from the library's SensMe tags (the player's own scanner wrote them; Preview
/// reads them, the switch that showed them is gone). Empty when the store has none.
// ponytail: opens the store on the tap and reads every song's tags (tens of ms at 3,500 songs);
// a per-id query when it matters.
fn chorus_points() -> HashMap<i64, i64> {
    let path = crate::DB_PATH.lock().unwrap().clone();
    let Some(db) = path.and_then(|p| cinder_db::Db::open(&p).ok()) else {
        return HashMap::new();
    };
    db.sensme()
        .into_iter()
        .map(|(id, m)| (id, i64::from(m.sabi_ms)))
        .collect()
}

/// Start a pass over the queue. Always the start action: with nothing to play the shell says so
/// and lets go of the hold itself.
pub fn begin(preview_ms: u32, q: &crate::queue::Queue, s: &crate::backend::Snapshot) -> i32 {
    let found = candidates(q, s, &chorus_points(), preview_ms);
    with(|e| e.start(preview_ms, found));
    ACT_START
}

/// The Keep tap: the clip's song plays in full, with Up Next as the pass went through it. ACT_END
/// when it cannot (the song left Up Next): the pass just ends.
pub fn keep(q: &mut crate::queue::Queue, s: &crate::backend::Snapshot) -> i32 {
    let Some((id, occurrence)) = with(|e| e.current().map(|c| (c.id, c.occurrence))) else {
        return ACT_END;
    };
    // Up Next may have been edited since: find the same song, the same time round.
    let row = q
        .list
        .iter()
        .enumerate()
        .filter(|(_, x)| **x == id)
        .nth(occurrence)
        .map(|(i, _)| i);
    let ready = row.is_some_and(|i| q.jump(i, &s.files));
    with(|e| {
        e.stop(false);
        if ready {
            e.arm_handoff(&q.pending, q.start, false);
        }
    });
    if ready {
        ACT_FULL
    } else {
        ACT_END
    }
}

/// The End tap or the last clip finishing: the pass is over and the player waits on Play, which
/// takes you back.
pub fn end() -> i32 {
    with(|e| e.stop(true));
    ACT_END
}

/// Tests share the process's one pass: they start from none.
#[cfg(test)]
pub(crate) fn reset() {
    with(|e| *e = Engine::new());
}

#[cfg(test)]
mod tests;
