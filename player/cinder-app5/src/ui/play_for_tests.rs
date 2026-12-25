//! Play for…: the page, its two doors, and that nothing changes until Play.

use super::play_for_ui::Src;
use super::*;
use crate::glue::Scope;
use crate::shelf::Place;
use cinder_ui::model::SongRow;
use cinder_ui::set5;

fn row(id: i64, dur: &str) -> SongRow {
    SongRow {
        object_id: id,
        album_id: 1,
        dur: dur.into(),
        title: format!("S{id}"),
        artist: "A".into(),
        ..Default::default()
    }
}

fn snapshot_of(songs: Vec<SongRow>) -> Arc<Snapshot> {
    let mut lib = cinder_ui::Library::sample();
    lib.songs = songs;
    lib.prepare_order();
    let path = |r: &SongRow| (r.object_id, format!("/m/{}.flac", r.object_id));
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

/// `n` songs of three minutes.
fn threes(n: i64) -> Arc<Snapshot> {
    snapshot_of((1..=n).map(|i| row(i, "3:00")).collect())
}

fn ui_on(s: &Arc<Snapshot>) -> Ui {
    let mut u = Ui::new(None, Default::default());
    u.size = Size::Big;
    u.prefs_rev = None;
    u.draw(s);
    u
}

/// Open from Places and draw.
fn open(u: &mut Ui, s: &Arc<Snapshot>) {
    u.open_play_for(None);
    u.draw(s);
}

/// Tap Play (0), Mix again (1) or Save (2).
fn act(u: &mut Ui, s: &Arc<Snapshot>, k: usize) -> i32 {
    let i = u.page.above.len() - 1;
    let r = u.tap_play_for(set5::SetHit::Opt(i, k));
    u.draw(s);
    r
}

/// The 15 min chip.
fn act15(u: &mut Ui, s: &Arc<Snapshot>) {
    u.tap_play_for(set5::SetHit::Opt(0, 0));
    u.draw(s);
}

fn kind_of(u: &Ui, f: impl Fn(&set5::Kind) -> bool) -> Option<&set5::Row> {
    u.page.above.iter().find(|r| f(&r.kind))
}

fn total(u: &Ui) -> (String, String) {
    let r = kind_of(u, |k| matches!(k, set5::Kind::Total)).expect("a total");
    (r.label.clone(), r.sub.clone())
}

fn over_note(u: &Ui) -> bool {
    kind_of(u, |k| matches!(k, set5::Kind::Note)).is_some_and(|r| r.label.contains("closest"))
}

/// What Back, a new choice or Mix again must leave alone.
fn state(u: &Ui) -> (Vec<i64>, usize, Option<Place>, Vec<Place>, bool, u8) {
    let q = u.q();
    let parked = q.parked.iter().map(|p| p.place.clone()).collect();
    (
        q.list.clone(),
        q.idx,
        q.src.clone(),
        parked,
        q.shuffle,
        q.repeat,
    )
}

fn playing(u: &mut Ui, s: &Arc<Snapshot>, place: Option<Place>, at: usize) {
    let ids: Vec<i64> = (1..=20).collect();
    u.q().play_from(place, &ids, at, &s.files);
    u.q().start_at(45_000);
}

#[test]
fn an_exact_fit_and_the_closest_one() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    crate::glue::reset();
    let s = threes(600);
    let mut u = ui_on(&s);
    open(&mut u, &s);
    assert_eq!(u.screen, Screen::Page(Kind::PlayFor));
    assert_eq!(
        total(&u),
        ("30:00".to_string(), "10 songs from Library".to_string())
    );
    assert_eq!(u.page.songs.len(), 10);
    assert!(!over_note(&u));

    // One song that is longer than the time: it is the closest, and the page says so.
    let s = snapshot_of(vec![row(1, "20:00")]);
    let mut u = ui_on(&s);
    open(&mut u, &s);
    act15(&mut u, &s);
    assert_eq!(
        total(&u),
        ("20:00".to_string(), "1 song from Library".to_string())
    );
    assert!(over_note(&u));

    // A kept run that is longer than the time: the whole run.
    let s = snapshot_of(vec![row(1, "10:00"), row(2, "10:00")]);
    crate::glue::link(Scope::Everywhere, "/m/1.flac", "/m/2.flac").unwrap();
    let mut u = ui_on(&s);
    open(&mut u, &s);
    act15(&mut u, &s);
    assert_eq!(u.page.songs, [1, 2]);
    assert!(over_note(&u));
    crate::glue::reset();
}

