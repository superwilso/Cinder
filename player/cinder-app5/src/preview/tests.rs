use super::*;
use crate::backend::{Files, Snapshot};
use crate::queue::Queue;
use std::sync::Arc;

const SONGS: i64 = 4;

fn uri(id: i64) -> String {
    format!("/m/{id}.flac")
}

fn files() -> Files {
    Files {
        path: (1..=SONGS).map(|i| (i, uri(i))).collect(),
        id: (1..=SONGS).map(|i| (uri(i), i)).collect(),
        ..Default::default()
    }
}

/// A snapshot where every song is three minutes long.
fn snap() -> Snapshot {
    let mut lib = cinder_ui::Library::sample();
    lib.songs.truncate(SONGS as usize);
    for (i, r) in lib.songs.iter_mut().enumerate() {
        r.object_id = i as i64 + 1;
        r.dur = "3:00".into();
    }
    let mut f = files();
    f.song = crate::backend::rows_of(&lib);
    Snapshot {
        library: Arc::new(lib),
        files: Arc::new(f),
        ..Snapshot::default()
    }
}

fn cands(n: i64) -> Vec<Candidate> {
    (1..=n)
        .map(|id| Candidate {
            id,
            occurrence: 0,
            uri: uri(id),
            plan: plan(Some(180_000), None, 4_000),
            duration_ms: Some(180_000),
        })
        .collect()
}

#[test]
fn clips_advance_to_the_end_and_the_pass_stays_active_there() {
    let mut e = Engine::new();
    assert!(e.start(4_000, cands(3)) && e.held());
    assert_eq!(e.advance(true), Some(1));
    assert_eq!(e.advance(true), Some(2));
    assert_eq!(e.advance(true), None, "no wrap");
    assert!(
        e.active(),
        "the shell ends the pass when the last clip is done"
    );
    assert_eq!(e.advance(false), Some(1));
    e.stop(true);
    assert!(
        !e.active() && e.held(),
        "a finished pass still holds until Play goes back"
    );
    assert!(
        !Engine::new().start(4_000, vec![]),
        "nothing to play, nothing held"
    );
}

#[test]
fn a_late_callback_for_another_clip_or_pass_is_refused() {
    let mut e = Engine::new();
    e.start(4_000, cands(2));
    let g = e.generation;
    assert!(!e.confirm_candidate(g, 0, 2, &uri(2)), "another song");
    assert!(e.confirm_candidate(g, 0, 1, &uri(1)));
    assert!(!e.confirm_candidate(g, 0, 1, &uri(1)), "once");
    assert!(!e.confirm_candidate(g + 1, 0, 1, &uri(1)), "another pass");
}

#[test]
fn going_back_leaves_up_next_and_its_place_as_they_were() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset();
    let (s, f) = (snap(), files());
    let mut q = Queue::default();
    assert!(q.play(&[1, 2, 3, 4], 1, &f));
    q.moved_to(42_000);
    let before = (q.list.clone(), q.idx, q.position_ms());
    assert_eq!(begin(4_000, &q, &s), ACT_START);
    assert_eq!(with(|e| e.candidates.len()), 3, "from the playing song on");
    with(|e| {
        e.advance(true);
        e.stop(true);
    });
    assert_eq!((q.list.clone(), q.idx, q.position_ms()), before);
    // The shell hands the old queue back; its song must report at the bookmark.
    q.rearm();
    assert!(q.take_resume(&f));
    with(|e| e.arm_handoff(&q.pending, q.start, true));
    let at = |progress| with(|e| e.confirm_handoff(&uri(2), progress, true, 180_000, 42_000));
    assert_eq!(at(0.0), None, "a clip's offset is not the bookmark");
    assert_eq!(at(42.0 / 180.0), Some(Release::Origin));
    assert!(!holding());
    reset();
}

#[test]
fn keep_hands_the_clip_over_as_the_queue_and_starts_it_from_zero() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset();
    let s = snap();
    let mut q = Queue::default();
    assert!(q.play(&[1, 2, 3, 4], 0, &files()));
    begin(15_000, &q, &s);
    with(|e| e.advance(true));
    assert_eq!(keep(&mut q, &s), ACT_FULL);
    assert_eq!(
        (q.now(), q.pending[q.start].as_str()),
        (Some(2), "/m/2.flac")
    );
    assert_eq!(q.hist, [1], "the song you were on is what back returns to");
    assert!(holding(), "held until the service reports the song");
    let c = |uri: &str, p, playing| with(|e| e.confirm_handoff(uri, p, playing, 180_000, 0));
    assert_eq!(c(&uri(3), 0.0, true), None, "not the song kept");
    assert_eq!(c(&uri(2), 0.0, false), None, "not playing yet");
    assert_eq!(c(&uri(2), 0.5, true), None, "not at the start");
    assert_eq!(c(&uri(2), 0.01, true), Some(Release::Fresh));
    assert!(with(|e| e.take_handoff_confirmed()) && !with(|e| e.take_handoff_confirmed()));
    reset();
}

#[test]
fn keep_after_the_song_left_up_next_just_ends_the_pass() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset();
    let s = snap();
    let mut q = Queue::default();
    q.play(&[1, 2], 0, &files());
    begin(4_000, &q, &s);
    // Up Next was replaced meanwhile: the clip's song is not in it.
    q = Queue::default();
    q.play(&[3, 4], 0, &files());
    assert_eq!(keep(&mut q, &s), ACT_END);
    reset();
}

#[test]
fn the_pass_skips_audiobooks_and_adjacent_repeats() {
    let mut f = files();
    f.path.insert(3, "/contents/LEARNING/book.mp3".into());
    let mut s = snap();
    s.files = Arc::new(f);
    let mut q = Queue::default();
    q.play(&[1, 1, 2, 3, 4, 1], 0, &s.files);
    let ids: Vec<(i64, usize)> = candidates(&q, &s, &HashMap::new(), 4_000)
        .iter()
        .map(|c| (c.id, c.occurrence))
        .collect();
    assert_eq!(ids, [(1, 0), (2, 0), (4, 0), (1, 2)]);
}
