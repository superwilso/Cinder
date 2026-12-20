//! Keep with next, from the song sheet to the brackets.

use super::*;

fn snapshot() -> Arc<Snapshot> {
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let path = |r: &cinder_ui::model::SongRow| (r.object_id, format!("/m/{}.flac", r.object_id));
    let files = crate::backend::Files {
        path: lib.songs.iter().map(path).collect(),
        id: lib.songs.iter().map(path).map(|(i, p)| (p, i)).collect(),
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        ..Snapshot::default()
    })
}

fn ui_on_album(s: &Arc<Snapshot>) -> Ui {
    let mut u = Ui::new(None, Default::default());
    u.size = Size::Big;
    u.prefs_rev = None;
    let first = s.library.songs[0].clone();
    u.screen = Screen::Page(pages::album_of(&first));
    u.draw(s);
    u
}

/// The sheet's row `i` is tapped at the y the sheet itself answers to.
fn tap_row(u: &mut Ui, n: usize, i: usize) {
    let y = (0..800)
        .find(|&y| sheet5::song_actions_hit(u.size, n, y) == SheetHit::Item(i))
        .unwrap();
    u.tap(240, y);
}

#[test]
fn a_held_song_is_kept_with_the_next_and_unlinked_again() {
    let _turn = crate::settings::fresh();
    crate::glue::reset();
    let s = snapshot();
    let mut u = ui_on_album(&s);
    let songs = u.page.songs.clone();
    assert!(songs.len() >= 3, "the sample album has songs to join");
    u.open_actions(songs[0]);
    let rows = u.acts_now();
    let at = rows
        .iter()
        .position(|a| *a == Act::Glue)
        .expect("Keep with next is offered");
    assert_eq!(rows[at - 1], Act::AddTo, "after Add to playlist");
    assert_eq!(
        act_word(&s, songs[0], Act::Glue, u.offer.as_ref()),
        "Keep with next"
    );
    // In an album there is a choice: this album, or everywhere.
    tap_row(&mut u, rows.len(), at);
    assert_eq!(u.sheet, Some(Sheet::Glue));
    tap_row(&mut u, 2, 1);
    assert_eq!(u.sheet, None);
    let saved = crate::glue::links();
    assert_eq!(saved.0.len(), 1);
    assert_eq!(saved.0[0].scope, crate::glue::Scope::Everywhere);
    // The bracket joins rows 0 and 1 of the page.
    u.draw(&s);
    let first = u
        .page
        .items
        .iter()
        .position(|i| matches!(i, Item::Song(id, _) if *id == songs[0]))
        .unwrap();
    assert_eq!(u.joins.page.get(first), Some(&true));
    // Held again, it offers Unlink and says where it is kept.
    u.open_actions(songs[0]);
    assert_eq!(
        act_word(&s, songs[0], Act::Glue, u.offer.as_ref()),
        "Unlink"
    );
    assert_eq!(
        act_sub(&s, songs[0], Act::Glue, u.offer.as_ref()),
        "Everywhere"
    );
    let rows = u.acts_now();
    let at = rows.iter().position(|a| *a == Act::Glue).unwrap();
    tap_row(&mut u, rows.len(), at);
    assert!(crate::glue::links().0.is_empty());
    u.draw(&s);
    assert!(u.joins.page.iter().all(|j| !j));
    // A song cannot be kept with two: the second try says so and changes nothing.
    crate::glue::link(
        crate::glue::Scope::Everywhere,
        "/m/other.flac",
        &s.files.path[&songs[1]],
    )
    .unwrap();
    u.open_actions(songs[0]);
    u.glue_row();
    tap_row(&mut u, 2, 1);
    assert_eq!(crate::glue::links().0.len(), 1);
    assert!(u.toast.is_some());
    crate::glue::reset();
}

#[test]
fn up_next_shows_the_bracket_and_the_last_song_has_no_offer() {
    let _turn = crate::settings::fresh();
    crate::glue::reset();
    let s = snapshot();
    let mut u = ui_on_album(&s);
    let ids: Vec<i64> = s
        .library
        .songs
        .iter()
        .take(4)
        .map(|r| r.object_id)
        .collect();
    u.q().play(&ids, 0, &s.files);
    crate::glue::link(
        crate::glue::Scope::Everywhere,
        &s.files.path[&ids[0]],
        &s.files.path[&ids[1]],
    )
    .unwrap();
    crate::glue::link(
        crate::glue::Scope::Everywhere,
        &s.files.path[&ids[1]],
        &s.files.path[&ids[2]],
    )
    .unwrap();
    u.screen = Screen::UpNext;
    u.draw(&s);
    assert!(
        u.joins.now,
        "the playing song is kept with the first after it"
    );
    assert_eq!(u.joins.up, [true, false], "ids 1-2 joined, 2-3 not");
    u.open_actions(ids[3]);
    assert!(u.offer.is_none(), "the last song has nothing after it");
    u.open_actions(ids[1]);
    assert_eq!(
        u.offer.as_ref().and_then(|o| o.linked()),
        Some(&crate::glue::Scope::Everywhere)
    );
    crate::glue::reset();
}