#[test]
fn the_stepper_and_the_choices_make_other_lists() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    let s = threes(600);
    let mut u = ui_on(&s);
    open(&mut u, &s);
    let rows = u.page.above.len();
    // Other opens the stepper at the same time; + adds five minutes, - takes them off.
    u.tap_play_for(set5::SetHit::Opt(0, 3));
    u.draw(&s);
    assert_eq!(u.page.above.len(), rows + 1);
    assert_eq!(u.play_for.mins, 30);
    u.tap_play_for(set5::SetHit::Opt(1, 1));
    u.draw(&s);
    assert_eq!((u.play_for.mins, total(&u).0.as_str()), (35, "33:00"));
    for _ in 0..40 {
        u.tap_play_for(set5::SetHit::Opt(1, 0));
    }
    assert_eq!(u.play_for.mins, 5);
    for _ in 0..40 {
        u.tap_play_for(set5::SetHit::Opt(1, 1));
    }
    assert_eq!(u.play_for.mins, 180);
    // A chip closes the stepper again.
    u.tap_play_for(set5::SetHit::Opt(0, 2));
    u.draw(&s);
    assert_eq!((u.play_for.mins, u.page.above.len()), (60, rows));
}

#[test]
fn back_choices_and_mix_again_leave_the_queue_alone() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    let s = threes(600);
    let mut u = ui_on(&s);
    playing(&mut u, &s, Some(Place::Album(1, "A".into())), 4);
    {
        let mut q = u.q();
        q.shuffle = true;
        q.repeat = crate::queue::REPEAT_ALL;
    }
    let before = state(&u);
    open(&mut u, &s);
    let first = u.page.songs.clone();
    act(&mut u, &s, 1);
    assert_ne!(u.page.songs, first);
    for (i, k) in [(0, 0), (0, 2), (3, 1), (3, 2)] {
        u.tap_play_for(set5::SetHit::Opt(i, k));
        u.draw(&s);
        assert_eq!(state(&u), before);
    }
    u.back();
    assert_eq!(state(&u), before);
}

#[test]
fn play_parks_the_queue_and_carry_brings_it_back() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    let s = threes(600);
    // A list with a name, and one made by hand.
    for place in [Some(Place::Album(1, "A".into())), None] {
        let mut u = ui_on(&s);
        playing(&mut u, &s, place.clone(), 4);
        open(&mut u, &s);
        // A mix that begins with the playing song keeps it on instead of starting it, 1 in 600.
        while u.page.songs[0] == 5 {
            act(&mut u, &s, 1);
        }
        assert_eq!(act(&mut u, &s, 0), ACT_PLAY_INDEX);
        let shown = u.page.songs.clone();
        let (made, mins) = match u.q().src.clone() {
            Some(Place::PlayFor { made, mins }) => (made, mins),
            other => panic!("{other:?}"),
        };
        assert_eq!(mins, 30);
        {
            let q = u.q();
            assert_eq!(q.list, shown);
            let at = place.clone().unwrap_or(Place::UpNext);
            assert_eq!(q.parked.len(), 1);
            assert_eq!(q.parked[0].place, at);
            assert_eq!(q.parked[0].saved.song, 5);
            assert_eq!(q.parked[0].saved.pos_ms, 45_000);
        }
        // A second timed list parks the first beside it.
        act(&mut u, &s, 1);
        act(&mut u, &s, 0);
        {
            let q = u.q();
            let places: Vec<&Place> = q.parked.iter().map(|p| &p.place).collect();
            assert_eq!(places.len(), 2, "{places:?}");
            assert!(places.contains(&&Place::PlayFor { made, mins }));
        }
        // Carry on from the old queue's song and place.
        let files = s.files.clone();
        let at = u
            .q()
            .parked
            .iter()
            .position(|p| p.place == place.clone().unwrap_or(Place::UpNext))
            .unwrap();
        assert!(u.q().carry(at, &files));
        let q = u.q();
        assert_eq!((q.now(), q.position_ms()), (Some(5), 45_000));
    }
}

