//! Back on Now Playing, and a theme's back arrow (`layout.<size>.back`), which is that same Back.

use super::*;
use crate::ui::tests::{draw, test_ui};
use cinder_ui::look;
use std::sync::Arc;

/// Sixty songs, so the list scrolls, and one playing.
fn playing() -> Arc<Snapshot> {
    let mut library = cinder_ui::Library::sample();
    library.songs = (0..60)
        .map(|i| cinder_ui::model::SongRow {
            title: format!("Song {i:03}"),
            object_id: 1000 + i,
            ..Default::default()
        })
        .collect();
    library.prepare_order();
    Arc::new(Snapshot {
        library: Arc::new(library),
        title: "A song".into(),
        artist: "Someone".into(),
        ..Snapshot::default()
    })
}

/// A tap on the header's clock.
fn clock(u: &mut Ui, s: &Arc<Snapshot>) {
    let (x, y) = (0..cinder_ui::canvas::W as i32)
        .rev()
        .map(|x| (x, 20))
        .find(|&(x, y)| lib5::clock_hit(u.size, x, y))
        .expect("a clock to tap");
    u.tap(x, y);
    assert_eq!(u.screen, Screen::NowPlaying, "the clock at {x},{y}");
    draw(u, s);
}

fn open(u: &mut Ui, s: &Arc<Snapshot>, to: Screen) {
    u.go(to);
    draw(u, s);
}

#[test]
fn the_clock_then_back_returns_to_the_same_place_in_the_list() {
    let _turn = crate::settings::fresh();
    let s = playing();
    let mut u = test_ui();
    open(&mut u, &s, Screen::Library);
    u.drag(500);
    draw(&mut u, &s);
    let at = u.lib.scroll_px;
    assert!(at > 0, "it scrolled");
    clock(&mut u, &s);
    assert_eq!(u.input(BTN_BACK), ACT_NONE);
    draw(&mut u, &s);
    assert_eq!(
        (&u.screen, u.lib.view, u.lib.scroll_px),
        (&Screen::Library, View::Songs, at)
    );
    // And the way back from there is as it was: to Now Playing, then nowhere.
    u.input(BTN_BACK);
    assert_eq!(u.screen, Screen::NowPlaying);
    u.input(BTN_BACK);
    assert_eq!(u.screen, Screen::NowPlaying, "no loop");

    // A page and Search keep their scroll too, however Now Playing was opened.
    let album = s.library.albums_flat()[0];
    let page = Screen::Page(Kind::Album(album.album_id, album.art.clone()));
    open(&mut u, &s, page.clone());
    u.page_scroll = 40;
    open(&mut u, &s, Screen::NowPlaying);
    u.input(BTN_BACK);
    assert_eq!((&u.screen, u.page_scroll), (&page, 40));
    open(&mut u, &s, Screen::Search);
    u.typing.scroll = 30;
    u.go(Screen::NowPlaying);
    u.input(BTN_BACK);
    assert_eq!((&u.screen, u.typing.scroll), (&Screen::Search, 30));
}

#[test]
fn back_on_a_fresh_start_does_nothing() {
    let _turn = crate::settings::fresh();
    let s = playing();
    let mut u = test_ui();
    draw(&mut u, &s);
    for _ in 0..3 {
        assert_eq!(u.input(BTN_BACK), ACT_NONE);
        assert_eq!((&u.screen, u.sheet), (&Screen::NowPlaying, None));
    }
}

#[test]
fn going_back_and_forth_piles_nothing_up() {
    let _turn = crate::settings::fresh();
    let mut u = test_ui();
    for _ in 0..100 {
        u.go(Screen::Library);
        u.go(Screen::NowPlaying);
    }
    assert_eq!(u.trail.len(), 2, "Now Playing, then the Library");
    // Twice back: the Library, then Now Playing, where it ends.
    for want in [Screen::Library, Screen::NowPlaying, Screen::NowPlaying] {
        u.input(BTN_BACK);
        assert_eq!(u.screen, want);
    }
}

/// v0.4's rule: not to a screen only passed through. The Hold switch opens Now Playing by itself
/// and keeps the way back too.
#[test]
fn hold_keeps_the_way_back_and_passing_screens_are_not_it() {
    let _turn = crate::settings::fresh();
    let mut u = test_ui();
    u.go(Screen::Library);
    u.set_hold(true);
    u.set_hold(false);
    u.input(BTN_BACK);
    assert_eq!(u.screen, Screen::Library);
    for passing in [
        Screen::Usb,
        Screen::Name(Naming::Smart),
        Screen::Settings(Group::Welcome),
    ] {
        u.go(Screen::UpNext);
        u.go(passing.clone());
        u.go(Screen::NowPlaying);
        u.input(BTN_BACK);
        assert_eq!(u.screen, Screen::UpNext, "past {passing:?}");
    }
}

#[test]
fn a_themes_arrow_is_that_back_and_is_not_there_unless_asked_for() {
    let _turn = crate::settings::fresh();
    let s = playing();
    let mut u = test_ui();
    let plain = look::active();
    let picture = |u: &mut Ui| {
        u.dirty = true;
        draw(u, &s);
        u.canvas.buf.clone()
    };
    let without = picture(&mut u);
    let mut themed = plain.clone();
    let set = themed.sizes.set_layout("big.back", "16,48");
    assert_eq!(set, Ok(true));
    look::set_active(themed);
    let with = picture(&mut u);
    open(&mut u, &s, Screen::Library);
    open(&mut u, &s, Screen::NowPlaying);
    // The chip, then the margin between it and the glass.
    for x in [48, 2] {
        assert_eq!(u.tap(x, 76), ACT_NONE);
        assert_eq!(u.screen, Screen::Library, "x={x}");
        open(&mut u, &s, Screen::NowPlaying);
    }
    look::set_active(plain.clone());
    assert!(without != with, "drawn");
    assert_eq!(picture(&mut u), without, "gone with the theme");
    u.tap(48, 76);
    assert_eq!(u.screen, Screen::NowPlaying, "no arrow, no target");
}
