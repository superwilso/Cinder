//! What `scenes.txt` cannot hold: today's date (it changes daily) and the album's name, which
//! only a theme that asks for them shows.

use super::scene_tests::{in_child, player, reset, snapshot, CHILD};
use super::*;
use cinder_ui::look;

extern "C" {
    fn tzset();
}

#[test]
#[ignore = "now_playing_and_the_lock_show_the_date_and_the_album runs it in a process of its own"]
fn now_worker() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("app5-now-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The sample's albums have no id and its songs no album 0 to share: the first album is made
    // the playing song's. A short artist leaves the name its room after it.
    let named = |name: &str| {
        let mut s = snapshot();
        let id = s.song(s.now_id.unwrap()).unwrap().album_id.max(1);
        let lib = Arc::make_mut(&mut s.library);
        lib.songs
            .iter_mut()
            .for_each(|r| r.album_id = r.album_id.max(1));
        let first = &mut lib.album_groups[0].albums[0];
        (first.album_id, first.name) = (id, name.into());
        s.artist = "Ab".into();
        Arc::new(s)
    };
    let (base, renamed) = (named("Here"), named("Elsewhere"));
    // The same moment a day apart, so the date differs whenever this runs.
    let picture = |locked: bool, zone: &str, s: &Arc<Snapshot>| {
        std::env::set_var("TZ", zone);
        unsafe { tzset() };
        let _turn = reset(&dir);
        let mut u = player(Size::Big, s);
        u.locked = locked;
        u.draw(s);
        u.canvas.buf.clone()
    };
    // `builtins` panics while the return bar is scrolled away.
    cinder_ui::hide5::set_bar(0);
    let themes = look::builtins();
    let wear = |id: &str| {
        let d = themes
            .iter()
            .find(|d| d.id == id)
            .expect("a built-in theme");
        look::set_active(d.clone());
    };
    // Ledger lists the album among its facts.
    wear("ledger");
    assert!(np5::shows_album());
    let a = picture(false, "XXX+12", &base);
    assert!(
        a != picture(false, "XXX+12", &renamed),
        "Now Playing lost the album"
    );
    // Clock has a clock band with the date under the time; the lock shows the date too.
    wear("clock");
    assert!(np5::shows_date());
    for (locked, what) in [(false, "Now Playing"), (true, "the lock")] {
        let a = picture(locked, "XXX+12", &base);
        assert!(
            a != picture(locked, "XXX-12", &base),
            "{what} lost the date"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn now_playing_and_the_lock_show_the_date_and_the_album() {
    in_child("ui::now_tests::now_worker");
}

/// A tap on every part of Cinder's own, in every theme, goes to the part and not to a cover under it.
#[test]
#[ignore = "what_lies_on_the_cover_takes_its_own_tap runs it in a process of its own"]
fn over_cover_worker() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("app5-over-{}", std::process::id()));
    let s = Arc::new(snapshot());
    cinder_ui::hide5::set_bar(0);
    let mut hearts = 0;
    for d in look::builtins().into_iter().chain(look::bundle::themes()) {
        look::set_active(d.clone());
        for size in [Size::Big, Size::Huge] {
            let _turn = reset(&dir);
            let mut u = player(size, &s);
            u.screen = Screen::NowPlaying;
            u.draw(&s);
            let l = np5::layout(u.np(), false, u.tools.len());
            for hit in [Hit::Like, Hit::Info, Hit::PlayPause, Hit::Shuffle] {
                let Some((x, y)) = l.at(hit).map(|r| r.centre()) else {
                    continue;
                };
                // A button of the theme's own over the part takes the tap.
                if l.hit(x, y) != Some(hit) || u.scene_on(x, y).is_some() {
                    continue;
                }
                let on_cover = np5::viz::cover_hit(u.np(), false, x, y);
                hearts += (on_cover && hit == Hit::Like) as i32;
                let was = crate::viz::on();
                u.cmds.clear();
                u.tap(x, y);
                let what = format!("{}, {size:?}: {hit:?} at {x},{y}", d.id);
                assert_eq!(crate::viz::on(), was, "{what} showed the visualiser");
                if hit == Hit::Like {
                    assert!(matches!(u.cmds.pop(), Some(Cmd::Like(_))), "{what}");
                }
                u.sheet = None;
                u.screen = Screen::NowPlaying;
            }
        }
    }
    assert!(hearts > 1, "no theme has its heart on the cover any more");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_lies_on_the_cover_takes_its_own_tap() {
    in_child("ui::now_tests::over_cover_worker");
}

/// A theme without the toolbar needs a button of its own to Places, or the listener cannot get to
/// the Library or Settings again (Bare had neither). And a theme's button lies over the page's own
/// parts, so none may take a tap meant for the toolbar (Bare's strip did, with the cover cropped).
#[test]
#[ignore = "every_shipped_theme_leads_out_of_now_playing runs it in a process of its own"]
fn way_out_worker() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("app5-wayout-{}", std::process::id()));
    let s = Arc::new(snapshot());
    cinder_ui::hide5::set_bar(0);
    let mut bad = Vec::new();
    for d in look::builtins().into_iter().chain(look::bundle::themes()) {
        look::set_active(d.clone());
        for (size, cover) in [
            (Size::Big, np5::Cover::Whole),
            (Size::Big, np5::Cover::Crop),
            (Size::Huge, np5::Cover::Whole),
        ] {
            let _turn = reset(&dir);
            let mut u = player(size, &s);
            u.np_cover = cover;
            let what = format!("{}, {size:?}, {cover:?}", d.id);
            let points = || {
                (0..800)
                    .rev()
                    .step_by(6)
                    .flat_map(|y| (3..480).step_by(12).map(move |x| (x, y)))
            };
            let own = np5::layout(u.np(), false, u.tools.len());
            let taken = points().find(|&(x, y)| {
                matches!(own.hit(x, y), Some(Hit::Toolbar(_))) && u.scene_on(x, y).is_some()
            });
            if let Some(p) = taken {
                bad.push(format!(
                    "{what}: a theme's control takes the toolbar's tap at {p:?}"
                ));
            }
            let out = points().any(|(x, y)| {
                (u.screen, u.sheet) = (Screen::NowPlaying, None);
                u.draw(&s);
                u.tap(x, y);
                u.sheet == Some(Sheet::Places) || matches!(u.screen, Screen::Settings(_))
            });
            if !out {
                bad.push(format!("{what}: nothing opens Places or Settings"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_shipped_theme_leads_out_of_now_playing() {
    in_child("ui::now_tests::way_out_worker");
}

/// A held side key (`hold_seek.h`): the bar runs from where the song is, stays inside it, and the
/// release gives the place once, unless the song has changed.
#[test]
fn a_held_key_moves_the_bar_and_lands_once() {
    let mut s = snapshot();
    (s.playing, s.pos_ms) = (false, 10_000);
    let mut u = crate::ui::tests::test_ui();
    assert!(u.hold_seek(&s, 0));
    assert_eq!(
        (u.scrub, u.hold_seek_end(&s, true)),
        (None, -1),
        "a tap moves nothing"
    );
    let at = |ms: i32| Some(ms as f32 / s.total_ms as f32);
    assert!(u.hold_seek(&s, 0));
    assert!(u.hold_seek(&s, 1_000));
    assert_eq!(u.scrub, at(11_000));
    assert!(u.hold_seek(&s, -30_000));
    assert_eq!(u.scrub, at(0));
    assert!(u.hold_seek(&s, 999_000));
    assert_eq!(u.scrub, at(s.total_ms - 2000));
    assert_eq!(u.hold_seek_end(&s, true), s.total_ms - 2000);
    assert_eq!((u.scrub, u.hold_seek_end(&s, true)), (None, -1), "once");
    assert!(u.hold_seek(&s, 0) && u.hold_seek(&s, 1_000));
    assert_eq!(u.hold_seek_end(&s, false), -1, "given up");
    // Another song under the key: no more moving, and nowhere to seek.
    assert!(u.hold_seek(&s, 0) && u.hold_seek(&s, 1_000));
    let mut next = snapshot();
    next.now_id = s.now_id.map(|id| id + 1);
    assert!(!u.hold_seek(&next, 1_000));
    assert_eq!(u.hold_seek_end(&next, true), -1);
    next.total_ms = 0;
    assert!(!u.hold_seek(&next, 0), "a length unknown");
    next.now_id = None;
    assert!(!u.hold_seek(&next, 0), "no song");
}