#[test]
fn shuffle_on_plays_the_shown_order_and_turning_it_off_loses_nothing() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    let s = threes(600);
    let mut u = ui_on(&s);
    u.q().shuffle = true;
    open(&mut u, &s);
    act(&mut u, &s, 0);
    let shown = u.page.songs.clone();
    assert_eq!(u.q().list, shown);
    assert!(u.q().shuffle, "Shuffle stays as it was set");
    u.q().toggle_shuffle();
    assert_eq!(u.q().list, shown);
    assert!(!u.q().shuffle);
    // A tap on a row starts the list from that song, in order, with Shuffle on again.
    u.q().toggle_shuffle();
    assert_eq!(u.play(&shown, 3), ACT_PLAY_INDEX);
    let q = u.q();
    assert_eq!((q.list.clone(), q.idx), (shown, 3));
}

#[test]
fn books_and_songs_of_unknown_length_never_appear_and_512_is_the_most() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    // Far from the sample books' ids, or a song would pass for a chapter.
    let mut songs: Vec<SongRow> = (10_001..=15_000).map(|i| row(i, "0:10")).collect();
    for r in songs.iter_mut().skip(4000) {
        r.dur = String::new();
    }
    let s = snapshot_of(songs);
    let books: Vec<i64> = s
        .library
        .books
        .iter()
        .flat_map(|b| b.chapters.iter().map(|c| c.object_id))
        .collect();
    assert!(!books.is_empty(), "the sample has books");
    let mut u = ui_on(&s);
    open(&mut u, &s);
    u.tap_play_for(set5::SetHit::Opt(0, 3));
    for _ in 0..40 {
        u.tap_play_for(set5::SetHit::Opt(1, 1));
    }
    u.draw(&s);
    let ids = u.page.songs.clone();
    assert!(ids.len() <= 512 && ids.len() > 400, "{}", ids.len());
    assert!(ids
        .iter()
        .all(|id| (10_001..=14_000).contains(id) && !books.contains(id)));
}

#[test]
fn no_songs_and_no_lengths_say_why() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    for (songs, why) in [
        (Vec::new(), "No songs to pick from."),
        (vec![row(1, "")], "None of these songs has a known length."),
    ] {
        let s = snapshot_of(songs);
        let mut u = ui_on(&s);
        open(&mut u, &s);
        let last = u.page.above.last().unwrap();
        assert_eq!(
            (last.kind.clone(), last.label.as_str()),
            (set5::Kind::Note, why)
        );
        assert!(u.page.songs.is_empty());
        // Forgotten (chip 1 of From) has its own reason.
        u.tap_play_for(set5::SetHit::Opt(1, 1));
        u.draw(&s);
        let last = u.page.above.last().unwrap();
        assert!(last.label.starts_with("Nothing yet."), "{}", last.label);
    }
}

