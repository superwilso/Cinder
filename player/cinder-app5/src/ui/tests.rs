//! The UI's taps, as a listener makes them.

use super::*;

/// Draw, and leave the cover requests out of what a tap asked for.
pub(super) fn draw(u: &mut Ui, s: &Arc<Snapshot>) {
    u.draw(s);
    u.cmds
        .retain(|c| !matches!(c, Cmd::Want(_) | Cmd::Extra(_)));
}

/// What `make` makes, at the address `freed` if the allocator will give it: something the UI
/// remembers by address must not take it for the old one. Else the last one made.
pub(super) fn at_address<T>(
    freed: usize,
    mut make: impl FnMut() -> T,
    at: impl Fn(&T) -> usize,
) -> T {
    let mut spare = Vec::new();
    for _ in 0..1000 {
        let x = make();
        if at(&x) == freed {
            return x;
        }
        spare.push(x);
    }
    make()
}

fn pending(u: &Ui) -> (Vec<String>, usize) {
    let q = u.q();
    (q.pending.clone(), q.start)
}

const BIG: np5::Shown = np5::Shown {
    size: Size::Big,
    crop: false,
    small: false,
    ends: false,
};

/// The tests' taps are at Big's coordinates.
pub(super) fn test_ui() -> Ui {
    let mut u = Ui::new(None, Default::default());
    u.size = Size::Big;
    // The settings are the process's: the tests that use them say so (`settings::fresh`).
    u.prefs_rev = None;
    u
}

