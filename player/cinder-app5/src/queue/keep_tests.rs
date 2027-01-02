//! Keeping a list in the Shelf's Carry on (issue 94).

use super::*;

fn files(n: i64) -> Files {
    Files {
        path: (1..=n).map(|i| (i, format!("/m/{i}"))).collect(),
        ..Default::default()
    }
}

fn album(n: i64) -> Place {
    Place::Album(n, String::new())
}

/// Album `n`'s three songs from the first: something is always left of it.
fn start(q: &mut Queue, f: &Files, n: i64) {
    let ids = [n * 3 + 1, n * 3 + 2, n * 3 + 3];
    q.play_from(Some(album(n)), &ids, 0, f);
}

fn shelf(q: &Queue) -> Vec<(Place, bool)> {
    q.parked.iter().map(|p| (p.place.clone(), p.keep)).collect()
}

fn card(q: &Queue, p: &Place) -> usize {
    q.parked.iter().position(|c| &c.place == p).expect("on it")
}

/// Albums 1 and 2 kept on the Shelf, 3 playing.
fn two_kept() -> (Queue, Files) {
    let f = files(90);
    let mut q = Queue::default();
    for n in 1..=3 {
        start(&mut q, &f, n);
    }
    assert!(q.set_keep(card(&q, &album(1)), true));
    assert!(q.set_keep(card(&q, &album(2)), true));
    (q, f)
}

#[test]
fn a_kept_list_is_never_pushed_out_and_comes_back_kept() {
    let f = files(90);
    let mut q = Queue::default();
    start(&mut q, &f, 1);
    start(&mut q, &f, 2);
    assert!(q.set_keep(0, true));
    for n in 3..10 {
        start(&mut q, &f, n);
    }
    assert_eq!(
        shelf(&q),
        [(album(8), false), (album(7), false), (album(1), true)],
        "the oldest that is not kept drops out"
    );
    // Carried on, its place moves, and seven other lists come and go.
    assert!(q.carry(card(&q, &album(1)), &f));
    assert!(q.keep);
    q.started(5, &f);
    q.position(12_000, 60_000, true, &f, &[]);
    for n in 10..17 {
        start(&mut q, &f, n);
    }
    let p = &q.parked[card(&q, &album(1))];
    assert_eq!((p.keep, &p.saved.list[..]), (true, &[4, 5, 6][..]));
    assert_eq!((p.saved.idx, p.saved.pos_ms), (1, 12_000));
    assert!(!q.keep, "the list playing now is another");
}

#[test]
fn two_are_kept_and_a_third_is_refused() {
    let (mut q, f) = two_kept();
    start(&mut q, &f, 4);
    let i = card(&q, &album(3));
    assert!(!q.set_keep(i, true));
    assert!(!q.parked[i].keep);
    // One of them playing still counts.
    assert!(q.carry(card(&q, &album(1)), &f));
    assert!(!q.set_keep(card(&q, &album(4)), true));
    assert!(q.set_keep(card(&q, &album(2)), false));
    assert!(q.set_keep(card(&q, &album(4)), true));
}

#[test]
fn started_again_from_its_page_it_stays_kept() {
    let (mut q, f) = two_kept();
    start(&mut q, &f, 1);
    assert!(q.keep);
    assert!(q.parked.iter().all(|p| p.place != album(1)), "it plays");
    start(&mut q, &f, 1);
    assert!(q.keep, "and again");
    start(&mut q, &f, 4);
    assert!(q.parked[card(&q, &album(1))].keep);
}

#[test]
fn a_kept_list_resumes_even_at_the_start_of_its_last_song() {
    let (mut q, f) = two_kept();
    assert!(q.carry(card(&q, &album(1)), &f));
    q.started(6, &f);
    // Switch before the first time report, then again during the first 30 seconds.
    start(&mut q, &f, 4);
    assert!(q.carry(card(&q, &album(1)), &f));
    assert!(q.keep);
    assert_eq!((q.now(), q.take_seek()), (Some(6), 0));

    q.position(12_000, 60_000, false, &f, &[]);
    start(&mut q, &f, 5);
    let p = &q.parked[card(&q, &album(1))];
    assert!(p.keep);
    assert_eq!(p.saved.list, [4, 5, 6]);
    // A shorter song's duration must not make the saved 12 seconds look finished.
    q.position(10_000, 10_000, false, &f, &[]);
    assert!(q.carry(card(&q, &album(1)), &f));
    assert_eq!((q.now(), q.take_seek()), (Some(6), 12_000));
    start(&mut q, &f, 6);
    assert!(q.parked[card(&q, &album(1))].keep);
}