#[test]
fn song_info_and_back_shows_the_same_list_and_a_deleted_song_drops_out() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    let s = threes(600);
    let mut u = ui_on(&s);
    open(&mut u, &s);
    let songs = u.page.songs.clone();
    u.go(Screen::Page(Kind::Info(songs[0])));
    u.draw(&s);
    u.back();
    u.draw(&s);
    assert_eq!(u.screen, Screen::Page(Kind::PlayFor));
    assert_eq!(u.page.songs, songs);
    // Typing a name for Save and Back: the same.
    act(&mut u, &s, 2);
    assert!(matches!(u.screen, Screen::Name(Naming::New(_))));
    assert_eq!(u.typing.typed.text, "Play for 30 min");
    u.back();
    u.draw(&s);
    assert_eq!(u.page.songs, songs);
    // One song is deleted: the rest stay, in order, and the total follows.
    let gone = songs[0];
    let s2 = snapshot_of(
        (1..=600)
            .filter(|i| *i != gone)
            .map(|i| row(i, "3:00"))
            .collect(),
    );
    u.draw(&s2);
    assert_eq!(u.page.songs, songs[1..]);
    assert_eq!(total(&u).0, "27:00");
}

#[test]
fn a_held_album_comes_first_and_the_item_sheet_still_works() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let path = |r: &SongRow| (r.object_id, format!("/m/{}", r.object_id));
    let files = crate::backend::Files {
        path: lib.songs.iter().map(path).collect(),
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    let s = Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        ..Snapshot::default()
    });
    let mut u = ui_on(&s);
    u.go(Screen::Library);
    u.set_view(View::Albums);
    u.draw(&s);
    let n = u.lists.order.rows.len();
    let at = |u: &Ui| {
        (0..800)
            .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
            .find(|&(x, y)| {
                lib5::hit(&u.fonts, &u.theme, u.size, &u.lib, n, x, y) == Some(LibHit::Row(0))
            })
            .unwrap()
    };
    let row_y = |rows: usize, i: usize| {
        (0..800)
            .find(|&y| sheet5::song_actions_hit(Size::Big, rows, y) == SheetHit::Item(i))
            .unwrap()
    };
    let (x, y) = at(&u);
    assert!(u.hold(x, y).is_some());
    u.tap(240, row_y(6, 3));
    assert_eq!(u.screen, Screen::Page(Kind::PlayFor));
    assert_eq!(u.play_for.src, Src::First);
    let name = u.play_for.first.as_ref().unwrap().0.clone();
    let album: Vec<i64> = u.play_for.first.as_ref().unwrap().2.clone();
    u.draw(&s);
    assert!(!u.page.songs.is_empty() && u.page.songs.iter().all(|id| album.contains(id)));
    assert_eq!(
        u.here(),
        Some(crate::shelf::Place::Spot(crate::shelf::Spot::PlayFor)),
        "the page is pinned, never the list on it"
    );
    // Back is the Library; Open on the same row is that album's page.
    u.back();
    assert_eq!(u.screen, Screen::Library);
    assert!(u.hold(x, y).is_some());
    u.tap(240, row_y(6, 5));
    assert!(matches!(&u.screen, Screen::Page(Kind::Album(..))), "{name}");

    // An artist with a photo has a seventh row, Hide photo, and it still hides.
    u.go(Screen::Library);
    u.set_view(View::Artists);
    u.draw(&s);
    let artist = s.library.artists[u.lists.order.rows[0]].name.clone();
    let found = [(artist.clone(), std::path::PathBuf::from("/p.jpg"))];
    crate::artist_photo::install(found.into_iter().collect());
    let n = u.lists.order.rows.len();
    let (x, y) = (0..800)
        .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
        .find(|&(x, y)| {
            lib5::hit(&u.fonts, &u.theme, u.size, &u.lib, n, x, y) == Some(LibHit::Row(0))
        })
        .unwrap();
    assert!(u.hold(x, y).is_some());
    u.tap(240, row_y(7, 6));
    assert!(u
        .cmds
        .iter()
        .any(|c| matches!(c, Cmd::HidePhoto(n, true) if *n == artist)));
    crate::artist_photo::install(Default::default());
}