#[test]
fn the_listeners_font_is_put_to_use_and_taken_away() {
    let _turn = crate::settings::fresh();
    let dir = std::env::temp_dir().join(format!("app5-userfont-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let font = include_bytes!("../../../cinder-ui/assets/fonts/JetBrainsMono-Regular.ttf");
    std::fs::write(dir.join("cinder_font.ttf"), font).unwrap();
    let mut looks = crate::looks::Looks::builtin();
    looks.user_font = crate::looks::user_font(&dir, None);
    let with = Arc::new(Snapshot {
        looks: Arc::new(looks),
        ..Snapshot::default()
    });
    let st = cinder_ui::TextStyle {
        fam: cinder_ui::Family::Sans,
        weight: cinder_ui::Weight::Regular,
        size: 20.0,
        color: Default::default(),
        tracking: 0.0,
    };
    let wide = |u: &Ui| cinder_ui::text::measure(&u.fonts, "iiiiiiii", &st);
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    let cinders = wide(&u);
    draw(&mut u, &with);
    assert!(wide(&u) > cinders * 1.3, "a mono font's i is wide");
    draw(&mut u, &Arc::new(Snapshot::default()));
    assert_eq!(wide(&u), cinders);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_transport_answers_and_the_title_opens_this_songs_actions() {
    let _turn = crate::settings::fresh();
    let mut u = test_ui();
    let l = np5::layout(BIG, false, 4);
    let (x, y) = l.at(Hit::PlayPause).unwrap().centre();
    assert_eq!(u.tap(x, y), ACT_PLAYPAUSE);
    let (x, y) = l.at(Hit::Info).unwrap().centre();
    assert_eq!(u.tap(x, y), ACT_NONE);
    assert_eq!(u.sheet, Some(Sheet::Actions));
    assert_eq!(u.tap(240, 790), ACT_NONE, "Close");
    assert_eq!(u.sheet, None);
}

/// The Library opens from the toolbar, its header picks the view, the list scrolls and stops
/// at its ends, a fling carries it, and Back (or the return bar) goes back to Now Playing.
#[test]
fn the_library_opens_scrolls_and_goes_back() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    // Off: the picker lists the views alone.
    crate::books::ON.store(false, std::sync::atomic::Ordering::SeqCst);
    let mut lib = cinder_ui::Library::sample();
    // Enough songs to scroll: the sample's, eight times over.
    lib.songs = (0..8).flat_map(|_| lib.songs.clone()).collect();
    lib.prepare_order();
    let s = std::sync::Arc::new(Snapshot {
        library: std::sync::Arc::new(lib),
        title: "Atlas Hands".into(),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    assert_eq!(u.tap(60, 780), ACT_NONE, "Library is the first tool");
    assert_eq!(u.screen, Screen::Library);
    draw(&mut u, &s);
    assert!(!u.lists.order.rows.is_empty());
    u.tap(60, 30);
    assert_eq!(u.sheet, Some(Sheet::Views));
    let item = (0..800)
        .find(|&y| {
            sheet5::sort_hit(u.size, Ui::picker(&u.lib).len(), false, 240, y) == SheetHit::Item(1)
        })
        .unwrap();
    u.tap(240, item);
    assert_eq!((u.sheet, u.lib.view), (None, View::Albums));
    u.lib.set_sort(2);
    u.set_view(View::Songs);
    u.set_view(View::Albums);
    assert_eq!(u.lib.sort, 2, "a view keeps its own sort");
    u.set_view(View::Songs);
    assert_eq!(u.lib.sort, 0);
    draw(&mut u, &s);
    u.drag(-50);
    assert_eq!(u.lib.scroll_px, 0, "stops at the top");
    u.drag(100_000);
    let max = lib5::max_scroll(u.size, &u.lib, u.lists.order.rows.len());
    assert!(max > 0);
    assert_eq!(u.lib.scroll_px, max, "and at the bottom");
    u.fling(-3000);
    assert!(u.tick());
    assert!(u.lib.scroll_px < max, "the fling carries it up");
    u.stop_fling();
    // The bars it left half way settle, then nothing moves.
    let t0 = std::time::Instant::now();
    while u.tick() {
        assert!(t0.elapsed().as_secs() < 10, "they never settle");
    }
    assert_eq!(u.input(BTN_BACK), ACT_NONE);
    assert_eq!(u.screen, Screen::NowPlaying);
    u.tap(60, 780);
    assert_eq!(u.tap(100, 795), ACT_NONE, "the return bar");
    assert_eq!(u.screen, Screen::NowPlaying);
}

/// Sort opens a sheet of the view's sorts with a direction; Filter a sheet of switches, whose
/// Genre row opens a picker that scrolls; Back from the picker returns to Filter.
#[test]
fn sort_and_filter_open_sheets_that_change_the_list() {
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    for (i, s) in lib.songs.iter_mut().enumerate() {
        s.genre_id = 1 + (i % 2) as i64;
    }
    lib.genres = (1..=40)
        .map(|id| cinder_ui::model::GenreRow {
            id,
            name: format!("Genre {id}"),
            tracks: 41 - id as u32,
        })
        .collect();
    lib.prepare_order();
    let s = std::sync::Arc::new(Snapshot {
        library: std::sync::Arc::new(lib),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    u.tap(60, 780);
    draw(&mut u, &s);
    let find = |u: &Ui, want: LibHit| {
        (0..300)
            .flat_map(|y| (0..480).step_by(4).map(move |x| (x, y)))
            .find(|&(x, y)| {
                lib5::hit(
                    &u.fonts,
                    &u.theme,
                    u.size,
                    &u.lib,
                    u.lists.order.rows.len(),
                    x,
                    y,
                ) == Some(want)
            })
            .unwrap()
    };
    let (x, y) = find(&u, LibHit::Sort);
    u.tap(x, y);
    assert_eq!(u.sheet, Some(Sheet::Sort));
    draw(&mut u, &s);
    let n = View::Songs.sorts_for(&s.library).len();
    let y1 = (0..800)
        .find(|&y| sheet5::sort_hit(u.size, n, true, 240, y) == SheetHit::Item(1))
        .unwrap();
    u.tap(240, y1);
    assert_eq!(
        (u.lib.sort, u.sheet),
        (1, Some(Sheet::Sort)),
        "a choice applies and the sheet stays"
    );
    let yd = (0..800)
        .find(|&y| sheet5::sort_hit(u.size, n, true, 400, y) == SheetHit::Item(n + 1))
        .unwrap();
    u.tap(400, yd);
    assert!(u.lib.desc, "the second direction reverses");
    u.tap(240, 790);
    assert_eq!(u.sheet, None, "Done");
    let (x, y) = find(&u, LibHit::Filter);
    u.tap(x, y);
    assert_eq!(u.sheet, Some(Sheet::Filter));
    let yh = (0..800)
        .find(|&y| sheet5::filter_hit(3, y) == SheetHit::Item(1))
        .unwrap();
    u.tap(240, yh);
    assert!(u.lib.hires);
    u.tap(240, yh);
    let yg = (0..800)
        .find(|&y| sheet5::filter_hit(3, y) == SheetHit::Item(2))
        .unwrap();
    u.tap(240, yg);
    assert_eq!(u.sheet, Some(Sheet::Genre));
    u.drag(100_000);
    assert!(u.lists.genre_scroll > 0, "forty genres scroll");
    u.lists.genre_scroll = 0;
    let y2 = (0..800)
        .find(|&y| sheet5::genre_hit(41, 0, y) == SheetHit::Item(1))
        .unwrap();
    u.tap(240, y2);
    assert_eq!(
        (u.lib.genre, u.sheet),
        (Some(1), Some(Sheet::Filter)),
        "most songs first, back to Filter"
    );
    draw(&mut u, &s);
    assert!(u
        .lists
        .order
        .rows
        .iter()
        .all(|&i| s.library.songs[i].genre_id == 1));
    u.tap(240, yg);
    assert_eq!(u.input(BTN_BACK), ACT_NONE);
    assert_eq!(
        u.sheet,
        Some(Sheet::Filter),
        "Back leaves the picker for Filter"
    );
    u.input(BTN_BACK);
    assert_eq!(u.sheet, None);
}

/// Playlists' + names an empty playlist of your own; the first row is the smart one's.
#[test]
fn the_plus_in_playlists_makes_a_plain_one() {
    let _turn = crate::settings::fresh();
    let s = std::sync::Arc::new(Snapshot::default());
    let mut u = test_ui();
    u.screen = Screen::Library;
    u.lib.set_view(View::Playlists);
    draw(&mut u, &s);
    let (x, y) = lib_at(&u, LibHit::New);
    assert_eq!(u.tap(x, y + 10), ACT_NONE);
    assert_eq!(u.screen, Screen::Name(Naming::New(Vec::new())));
    u.typing.typed.text = "Run".into();
    let done = (468..800)
        .step_by(8)
        .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
        .find(|&(x, y)| {
            cinder_ui::keyboard5::hit(u.size, u.typing.typed.page, x, y)
                == Some(cinder_ui::keyboard::Key::Done)
        })
        .unwrap();
    u.tap(done.0, done.1);
    assert_eq!(u.screen, Screen::Library, "until it is saved");
    let mut s = Snapshot::clone(&s);
    s.made = (1, -5);
    draw(&mut u, &std::sync::Arc::new(s));
    assert_eq!(
        u.screen,
        Screen::EditList(-5),
        "then its editor, for Add songs"
    );
}

/// A song row plays the list from that song, an album row its album, Shuffle all of it; the
/// shell gets file paths. Over 512 songs it gets the window around the tapped one.
#[test]
fn a_row_or_shuffle_hands_the_shell_files_to_play() {
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let files = crate::backend::Files {
        path: lib
            .songs
            .iter()
            .map(|r| (r.object_id, format!("/m/{}.flac", r.object_id)))
            .collect(),
        ..Default::default()
    };
    let s = std::sync::Arc::new(Snapshot {
        library: std::sync::Arc::new(lib),
        files: std::sync::Arc::new(files),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    u.screen = Screen::Library;
    draw(&mut u, &s);
    let (x, y) = lib_at(&u, LibHit::Row(2));
    assert_eq!(u.tap(x, y + 10), ACT_PLAY_INDEX);
    let want: Vec<String> = u
        .lists
        .order
        .rows
        .iter()
        .map(|&i| format!("/m/{}.flac", s.library.songs[i].object_id))
        .collect();
    assert_eq!(pending(&u), (want.clone(), 2));
    // Nothing playing: a shuffle dealing the playing song first keeps it (ACT_PLAYPAUSE), 1 in n.
    *u.q() = Default::default();
    let (x, y) = lib_at(&u, LibHit::Shuffle);
    assert_eq!(u.tap(x, y + 10), ACT_PLAY_INDEX, "Shuffle");
    let mut got = pending(&u).0;
    got.sort();
    let mut all = want;
    all.sort();
    assert_eq!(got, all, "every song, once");
    // Nothing playing: a shuffled song that is the album's first would be picked up, not started.
    *u.q() = Default::default();
    u.lib.set_view(View::Albums);
    draw(&mut u, &s);
    let (x, y) = lib_at(&u, LibHit::Row(0));
    assert_eq!(u.tap(x, y + 10), ACT_NONE, "an album opens its page");
    draw(&mut u, &s);
    let (x, y) = page_button(&u, Do::Play);
    assert_eq!(u.tap(x, y), ACT_PLAY_INDEX, "Play");

    u.back();
    let a = s.library.albums_flat()[u.lists.order.rows[0]];
    assert_eq!(pending(&u).0.len(), a.track_list.len());
    assert_eq!(pending(&u).1, 0);
    // 600 songs, the 550th tapped: 512 of them, starting 128 before it.
    let ids: Vec<i64> = (0..600).collect();
    let mut big = s.files.path.clone();
    big.extend(ids.iter().map(|&i| (i, format!("/b/{i}"))));
    u.snap = std::sync::Arc::new(Snapshot {
        files: std::sync::Arc::new(crate::backend::Files {
            path: big,
            ..Default::default()
        }),
        ..(*s).clone()
    });
    assert_eq!(u.play(&ids, 550), ACT_PLAY_INDEX);
    assert_eq!(pending(&u).0.len(), 512);
    assert_eq!(pending(&u).0[pending(&u).1], "/b/550");
    assert_eq!(pending(&u).0[0], "/b/88");
}

/// The song ends while a row of Up Next is being dragged: the row held is still the one that moves.
#[test]
fn a_dragged_row_stays_the_same_song_when_the_track_changes() {
    let _turn = crate::settings::fresh();
    let lib = cinder_ui::Library::sample();
    let files = crate::backend::Files {
        path: lib
            .songs
            .iter()
            .map(|r| (r.object_id, format!("/m/{}", r.object_id)))
            .collect(),
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    let ids: Vec<i64> = lib.songs.iter().map(|r| r.object_id).collect();
    let s = Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    draw(&mut u, &s);
    u.q().play(&ids[..6], 0, &s.files);
    u.go(Screen::UpNext);
    draw(&mut u, &s);
    let (x, y) = (44..800)
        .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
        .find(|&(x, y)| u.up_hit(x, y) == Some(UpHit::Grip(1)))
        .unwrap();
    // Song 2 is picked up, song 1 starts, and the finger goes on down the list.
    assert!(u.reorder_begin(x, y + 4, false));
    assert!(u.q().jump(1, &s.files));
    u.reorder_track(264);
    u.reorder_release();
    let next = u.q().next().to_vec();
    assert_ne!(next[0], ids[2], "the held row did not move: {next:?}");
    let others: Vec<i64> = next.iter().copied().filter(|i| *i != ids[2]).collect();
    assert_eq!(others, ids[3..6], "another row moved");
}

/// Up Next from the toolbar: rows play, leave, move and mix; Clear asks; history replays; a
/// Library swipe adds. The list starts empty and then ▶ plays it.
#[test]
fn up_next_edits_the_list() {
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let files = crate::backend::Files {
        path: lib
            .songs
            .iter()
            .map(|r| (r.object_id, format!("/m/{}", r.object_id)))
            .collect(),
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    let s = Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    u.go(Screen::Library);
    draw(&mut u, &s);
    let first = s.library.songs[u.lists.order.rows[0]].object_id;
    u.swipe(1, 240, lib_at(&u, LibHit::Row(0)).1 + 10);
    assert_eq!(u.q().list, [first]);
    assert!(u.fx_note().is_some(), "the card says where it went");
    assert_eq!(u.input(BTN_PLAY), ACT_PLAY_INDEX, "▶ starts it");
    assert_eq!(u.input(BTN_PLAY), ACT_PLAYPAUSE);
    u.back();
    u.tap(180, 780);
    assert_eq!(u.screen, Screen::UpNext);
    let ids: Vec<i64> = s.library.songs.iter().map(|r| r.object_id).collect();
    assert!(ids.len() > 4);
    u.q().play(&ids, 1, &s.files);
    draw(&mut u, &s);
    let english = u.up.left.1.clone();
    assert!(english.contains("songs"));
    {
        let _zh = cinder_ui::i18n::enter(cinder_ui::i18n::Language::SimplifiedChinese);
        draw(&mut u, &s);
        assert!(
            u.up.left.1.contains("首歌曲"),
            "in the new language at once"
        );
    }
    draw(&mut u, &s);
    assert_eq!(u.up.left.1, english);
    let find = |u: &mut Ui, want: UpHit| {
        for y in 44..800 {
            for x in (4..480).step_by(8) {
                let q = u.q();
                let v = up_view(u.size, &q, u.up.scroll, None, "");
                if up5::hit(&u.fonts, &u.theme, &v, x, y) == Some(want) {
                    return (x, y + 4);
                }
            }
        }
        panic!("{want:?} is nowhere")
    };
    let (x, y) = find(&mut u, UpHit::Remove(0));
    u.tap(x, y);
    assert_eq!(u.q().next()[0], ids[3], "its row left");
    let (x, y) = find(&mut u, UpHit::Grip(0));
    assert!(!u.reorder_begin(240, y, false));
    assert!(u.reorder_begin(x, y, false));
    u.reorder_track(88);
    draw(&mut u, &s);
    u.reorder_release();
    assert_eq!(u.q().next()[..2], [ids[4], ids[3]]);
    let (x, y) = find(&mut u, UpHit::Row(1));
    assert_eq!(u.tap(x, y), ACT_PLAY_INDEX);
    assert_eq!(u.q().now(), Some(ids[3]));
    let (x, y) = find(&mut u, UpHit::Clear);
    u.tap(x, y);
    assert!(!u.q().next().is_empty(), "the first tap asks");
    u.tap(x, y);
    assert!(u.q().next().is_empty());
    draw(&mut u, &s);
    let (x, y) = find(&mut u, UpHit::Heard(0));
    let now = u.q().now();
    assert_eq!(
        u.hold(x, y),
        Some(ACT_NONE),
        "a held played song opens its sheet"
    );
    assert_eq!(
        (u.sheet.is_some(), u.q().now()),
        (true, now),
        "and plays nothing"
    );
    u.sheet = None;
    assert_eq!(u.tap(x, y), ACT_PLAY_INDEX);
    assert_eq!(u.q().now(), Some(ids[1]));
    let title = s.song(ids[1]).unwrap().title.clone();
    let said = u.toast.on.as_ref().map(|t| t.0.clone());
    assert_eq!(
        said,
        Some(format!("Playing again — {title}")),
        "a replay says so"
    );
    assert!(u.q().again(), "and Up Next marks the copy");
    draw(&mut u, &s);
    assert_eq!(u.input(BTN_BACK), ACT_NONE);
    assert_eq!(u.screen, Screen::NowPlaying);
    // The transport's two buttons, on Now Playing.
    let l = np5::layout(BIG, false, 4);
    let (x, y) = l.at(Hit::Repeat).unwrap().centre();
    assert_eq!(u.tap(x, y), ACT_REPEAT);
    let (x, y) = l.at(Hit::Shuffle).unwrap().centre();
    u.tap(x, y);
    let got = {
        let q = u.q();
        (q.repeat, q.shuffle)
    };
    assert_eq!(got, (crate::queue::REPEAT_ALL, true));
    let kept = ["repeat", "shuffle"].map(|k| crate::settings::num(k, 0));
    assert_eq!(kept, [2, 1], "a restart finds them (v0.4's keys)");
}

/// The song sheet leads to Song info, whose stars and Like reach the backend, and on to the
/// album and the artist; Back retraces it. A song row's "…" offers it for any song.
#[test]
fn the_song_sheet_leads_to_its_pages() {
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let files = crate::backend::Files {
        path: lib
            .songs
            .iter()
            .map(|r| (r.object_id, format!("/m/{}", r.object_id)))
            .collect(),
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    let id = lib.songs[0].object_id;
    let s = Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        now_id: Some(id),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    draw(&mut u, &s);
    let l = np5::layout(BIG, false, 4);
    let (x, y) = l.at(Hit::Like).unwrap().centre();
    u.tap(x, y);
    assert!(matches!(u.cmds.pop(), Some(Cmd::Like(i)) if i == id));
    let (x, y) = l.at(Hit::Info).unwrap().centre();
    u.tap(x, y);
    let row = |u: &Ui, a: Act| {
        let all = u.acts_now();
        let k = all.iter().position(|b| *b == a).unwrap();
        let at = |y| sheet5::song_actions_hit(u.size, all.len(), y) == SheetHit::Item(k);
        (0..800).find(|y| at(*y)).unwrap()
    };
    let y = row(&u, Act::Info);
    draw(&mut u, &s);
    u.tap(240, y);
    assert_eq!(u.screen, Screen::Page(Kind::Info(id)));
    assert!(matches!(u.cmds.pop(), Some(Cmd::Info(i)) if i == id));
    draw(&mut u, &s);
    let find = |u: &Ui, want: PageHit| {
        (44..800)
            .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
            .find(|&(x, y)| u.page_hit(x, y) == Some(want))
            .unwrap_or_else(|| panic!("{want:?} is nowhere"))
    };
    let (x, y) = find(&u, PageHit::Star(4));
    u.tap(x, y);
    assert!(matches!(u.cmds.pop(), Some(Cmd::Rate(i, 4)) if i == id));
    let chip = |u: &Ui, d: Do| u.page.acts.iter().position(|a| *a == d).unwrap();
    let (x, y) = find(&u, PageHit::Chip(chip(&u, Do::AddTo)));
    u.tap(x, y);
    assert_eq!(
        (u.sheet, &u.typing.adding[..]),
        (Some(Sheet::Pick), &[id][..])
    );
    u.sheet = None;
    // The artist's page is behind the name.
    let (x, y) = find(&u, PageHit::Sub);
    u.tap(x, y);
    draw(&mut u, &s);
    let name = s.library.songs[0].group_artist().to_string();
    assert_eq!(u.screen, Screen::Page(Kind::Artist(name)));
    let (x, y) = find(&u, PageHit::Item(1));
    u.tap(x, y);
    draw(&mut u, &s);
    assert!(matches!(u.screen, Screen::Page(Kind::Album(..))));
    let (x, y) = find(&u, PageHit::More(0));
    u.tap(x, y);
    assert_eq!(u.sheet, Some(Sheet::Actions));
    u.about = s.library.songs[1].object_id;
    let y = row(&u, Act::AddUp);
    u.tap(240, y);
    assert_eq!(u.q().list, [s.library.songs[1].object_id]);
    u.input(BTN_BACK);
    u.input(BTN_BACK);
    assert_eq!(u.screen, Screen::Page(Kind::Info(id)));
    u.input(BTN_BACK);
    assert_eq!(u.screen, Screen::NowPlaying);
}

/// Lay out the page once, then find the same action a finger would hit at either size.
fn page_button(u: &Ui, action: Do) -> (i32, i32) {
    let p = page_view(u.size, &u.page, u.page_scroll);
    let l = page5::lay(&u.fonts, &u.theme, &p);
    let i = u.page.acts.iter().position(|d| *d == action).unwrap();
    find_at(|x, y| page5::hit(&p, &l, x, y) == Some(PageHit::Chip(i)))
}

/// Play later on an album puts its songs at the end of Up Next and says so.
#[test]
fn play_later_on_a_page_adds_its_songs_to_up_next() {
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let files = crate::backend::Files {
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    let a = lib.albums_flat()[0].clone();
    let s = Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    u.go(Screen::Page(Kind::Album(a.album_id, a.art.clone())));
    draw(&mut u, &s);
    let (x, y) = page_button(&u, Do::Later);

    u.tap(x, y);
    let want: Vec<i64> = a.track_list.iter().map(|t| t.object_id).collect();
    assert_eq!(u.q().list, want);
    let (title, sub) = u.fx_note().unwrap();
    assert_eq!(title, a.name, "the page's name");
    assert!(sub.contains("in Up Next"), "{sub}");
}

#[test]
fn places_opens_from_the_bar_and_back_closes_it() {
    let _turn = crate::settings::fresh();
    let mut u = test_ui();
    assert_eq!(u.tap(420, 780), ACT_NONE);
    assert_eq!(u.sheet, Some(Sheet::Places));
    assert_eq!(u.input(BTN_BACK), ACT_NONE);
    assert_eq!(u.sheet, None);
    assert_eq!(u.input(BTN_NEXT), ACT_NEXT);
    assert_eq!(
        u.input(BTN_POWER),
        ACT_SLEEP,
        "Power wakes and darkens the screen"
    );
    assert_eq!(u.swipe(-1, 240, 300), ACT_NEXT);
}

/// A song goes into a playlist from its sheet (a new one is named on the keyboard), the playlist's
/// page edits it, and Delete asks first.
#[test]
fn a_song_goes_into_a_playlist_and_search_finds_it() {
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let files = crate::backend::Files {
        path: lib
            .songs
            .iter()
            .map(|r| (r.object_id, format!("/m/{}", r.object_id)))
            .collect(),
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    let mine = cinder_ui::model::PlaylistRow {
        id: -5,
        name: "Run".into(),
        tracks: 3,
        user: true,
        track_list: lib.songs[..3].to_vec(),
        ..Default::default()
    };
    let ids: Vec<i64> = lib.songs.iter().map(|r| r.object_id).collect();
    let s = Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        playlists: Arc::new(vec![mine]),
        now_id: Some(ids[0]),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    u.search_on = true;
    draw(&mut u, &s);
    u.open_actions(ids[0]);
    u.act(Act::AddTo);
    assert_eq!(u.sheet, Some(Sheet::Pick));
    draw(&mut u, &s);
    let pick = |i| {
        let hit = |y: &i32| sheet5::pick::hit(Size::Big, 1, 0, *y) == SheetHit::Item(i);
        (0..800).find(hit)
    };
    u.tap(240, pick(1).unwrap());
    assert!(matches!(u.cmds.pop(), Some(Cmd::List(Edit::Add(-5, a))) if a == [ids[0]]));
    u.open_actions(ids[0]);
    u.act(Act::AddTo);
    u.tap(240, pick(0).unwrap());
    assert!(matches!(u.screen, Screen::Name(Naming::New(_))));
    let key = |u: &mut Ui, want: cinder_ui::keyboard::Key| {
        let at = (468..800)
            .step_by(8)
            .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
            .find(|&(x, y)| {
                cinder_ui::keyboard5::hit(u.size, u.typing.typed.page, x, y) == Some(want)
            })
            .unwrap();
        u.tap(at.0, at.1);
    };
    use cinder_ui::keyboard::Key;
    key(&mut u, Key::Done);
    assert!(u.cmds.is_empty(), "no name, nothing saved");
    key(&mut u, Key::Char('r'));
    key(&mut u, Key::Char('u'));
    key(&mut u, Key::Done);
    let made = u.cmds.pop();
    assert!(matches!(made, Some(Cmd::List(Edit::New(n, a))) if n == "Ru" && a == [ids[0]]));
    assert_eq!(u.screen, Screen::NowPlaying);
    // Its page, and editing it.
    u.go(Screen::Page(Kind::Playlist(-5)));
    draw(&mut u, &s);
    assert_eq!(
        u.page.acts,
        [Do::Play, Do::Shuffle, Do::Next, Do::Later, Do::Edit]
    );
    u.go(Screen::EditList(-5));
    draw(&mut u, &s);
    let find = |u: &Ui, want: UpHit| {
        (44..800)
            .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
            .find(|&(x, y)| u.up_hit(x, y) == Some(want))
            .unwrap()
    };
    let (x, y) = find(&u, UpHit::Remove(1));
    u.tap(x, y);
    let cut = u.cmds.pop();
    assert!(matches!(cut, Some(Cmd::List(Edit::Order(-5, a))) if a == [ids[0], ids[2]]));
    let (x, y) = find(&u, UpHit::Grip(0));
    assert!(u.reorder_begin(x, y, false));
    u.reorder_track(88);
    u.reorder_release();
    let moved = u.cmds.pop();
    assert!(matches!(moved, Some(Cmd::List(Edit::Order(-5, a))) if a == [ids[1], ids[0], ids[2]]));
    let (x, y) = find(&u, UpHit::Clear);
    u.tap(x, y);
    assert!(u.cmds.is_empty(), "Delete asks");
    u.tap(x, y);
    u.cmds.retain(|c| !matches!(c, Cmd::Extra(_)));
    assert!(matches!(u.cmds.pop(), Some(Cmd::List(Edit::Delete(-5)))));
    assert_eq!(u.screen, Screen::NowPlaying, "its page is gone too");
    // Search: typed, then a result plays.
    u.go(Screen::Library);
    draw(&mut u, &s);
    let (x, y) = lib_at(&u, LibHit::Search);
    u.tap(x + 4, y + 4);
    assert_eq!(u.screen, Screen::Search);
    u.typing.typed.text = s.library.songs[2].title.to_lowercase();
    draw(&mut u, &s);
    let at = u
        .typing
        .found
        .1
        .iter()
        .position(|f| *f == cinder_ui::search::Hit::Song(2));
    assert!(at.is_some());
    u.drag(1);
    assert!(
        !u.typing.typed.keys || u.typing.found.1.is_empty(),
        "the list moved, the keys went"
    );
    u.typing.scroll = 0;
    assert_eq!(
        u.tap(
            240,
            cinder_ui::type5::row_y(
                Size::Big,
                u.typing.typed.keys,
                &u.typing.found.1,
                at.unwrap()
            ) + 20
        ),
        ACT_PLAY_INDEX
    );
    assert_eq!(u.q().now(), Some(ids[2]));
    // Save from Up Next.
    u.go(Screen::UpNext);
    draw(&mut u, &s);
    let (x, y) = find(&u, UpHit::Save);
    u.tap(x, y);
    assert!(matches!(u.screen, Screen::Name(Naming::New(_))));
    assert_eq!(u.typing.typed.text, "Up Next");
    // The offered name is in the listener's language.
    let _zh = cinder_ui::i18n::enter(cinder_ui::i18n::Language::from_token("zh-CN"));
    u.back();
    draw(&mut u, &s);
    let (x, y) = find(&u, UpHit::Save);
    u.tap(x, y);
    assert_eq!(u.typing.typed.text, "待播队列");
}

/// A drag on the seek bar shows where it would go and answers the ms; a decoded cover is drawn in
/// place of the gradient; the sleep row steps without closing its sheet.
#[test]
fn the_bar_seeks_the_cover_arrives_and_the_sleep_row_steps() {
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let files = crate::backend::Files {
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    let id = lib.songs[0].object_id;
    let mut s = Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        now_id: Some(id),
        title: "Atlas Hands".into(),
        total_ms: 200_000,
        ..Snapshot::default()
    };
    let mut u = test_ui();
    u.draw(&Arc::new(s.clone()));
    let Some(Cmd::Want(w)) = u.cmds.pop() else {
        panic!("the playing song's cover was not asked for")
    };
    assert_eq!((w.slot, w.song, w.edge), (Slot::Now, id, 480));
    u.draw(&Arc::new(s.clone()));
    assert!(u.cmds.is_empty(), "once");
    let red = cinder_ui::art::Image {
        w: 480,
        h: 480,
        rgb: [200, 0, 0].repeat(480 * 480),
    };
    let at = |u: &Ui| u.canvas.buf[250 * 480 + 240];
    let before = at(&u);
    s.covers[0] = Some((w, Arc::new(red)));
    u.draw(&Arc::new(s.clone()));
    assert_ne!(at(&u), before);
    let rail = np5::layout(BIG, false, 4).rail;
    let y = (rail.grab_top + rail.grab_bot) / 2;
    assert!(!u.scrub_hit(240, rail.grab_bot + 30));
    assert!(u.scrub_hit(rail.x0, y));
    assert_eq!(u.scrub_to(rail.x0 + rail.w / 2, 0), 100_000);
    u.draw(&Arc::new(s.clone()));
    assert_eq!((u.scrub_end(), u.scrub_end()), (100_000, -1));
    u.open_actions(id);
    let all = u.acts_now();
    let k = all.iter().position(|a| *a == Act::Sleep).unwrap();
    let y = (0..800).find(|&y| sheet5::song_actions_hit(u.size, all.len(), y) == SheetHit::Item(k));
    u.tap(240, y.unwrap());
    assert_eq!(u.sheet, Some(Sheet::Actions));
}

/// Places opens Settings; a page's rows change what they say, the Size sheet the whole screen, a
/// row that cannot be taken back asks first; the clock goes back to Now Playing.
#[test]
fn settings_change_the_player() {
    let _turn = crate::settings::fresh();
    let s = Arc::new(Snapshot::default());
    let mut u = test_ui();
    u.sheet = Some(Sheet::Places);
    let y = (0..800).find(|&y| sheet5::places_hit(Size::Big, 5, 6, 0, 20, y) == SheetHit::Item(4));
    u.tap(20, y.unwrap());
    assert_eq!(u.screen, Screen::Settings(Group::All));
    u.prefs_rev = Some(0);
    draw(&mut u, &s);
    use cinder_ui::set5::SetHit;
    let find = |u: &Ui, g, want| {
        (44..710)
            .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
            .find(|&(x, y)| u.set_hit(g, x, y) == Some(want))
            .unwrap_or_else(|| panic!("{want:?} is nowhere"))
    };
    let (x, y) = find(&u, Group::All, SetHit::Row(1));
    u.tap(x, y);
    draw(&mut u, &s);
    assert_eq!(u.screen, Screen::Settings(Group::Look));
    let (x, y) = find(&u, Group::Look, SetHit::Opt(0, 4));
    assert_eq!(u.tap(x, y), 20, "the shell sets the backlight");
    assert_eq!(crate::settings::cinder_get_brightness(), 5);
    let day = u.theme.bg;
    let (x, y) = find(&u, Group::Look, SetHit::Opt(4, 1));
    assert_eq!(u.tap(x, y), ACT_THEME);
    draw(&mut u, &s);
    assert_ne!(u.theme.bg, day, "Night");
    u.input(BTN_BACK);
    let (x, y) = find(&u, Group::All, SetHit::Row(0));
    u.tap(x, y);
    assert_eq!(u.sheet, Some(Sheet::Size));
    let y = (0..800).find(|&y| sheet5::sort_hit(u.size, 2, false, 240, y) == SheetHit::Item(1));
    u.tap(240, y.unwrap());
    draw(&mut u, &s);
    assert_eq!(u.size, Size::Huge);
    u.tap(240, 790);
    u.go(Screen::Settings(Group::System));
    draw(&mut u, &s);
    let (x, y) = find(&u, Group::System, SetHit::Row(4));
    assert_eq!(u.tap(x, y), ACT_NONE, "Restart asks");
    assert_eq!(u.tap(x, y), 24, "and then does it");
    u.tap(400, 20);
    assert_eq!(u.screen, Screen::NowPlaying, "the clock");
}

/// The words follow the song until the finger takes them; a tap on them follows again.
#[test]
fn the_words_follow_the_song() {
    let _turn = crate::settings::fresh();
    let line = |i: u32| cinder_ui::lyrics::Line {
        at_ms: Some(i * 1000),
        text: format!("Line {i}"),
    };
    let lyrics = cinder_ui::lyrics::Lyrics {
        lines: (0..60).map(line).collect(),
    };
    let mut s = Snapshot {
        lyrics: Some(Arc::new(lyrics)),
        title: "Atlas Hands".into(),
        ..Snapshot::default()
    };
    let mut u = test_ui();
    u.draw(&Arc::new(s.clone()));
    // No button on the cover (owner 12-02); this song's actions and the toolbar open the words.
    let (x, y) = np5::layout(BIG, true, 4).at(Hit::Lyrics).unwrap().centre();
    u.tap(x, y);
    assert_eq!(u.screen, Screen::NowPlaying);
    u.go(Screen::Lyrics);
    s.pos_ms = 40_500;
    u.draw(&Arc::new(s.clone()));
    assert_eq!(u.lyr.line, Some(40));
    let at = u.page_scroll;
    assert!(at > 0);
    u.drag(-200);
    s.pos_ms = 41_500;
    u.draw(&Arc::new(s.clone()));
    assert_eq!(
        (u.lyr.line, u.page_scroll),
        (Some(41), at - 200),
        "the finger has it"
    );
    assert_eq!(
        u.tap(240, 400),
        ACT_NONE,
        "unknown duration only resumes following"
    );
    u.draw(&Arc::new(s.clone()));
    assert!(u.page_scroll > at);
    s.total_ms = 60_000;
    u.draw(&Arc::new(s.clone()));
    let line = match lyr5::hit(
        u.size,
        Some(&u.lyr.words.as_ref().unwrap().2),
        u.page_scroll,
        240,
        400,
    ) {
        Some(LyrHit::Line(i)) => i,
        _ => panic!("expected a lyric line"),
    };
    assert_eq!(u.tap(240, 400), ACT_LYRIC_SEEK);
    assert_eq!(u.scrub_end(), line as i32 * 1000);
    assert_eq!(u.scrub_end(), -1, "one seek per tap");
    s.total_ms = 1000;
    u.draw(&Arc::new(s.clone()));
    assert_eq!(u.tap(240, 400), ACT_NONE, "timestamp outside the song");
    s.total_ms = 60_000;
    for line in &mut Arc::make_mut(s.lyrics.as_mut().unwrap()).lines {
        line.at_ms = None;
    }
    u.draw(&Arc::new(s.clone()));
    assert_eq!(u.tap(240, 400), ACT_NONE, "plain lyrics stay scrollable");
    assert_eq!(u.scrub_end(), -1);
    s.lyrics = None;
    u.draw(&Arc::new(s));
    assert!(u.lyr.words.is_none());
}

/// The side keys move the volume and show it; Hold locks the touch but not them; Power held opens
/// its menu, which Hold refuses; the panel pulls down from the top edge while its setting is on.
#[test]
fn the_side_keys_hold_power_and_the_panel() {
    let _turn = crate::settings::fresh();
    crate::volume::cinder_set_bt_route(0);
    crate::volume::cinder_set_volume(40);
    let s = Arc::new(Snapshot {
        title: "Atlas Hands".into(),
        clock: "14:32".into(),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    draw(&mut u, &s);
    assert_eq!(u.input(BTN_VOLUP), ACT_VOLUP);
    assert_eq!(crate::settings::cinder_get_volume(), 41);
    assert!(u.vol_at.is_some());
    draw(&mut u, &s);
    u.set_hold(true);
    draw(&mut u, &s);
    let l = np5::layout(BIG, false, 4);
    let (x, y) = l.at(Hit::PlayPause).unwrap().centre();
    assert_eq!(u.tap(x, y), ACT_NONE, "locked");
    assert_eq!(u.swipe(-1, 240, 300), ACT_NONE);
    assert_eq!(u.input(BTN_NEXT), ACT_NEXT, "the side keys still do");
    assert_eq!(u.input(BTN_VOLDOWN), ACT_VOLDOWN);
    assert!(!u.power_held() && !u.pull_begin(5));
    u.set_hold(false);
    assert!(u.power_held() && u.power_menu());
    assert!(!u.power_held(), "once");
    draw(&mut u, &s);
    let tap = |u: &mut Ui, g, want| {
        let (rows, _) = crate::prefs::rows(g, &u.snap, None);
        let l = cinder_ui::set5::lay_tight(&u.fonts, &u.theme, u.size, &rows);
        let at = (44..730)
            .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
            .find(|&(x, y)| sheet5::rows_hit(&rows, &l, x, y) == Some(Some(want)))
            .unwrap();
        u.tap(at.0, at.1)
    };
    use cinder_ui::set5::SetHit;
    assert_eq!(tap(&mut u, Group::Power2, SetHit::Row(0)), 25, "Power off");
    assert_eq!(u.sheet, None);
    assert!(!u.pull_begin(300), "only from the top edge");
    assert!(u.pull_begin(5) && u.pull_open());
    draw(&mut u, &s);
    assert_eq!(tap(&mut u, Group::Quick, SetHit::Opt(0, 1)), 20);
    assert_eq!(crate::settings::cinder_get_brightness(), 2);
    tap(&mut u, Group::Quick, SetHit::Opt(2, 5));
    assert_eq!(Sleep::get(), Sleep::SongEnd);
    Sleep::Off.set();
    assert_eq!(tap(&mut u, Group::Quick, SetHit::Row(3)), 26, "Bluetooth");
    assert_eq!(crate::settings::cinder_get_bt_on(), 0);
    assert_eq!(u.sheet, Some(Sheet::Quick), "its switch keeps the panel up");
    let list = tap(&mut u, Group::Quick, SetHit::Opt(3, 0));
    assert_eq!(list, 30, "its words open the page, which asks for the list");
    assert_eq!(
        (&u.screen, u.sheet),
        (&Screen::Bt(crate::bt::Page::Main), None)
    );
    assert_eq!(crate::settings::cinder_get_bt_on(), 0, "and switch nothing");
    assert!(u.pull_open());
    draw(&mut u, &s);
    u.tap(240, 60);
    assert_eq!(u.sheet, None, "above it closes it");
    let _ = crate::settings::set("v5_quick", "0");
    assert!(u.pull_open(), "off, the pull is still taken");
    assert_eq!(u.sheet, None, "but opens nothing");
    assert!(u
        .toast
        .on
        .as_ref()
        .is_some_and(|(t, _)| t.contains("Settings ▸ Controls")));
}

/// Bluetooth opens from the toolbar and asks for its list; its search stops when its page is left;
/// a pairing question comes up on its own, and closing it answers no.
#[test]
fn bluetooth_opens_searches_and_answers() {
    use crate::bt::{self, Page};
    let _turn = crate::settings::fresh();
    bt::reset();
    let s = Arc::new(Snapshot::default());
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    draw(&mut u, &s);
    assert_eq!(u.tap(300, 780), 30, "the third tool: the paired list");
    assert_eq!(u.screen, Screen::Bt(Page::Main));
    draw(&mut u, &s);
    let tap = |u: &mut Ui, p, d| {
        let (rows, acts) = u.bt_rows(p);
        let i = acts.iter().position(|a| *a == d).unwrap();
        let l = cinder_ui::set5::lay(&u.fonts, &u.theme, u.size, &rows);
        let want = Some(cinder_ui::set5::SetHit::Row(i));
        let y = (44..710)
            .find(|&y| cinder_ui::set5::hit(u.size, &rows, &l, u.page_scroll, 240, y) == want);
        u.tap(240, y.unwrap())
    };
    // Its tiles are pages; with nothing paired there is nothing to forget.
    let tiles = [Page::Pair, Page::Quality, Page::Receiver];
    assert_eq!(bt::tiles(), tiles);
    let (rows, _) = u.bt_rows(Page::Main);
    let l = cinder_ui::set5::lay(&u.fonts, &u.theme, u.size, &rows);
    let first = Some(cinder_ui::set5::SetHit::Opt(1, 0));
    let y =
        (44..710).find(|&y| cinder_ui::set5::hit(u.size, &rows, &l, u.page_scroll, 60, y) == first);
    assert_eq!(u.tap(60, y.unwrap()), 31, "Pair new looks at once");
    assert_eq!(bt::cinder_get_bt_scanning(), 1);
    draw(&mut u, &s);
    unsafe { bt::cinder_bt_found_add(c"Speaker".as_ptr(), std::ptr::null()) };
    assert!(u.moved(), "the list changed");
    draw(&mut u, &s);
    assert_eq!(tap(&mut u, Page::Pair, bt::Do::Pair(0)), 32);
    assert_eq!(u.input(BTN_BACK), 31, "leaving stops the search");
    assert_eq!(bt::cinder_get_bt_scanning(), 0);
    draw(&mut u, &s);
    assert!(u.motion.ring.is_some(), "the ring turns while it connects");
    unsafe { bt::cinder_set_bt_connected(c"Speaker".as_ptr()) };
    assert!(u.moved() && !bt::busy(), "linked: the ring comes down");
    draw(&mut u, &s);
    unsafe { bt::cinder_bt_prompt_set(1, c"Speaker".as_ptr(), 7) };
    draw(&mut u, &s);
    assert_eq!(u.sheet, Some(Sheet::BtPrompt));
    assert_eq!(u.tap(240, 790), 34, "closing it is a no");
    bt::cinder_bt_prompt_clear();
    draw(&mut u, &s);
    assert_eq!(u.sheet, None);
    bt::reset();
}

/// Sound opens from Places; a slider follows the finger, asks the shell as it goes and is written
/// once, when the finger lifts; starting on a label scrolls.
#[test]
fn a_sound_slider_follows_the_finger() {
    use crate::sound::{self, Page};
    let _turn = crate::settings::fresh();
    crate::settings::keep("jack_eq", "10band");
    let s = Arc::new(Snapshot::default());
    let mut u = test_ui();
    u.sheet = Some(Sheet::Places);
    let y = (0..800).find(|&y| sheet5::places_hit(Size::Big, 5, 6, 0, 100, y) == SheetHit::Item(2));
    u.tap(100, y.unwrap());
    assert_eq!(u.screen, Screen::Sound(Page::Main));
    u.go(Screen::Sound(Page::Eq));
    draw(&mut u, &s);
    let (rows, _) = sound::rows(Page::Eq);
    let l = cinder_ui::set5::lay(&u.fonts, &u.theme, u.size, &rows);
    // Ten bands side by side: the first column, dragged to the top.
    let at = |y| cinder_ui::set5::slider_at(u.size, &rows, &l, 0, (30, y));
    let y = (44..700).find(|&y| at(y) == Some(1)).unwrap() + 200;
    assert!(u.scrub_hit(30, y));
    take_slid();
    assert_eq!(u.scrub_to(30, 100), -1, "no seek");
    assert_eq!(take_slid(), 12, "the equaliser");
    assert_eq!(take_slid(), 0, "once");
    let mut eq = [0 as libc::c_schar; 10];
    unsafe { sound::cinder_get_eq_bands(eq.as_mut_ptr()) };
    assert_eq!(eq[0], 20);
    assert_eq!(u.scrub_end(), -1);
    assert_eq!(
        take_slid(),
        12,
        "again on the lift: the shell may have dropped the last move"
    );
    assert!(!u.scrub_hit(240, cinder_ui::set5::top(u.size) + 4));
    // A DAC EQ band runs a helper: not while the finger moves.
    crate::sound_pages::cinder_set_vol_curve_available(1);
    u.go(Screen::Sound(Page::Dac));
    draw(&mut u, &s);
    let (rows, _) = sound::rows(Page::Dac);
    let l = cinder_ui::set5::lay(&u.fonts, &u.theme, u.size, &rows);
    let at = |y| cinder_ui::set5::slider_at(u.size, &rows, &l, 0, (30, y));
    let y = (44..700).find(|&y| at(y) == Some(2)).unwrap() + 100;
    assert!(u.scrub_hit(30, y));
    u.scrub_to(30, y - 20);
    assert_eq!(take_slid(), 0);
    u.scrub_end();
    assert_eq!(take_slid(), crate::sound_pages::ACT_DAC_EQ);
}

/// The stubs the shell reads a 0 from as an answer: 0 here sent every skip to the song's start.
#[test]
fn no_cue_sheet_is_not_the_start_of_one() {
    assert_eq!(crate::cue_tracks::cinder_cue_skip(1), -1);
}

/// The Shelf: a swipe opens it, Pin this pins the page behind it, a pin opens its page, Carry on
/// swaps the lists, and Edit takes both off.
#[test]
fn the_shelf_pins_opens_and_carries_on() {
    use crate::shelf::Place;
    use cinder_ui::shelf5::{self, ShelfHit};
    let _one = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let ids: Vec<i64> = lib.songs.iter().map(|r| r.object_id).collect();
    let files = crate::backend::Files {
        path: ids.iter().map(|i| (*i, format!("/m/{i}"))).collect(),
        song: ids.iter().enumerate().map(|(k, i)| (*i, k)).collect(),
        ..Default::default()
    };
    let name = lib.artists[0].name.clone();
    let s = Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    draw(&mut u, &s);
    // The first place the sheet answers `want` at.
    fn find(u: &Ui, want: ShelfHit, carry: usize, pins: usize, here: bool) -> (i32, i32) {
        let mut sh = shelf5::sample();
        sh.carry.truncate(carry);
        sh.pins.truncate(pins);
        sh.here = here.then_some("x");
        sh.edit = u.shelf_edit;
        (0..800)
            .flat_map(|y| (0..480).step_by(4).map(move |x| (x, y)))
            .find(|&(x, y)| shelf5::hit(u.size, &sh, x, y) == want)
            .map(|(x, y)| (x + 4, y + 8))
            .unwrap()
    }
    u.go(Screen::Page(Kind::Artist(name.clone())));
    draw(&mut u, &s);
    assert!(u.open_shelf());
    assert!(!u.open_shelf(), "it is open");
    let (x, y) = find(&u, ShelfHit::New, 0, 0, true);
    assert_eq!(u.tap(x, y), ACT_NONE);
    assert_eq!(crate::shelf::pins(), [Place::Artist(name.clone())]);
    // Pinned: no Pin this. Close, go away, and the pin leads back.
    u.tap(240, 790);
    assert_eq!(u.sheet, None);
    u.go(Screen::UpNext);
    draw(&mut u, &s);
    assert!(u.open_shelf());
    draw(&mut u, &s);
    let (x, y) = find(&u, ShelfHit::Pin(0), 0, 1, true);
    // Holding a music pin offers the same songs as opening its page. Open follows
    // the pin even though the sheet replaced the Shelf, and Back returns to the Shelf.
    assert_eq!(u.hold(x, y), Some(ACT_NONE));
    assert_eq!(u.sheet, Some(Sheet::Item));
    let songs = u.item.ids.clone();
    let open = (0..800)
        .find(|&y| sheet5::song_actions_hit(u.size, 6, y) == SheetHit::Item(5))
        .unwrap();
    u.tap(240, open);
    assert_eq!(u.screen, Screen::Page(Kind::Artist(name.clone())));
    draw(&mut u, &s);
    assert_eq!(songs, u.page.songs);
    u.back();
    assert_eq!(u.sheet, Some(Sheet::Shelf));
    u.tap(x, y);
    assert_eq!(
        (u.sheet, &u.screen),
        (None, &Screen::Page(Kind::Artist(name.clone())))
    );
    // Two lists, one after the other: the first waits with its place, and comes back.
    u.q()
        .play_from(Some(Place::Artist(name.clone())), &ids[..3], 0, &s.files);
    u.q().position(50_000, 200_000, true, &s.files, &[]);
    u.go(Screen::Library);
    draw(&mut u, &s);
    u.play(&ids, 1);
    assert!(u.toast.on.as_ref().is_some_and(|t| t.0.contains("Shelf")));
    assert!(u.open_shelf());
    draw(&mut u, &s);
    let (x, y) = find(&u, ShelfHit::Carry(0), 1, 1, true);
    assert_eq!(u.tap(x, y), ACT_PLAY_INDEX);
    assert_eq!(u.screen, Screen::NowPlaying);
    let now = u.q().now();
    let at = u.q().take_seek();
    assert_eq!((now, at), (Some(ids[0]), 50_000));
    // Edit: a cross each, and Done is gone with the last of them.
    u.go(Screen::UpNext);
    u.open_shelf();
    let (x, y) = find(&u, ShelfHit::Edit, 1, 1, true);
    u.tap(x, y);
    assert!(u.shelf_edit);
    let (x, y) = find(&u, ShelfHit::Carry(0), 1, 1, true);
    u.tap(x, y);
    assert!(u.q().parked.is_empty() && u.shelf_edit);
    // Left in Edit from a page it opened: Back brings it up plain.
    u.sheet = Some(Sheet::Shelf);
    u.go(Screen::Lyrics);
    u.shelf_edit = true;
    u.back();
    assert!(u.sheet == Some(Sheet::Shelf) && !u.shelf_edit);
    u.shelf_edit = true;
    let (x, y) = find(&u, ShelfHit::Pin(0), 0, 1, true);
    assert_eq!(u.hold(x, y), None, "editing");
    u.tap(x, y);
    assert!(crate::shelf::pins().is_empty() && !u.shelf_edit);
    // A pin of something that left the library says so.
    u.tap(240, 790);
    let _ = crate::shelf::pin(&Place::Album(987_654, "Gone".into()), &u.snap);
    u.open_shelf();
    draw(&mut u, &s);
    let (x, y) = find(&u, ShelfHit::Pin(0), 0, 1, true);
    assert_eq!(u.hold(x, y), None, "missing album");
    u.tap(x, y);
    assert_eq!(u.sheet, Some(Sheet::Shelf));
    assert!(u.toast.on.is_some());
    u.tap(240, 790);
    u.locked = true;
    assert!(!u.open_shelf());
}

#[test]
fn a_trial_uses_its_toolbar_at_once_and_respects_a_saved_one() {
    let _turn = crate::settings::fresh();
    let mut s = Snapshot::default();
    let theme = cinder_ui::look::DataLook::parse(
        "custom",
        "format = 2\nname = Custom\nlayout.big.toolbar = 724 places, library, upnext, sound\n",
    )
    .unwrap();
    let looks = Arc::make_mut(&mut s.looks);
    let slot = looks.themes.len();
    looks.themes.push(theme);
    let s = Arc::new(s);
    let mut u = Ui::new(None, Default::default());
    draw(&mut u, &s);
    u.try_theme(slot, false);
    draw(&mut u, &s);
    assert_eq!(
        u.tools,
        [Tool::Places, Tool::Library, Tool::UpNext, Tool::Sound]
    );
    u.end_trial(false);
    draw(&mut u, &s);
    assert_eq!(u.tools, Tool::DEFAULT);
    let _ = crate::settings::set("v5_toolbar", "settings,library");
    u.try_theme(slot, false);
    draw(&mut u, &s);
    assert_eq!(u.tools, [Tool::Settings, Tool::Library]);
    u.end_trial(false);
    draw(&mut u, &s);
}

/// Look ▸ Theme: a tile puts the theme on trial at once; Go back, Keep and the clock end it;
/// Power's menu takes it back to Cinder's. Look ▸ Colours puts a palette on any theme.
#[test]
fn a_theme_is_tried_then_kept_or_given_back() {
    use cinder_ui::set5::SetHit;
    use cinder_ui::theme5;
    let _turn = crate::settings::fresh();
    let s = Arc::new(Snapshot::default());
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    u.go(Screen::Settings(Group::Themes));
    draw(&mut u, &s);
    let cinder = u.theme;
    let find = |u: &Ui, g, want| {
        (44..760)
            .flat_map(|y| (4..480).step_by(4).map(move |x| (x, y)))
            .find(|&(x, y)| u.set_hit(g, x, y) == Some(want))
            .unwrap_or_else(|| panic!("{want:?} is nowhere"))
    };
    let paper = s
        .looks
        .themes
        .iter()
        .position(|t| t.id == "paper-soft")
        .unwrap();
    let (x, y) = find(&u, Group::Themes, SetHit::Opt(0, paper));
    u.tap(x, y);
    draw(&mut u, &s);
    assert_eq!(
        u.screen,
        Screen::NowPlaying,
        "the theme is shown where it matters"
    );
    assert_eq!(crate::prefs::theme_id(), "paper-soft");
    assert_ne!(u.theme, cinder, "drawn at once in its own colours");
    assert_eq!(cinder_ui::look::active().id, "paper-soft");
    let bar = |u: &Ui, want| {
        (0..480)
            .find(|&x| {
                theme5::trial_hit(&u.fonts, u.size, x, theme5::trial_top(Size::Big) + 40)
                    == Some(want)
            })
            .unwrap()
    };
    // Go back: the one before, and nothing kept.
    let x = bar(&u, theme5::TrialHit::Back);
    u.tap(x, theme5::trial_top(Size::Big) + 40);
    draw(&mut u, &s);
    assert_eq!(
        (crate::prefs::theme_id().as_str(), u.theme),
        ("cinder", cinder)
    );
    let page = Screen::Settings(Group::Themes);
    assert_eq!(u.screen, page, "to try the next one (#77)");
    // Back is that page too, where it was left, with the theme still on trial.
    u.page_scroll = 40;
    let (x, y) = find(&u, Group::Themes, SetHit::Opt(0, paper));
    u.tap(x, y);
    u.back();
    assert_eq!((&u.screen, u.page_scroll), (&page, 40));
    assert!(u.trial.at.is_some());
    u.end_trial(false);
    assert_eq!((&u.screen, u.page_scroll), (&page, 40), "already there");
    u.page_scroll = 0;
    // The clock: 15 s and it goes back by itself, from wherever the theme was looked at.
    draw(&mut u, &s);
    let (x, y) = find(&u, Group::Themes, SetHit::Opt(0, paper));
    u.tap(x, y);
    u.go(Screen::Library);
    u.trial.at = Some(Instant::now() - Duration::from_secs(16));
    u.tick();
    draw(&mut u, &s);
    assert_eq!(crate::prefs::theme_id(), "cinder", "it went back by itself");
    assert_eq!(u.screen, page);
    // Keep: it stays, and Power's menu offers the way out.
    u.go(Screen::Settings(Group::Themes));
    draw(&mut u, &s);
    let (x, y) = find(&u, Group::Themes, SetHit::Opt(0, paper));
    u.tap(x, y);
    let x = bar(&u, theme5::TrialHit::Keep);
    u.tap(x, theme5::trial_top(Size::Big) + 40);
    draw(&mut u, &s);
    assert!(u.trial.at.is_none());
    assert_eq!(u.screen, Screen::NowPlaying, "kept: it stays in view");
    assert_eq!(
        crate::settings::get("v5_theme").as_deref(),
        Some("paper-soft")
    );
    assert_eq!(crate::settings::get("v5_theme_trial").as_deref(), Some(""));
    assert!(crate::prefs::chosen(&s).tokens.accent.is_some());
    let (rows, _) = crate::prefs::rows(Group::Look, &s, None);
    assert!(
        !rows.iter().any(|r| r.label == "Accent"),
        "Paper brings its own accent"
    );
    let (rows, acts) = crate::prefs::rows(Group::Power2, &s, None);
    assert_eq!(rows[0].sub, "Paper Soft is on");
    assert_eq!(acts[0], crate::prefs::What::UseCinder);
    // Colours: any palette on this theme, and back to its own.
    u.go(Screen::Settings(Group::Colours));
    draw(&mut u, &s);
    let slate = s
        .looks
        .palettes
        .iter()
        .position(|p| p.id == "slate")
        .unwrap();
    let (x, y) = find(&u, Group::Colours, SetHit::Opt(0, slate + 2));
    u.tap(x, y);
    draw(&mut u, &s);
    assert_eq!(crate::prefs::chosen(&s).colours, "Slate");
    assert_eq!(
        u.theme.bg,
        s.looks
            .palette("slate")
            .unwrap()
            .tokens
            .theme(false, Default::default())
            .bg
    );
    let (x, y) = find(&u, Group::Colours, SetHit::Opt(0, 0));
    u.tap(x, y);
    // Use Cinder's theme.
    u.sheet = Some(Sheet::Power);
    draw(&mut u, &s);
    let (rows, _) = crate::prefs::rows(Group::Power2, &s, None);
    let l = cinder_ui::set5::lay_tight(&u.fonts, &u.theme, u.size, &rows);
    let y = (0..800)
        .find(|&y| cinder_ui::sheet5::rows_hit(&rows, &l, 240, y) == Some(Some(SetHit::Row(0))))
        .unwrap();
    u.tap(240, y);
    draw(&mut u, &s);
    assert_eq!(crate::prefs::theme_id(), "cinder");
    assert_eq!(u.theme, cinder);
}

/// Look ▸ Theme at night: tried in Night's colours whatever the hour, kept apart from the day's,
/// in force only in Night; Same as day takes it off.
#[test]
fn night_has_a_theme_of_its_own() {
    use cinder_ui::set5::SetHit;
    let _turn = crate::settings::fresh();
    let s = Arc::new(Snapshot::default());
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    draw(&mut u, &s);
    let day = u.theme;
    let tap = |u: &mut Ui, k| {
        u.go(Screen::Settings(Group::ThemesNight));
        draw(u, &s);
        let want = Some(SetHit::Opt(0, k));
        let (x, y) = (44..720)
            .flat_map(|y| (4..480).step_by(4).map(move |x| (x, y)))
            .find(|&(x, y)| u.set_hit(Group::ThemesNight, x, y) == want)
            .unwrap();
        u.tap(x, y);
        draw(u, &s);
    };
    let at = |id| s.looks.themes.iter().position(|t| t.id == id).unwrap();
    tap(&mut u, at("paper-soft") + 1);
    assert_eq!(u.screen, Screen::NowPlaying);
    assert!(
        u.theme.night,
        "shown as Night will draw it, though it is day"
    );
    assert!(u.np().small);
    u.end_trial(true);
    draw(&mut u, &s);
    assert_eq!(
        (crate::prefs::theme_id().as_str(), u.theme),
        ("cinder", day)
    );
    crate::settings::remember("night_now", "1");
    draw(&mut u, &s);
    assert_eq!(crate::prefs::theme_id(), "paper-soft", "with Night");
    assert_eq!(cinder_ui::look::active().id, "paper-soft");
    // The day's page still names and marks the day's theme.
    assert_eq!(crate::prefs::day_theme_id(), "cinder");
    // Adjust is per theme: Cinder's change does nothing to Night's Paper Soft.
    let _ = crate::settings::set("v5_adj.cinder.np.night_cover", "1");
    assert!(u.np().small);
    let _ = crate::settings::set("v5_adj.paper-soft.np.night_cover", "1");
    assert!(!u.np().small, "Big cover at night");
    crate::settings::remember("night_now", "0");
    draw(&mut u, &s);
    assert_eq!(
        (crate::prefs::theme_id().as_str(), u.theme),
        ("cinder", day)
    );
    tap(&mut u, 0);
    assert_eq!(crate::prefs::night_theme_id(), None);
    assert!(u.trial.at.is_none(), "Same as day needs no trial");
}

/// A start that finds a theme still on trial starts in Cinder's.
#[test]
fn a_stop_mid_trial_starts_in_cinders_theme() {
    let _turn = crate::settings::fresh();
    let dir = std::env::temp_dir().join(format!("app5-trial-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cinder_settings.conf");
    std::fs::write(&path, "volume=10\n").unwrap();
    std::fs::write(
        dir.join("cinder_v5.conf"),
        "v5_theme=ledger\nv5_theme_trial=paper-soft\n",
    )
    .unwrap();
    let c = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
    unsafe { crate::settings::cinder_settings_load(c.as_ptr()) };
    assert_eq!(crate::prefs::theme_id(), "cinder");
    let own = std::fs::read_to_string(dir.join("cinder_v5.conf")).unwrap();
    assert_eq!(own, "v5_theme=cinder\nv5_theme_trial=\nv5_theme_night=\n");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "volume=10\n",
        "v0.4's file untouched"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Back is the step before (owner 12-01): a page opened from Places comes back to Places, and the
/// sheet opens over the screen it was on; a second Back closes it.
/// Seen on the player 12-25: song A's menu ▸ Go to album ▸ song B's menu ▸ Song info, then Back to
/// the start: A's menu came back with B's name, and Unlike or Delete there would have meant B.
#[test]
fn a_menu_back_opens_again_is_still_about_its_own_song() {
    let _turn = crate::settings::fresh();
    let mut u = test_ui();
    let s = Arc::new(scene_tests::snapshot());
    u.draw(&s);
    let (a, b) = (s.library.songs[0].object_id, s.library.songs[1].object_id);
    u.open_actions(a);
    u.act(song_ui::Act::Album);
    u.sheet = None;
    u.open_actions(b);
    u.act(song_ui::Act::Info);
    for (id, screen_back) in [(b, "the album"), (a, "Now Playing")] {
        u.back();
        assert_eq!(
            (u.sheet, u.about),
            (Some(Sheet::Actions), id),
            "{screen_back}"
        );
        u.sheet = None;
    }
}

#[test]
fn back_reopens_the_sheet_a_page_came_from() {
    let _turn = crate::settings::fresh();
    let mut u = test_ui();
    u.sheet = Some(Sheet::Places);
    let y = (0..800).find(|&y| sheet5::places_hit(Size::Big, 5, 6, 0, 20, y) == SheetHit::Item(4));
    u.tap(20, y.unwrap());
    assert_eq!(
        (u.screen.clone(), u.sheet),
        (Screen::Settings(Group::All), None)
    );
    u.input(BTN_BACK);
    assert_eq!(
        (u.screen.clone(), u.sheet),
        (Screen::NowPlaying, Some(Sheet::Places))
    );
    u.input(BTN_BACK);
    assert_eq!((u.screen.clone(), u.sheet), (Screen::NowPlaying, None));
}

/// The Library scrolled down (owner 12-13): the chips and the return bar are gone and rows are in
/// their place, for taps too; a scroll up brings both back; another screen starts with its bar.
#[test]
fn the_bars_leave_as_the_library_scrolls() {
    let _turn = crate::settings::fresh();
    let s = long_library();
    let mut u = test_ui();
    u.go(Screen::Library);
    u.set_view(View::Songs);
    draw(&mut u, &s);
    let hit = |u: &Ui, y| {
        let n = u.lists.order.rows.len();
        lib5::hit(&u.fonts, &u.theme, u.size, &u.lib, n, 200, y)
    };
    let chips = lib5::page_top(u.size) + 10;
    assert!(!matches!(hit(&u, chips), Some(LibHit::Row(_))));
    assert_eq!(hit(&u, 790), Some(LibHit::Return));
    u.drag(400);
    draw(&mut u, &s);
    let row = |h| match h {
        Some(LibHit::Row(k)) => k,
        h => panic!("{h:?} is not a row"),
    };
    for y in chips..790 {
        assert!(
            matches!(row(hit(&u, y + 1)) - row(hit(&u, y)), 0 | 1),
            "{y}"
        );
    }
    u.drag(-100);
    draw(&mut u, &s);
    assert!(!matches!(hit(&u, chips), Some(LibHit::Row(_))));
    assert_eq!(hit(&u, 790), Some(LibHit::Return));
    u.drag(300);
    draw(&mut u, &s);
    assert!(cinder_ui::hide5::bar() > 0);
    u.go(Screen::UpNext);
    draw(&mut u, &s);
    assert_eq!(cinder_ui::hide5::bar(), 0);
}

#[test]
fn an_album_rail_drags_to_both_ends_before_and_after_scrolling() {
    let _turn = crate::settings::fresh();
    let s = held_snap();
    let a = s.library.albums_flat()[0];
    for size in [Size::Big, Size::Huge] {
        let mut u = test_ui();
        u.size = size;
        u.go(Screen::Page(Kind::Album(a.album_id, a.art.clone())));
        draw(&mut u, &s);
        let (x, y, _, h) = cinder_ui::rail5::page_area(size);
        u.page.items = (1..=80).map(|i| Item::Song(i, Some(i as u32))).collect();
        let max = u.page_max();
        assert!(max > h);
        cinder_ui::rail5::set_edge(cinder_ui::rail5::Edge::Off);
        assert!(!u.sbar_begin(x + 10, y + 10), "switched off: the list's");
        cinder_ui::rail5::set_edge(cinder_ui::rail5::Edge::Letters);
        assert!(!u.hide.rail());
        assert!(u.sbar_begin(x + 10, y + h - 1), "with no scroll before");
        assert_eq!((u.page_scroll, u.hide.rail()), (max, true));
        u.sbar_release();
        u.page_scroll = 0;
        u.hide = Default::default();
        u.drag(100);
        assert!(!u.sbar_begin(x - 1, y + 10));
        assert!(!u.sbar_begin(x + 10, y - 1), "leave the header alone");
        assert!(
            u.sbar_begin(x + 10, y),
            "the first pixel of the visible album rail"
        );
        assert_eq!(u.page_scroll, 0);
        u.sbar_track(h / 2);
        assert!((u.page_scroll * 2 - max).abs() <= max / (h - 1) + 2);
        u.sbar_track(h);
        assert_eq!(u.page_scroll, max);
        u.sbar_track(-h);
        assert_eq!(u.page_scroll, 0);
        u.sbar_release();
        u.page.items.clear();
        assert!(!u.sbar_begin(x + 10, y + 10));
    }
}

fn long_library() -> Arc<Snapshot> {
    let mut lib = cinder_ui::Library::sample();
    lib.songs = (0..8).flat_map(|_| lib.songs.clone()).collect();
    lib.prepare_order();
    Arc::new(Snapshot {
        library: Arc::new(lib),
        ..Snapshot::default()
    })
}

/// The A–Z rail (owner 12-01, as v0.4): a tap low on the rail goes to the end of the list, one at
/// the top to the start, a drag from there follows the finger; a tap left of it is a row. Until
/// the list scrolls there is no rail, and a tap on its place is the row's (owner 12-13); a drag
/// from there brings it in at once.
#[test]
fn the_rail_scrolls_the_library() {
    let _turn = crate::settings::fresh();
    let s = long_library();
    let mut u = test_ui();
    u.go(Screen::Library);
    u.set_view(View::Songs);
    draw(&mut u, &s);
    let (ax, ay, _, ah) = cinder_ui::rail5::area(u.size, &u.lib);
    let max = lib5::max_scroll(u.size, &u.lib, u.lists.order.rows.len());
    u.tap(ax + 10, ay + ah / 2);
    assert_eq!((u.lib.scroll_px, u.sheet), (0, Some(Sheet::Actions)));
    u.sheet = None;
    assert!(!u.sbar_begin(ax + 10, ay - 1), "the header's");
    assert!(!u.sbar_begin(ax + 10, ay + ah), "the mini-bar's");
    assert!(!u.hide.rail());
    assert!(u.sbar_begin(ax + 10, ay + ah / 2), "with no scroll before");
    assert!(u.lib.scroll_px > 0 && u.hide.rail());
    assert!(u.toast.on.is_some(), "the letter");
    u.sbar_release();
    (u.lib.scroll_px, u.hide, u.toast.on) = (0, Default::default(), None);
    u.drag(20);
    draw(&mut u, &s);
    u.tap(ax + 10, ay + ah - 2);
    assert!(u.lib.scroll_px > 20, "Z is further down");
    u.tap(ax + 10, ay + 1);
    assert_eq!(u.lib.scroll_px, 0, "# or A is the top");
    assert!(u.sbar_begin(ax + 10, ay + 1));
    u.sbar_track(ah);
    assert!(u.lib.scroll_px > 0 && u.lib.scroll_px <= max);
    u.sbar_release();
    assert!(
        !u.sbar_begin(ax - 40, ay + 1),
        "left of the rail is the list's"
    );
    // The thin bar (a sort that is not by name): dragged, but a tap there is the row's "•••".
    let by = u
        .lib
        .view
        .sorts()
        .iter()
        .position(|s| s.0 == "Recently added");
    u.lib.set_sort(by.unwrap());
    draw(&mut u, &s);
    u.tap(ax + 10, ay + ah / 2);
    assert_eq!((u.lib.scroll_px, u.sheet), (0, Some(Sheet::Actions)));
    u.sheet = None;
    assert!(u.sbar_begin(ax + 10, ay + ah / 2));
    assert!(u.lib.scroll_px > 0);
}

/// No rail to wake: a list that fits, or the Edge bar off, scrolls from the strip as anywhere.
#[test]
fn a_drag_at_the_edge_is_the_lists_without_a_rail() {
    let _turn = crate::settings::fresh();
    let mut u = test_ui();
    u.go(Screen::Library);
    u.set_view(View::Songs);
    let mut lib = cinder_ui::Library::sample();
    lib.songs.truncate(2);
    lib.prepare_order();
    let short = Arc::new(Snapshot {
        library: Arc::new(lib),
        ..Snapshot::default()
    });
    draw(&mut u, &short);
    let (ax, ay, _, ah) = cinder_ui::rail5::area(u.size, &u.lib);
    assert!(!u.sbar_begin(ax + 10, ay + ah / 2), "nothing to scroll");
    draw(&mut u, &long_library());
    cinder_ui::rail5::set_edge(cinder_ui::rail5::Edge::Off);
    assert!(!u.sbar_begin(ax + 10, ay + ah / 2), "switched off");
    assert!(!u.hide.rail());
    cinder_ui::rail5::set_edge(cinder_ui::rail5::Edge::Letters);
    assert!(u.sbar_begin(ax + 10, ay + ah / 2));
}

/// Look ▸ Theme ▸ Adjust (owner 12-03): the chosen tile tapped again opens it, as does its row;
/// Crop there changes Now Playing for that theme alone.
#[test]
fn the_chosen_theme_tapped_again_adjusts_it() {
    use cinder_ui::set5::SetHit;
    let _turn = crate::settings::fresh();
    let s = Arc::new(Snapshot::default());
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    u.go(Screen::Settings(Group::Themes));
    draw(&mut u, &s);
    let find = |u: &Ui, g, want| {
        (44..760)
            .flat_map(|y| (4..480).step_by(4).map(move |x| (x, y)))
            .find(|&(x, y)| u.set_hit(g, x, y) == Some(want))
            .unwrap_or_else(|| panic!("{want:?} is nowhere"))
    };
    let (x, y) = find(&u, Group::Themes, SetHit::Opt(0, 0));
    u.tap(x, y);
    draw(&mut u, &s);
    assert_eq!(
        u.screen,
        Screen::Settings(Group::Adjust),
        "Cinder is in use"
    );
    assert!(u.trial.at.is_none(), "nothing on trial");
    assert!(!u.np().crop);
    let (_, acts) = u.set_rows(Group::Adjust);
    let cover = acts
        .iter()
        .position(|w| *w == crate::prefs::What::Adjust(Some(crate::adjust::Key::Cover), false))
        .unwrap();
    let (x, y) = find(&u, Group::Adjust, SetHit::Opt(cover, 1));
    u.tap(x, y);
    draw(&mut u, &s);
    assert!(u.np().crop, "Crop, for Cinder");
    assert_eq!(
        crate::settings::get("v5_adj.cinder.np.cover").as_deref(),
        Some("1")
    );
    // The row under the tiles opens the same page.
    u.go(Screen::Settings(Group::Themes));
    draw(&mut u, &s);
    let (_, acts) = u.set_rows(Group::Themes);
    let row = acts
        .iter()
        .position(|w| *w == crate::prefs::What::Open(Group::Adjust))
        .unwrap();
    let (x, y) = find(&u, Group::Themes, SetHit::Row(row));
    u.tap(x, y);
    assert_eq!(u.screen, Screen::Settings(Group::Adjust));
}

fn held_snap() -> Arc<Snapshot> {
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let files = crate::backend::Files {
        path: lib
            .songs
            .iter()
            .map(|r| (r.object_id, format!("/m/{}", r.object_id)))
            .collect(),
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        ..Snapshot::default()
    })
}

/// A hold on a song row (a Songs row, a page's song) opens that song's actions; elsewhere it
/// answers None and changes nothing: a header, Now Playing, a sheet open, locked.
#[test]
fn a_hold_on_a_song_row_opens_its_actions() {
    let _turn = crate::settings::fresh();
    let s = held_snap();
    let mut u = test_ui();
    assert_eq!(u.hold(240, 300), None, "Now Playing");
    u.go(Screen::Library);
    draw(&mut u, &s);
    assert_eq!(u.hold(240, 20), None, "the status bar");
    let (x, y) = (0..800)
        .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
        .find(|&(x, y)| {
            matches!(
                lib5::hit(
                    &u.fonts,
                    &u.theme,
                    u.size,
                    &u.lib,
                    u.lists.order.rows.len(),
                    x,
                    y
                ),
                Some(LibHit::Row(0))
            )
        })
        .unwrap();
    u.locked = true;
    assert_eq!(u.hold(x, y), None, "locked");
    u.locked = false;
    assert_eq!(u.hold(x, y), Some(ACT_NONE));
    assert_eq!(u.sheet, Some(Sheet::Actions));
    assert_eq!(u.about, s.library.songs[u.lists.order.rows[0]].object_id);
    assert_eq!(u.hold(x, y), None, "a sheet is open");
    u.sheet = None;
    // A song's page.
    let r = s.library.songs[0].clone();
    u.go(Screen::Page(pages::album_of(&r)));
    draw(&mut u, &s);
    let (x, y, id) = (0..800)
        .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
        .find_map(|(x, y)| match u.page_hit(x, y)? {
            PageHit::Item(i) => match u.page.items[i] {
                Item::Song(id, _) => Some((x, y, id)),
                _ => None,
            },
            _ => None,
        })
        .unwrap();
    assert_eq!(u.hold(x, y), Some(ACT_NONE));
    assert_eq!((u.sheet, u.about), (Some(Sheet::Actions), id));
    u.sheet = None;
    // A search result, keys down.
    u.go(Screen::Search);
    u.typing.typed.text = s.library.songs[2].title.to_lowercase();
    u.typing.typed.keys = false;
    draw(&mut u, &s);
    let song = cinder_ui::search::Hit::Song(2);
    let (x, y) = (0..800)
        .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
        .find(|&(x, y)| {
            let hit = cinder_ui::type5::hit(u.size, &u.typing.typed, &u.typing.found.1, 0, x, y);
            matches!(hit, Some(cinder_ui::type5::TypeHit::Row(i)) if u.typing.found.1[i] == song)
        })
        .unwrap();
    assert_eq!(u.hold(x, y), Some(ACT_NONE));
    assert_eq!(
        (u.sheet, u.about),
        (Some(Sheet::Actions), s.library.songs[2].object_id)
    );
}

/// A held Up Next row lifted where it was opens its actions; held and moved it reorders.
#[test]
fn a_held_up_next_row_opens_actions_unless_it_moves() {
    let _turn = crate::settings::fresh();
    let s = held_snap();
    let mut u = test_ui();
    let ids: Vec<i64> = s.library.songs.iter().map(|r| r.object_id).collect();
    assert!(ids.len() > 4);
    u.q().play(&ids, 1, &s.files);
    u.go(Screen::UpNext);
    draw(&mut u, &s);
    let (x, y) = (44..800)
        .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
        .find(|&(x, y)| u.up_hit(x, y) == Some(UpHit::Row(0)))
        .unwrap();
    assert!(u.reorder_begin(x, y, true));
    u.reorder_release();
    assert_eq!((u.sheet, u.about), (Some(Sheet::Actions), ids[2]));
    assert_eq!(u.q().next()[0], ids[2], "nothing moved");
    u.sheet = None;
    // A grip drag that ends where it began does nothing new.
    assert!(u.reorder_begin(x.min(20), y, false) || u.reorder_begin(x, y, true));
    u.up.held = false;
    u.reorder_release();
    assert_eq!(u.sheet, None);
    // Held and moved: it reorders and opens nothing.
    assert!(u.reorder_begin(x, y, true));
    u.reorder_track(88);
    draw(&mut u, &s);
    u.reorder_release();
    assert_eq!(u.sheet, None);
    assert_eq!(u.q().next()[..2], [ids[3], ids[2]]);
}

/// Up Next opens on the playing song with the history above it, and Folders leaves Places when
/// Settings > Library > Folders is off.
#[test]
fn up_next_opens_on_now_and_folders_can_go() {
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let ids: Vec<i64> = lib.songs.iter().map(|r| r.object_id).collect();
    let files = crate::backend::Files {
        path: ids.iter().map(|i| (*i, format!("/m/{i}"))).collect(),
        song: ids.iter().enumerate().map(|(k, i)| (*i, k)).collect(),
        ..Default::default()
    };
    let s = Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    u.q().play(&ids, 3, &s.files);
    u.q().hist = ids[..3].to_vec();
    u.go(Screen::UpNext);
    draw(&mut u, &s);
    let hist = u.with_up(|v| v.home());
    assert!(hist > 0, "three songs above");
    assert_eq!(u.up.scroll, hist, "opens at Now Playing");
    assert!(
        places_list().iter().any(|l| l.2 == Go::Folders),
        "on by default"
    );
    let _ = crate::settings::set("v5_folders", "0");
    assert!(places_list().iter().all(|l| l.2 != Go::Folders));
}

/// A smart playlist opens as one: its rules in words, "Rules" in place of "Edit" (which opens the
/// rules page, where a pick changes what matches), and Type: Smart on its info.
#[test]
fn a_smart_playlist_opens_with_rules() {
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let files = crate::backend::Files {
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    let view = cinder_ui::views::SavedView::new("Fresh");
    let id = view.id();
    let smart = cinder_ui::model::PlaylistRow {
        id,
        name: "Fresh".into(),
        smart: true,
        rules: "Added in the last 30 days".into(),
        tracks: 3,
        track_list: lib.songs[..3].to_vec(),
        ..Default::default()
    };
    let s = Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        playlists: Arc::new(vec![smart]),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    u.go(Screen::Page(Kind::Playlist(id)));
    draw(&mut u, &s);
    assert_eq!(u.page.head, "Smart playlist");
    assert_eq!(u.page.sub, "Added in the last 30 days");
    assert_eq!(
        u.page.acts,
        [Do::Play, Do::Shuffle, Do::Next, Do::Later, Do::Edit]
    );
    assert_eq!(u.page.chips[4].word, "Rules");
    u.go(Screen::Page(Kind::PlaylistInfo(id)));
    draw(&mut u, &s);
    let ty = u.page.items.iter().find_map(|i| match i {
        Item::Field("Type", v) => Some(v.as_str()),
        _ => None,
    });
    assert_eq!(ty, Some("Smart"));
    // The Rules button opens the rules page.
    u.back();
    draw(&mut u, &s);
    let at = page_button(&u, Do::Edit);
    u.tap(at.0, at.1);
    assert_eq!(u.screen, Screen::Rules);
    assert_eq!(u.rules.old, None, "the file has no such view on this host");
    // A pick on it changes the rules; Save keeps them.
    u.rules.view = view;
    draw(&mut u, &s);
    let (rows, _) = crate::smart::rows(&u.rules);
    let l = cinder_ui::set5::lay(&u.fonts, &u.theme, u.size, &rows);
    let hit = (0..800)
        .flat_map(|y| (4..480).step_by(4).map(move |x| (x, y)))
        .find(|&(x, y)| {
            let h = cinder_ui::set5::hit(u.size, &rows, &l, 0, x, y);
            h == Some(cinder_ui::set5::SetHit::Opt(1, 2))
        })
        .unwrap();
    u.tap(hit.0, hit.1);
    assert_eq!(u.rules.view.summary(), "Added in the last 30 days");
    // Save is the last row: scroll down to it, as a person would.
    let save = rows.len() - 1;
    let (sc, x, y) = (0..2000)
        .step_by(20)
        .flat_map(|sc| (0..800).step_by(4).map(move |y| (sc, 240, y)))
        .find(|&(sc, x, y)| {
            cinder_ui::set5::hit(u.size, &rows, &l, sc, x, y)
                == Some(cinder_ui::set5::SetHit::Row(save))
        })
        .expect("Save can be reached");
    u.page_scroll = sc;
    u.tap(x, y);
    assert!(
        u.cmds
            .iter()
            .any(|c| matches!(c, Cmd::View(v, None) if v.name == "Fresh")),
        "Save sends the rules; screen {:?}, rules hit {:?}",
        u.screen,
        cinder_ui::set5::hit(u.size, &rows, &l, sc, x, y)
    );
}

/// The playing song tapped in a list plays on: no action while it plays, ▶ when it is paused.
#[test]
fn tapping_the_playing_song_does_not_restart_it() {
    let _turn = crate::settings::fresh();
    let files = crate::backend::Files {
        path: (1..=5).map(|i| (i, format!("/m/{i}"))).collect(),
        ..Default::default()
    };
    let mut u = test_ui();
    u.snap = Arc::new(Snapshot {
        files: Arc::new(files),
        playing: true,
        ..Snapshot::default()
    });
    assert_eq!(u.play(&[1, 2, 3], 1), ACT_PLAY_INDEX);
    assert_eq!(u.play(&[4, 2, 5], 1), ACT_NONE, "plays on");
    assert_eq!(u.q().list, [4, 2, 5]);
    // The toast's Undo puts the album back, the song still playing.
    let (rev, bot) = (u.q().shelf_rev, u.toast_bot());
    assert!(u.toast.undo);
    assert_eq!(u.tap(400, bot - 40), ACT_NONE);
    let idx = u.q().idx;
    assert_eq!((u.q().list.clone(), idx), (vec![1, 2, 3], 1));
    assert!(u.toast.on.is_none() && u.q().shelf_rev > rev);
    assert!(!u.q().can_undo(), "once");
    assert_eq!(u.q().list, [1, 2, 3]);
    u.snap = Arc::new(Snapshot {
        playing: false,
        ..(*u.snap).clone()
    });
    assert_eq!(u.play(&[2, 3], 0), ACT_PLAYPAUSE, "paused: it plays");
    assert_eq!(u.play(&[3, 4], 0), ACT_PLAY_INDEX, "another song starts");
}

/// The playing song tapped in the place it plays from: Up Next stays exactly as it is, and says
/// nothing (owner, 12-26). It was rebuilt from the album, undoing whatever was queued or moved.
#[test]
fn tapping_the_playing_song_where_it_plays_leaves_up_next_alone() {
    let _turn = crate::settings::fresh();
    let files = Arc::new(crate::backend::Files {
        path: (1..=9).map(|i| (i, format!("/m/{i}"))).collect(),
        ..Default::default()
    });
    let mut u = test_ui();
    let snap = |playing| {
        Arc::new(Snapshot {
            files: files.clone(),
            playing,
            ..Snapshot::default()
        })
    };
    let album = |n: i64| Screen::Page(Kind::Album(n, String::new()));
    u.snap = snap(true);
    u.screen = album(1);
    assert_eq!(
        u.play_row(&[1, 2, 3, 4], 1),
        ACT_PLAY_INDEX,
        "a new song starts"
    );
    u.toast.on = None;
    let same = |u: &mut Ui, ids: &[i64], at: usize, act: i32, why: &str| {
        let now = |u: &Ui| {
            let q = u.q();
            (q.list.clone(), q.idx, q.rev)
        };
        let was = now(u);
        assert_eq!(u.play_row(ids, at), act, "{why}");
        assert_eq!(now(u), was, "{why}");
        assert!(u.toast.on.is_none(), "{why}: says nothing");
    };
    same(&mut u, &[1, 2, 3, 4], 1, ACT_NONE, "untouched");
    u.q().insert(&[8, 9], true);
    same(&mut u, &[1, 2, 3, 4], 1, ACT_NONE, "songs queued");
    u.q().toggle_shuffle();
    same(&mut u, &[1, 2, 3, 4], 1, ACT_NONE, "shuffled");
    same(
        &mut u,
        &[4, 3, 2, 1],
        2,
        ACT_NONE,
        "the page sorted another way",
    );
    u.snap = snap(false);
    same(&mut u, &[1, 2, 3, 4], 1, ACT_PLAYPAUSE, "paused: it plays");
    // Kept over a restart: the first ▶ resumes this very list.
    let seq = crate::resume::encode(&u.q());
    let saved = crate::resume::parse(&seq, "track=2\npos=61000\n");
    u.q().restore(saved);
    same(&mut u, &[1, 2, 3, 4], 1, ACT_PLAYPAUSE, "after a restart");
    // FM or a server has the output: the song starts again from where it was.
    u.live.0 = cinder_ui::live::FM;
    u.q().moved_to(61_000);
    let list = u.q().list.clone();
    assert_eq!(u.play_row(&[1, 2, 3, 4], 1), ACT_PLAY_INDEX);
    assert_eq!(u.q().list, list);
    assert_eq!(u.q().take_seek(), 61_000);
    u.live.0 = 0;
    // Another place, or the same one showing other songs, is another list, as before.
    u.snap = snap(true);
    u.q().toggle_shuffle();
    u.screen = album(2);
    assert_eq!(u.play_row(&[7, 2, 5], 1), ACT_NONE);
    assert_eq!(u.q().list, [7, 2, 5]);
    u.screen = Screen::Search;
    u.play_row(&[2, 3], 0);
    assert_eq!(u.q().list, [2, 3]);
    u.play_row(&[6, 2, 4], 1);
    assert_eq!(u.q().list, [6, 2, 4], "other words in Search");
}

/// Controls' swipes on Now Playing: up opens the Shelf unless told otherwise, down is off, and a
/// short drag is not a swipe.
#[test]
fn now_playings_swipes_open_what_controls_picked() {
    let _turn = crate::settings::fresh();
    let mut u = test_ui();
    assert_eq!(u.np_swipe(-79), None, "too short");
    assert_eq!(u.np_swipe(200), None, "down is off");
    assert!(u.np_swipe(-200).is_some() && u.sheet == Some(Sheet::Shelf));
    u.sheet = None;
    let _ = crate::settings::set("np_swipe_up", "upnext");
    let _ = crate::settings::set("np_swipe_down", "menu");
    assert!(u.np_swipe(-200).is_some() && u.screen == Screen::UpNext);
    u.screen = Screen::NowPlaying;
    assert!(u.np_swipe(200).is_some() && u.sheet == Some(Sheet::Places));
}

/// Every place v0.4's swipes could open (#51), up and down, and Bluetooth asks the shell for the
/// paired list as its other doors do.
#[test]
fn a_swipe_opens_every_place_v04s_did() {
    let _turn = crate::settings::fresh();
    let bt = Some(crate::bt::opened(crate::bt::Page::Main));
    for (key, dy) in [("np_swipe_up", -200), ("np_swipe_down", 200)] {
        for (word, to, act) in [
            ("sound", Screen::Sound(crate::sound::Page::Main), Some(0)),
            ("eq", Screen::Sound(crate::sound::Page::Eq), Some(0)),
            ("upnext", Screen::UpNext, Some(0)),
            ("bluetooth", Screen::Bt(crate::bt::Page::Main), bt),
            ("library", Screen::Library, Some(0)),
            ("folders", Screen::Library, Some(0)),
        ] {
            let mut u = test_ui();
            let _ = crate::settings::set(key, word);
            assert_eq!((u.np_swipe(dy), &u.screen), (act, &to), "{key}={word}");
            assert_eq!(u.lib.view == View::Folders, word == "folders");
        }
    }
}

/// The Library's picker lists Audiobooks (#76) while they are on, and opens their screen.
#[test]
fn the_librarys_picker_opens_audiobooks() {
    use std::sync::atomic::Ordering::SeqCst;
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _turn = crate::settings::fresh();
    let was = crate::books::ON.swap(true, SeqCst);
    let mut u = test_ui();
    u.go(Screen::Library);
    u.sheet = Some(Sheet::Views);
    let n = Ui::picker(&u.lib).len();
    let y = (0..800)
        .find(|&y| sheet5::sort_hit(u.size, n, false, 240, y) == SheetHit::Item(n - 1))
        .unwrap();
    u.tap(240, y);
    crate::books::ON.store(was, SeqCst);
    assert_eq!((&u.screen, u.sheet), (&Screen::Books, None));
    u.back();
    assert_eq!(u.screen, Screen::Library);
}

/// Delete on Song info and Album info: absent while the switch is off; the first tap arms it, the
/// second sends the files to the backend (nothing is touched here), goes back and clears the
/// songs from Up Next; the first tap lapses after 3 s.
#[test]
fn delete_asks_twice_and_the_ask_lapses() {
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let a = lib.albums_flat()[0].clone();
    let ids: Vec<i64> = a.track_list.iter().map(|t| t.object_id).collect();
    let files = crate::backend::Files {
        song: crate::backend::rows_of(&lib),
        path: ids
            .iter()
            .map(|id| (*id, format!("/fake/{id}.flac")))
            .collect(),
        ..Default::default()
    };
    let s = Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    // From the album's own menu, as a finger gets there.
    u.sheet = Some(Sheet::Actions);
    u.go(Screen::Library);
    u.sheet = Some(Sheet::Item);
    u.go(Screen::Page(Kind::AlbumInfo(a.album_id, a.art.clone())));
    u.sheet = None;
    draw(&mut u, &s);
    let has = |u: &Ui| u.page.items.iter().any(|i| matches!(i, Item::Delete(_)));
    assert!(!has(&u), "off by default");

    let _ = crate::settings::set("delete_music", "1");
    draw(&mut u, &s);
    let label = |u: &Ui| match u.page.items.last() {
        Some(Item::Delete(w)) => w.clone(),
        _ => String::new(),
    };
    assert_eq!(label(&u), "Delete the album from the player");
    let button = |u: &mut Ui| {
        u.page_scroll = u.page_max();
        (4..480)
            .flat_map(|x| (44..800).step_by(4).map(move |y| (x, y)))
            .find(|&(x, y)| {
                matches!(u.page_hit(x, y), Some(PageHit::Item(i)) if matches!(u.page.items[i], Item::Delete(_)))
            })
            .expect("the button can be tapped")
    };
    let (x, y) = button(&mut u);
    u.q().insert(&ids, false);
    assert_eq!(u.tap(x, y), ACT_NONE);
    draw(&mut u, &s);
    assert_eq!(
        label(&u),
        cinder_ui::ui_format!("Tap again to delete {n} songs", n = ids.len())
    );
    assert!(!u.cmds.iter().any(|c| matches!(c, Cmd::Delete(..))));

    // Three seconds on, it asks again from the top.
    u.del = Instant::now().checked_sub(Duration::from_secs(4));
    u.tick();
    draw(&mut u, &s);
    assert_eq!(label(&u), "Delete the album from the player");

    let (x, y) = button(&mut u);
    u.tap(x, y);
    u.tap(x, y);
    assert_eq!(u.sheet, None, "not back on the menu of what is gone");
    let sent: Vec<_> = u
        .cmds
        .iter()
        .filter_map(|c| match c {
            Cmd::Delete(p, t) => Some((p.clone(), t.clone())),
            _ => None,
        })
        .collect();
    let want: Vec<String> = ids.iter().map(|id| format!("/fake/{id}.flac")).collect();
    assert_eq!(sent, [(want, a.name.clone())]);
    assert_eq!(u.screen, Screen::Library, "one screen back");
    u.back();
    assert_eq!((&u.screen, u.sheet), (&Screen::NowPlaying, None));
    assert!(u.q().next().is_empty(), "out of Up Next");

    // A song: the file's words, then the count is not in them.
    let one = ids[0];
    u.go(Screen::Page(Kind::Info(one)));
    draw(&mut u, &s);
    assert_eq!(label(&u), "Delete from the player");
    let (x, y) = button(&mut u);
    u.tap(x, y);
    draw(&mut u, &s);
    assert_eq!(label(&u), "Tap again to delete the file");
}

/// Wi-Fi: no tile where it is not installed; where it is, the tile opens the page, the switch
/// asks the shell, Join on a locked network types the password and it reaches the shell once in
/// v0.4's format, and Forget asks twice. Status and scan text is v0.4's (`cinder-ui` nav tests).
#[test]
fn wifi_pages_switch_join_and_forget() {
    let _turn = crate::settings::fresh();
    crate::wifi::reset();
    let s = Arc::new(Snapshot::default());
    let mut u = test_ui();
    // Not installed: five tiles, and Wi-Fi is not among them.
    assert!(!super::tiles().iter().any(|t| t.2 == Go::Wifi));
    crate::wifi::cinder_set_wifi_installed(1);
    assert_eq!(super::tiles().iter().position(|t| t.2 == Go::Wifi), Some(4));
    unsafe { crate::wifi::cinder_set_wifi_status(c"state=off\n".as_ptr(), c"".as_ptr()) };
    u.sheet = Some(Sheet::Places);
    let at = (0..480)
        .step_by(20)
        .flat_map(|x| (0..800).step_by(10).map(move |y| (x, y)))
        .find(|&(x, y)| sheet5::places_hit(Size::Big, 6, 6, 0, x, y) == SheetHit::Item(4));
    let (x, y) = at.expect("a Wi-Fi tile");
    u.tap(x, y);
    assert_eq!(u.screen, Screen::Wifi(crate::wifi::Page::Main));
    draw(&mut u, &s);
    // Off: the switch row is the first row; a tap on it asks for ON.
    let (rows, actions) = u.wifi_rows(crate::wifi::Page::Main);
    assert_eq!(rows[0].kind, cinder_ui::set5::Kind::Toggle(false));
    assert_eq!(actions[0], crate::wifi::Do::Switch);
    assert!(actions.contains(&crate::wifi::Do::Open(crate::wifi::Page::Options)));
    assert!(!actions.contains(&crate::wifi::Do::Tile));
    let y = cinder_ui::set5::top(u.size) + 20;
    assert_eq!(u.tap(240, y), crate::wifi::ACT_ON);
    unsafe {
        crate::wifi::cinder_set_wifi_status(c"state=connected\nssid=6162\n".as_ptr(), c"".as_ptr())
    };
    unsafe { crate::wifi::cinder_set_wifi_scan(c"-50\twpa2\t6162\n-60\twpa2\t6364\n".as_ptr()) };
    let act = u.open_wifi(crate::wifi::Page::Networks);
    assert_eq!(act, 0, "it has been looked at");
    draw(&mut u, &s);
    let (_, acts) = u.wifi_rows(crate::wifi::Page::Networks);
    // The first card is the first row, 80 px or more.
    let first = cinder_ui::set5::top(u.size) + 20;
    // Forget asks twice.
    assert_eq!(acts[0], crate::wifi::Do::Forget(0));
    assert_eq!(u.tap(240, first), ACT_NONE);
    assert!(u.sure.is_some());
    assert_eq!(u.tap(240, first), crate::wifi::ACT_FORGET);
    // Join the locked one: the keyboard opens, and the password goes once.
    unsafe { crate::wifi::cinder_set_wifi_status(c"state=on\n".as_ptr(), c"".as_ptr()) };
    unsafe { crate::wifi::cinder_set_wifi_scan(c"-50\twpa2\t6162\n".as_ptr()) };
    assert_eq!(u.tap(240, first), ACT_NONE);
    assert_eq!(u.screen, Screen::Name(Naming::WifiPassword(b"ab".to_vec())));
    u.typing.typed.text = "pw".into();
    let key = cinder_ui::keyboard::Key::Done;
    let (x, y) = (0..480)
        .flat_map(|x| (0..800).map(move |y| (x, y)))
        .find(|&(x, y)| {
            cinder_ui::type5::hit(u.size, &u.typing.typed, &[], 0, x, y)
                == Some(cinder_ui::type5::TypeHit::Key(key))
        })
        .unwrap();
    assert_eq!(u.tap(x, y), crate::wifi::ACT_JOIN);
    let mut buf = [0u8; 64];
    let n = unsafe { crate::wifi::cinder_take_wifi_join(buf.as_mut_ptr(), 64) };
    assert_eq!(&buf[..n as usize], b"ab\npw\n");
    assert_eq!(u.screen, Screen::Wifi(crate::wifi::Page::Networks));
    crate::wifi::reset();
}

/// Whatever makes the sound is what Now Playing, the lock screen and the return bar say (owner
/// 12-13): FM and USB-DAC take the song's place, and the song is there again after.
#[test]
fn now_playing_says_what_is_heard() {
    use cinder_ui::live::{FM, USB_DAC};
    let _turn = crate::settings::fresh();
    crate::settings::keep("fm_khz", "97300");
    crate::settings::keep("fm_stations", "88100,97300,104900");
    let mut s = (*held_snap()).clone();
    let id = s.library.songs[0].object_id;
    let song = Want {
        slot: Slot::Now,
        song: id,
        edge: 480,
    };
    let img = cinder_ui::art::gradient_image(&cinder_ui::theme::Theme::day(), 480, 480, "a", 1.0);
    (s.title, s.now_id, s.total_ms) = ("Atlas Hands".into(), Some(id), 200_000);
    s.covers[0] = Some((song, Arc::new(img)));
    let s = Arc::new(s);
    let mut u = test_ui();
    draw(&mut u, &s);
    assert_eq!(u.snap.title, "Atlas Hands");
    let with_song = u.canvas.buf.clone();

    u.set_live((FM, true));
    assert!(u.dirty, "a change repaints");
    draw(&mut u, &s);
    assert_ne!(u.canvas.buf, with_song);
    let words = |u: &Ui| {
        let s = &u.snap;
        [&s.title, &s.artist, &s.badge, &s.elapsed, &s.remaining].map(|w| w.clone())
    };
    assert_eq!(words(&u), ["97.3 MHz", "FM radio", "FM", "LIVE", "P2"]);
    assert!(u.snap.playing && u.snap.now_id.is_none());
    let l = np5::layout(BIG, false, 4);
    let at = |h| l.at(h).unwrap().centre();
    assert!(!u.scrub_hit(l.rail.x0 + 50, l.rail.y), "nowhere to seek");
    // Next and back step round the saved stations; play/pause is the shell's, never a new list.
    assert_eq!(u.tap(at(Hit::Next).0, at(Hit::Next).1), crate::fm::ACT_TUNE);
    assert_eq!(crate::fm::khz(), 104_900);
    assert_eq!(u.input(BTN_NEXT), crate::fm::ACT_TUNE);
    assert_eq!(crate::fm::khz(), 88_100, "round the end");
    assert_eq!(u.swipe(1, 240, 200), crate::fm::ACT_TUNE);
    assert_eq!(crate::fm::khz(), 104_900, "and back round it");
    assert_eq!(u.input(BTN_PLAY), ACT_PLAYPAUSE);
    crate::settings::keep("fm_stations", "");
    assert_eq!(u.input(BTN_NEXT), ACT_NONE, "no stations, nowhere to go");
    u.tap(at(Hit::Info).0, at(Hit::Info).1);
    assert_eq!(u.screen, Screen::Fm, "the title opens the radio");
    u.back();

    // The song that was paused, tapped: it starts again at its place, FM or not.
    u.snap = crate::live::view(&s, (FM, true));
    u.q().play(&[id], 0, &s.files);
    u.q().moved_to(61_000);
    assert_eq!(u.play(&[id], 0), ACT_PLAY_INDEX);
    assert_eq!((pending(&u).0.len(), u.q().take_seek()), (1, 61_000));

    u.set_live((USB_DAC, true));
    draw(&mut u, &s);
    assert_eq!(u.snap.title, "From the PC");
    assert_eq!(u.snap.artist, "USB-DAC");
    assert_eq!(u.input(BTN_NEXT), ACT_NEXT, "the shell drops it");

    u.set_live((0, false));
    draw(&mut u, &s);
    assert_eq!(
        (u.snap.title.as_str(), u.snap.now_id),
        ("Atlas Hands", Some(id))
    );
    // Not the pictures in `assert_eq!`: it would print both. Under the status bar: its radios and busy
    // ring are the process's, and the tests beside this one switch them.
    let bar = 480 * cinder_ui::chrome::BAR5_H as usize;
    let off = (bar..with_song.len()).filter(|&i| u.canvas.buf[i] != with_song[i]);
    let off: Vec<_> = off.map(|i| (i % 480, i / 480)).collect();
    assert_eq!(
        off.first(),
        None,
        "the song and its cover are back, {:?}",
        off.last()
    );

    // A file the library does not have must not wear the last song's cover.
    let alone = Arc::new(Snapshot {
        now_id: None,
        ..(*s).clone()
    });
    draw(&mut u, &alone);
    assert_ne!(u.canvas.buf, with_song);
}

/// The title on Now Playing leads to the screen of what makes the sound; a source with none stays.
#[test]
fn the_title_opens_the_screen_of_its_source() {
    use crate::wifi::Page as W;
    use cinder_ui::live::{AIRPLAY, FM, RADIO, RECEIVER, USB_DAC};
    let _turn = crate::settings::fresh();
    crate::servers::reset();
    let s = Arc::new(Snapshot::default());
    let l = np5::layout(BIG, false, 4);
    let (x, y) = l.at(Hit::Info).unwrap().centre();
    let mut u = test_ui();
    let title = |u: &mut Ui| {
        u.go(Screen::NowPlaying);
        draw(u, &s);
        u.tap(x, y);
        u.screen.clone()
    };
    for (kind, to) in [
        (FM, Screen::Fm),
        (USB_DAC, Screen::UsbDac),
        (RADIO, Screen::Wifi(W::Radio)),
        (AIRPLAY, Screen::Wifi(W::AirPlay)),
        (RECEIVER, Screen::Bt(crate::bt::Page::Receiver)),
    ] {
        u.set_live((kind, true));
        assert_eq!(title(&mut u), to);
    }
    u.set_live((0, false));
    // A server's song: the deepest folder open, or the servers when none is.
    let song = cinder_core::media::Entry::Song(cinder_core::media::Song {
        url: "http://s/1".into(),
        ..Default::default()
    });
    assert!(cinder_core::media::play_from(&[song], 0));
    assert_eq!(title(&mut u), Screen::Wifi(W::Servers));
    crate::servers::fake_levels(2);
    assert_eq!(title(&mut u), Screen::Wifi(W::Folder(2)));
    crate::servers::reset();
}

/// Sound ▸ Presets by hand: the sound as it is gets a name, its tile lights, and Delete asks first.
#[test]
fn a_preset_is_named_loaded_and_deleted() {
    use crate::presets::{word, Act as Kept};
    use crate::sound::{self, Do, Page};
    let _turn = crate::settings::fresh();
    crate::settings::keep("jack_eq", "10band");
    crate::settings::keep("eq", "8,0,0,0,0,0,0,0,0,0");
    let s = held_snap();
    let mut u = test_ui();
    u.go(Screen::Sound(Page::Main));
    // Tap option `k` of the row that does `want`, scrolled into view.
    let tap = |u: &mut Ui, want: Do, k: usize| {
        use cinder_ui::set5::{hit, lay, SetHit};
        u.page_scroll = 0;
        draw(u, &s);
        let Screen::Sound(p) = u.screen else { panic!() };
        let (rows, acts) = sound::rows(p);
        let i = acts.iter().position(|a| *a == want).unwrap();
        let l = lay(&u.fonts, &u.theme, u.size, &rows);
        u.page_scroll = (l.row_y(i).unwrap().0 - 100).clamp(0, l.max_scroll(u.size));
        let at = (44..740).flat_map(|y| (8..480).step_by(8).map(move |x| (x, y)));
        let is = |h| h == Some(SetHit::Row(i)) && k == 0 || h == Some(SetHit::Opt(i, k));
        let mut at = at.filter(|&(x, y)| is(hit(u.size, &rows, &l, u.page_scroll, x, y)));
        let (x, y) = at.next().unwrap();
        u.tap(x, y)
    };
    tap(&mut u, Do::Open(Page::Presets), 0);
    tap(&mut u, Do::Kept(Kept::Save), 0);
    assert_eq!(u.screen, Screen::Name(Naming::Sound(true)));
    assert_eq!(u.typing.typed.text, "Preset 1");
    u.typing.typed.text = "Bass".into();
    let done = (468..800)
        .step_by(8)
        .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
        .find(|&(x, y)| {
            let k = cinder_ui::keyboard5::hit(u.size, u.typing.typed.page, x, y);
            k == Some(cinder_ui::keyboard::Key::Done)
        });
    let (x, y) = done.unwrap();
    u.tap(x, y);
    assert_eq!(u.screen, Screen::Sound(Page::Presets));
    assert_eq!(word(), "Bass");
    // A change is a sound of its own; the tile brings the saved one back.
    crate::settings::keep("eq", "2,0,0,0,0,0,0,0,0,0");
    assert_eq!(word(), "");
    assert_eq!(tap(&mut u, Do::Kept(Kept::Load), 0), sound::ACT_SOUND);
    assert_eq!(word(), "Bass");
    let kept = u.canvas.buf.clone();
    tap(&mut u, Do::Kept(Kept::Delete), 0);
    assert_eq!(word(), "Bass", "the first tap asks");
    draw(&mut u, &s);
    assert_ne!(u.canvas.buf, kept);
    tap(&mut u, Do::Kept(Kept::Rename), 0);
    u.back();
    tap(&mut u, Do::Kept(Kept::Delete), 0);
    tap(&mut u, Do::Kept(Kept::Delete), 0);
    let (_, acts) = sound::rows(Page::Presets);
    assert!(acts.contains(&Do::Kept(Kept::Save)), "{acts:?}");
    assert!(!acts.contains(&Do::Kept(Kept::Load)));
}

/// The first (x, y) on screen where `hit` says `want`.
fn find_at(hit: impl Fn(i32, i32) -> bool) -> (i32, i32) {
    (0..800)
        .flat_map(|y| (4..480).step_by(8).map(move |x| (x, y)))
        .find(|&(x, y)| hit(x, y))
        .unwrap()
}

#[test]
fn swipe_choice_controls_both_slide_and_insertion() {
    let _turn = crate::settings::fresh();
    let s = held_snap();
    let (rows, acts) = crate::prefs::rows(Group::Library, &s, None);
    let choice = acts[rows.iter().position(|r| r.label == "Swipe a row").unwrap()];
    for (mode, dir, next) in [
        (0, 1, false),
        (0, -1, true),
        (1, 1, true),
        (1, -1, false),
        (2, 1, false),
        (2, -1, false),
    ] {
        crate::prefs::choose(choice, mode, &s);
        let mut u = test_ui();
        u.go(Screen::Library);
        draw(&mut u, &s);
        let id = s.library.songs[u.lists.order.rows[0]].object_id;
        let mut expected = vec![-1, -2];
        u.q().list = expected.clone();
        let y = (0..800)
            .find(|&y| {
                lib5::hit(
                    &u.fonts,
                    &u.theme,
                    u.size,
                    &u.lib,
                    u.lists.order.rows.len(),
                    240,
                    y,
                ) == Some(LibHit::Row(0))
            })
            .unwrap();
        assert_eq!(u.swipe_track(dir * 85, y), mode != 2);
        u.swipe(dir, 240, y);
        u.swipe_release();
        if mode != 2 {
            expected.insert(if next { 1 } else { 2 }, id);
        }
        assert_eq!(u.q().list, expected);
        assert_eq!(u.fx_note().is_some(), mode != 2);
    }
}

#[test]
fn night_rows_remove_only_left_and_undo_restores_the_queue() {
    let _turn = crate::settings::fresh();
    let s = held_snap();
    let ids: Vec<_> = s
        .library
        .songs
        .iter()
        .take(3)
        .map(|r| r.object_id)
        .collect();
    let _ = crate::settings::set("v5_adj.cinder.np.night_next", "1");
    for size in [Size::Big, Size::Huge] {
        let mut u = test_ui();
        u.size = size;
        u.theme = Theme::night();
        // The missing song has no row but still occupies a place in the queue.
        let list = [ids[0], -999, ids[1], ids[2], ids[1]];
        u.q().list = list.to_vec();
        draw(&mut u, &s);
        let (_, top, _, h) = np5::next_rows(u.np(), false).nth(1).unwrap();
        let y = top + h / 2;
        assert!(!u.swipe_track(100, y));
        assert_eq!(u.swipe(1, 240, y), ACT_NONE);
        assert!(u.fx_note().is_none());
        assert_eq!(u.q().list, list);
        assert!(u.swipe_track(-100, y));
        assert_eq!(u.swipe(-1, 240, y), ACT_NONE);
        u.swipe_release();
        assert_eq!(u.q().list, [ids[0], -999, ids[1], ids[1]]);
        assert_eq!(u.fx_note().unwrap().1, "Removed from Up Next");
        u.tap(400, u.toast_bot() - 32);
        assert_eq!(u.q().list, list);
        let _ = crate::settings::set("v5_row_swipe", "off");
        assert!(!u.swipe_track(-100, y));
        assert_eq!(u.swipe(-1, 240, y), ACT_NONE);
        assert_eq!(u.q().list, list);
        let _ = crate::settings::set("v5_row_swipe", "right");
        u.tap(240, y);
        assert_eq!(u.screen, Screen::UpNext);
    }
}

/// A hold on an album row opens its item sheet; its rows queue, shuffle or open the album. A
/// hold on Shuffle asks what to shuffle by, and the answer is kept.
#[test]
fn a_hold_on_an_album_or_shuffle_opens_its_sheet() {
    let _turn = crate::settings::fresh();
    let s = held_snap();
    let mut u = test_ui();
    u.go(Screen::Library);
    u.set_view(View::Albums);
    draw(&mut u, &s);
    let n = u.lists.order.rows.len();
    let (x, y) = find_at(|x, y| {
        lib5::hit(&u.fonts, &u.theme, u.size, &u.lib, n, x, y) == Some(LibHit::Row(0))
    });
    let want: Vec<i64> = s.library.albums_flat()[u.lists.order.rows[0]]
        .track_list
        .iter()
        .map(|t| t.object_id)
        .collect();
    assert_eq!(u.hold(x, y), Some(ACT_NONE));
    assert_eq!(u.sheet, Some(Sheet::Item));
    assert_eq!(u.item.ids, want);
    // Play next (row 0): the sheet closes and the songs are queued.
    draw(&mut u, &s);
    let top = (0..800)
        .find(|&y| sheet5::song_actions_hit(u.size, 6, y) == SheetHit::Item(0))
        .unwrap();
    u.tap(240, top + 4);
    assert_eq!(u.sheet, None);
    assert_eq!(u.q().list, want);
    // Open (row 5) taps the album row again: its page.
    assert_eq!(u.hold(x, y), Some(ACT_NONE));
    let open = (0..800)
        .find(|&y| sheet5::song_actions_hit(u.size, 6, y) == SheetHit::Item(5))
        .unwrap();
    u.tap(240, open + 4);
    assert!(matches!(u.screen, Screen::Page(Kind::Album(..))));
    // Shuffle, held, asks for the mode (the library is on Songs again here).
    u.go(Screen::Library);
    u.set_view(View::Songs);
    draw(&mut u, &s);
    let (x, y) = find_at(|x, y| {
        lib5::hit(&u.fonts, &u.theme, u.size, &u.lib, 0, x, y) == Some(LibHit::Shuffle)
    });
    assert_eq!(u.hold(x, y), Some(ACT_NONE));
    assert_eq!(u.sheet, Some(Sheet::ShuffleBy));
    let albums = (0..800)
        .find(|&y| {
            sheet5::sort_hit(u.size, item_ui::shuffle_options().len(), false, 240, y)
                == SheetHit::Item(1)
        })
        .unwrap();
    u.tap(240, albums + 4);
    assert_eq!(u.q().by, cinder_ui::shuffle::ShuffleBy::Albums);
    assert_eq!(u.sheet, None);
    assert_eq!(
        crate::settings::get("shuffle_by").as_deref(),
        Some("albums")
    );
}

/// Play next on a page puts its songs straight after the playing one.
#[test]
fn play_next_on_a_page_goes_after_the_playing_song() {
    let _turn = crate::settings::fresh();
    let s = held_snap();
    let a = s.library.albums_flat()[0].clone();
    let mut u = test_ui();
    u.go(Screen::Page(Kind::Album(a.album_id, a.art.clone())));
    draw(&mut u, &s);
    let (x, y) = page_button(&u, Do::Next);
    let ids: Vec<i64> = s.library.songs.iter().map(|r| r.object_id).collect();
    u.q().play(&ids, 0, &s.files);
    assert_eq!(u.tap(x, y), ACT_NONE);
    let want: Vec<i64> = a.track_list.iter().map(|t| t.object_id).collect();
    assert_eq!(&u.q().list[1..1 + want.len()], &want[..]);
}

/// The playlist editor's Cover chip lists its covers and Add songs opens the Library.
#[test]
fn the_playlist_editor_offers_cover_and_add_songs() {
    let _turn = crate::settings::fresh();
    let s = held_snap();
    let mut u = test_ui();
    u.lib.set_view(View::Playlists);
    u.go(Screen::EditList(-1));
    draw(&mut u, &s);
    let find = |u: &Ui, want| find_at(|x, y| u.up_hit(x, y) == Some(want));
    let (x, y) = find(&u, UpHit::Cover);
    u.tap(x, y);
    assert_eq!(u.sheet, Some(Sheet::Cover(-1)));
    u.sheet = None;
    let (x, y) = find(&u, UpHit::AddSongs);
    u.tap(x, y);
    assert_eq!((u.screen, u.lib.view), (Screen::Library, View::Songs));
}

/// The Cover sheet ends in Picture, which opens the list of pictures; Close leaves both.
#[test]
fn the_cover_sheet_opens_the_picture_list() {
    let _turn = crate::settings::fresh();
    let mut u = test_ui();
    u.open_cover(-1);
    let rows = u.cover_rows(-1);
    assert!(rows >= 1, "Picture is always the last row");
    let y = (0..cinder_ui::canvas::H as i32)
        .find(|&y| {
            matches!(
                cinder_ui::sheet5::genre_hit(rows, 0, y),
                cinder_ui::sheet5::SheetHit::Item(i) if i == rows - 1
            )
        })
        .expect("the Picture row is on screen");
    u.cmds.clear();
    u.tap_cover_sheet(-1, y);
    assert!(
        !u.cmds.is_empty(),
        "a slow card must be listed off the screen's thread"
    );
    // The list is open at once with its one "Loading…" row, which is not a choice.
    assert_eq!(u.cover_pictures, Some(Vec::new()));
    assert_eq!(u.cover_rows(-1), 1);
    let y = (0..cinder_ui::canvas::H as i32)
        .find(|&y| {
            matches!(
                cinder_ui::sheet5::genre_hit(1, 0, y),
                cinder_ui::sheet5::SheetHit::Item(0)
            )
        })
        .expect("the row is on screen");
    u.tap_cover_sheet(-1, y);
    assert_eq!(u.sheet, Some(Sheet::Cover(-1)));
    // The list comes, and fills it.
    let mut s = Snapshot::clone(&u.snap);
    s.pictures = (s.pictures.0 + 1, Arc::new(vec!["Rain.png".into()]));
    draw(&mut u, &Arc::new(s));
    assert_eq!(u.cover_pictures, Some(vec!["Rain.png".into()]));
    u.open_cover(-1);
    assert_eq!(u.cover_pictures, None);
}

/// The bars move while a song plays and a frame drew them, and stop when it pauses.
#[test]
fn the_playing_bars_move_only_while_playing_and_drawn() {
    use cinder_ui::bars;
    let mut u = test_ui();
    let mut snap = Snapshot {
        playing: true,
        ..Snapshot::default()
    };
    u.snap = Arc::new(snap.clone());
    bars::clear_seen();
    u.bars_tick();
    assert_eq!(u.motion.bars, None, "no frame has drawn them");
    let mut c = cinder_ui::Canvas::new();
    bars::draw(&mut c, &u.theme, (0, 0, 22, 20));
    u.dirty = false;
    u.bars_tick();
    assert!(
        u.motion.bars.is_some() && u.dirty,
        "playing and drawn: it steps"
    );
    assert!(!bars::seen(), "the next frame says again");
    // Paused: one frame to lay them still, then nothing.
    bars::draw(&mut c, &u.theme, (0, 0, 22, 20));
    snap.playing = false;
    u.snap = Arc::new(snap);
    u.dirty = false;
    u.bars_tick();
    assert!(u.motion.bars.is_none() && u.dirty);
    u.dirty = false;
    u.bars_tick();
    assert!(!u.dirty);
    bars::set(None);
}

/// The first point (scanning down, then across) where the Library answers `want`.
fn lib_at(u: &Ui, want: LibHit) -> (i32, i32) {
    (0..800)
        .flat_map(|y| (0..480).step_by(4).map(move |x| (x, y)))
        .find(|&(x, y)| {
            lib5::hit(
                &u.fonts,
                &u.theme,
                u.size,
                &u.lib,
                u.lists.order.rows.len(),
                x,
                y,
            ) == Some(want)
        })
        .unwrap_or_else(|| panic!("nothing answers {want:?}"))
}

/// In Up Next a song still to come moves or leaves its row instead of adding a second copy; on
/// every other page the same song offers Play next and Add to Up Next.
#[test]
fn a_queued_songs_sheet_moves_or_removes_it() {
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let ids: Vec<i64> = lib.songs.iter().map(|r| r.object_id).collect();
    assert!(ids.len() > 5);
    let files = crate::backend::Files {
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    let mut u = test_ui();
    u.snap = Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        ..Snapshot::default()
    });
    u.q().list = ids[..4].to_vec();
    u.screen = Screen::Library;
    u.open_actions(ids[3]);
    let acts = u.acts_now();
    assert!(acts.contains(&Act::PlayNext) && acts.contains(&Act::AddUp));
    assert!(!acts.contains(&Act::MoveNext) && !acts.contains(&Act::RemoveUp));
    u.screen = Screen::UpNext;
    u.open_actions(ids[3]);
    let acts = u.acts_now();
    assert!(acts.contains(&Act::MoveNext) && acts.contains(&Act::RemoveUp));
    assert!(!acts.contains(&Act::PlayNext) && !acts.contains(&Act::AddUp));
    u.act(Act::MoveNext);
    assert_eq!(
        u.q().list,
        [ids[0], ids[3], ids[1], ids[2]],
        "moved, not copied"
    );
    u.open_actions(ids[1]);
    u.act(Act::RemoveUp);
    assert_eq!(u.q().list, [ids[0], ids[3], ids[2]]);
    u.open_actions(ids[5]);
    assert!(
        u.acts_now().contains(&Act::PlayNext),
        "not queued: adds as before"
    );
}

/// Every page with something to come back to can be pinned, and its pin opens that page. Settings'
/// pages under the ten main ones used to say "Pinned" and keep a blank line that took a slot.
#[test]
fn every_page_can_be_pinned_and_its_pin_opens_it() {
    use crate::prefs::Group;
    use crate::shelf::Place;
    use crate::{bt, moods::Mix, sound, wifi};
    let _one = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let song = lib.songs[0].object_id;
    let folder = lib.folders.iter().position(|f| f.parent.is_some()).unwrap();
    assert!(!lib.books.is_empty());
    let files = crate::backend::Files {
        path: (lib.songs.iter())
            .map(|r| (r.object_id, format!("/m/{}", r.object_id)))
            .collect(),
        song: crate::backend::rows_of(&lib),
        ..Default::default()
    };
    let s = Arc::new(Snapshot {
        library: Arc::new(lib),
        files: Arc::new(files),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    draw(&mut u, &s);
    let groups = [
        Group::All,
        Group::Look,
        Group::Playback,
        Group::Library,
        Group::Moods,
        Group::Controls,
        Group::Power,
        Group::Clock,
        Group::System,
        Group::About,
        Group::Device,
        Group::Storage,
        Group::Language,
        Group::Quick,
        Group::Power2,
        Group::Themes,
        Group::ThemesNight,
        Group::Colours,
        Group::Accent,
        Group::Adjust,
        Group::AdjustNight,
        Group::Database,
        Group::Viz,
        Group::Updates,
        Group::Help,
    ];
    let pages = [
        Screen::Fm,
        Screen::UsbDac,
        Screen::Books,
        Screen::Bt(bt::Page::Receiver),
        Screen::Page(Kind::PlayFor),
        Screen::Page(Kind::Book(0)),
        Screen::Sound(sound::Page::Scapes),
        Screen::Wifi(wifi::Page::Main),
        Screen::Wifi(wifi::Page::Networks),
        Screen::Wifi(wifi::Page::Options),
        Screen::Wifi(wifi::Page::AirPlay),
        Screen::Wifi(wifi::Page::Phone),
        Screen::Wifi(wifi::Page::Radio),
        Screen::Wifi(wifi::Page::Speakers),
        Screen::Wifi(wifi::Page::Servers),
    ];
    // Out and back through the file's own words.
    let reopen = |u: &mut Ui| {
        let p = u.here().expect("a pin is offered");
        assert!(!p.name(&s).is_empty());
        let p = Place::parse(&p.line()).unwrap();
        u.go(Screen::NowPlaying);
        u.open_place(p);
    };
    for to in groups.map(Screen::Settings).into_iter().chain(pages) {
        u.go(Screen::NowPlaying);
        u.go(to.clone());
        reopen(&mut u);
        assert_eq!(u.screen, to);
    }
    // A folder comes back to itself, not to the top.
    u.go(Screen::NowPlaying);
    u.open_folders();
    u.lib.folder = Some(folder);
    reopen(&mut u);
    let at = (&u.screen, u.lib.view, u.lib.folder);
    assert_eq!(at, (&Screen::Library, View::Folders, Some(folder)));
    // What plays from a folder or a book is set aside under its own name, not "Folders" or "Up Next".
    assert!(matches!(u.source(), Some(Place::Folder(_))));
    u.go(Screen::Page(Kind::Book(0)));
    assert!(matches!(u.source(), Some(Place::Book(_))));
    // With nothing analysed, a mood's pin leads to what to do about it.
    for to in [
        Kind::Moods,
        Kind::Mix(Mix::Ranked(cinder_core::moods::Mood::Calm)),
        Kind::Mix(Mix::Similar(song)),
    ] {
        u.go(Screen::NowPlaying);
        u.go(Screen::Page(to));
        reopen(&mut u);
        assert_eq!(u.screen, Screen::Settings(Group::Moods));
    }
    // Nothing to come back to.
    for to in [Screen::Usb, Screen::Rules, Screen::Settings(Group::Welcome)] {
        u.go(Screen::NowPlaying);
        u.go(to);
        assert_eq!(u.here(), None);
    }
}

/// A row or button half below the screen asked where nobody could read it, and the next tap on the
/// same sliver did it: at Huge, two taps there reset every setting.
#[test]
fn what_asks_for_a_second_tap_is_brought_wholly_into_view() {
    let _turn = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let song = lib.songs[0].object_id;
    let s = Arc::new(Snapshot {
        files: Arc::new(crate::backend::Files {
            song: crate::backend::rows_of(&lib),
            ..Default::default()
        }),
        library: Arc::new(lib),
        ..Snapshot::default()
    });
    let mut u = test_ui();
    u.size = Size::Huge;
    // Wi-Fi adds the Updates row, which pushes the last one off the screen.
    crate::wifi::reset();
    crate::wifi::cinder_set_wifi_installed(1);

    // Settings ▸ System: Reset settings, the last row, starts across the bottom edge.
    u.screen = Screen::Settings(crate::prefs::Group::System);
    draw(&mut u, &s);
    let last_row = |u: &Ui| {
        let kept = u.kept.as_ref().unwrap();
        let (y, h) = kept.laid.row_y(kept.rows.len() - 1).unwrap();
        let view = kept.laid.h - kept.laid.max_scroll(Size::Huge);
        (y - u.page_scroll, y + h - u.page_scroll, view)
    };
    let (top, bottom, view) = last_row(&u);
    assert!(
        top < view && bottom > view,
        "half on the screen: {top} {bottom} {view}"
    );
    u.tap(240, cinder_ui::canvas::H as i32 - 6);
    assert!(u.sure.is_some(), "it asks");
    draw(&mut u, &s);
    let (top, bottom, view) = last_row(&u);
    assert!(
        top >= 0 && bottom <= view,
        "the question shows: {top} {bottom} {view}"
    );
    crate::wifi::reset();

    // Song info: Delete, with its lower part still to come.
    let _ = crate::settings::set("delete_music", "1");
    u.screen = Screen::Page(Kind::Info(song));
    draw(&mut u, &s);
    u.page_scroll = u.page_max() - 30;
    let at = (44..800).rev().find(|&y| {
        matches!(u.page_hit(240, y), Some(PageHit::Item(i)) if matches!(u.page.items[i], Item::Delete(_)))
    });
    u.tap(240, at.expect("the top of the button shows"));
    assert!(u.del.is_some());
    assert_eq!(u.page_scroll, u.page_max());
}

/// The pairing sheet does not scroll, and a name may be 248 bytes: Pair and Cancel were pushed off
/// the screen.
#[test]
fn a_long_bluetooth_name_leaves_pair_and_cancel_on_the_screen() {
    let _turn = crate::settings::fresh();
    crate::bt::reset();
    let name = std::ffi::CString::new("W".repeat(248)).unwrap();
    unsafe { crate::bt::cinder_bt_prompt_set(1, name.as_ptr(), 42) };
    let mut u = test_ui();
    u.size = Size::Huge;
    u.sheet = Some(Sheet::BtPrompt);
    draw(&mut u, &Arc::new(Snapshot::default()));
    let (rows, _) = crate::bt::prompt_rows(&crate::bt::prompt().unwrap());
    let l = cinder_ui::set5::lay_tight(&u.fonts, &u.theme, u.size, &rows);
    assert_eq!(cinder_ui::sheet5::rows_max_scroll(&l), 0, "all of it fits");

    // Forget's question is under the name: the two have to fit on the screen together.
    unsafe { crate::bt::cinder_bt_paired_add(name.as_ptr(), c"Speaker".as_ptr(), 0) };
    u.sheet = None;
    u.screen = Screen::Bt(crate::bt::Page::Forget);
    draw(&mut u, &Arc::new(Snapshot::default()));
    let k = u.kept.as_ref().unwrap();
    let (_, h) = k.laid.row_y(0).unwrap();
    let view = k.laid.h - k.laid.max_scroll(u.size);
    assert!(h <= view, "the row is {h} high, the screen {view}");
    crate::bt::reset();
}

/// The row to show is the one that asks now: not one that has just stopped asking, further up the
/// page, which pulled the page back to it and left the new question off the screen.
#[test]
fn the_page_moves_to_the_question_that_is_asked_now() {
    let _turn = crate::settings::fresh();
    crate::bt::reset();
    super::scene_tests::bt_devices();
    let s = Arc::new(Snapshot::default());
    let mut u = test_ui();
    u.size = Size::Huge;
    u.screen = Screen::Bt(crate::bt::Page::Forget);
    let forget = |u: &mut Ui, at_end: bool| {
        u.page_scroll = if at_end { u.set_max().unwrap() } else { 0 };
        draw(u, &s);
        let y = if at_end { 600 } else { 300 };
        u.tap(240, y);
        assert!(u.sure.is_some(), "it asks");
        draw(u, &s);
    };
    forget(&mut u, false);
    let first = u.asking;
    forget(&mut u, true);
    assert_ne!(u.asking, first);
    assert_eq!(
        u.page_scroll,
        u.set_max().unwrap(),
        "the page stays at the second question"
    );
    crate::bt::reset();
}

/// What a screen says, as drawn.
fn words(u: &mut Ui, s: &Arc<Snapshot>) -> String {
    u.canvas.track_text();
    draw(u, s);
    u.canvas.text_runs().join(" ")
}

#[test]
fn an_empty_up_next_says_what_is_so_and_what_works() {
    let _turn = crate::settings::fresh();
    let s = Arc::new(Snapshot::default());
    let mut u = test_ui();
    u.screen = Screen::UpNext;
    let said = words(&mut u, &s);
    assert!(
        said.contains("Up Next is empty."),
        "no song is playing: {said}"
    );
    assert!(said.contains("Swipe a Library row to add it."), "{said}");
    let _ = crate::settings::set("v5_row_swipe", "off");
    let said = words(&mut u, &s);
    assert!(!said.contains("Swipe"), "swipes are off: {said}");
    assert!(said.contains("Add them from a song's … menu."), "{said}");
}

#[test]
fn an_empty_library_says_how_to_fill_it() {
    let _turn = crate::settings::fresh();
    let s = Arc::new(Snapshot {
        lib: crate::backend::LoadState::Ready,
        ..Snapshot::default()
    });
    let mut u = test_ui();
    u.screen = Screen::Library;
    let said = words(&mut u, &s);
    assert!(said.contains("No music yet"), "{said}");
    assert!(said.contains("Copy music to the player"), "{said}");
    // A list can be empty with music there: Genres, when no song has one.
    let _ = crate::settings::set("v5_lib_layout", "tabs");
    let _ = crate::settings::set("v5_lib_lists", "songs,genres");
    let mut library = cinder_ui::Library::sample();
    library.genres.clear();
    let s = Arc::new(Snapshot {
        library: Arc::new(library),
        ..(*s).clone()
    });
    words(&mut u, &s);
    u.lib.set_view(cinder_ui::lib5::View::Genres);
    let said = words(&mut u, &s);
    assert_eq!(u.lib.view, cinder_ui::lib5::View::Genres);
    assert!(!said.contains("Copy music"), "there is music: {said}");
}

#[test]
fn a_piece_the_listeners_accent_cannot_be_read_on_is_left_out() {
    use cinder_ui::look::{import::Sheet, skin::Part, DataLook};
    let _turn = crate::settings::fresh();
    let body = "format = 2\npalette = paper\nsheet.art = art.png\nskin.row = art ink #000000";
    let mut d = DataLook::parse("mine", body).unwrap();
    // Light grey: the palette's accent reads on it, the listener's pale grey does not.
    let px = vec![0xffd0_d0d0; 1600];
    d.sheets[0].px = Some(Arc::new(Sheet { w: 40, h: 40, px }));
    let mut looks = crate::looks::Looks::builtin();
    looks.themes.push(d.clone());
    looks.dressed = Some(d);
    let s = Snapshot {
        looks: Arc::new(looks),
        ..Snapshot::default()
    };
    crate::settings::remember("v5_theme", "mine");
    let row = || crate::prefs::chosen(&s).look.skins[Part::Row as usize].is_some();
    assert!(row());
    let paper = cinder_ui::palette::builtins()
        .into_iter()
        .find(|p| p.id == "paper")
        .unwrap();
    let pale = cinder_ui::accent5::grid(&paper.tokens)[6 * 8 + 7];
    crate::settings::remember("v5_accent", &format!("#{pale:06x}"));
    crate::settings::remember("v5_accent_over", "1");
    assert!(!row());
}

/// Holding a Carry on card: Keep, a pin on it, Stop keeping; a third is refused in a toast.
#[test]
fn a_held_carry_card_is_kept_and_a_third_refused() {
    use crate::shelf::Place;
    let _turn = crate::settings::fresh();
    let files = crate::backend::Files {
        path: (1..=12).map(|i| (i, format!("/m/{i}"))).collect(),
        ..Default::default()
    };
    let mut u = test_ui();
    u.snap = Arc::new(Snapshot {
        files: Arc::new(files),
        ..Snapshot::default()
    });
    for n in 0..4 {
        let place = Place::Album(n, format!("A{n}"));
        let files = u.snap.files.clone();
        u.q()
            .play_from(Some(place), &[n * 3 + 1, n * 3 + 2], 0, &files);
    }
    u.sheet = Some(Sheet::Shelf);
    // The y of card `i`'s row.
    let card = |u: &Ui, i: usize| {
        (0..800)
            .find(|&y| u.shelf_hit(100, y) == cinder_ui::shelf5::ShelfHit::Carry(i))
            .expect("a card")
    };
    let keep_row = |u: &mut Ui, i: usize| {
        let y = card(u, i);
        assert_eq!(u.hold(100, y), Some(ACT_NONE));
        assert_eq!(u.sheet, Some(Sheet::Item));
        // Keep is the first of seven rows: it, and an album's six.
        let y = (0..800)
            .find(|&y| sheet5::song_actions_hit(u.size, 7, y) == SheetHit::Item(0))
            .expect("the first row");
        u.tap_item(y + 2);
        assert_eq!(u.sheet, Some(Sheet::Shelf), "back to the Shelf");
    };
    let kept = |u: &Ui| u.q().parked.iter().map(|p| p.keep).collect::<Vec<_>>();
    keep_row(&mut u, 0);
    keep_row(&mut u, 1);
    assert_eq!(kept(&u), [true, true, false]);
    keep_row(&mut u, 2);
    assert_eq!(kept(&u), [true, true, false]);
    assert_eq!(
        u.toast.on.as_ref().map(|t| t.0.as_str()),
        Some("Two lists can be kept: stop keeping one first")
    );
    keep_row(&mut u, 0);
    assert_eq!(kept(&u), [false, true, false]);
    // Not while editing.
    let y = card(&u, 1);
    u.shelf_edit = true;
    assert_eq!(u.hold(440, y), None);
}

/// Pinning Now Playing pins the book it plays, not the moment; music still pins the moment.
#[test]
fn now_playing_pins_an_audiobook_as_the_book() {
    use crate::shelf::Place;
    let _turn = crate::settings::fresh();
    let mut u = test_ui();
    u.screen = Screen::NowPlaying;
    u.snap = Arc::new(Snapshot {
        now_id: Some(3),
        ..Snapshot::default()
    });
    assert!(matches!(u.here(), Some(Place::Moment(3, _))));
    let book = Place::Book("/contents/Books/Dune".into());
    u.q().src = Some(book.clone());
    assert_eq!(u.here(), Some(book.clone()));
    // The dashed New card names the book, and a tap on the Shelf does not lock up.
    u.sheet = Some(Sheet::Shelf);
    let (x, y) = (0..800)
        .flat_map(|y| [(70, y), (240, y), (400, y)])
        .find(|&(x, y)| u.shelf_hit(x, y) == cinder_ui::shelf5::ShelfHit::New)
        .expect("the New card");
    assert_eq!(book.name(&u.snap), "Dune");
    u.tap_shelf(x, y);
    assert_eq!(crate::shelf::pins(), [book]);
}