#[test]
fn carrying_a_playlist_that_shares_the_last_song_keeps_the_album() {
    let (mut q, f) = two_kept();
    let playlist = Place::Playlist(1, String::new());
    q.play_from(Some(playlist.clone()), &[9, 6], 0, &f);
    assert!(q.carry(card(&q, &album(1)), &f));
    q.started(6, &f);
    q.position(40_000, 60_000, true, &f, &[]);
    assert!(q.carry(card(&q, &playlist), &f));
    assert!(!q.keep);
    assert!(q.carry(card(&q, &album(1)), &f));
    assert!(q.keep);
    assert_eq!((q.now(), q.take_seek()), (Some(6), 40_000));
}

#[test]
fn it_leaves_when_played_out_or_taken_off() {
    let (mut q, f) = two_kept();
    assert!(q.carry(card(&q, &album(1)), &f));
    q.started(6, &f);
    q.position(60_000, 60_000, false, &f, &[]);
    start(&mut q, &f, 4);
    assert!(q.parked.iter().all(|p| p.place != album(1)));
    assert!(!q.keep);
    q.drop_parked(card(&q, &album(2)));
    assert!(q.parked.iter().all(|p| !p.keep && p.place != album(2)));
}

/// With new lists not set aside, a kept one that was playing still goes back.
#[test]
fn a_kept_list_goes_back_with_the_setting_off() {
    let (mut q, f) = two_kept();
    assert!(q.carry(card(&q, &album(1)), &f));
    q.no_park = true;
    start(&mut q, &f, 4);
    assert!(q.parked[card(&q, &album(1))].keep);
    start(&mut q, &f, 5);
    assert!(q.parked.iter().all(|p| p.place != album(4)), "not kept");
}

/// A list made by hand has no name: another one must not take a kept one's place.
#[test]
fn a_kept_list_with_no_name_is_not_replaced_by_another() {
    let f = files(9);
    let mut q = Queue::default();
    q.play_from(None, &[1, 2, 3], 0, &f);
    start(&mut q, &f, 2);
    assert!(q.set_keep(card(&q, &Place::UpNext), true));
    assert!(q.carry(0, &f));
    q.play_from(None, &[4, 5], 0, &f);
    let kept = card(&q, &Place::UpNext);
    assert_eq!(
        (&q.parked[kept].saved.list[..], q.parked[kept].keep),
        (&[1, 2, 3][..], true)
    );
    assert!(!q.keep);
    start(&mut q, &f, 2);
    let lists: Vec<&[i64]> = (q.parked.iter())
        .filter(|p| p.place == Place::UpNext)
        .map(|p| &p.saved.list[..])
        .collect();
    assert_eq!(lists, [&[4, 5][..], &[1, 2, 3]]);
}

#[test]
fn clear_keeps_it_and_undo_brings_it_back_kept() {
    let (mut q, f) = two_kept();
    assert!(q.carry(card(&q, &album(1)), &f));
    q.clear();
    assert!(!q.keep && q.parked[card(&q, &album(1))].keep);
    assert!(q.undo());
    assert!(q.keep && q.parked.iter().all(|p| p.place != album(1)));
    // Stop keeping on the card Clear made is not undone with it.
    q.clear();
    assert!(q.set_keep(card(&q, &album(1)), false));
    assert!(q.undo());
    assert!(!q.keep);
}

/// A card out: the part plays, the whole waits, and stays kept through being set aside.
#[test]
fn a_kept_list_with_songs_missing_stays_whole() {
    let (mut q, _) = two_kept();
    let mut half = files(90);
    half.path.remove(&5);
    assert!(q.carry(card(&q, &album(1)), &half));
    assert!(q.keep);
    start(&mut q, &half, 4);
    let on: Vec<&Parked> = q.parked.iter().filter(|p| p.place == album(1)).collect();
    assert_eq!(on.len(), 1);
    assert_eq!((on[0].keep, &on[0].saved.list[..]), (true, &[4, 5, 6][..]));
}