#[test]
fn places_lists_it_after_folders_and_the_place_survives_the_file() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    let list = places_list();
    let folders = list.iter().position(|p| p.2 == Go::Folders).unwrap();
    assert!(list[folders + 1].2 == Go::PlayFor);

    let s = threes(20);
    let mut q = Queue::default();
    let ids: Vec<i64> = (1..=10).collect();
    let (a, b) = (
        Place::PlayFor {
            made: 1_766_000_000_001,
            mins: 30,
        },
        Place::PlayFor {
            made: 1_766_000_000_002,
            mins: 45,
        },
    );
    q.play_from(Some(a.clone()), &ids, 0, &s.files);
    q.play_from(Some(b.clone()), &ids, 0, &s.files);
    let paths = crate::resume::paths::Reader::new(&s.files);
    let (now, parked) = crate::shelf::decode(&crate::shelf::encode(&q), &paths);
    assert_eq!(now, Some(b));
    assert_eq!(
        parked.iter().map(|p| p.place.clone()).collect::<Vec<_>>(),
        [a]
    );
}

#[test]
fn a_mood_from_the_sheet_makes_its_list_and_the_other_choices_drop_it() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    // No analysis on the player: no button.
    let plain = threes(600);
    let mut u = ui_on(&plain);
    open(&mut u, &plain);
    let rows = u.page.above.len();

    let dir = std::env::temp_dir().join(format!("cinder-playfor-moods-{}", std::process::id()));
    let mut s = (*plain).clone();
    s.moods = Arc::new(scene_tests::moods(&dir, &s));
    let s = Arc::new(s);
    let _ = std::fs::remove_dir_all(&dir);
    u.draw(&s);
    open(&mut u, &s);
    assert_eq!(u.page.above.len(), rows + 1);
    let button = |u: &Ui| match &u.page.above[2].kind {
        set5::Kind::Pick(words, sel) => (words.join("|"), *sel == 0),
        other => panic!("{other:?}"),
    };
    assert_eq!(button(&u), ("Mood".to_string(), false));
    let before = (u.page.songs.clone(), state(&u));
    let mood_y = |i| {
        (0..800)
            .find(|&y| sheet5::song_actions_hit(Size::Big, 6, y) == SheetHit::Item(i))
            .unwrap()
    };

    // The sheet opens over the same list; a tap above it changes nothing.
    u.tap_play_for(set5::SetHit::Opt(2, 0));
    u.draw(&s);
    assert_eq!(u.sheet, Some(Sheet::PlayForMood));
    u.tap(240, 60);
    u.draw(&s);
    assert_eq!((u.sheet, &u.page.songs), (None, &before.0));

    // A mood: its songs only, named on the button and in the total. The queue is not touched.
    u.tap_play_for(set5::SetHit::Opt(2, 0));
    u.tap(240, mood_y(3));
    u.draw(&s);
    assert_eq!(u.sheet, None);
    assert_eq!(button(&u), ("Mood: Energetic".to_string(), true));
    assert_eq!(total(&u).1, "10 songs from Energetic");
    let of = s.moods.songs(cinder_core::moods::Mood::Energetic);
    assert!(u.page.songs.iter().all(|id| of.contains(id)));
    assert_eq!(state(&u), before.1);
    assert!(matches!(&u.page.above[1].kind, set5::Kind::Pick(_, sel) if *sel == usize::MAX));

    // The same one again keeps the list; Mix again stays in the mood.
    let songs = u.page.songs.clone();
    u.tap_play_for(set5::SetHit::Opt(2, 0));
    u.tap(240, mood_y(3));
    u.draw(&s);
    assert_eq!(u.page.songs, songs);
    act(&mut u, &s, 1);
    assert_eq!(total(&u).1, "10 songs from Energetic");

    // Forgotten, then Library: the button is Mood again.
    for k in [1, 0] {
        u.tap_play_for(set5::SetHit::Opt(1, k));
        u.draw(&s);
        assert_eq!(button(&u), ("Mood".to_string(), false));
    }

    // Show moods off: no button.
    let _ = crate::settings::set("v5_moods", "0");
    open(&mut u, &s);
    assert_eq!(u.page.above.len(), rows);
}
