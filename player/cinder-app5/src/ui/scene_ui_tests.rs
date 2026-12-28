//! A theme's own controls on Now Playing, with the test theme (`cinder-ui/tests/scene-theme.py`).
//! In a process of its own: the look in use is the whole process's.

use super::scene_tests::{in_child, player, reset, snapshot};
use super::sound_ui::SLID;
use super::*;
use cinder_ui::look;
use cinder_ui::scene::Control;
use std::sync::atomic::Ordering;

fn wear(id: &str) {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../cinder-ui/tests"));
    let decode = cinder_core::png_rgba::decode_png_rgba;
    let (ok, bad) = look::read_folder(root, &cinder_ui::palette::builtins(), decode);
    let found = ok.into_iter().find(|d| d.id == id);
    look::set_active(found.unwrap_or_else(|| panic!("{id}: {bad:?}")));
}

#[test]
#[ignore = "run by the_themes_controls_answer, in a process of its own"]
fn scene_ui_worker() {
    let dir = std::env::temp_dir().join(format!("app5-scene-ui-{}", std::process::id()));
    let _turn = reset(&dir);
    cinder_ui::hide5::set_bar(0);
    // A settings file, so the writes can be seen.
    std::fs::create_dir_all(&dir).unwrap();
    let conf = dir.join("cinder_settings.conf");
    std::fs::write(&conf, "").unwrap();
    let path = std::ffi::CString::new(conf.to_str().unwrap()).unwrap();
    unsafe { crate::settings::cinder_settings_load(path.as_ptr()) };
    wear("scene-theme");
    let s = Arc::new(snapshot());
    let fresh = || {
        let mut u = player(Size::Big, &s);
        u.screen = Screen::NowPlaying;
        u.draw(&s);
        u.cmds.clear();
        u
    };

    // Buttons do what Cinder's own do; a near miss counts, a far one does not.
    let mut u = fresh();
    assert_eq!(u.tap(63, 680), ACT_PREV);
    assert_eq!(u.tap(150, 680), ACT_PLAYPAUSE);
    assert_eq!(u.tap(22, 680), ACT_PREV, "2 px left of the button");
    assert_eq!(u.tap(10, 680), ACT_NONE, "14 px is too far at Big");

    // Huge reaches 18 px out, and night keeps the theme's parts where they are.
    let mut u = player(Size::Huge, &s);
    u.screen = Screen::NowPlaying;
    u.draw(&s);
    assert_eq!(u.tap(8, 680), ACT_PREV, "16 px left");
    assert_eq!(u.tap(4, 680), ACT_NONE, "20 px is too far");
    let mut u = fresh();
    u.theme.night = true;
    assert!(!u.np().small, "no small night cover over a theme's parts");
    assert_eq!(u.tap(63, 680), ACT_PREV);

    // Let go off the button: the tap is where the finger left, as on Cinder's own.
    let mut u = fresh();
    u.scrub_hit(25, 680);
    assert_eq!(u.tap(4, 680), ACT_NONE);
    assert_eq!(u.scene.press, None);
    // Let go off a slider: it holds its end, wherever the finger is by then.
    assert!(u.scrub_hit(100, 565));
    u.scrub_to(-300, 100);
    assert_eq!(u.scrub_end(), 0);
    assert!(u.scrub_hit(100, 565));
    u.scrub_to(900, 799);
    assert_eq!(u.scrub_end(), s.total_ms);

    // Hold on: nothing lights, nothing answers, and a slider in hand stops moving.
    let mut u = fresh();
    assert!(u.scrub_hit(30, 610));
    let was = crate::volume::shown();
    u.set_hold(true);
    u.scrub_to(227, 610);
    assert_eq!(crate::volume::shown(), was);
    u.scrub_end();
    assert!(!u.scrub_hit(150, 680));
    assert_eq!((u.scene.press, u.tap(150, 680)), (None, ACT_NONE));
    assert!(!u.scrub_hit(30, 565));

    // Lit while the finger is down, let go by a tap, a drag and a sideways move.
    let mut u = fresh();
    assert!(!u.scrub_hit(150, 680), "a button leaves the contact a tap");
    assert_eq!(u.scene.press, Some(Control::Button(1)));
    u.dirty = false;
    u.tap(150, 680);
    assert_eq!((u.scene.press, u.dirty), (None, true));
    for move_off in [
        (|u: &mut Ui| u.drag(20)) as fn(&mut Ui),
        |u| {
            u.swipe_track(40, 680);
        },
        |u| {
            u.swipe(1, 150, 680);
        },
        |u| u.stop_fling(),
    ] {
        u.scrub_hit(150, 680);
        move_off(&mut u);
        assert_eq!(u.scene.press, None);
    }

    // `time` swaps the two, `stop` stops, the arrow leads back to where Now Playing was opened from.
    u.tap(150, 750);
    assert!(u.scene.time_left);
    assert_eq!(u.np_do(cinder_ui::scene::Do::Stop), ACT_STOP);
    u.screen = Screen::Library;
    u.go(Screen::NowPlaying);
    u.draw(&s);
    assert_eq!(u.tap(420, 750), ACT_NONE);
    assert_eq!(u.screen, Screen::Library);

    // The seek bar seeks on the lift, not before.
    let mut u = fresh();
    assert!(u.scrub_hit(30, 565), "a slider takes the contact");
    assert_eq!(u.scrub_to(450, 565), -1);
    let ms = u.scrub_end();
    assert_eq!(ms, s.total_ms, "the far end");
    assert_eq!((u.scene.slider, u.scene.press), (None, None));

    // Volume follows the finger, to the top and no further, and the shell is told.
    let mut u = fresh();
    SLID.store(0, Ordering::SeqCst);
    assert!(u.scrub_hit(30, 610));
    u.scrub_to(227, 610);
    assert_eq!(crate::volume::shown(), cinder_ui::overlay::VOL_MAX);
    assert_eq!(SLID.load(Ordering::SeqCst), ACT_VOLUP);
    u.scrub_to(400, 610);
    assert_eq!(crate::volume::shown(), cinder_ui::overlay::VOL_MAX);
    u.scrub_end();
    assert_eq!(crate::ui::take_slid(), ACT_VOLUP, "the last move once more");

    // Balance, saved when the finger lifts.
    let mut u = fresh();
    assert!(u.scrub_hit(455, 610));
    assert_eq!(crate::settings::cinder_get_balance(), 100);
    assert!(u.cmds.iter().all(|c| !matches!(c, Cmd::Save(_))));
    u.scrub_end();
    assert!(u.cmds.iter().any(|c| matches!(c, Cmd::Save(_))));
    assert_eq!(crate::ui::take_slid(), 38);

    // The list opens at the playing song; a row plays its song.
    let mut u = fresh();
    let playing = u.q().idx;
    assert_eq!(u.tap(100, 385), ACT_NONE, "the playing row is at the top");
    assert_eq!(u.tap(100, 420), ACT_PLAY_INDEX);
    assert_eq!(u.q().idx, playing + 1);

    // A drag on the list scrolls it, and is not Now Playing's own swipe.
    let mut u = fresh();
    let at = u.q().idx;
    assert!(!u.scrub_hit(100, 420));
    u.drag(34);
    assert_eq!(u.np_swipe(-200), None, "the Shelf stays down");
    u.tap(100, 385);
    assert_eq!(u.q().idx, at + 1, "one row further");

    // The clock runs only while the song plays, on a Now Playing that shows, at 18 a second.
    let mut u = fresh();
    let run = |u: &mut Ui, from: i64| (0..62).filter(|i| u.scene_tick(from + i * 16_000)).count();
    let frames = run(&mut u, 1_000_000);
    assert!((14..=18).contains(&frames), "{frames} frames in a second");
    let clock = u.scene.clock_us;
    assert_eq!(clock, 61 * 16_000);
    let paused = Arc::new(Snapshot {
        playing: false,
        ..snapshot()
    });
    u.draw(&paused);
    u.dirty = false;
    assert_eq!(run(&mut u, 9_000_000), 0, "paused: no frames");
    assert_eq!((u.scene.clock_us, u.dirty), (clock, false));
    u.draw(&s);
    run(&mut u, 20_000_000);
    assert_eq!(
        u.scene.clock_us,
        clock * 2,
        "it goes on from where it stood"
    );
    u.sheet = Some(Sheet::Places);
    assert_eq!(run(&mut u, 30_000_000), 0, "under a sheet: none");
    u.sheet = None;
    u.locked = true;
    assert_eq!(run(&mut u, 40_000_000), 0, "locked: none");
    // The screen was off a minute, and no tick came: the reels do not jump.
    u.locked = false;
    u.scene_tick(50_000_000);
    let clock = u.scene.clock_us;
    u.scene_tick(110_000_000);
    assert_eq!(u.scene.clock_us, clock + 200_000);

    // Only the reels turned: their rows alone are drawn, and the page is what a whole draw makes.
    let mut looks = crate::looks::Looks::builtin();
    looks.bundled = look::bundle::themes().into_iter().map(|t| t.id).collect();
    looks.themes.extend(look::bundle::themes());
    let cassettes = ["cassette-clear", "cassette-deck", "cassette-upright"];
    for id in ["scene-theme", "scene-turned"].iter().chain(&cassettes) {
        match cassettes.contains(id) {
            true => look::set_active(crate::looks::dress(&looks, id, None, &dir)),
            false => wear(id),
        }
        let mut u = fresh();
        let before = u.canvas.buf.clone();
        u.scene.clock_us += 700_000;
        (u.scene.due, u.scene.viz_due) = (true, true);
        let mut frames = 0;
        while let Some((top, end)) = u.take_due() {
            assert!((1..=400).contains(&(end - top)), "{id}: {top} to {end}");
            u.canvas.set_band(Some((top, end)));
            u.draw(&s);
            u.canvas.set_band(None);
            frames += 1;
        }
        let viz = cinder_ui::scene::has_viz();
        assert_eq!(frames, 1 + u32::from(viz), "{id}: a frame each");
        let few = u.canvas.buf.clone();
        u.draw(&s);
        assert!(few == u.canvas.buf, "{id}: as a whole draw");
        assert!(few != before, "{id}: and something moved");
    }

    // A tape or a skin has no cover, so no lyric line is laid over the page: cassette-clear's went
    // across the seek bar and Shuffle.
    for id in cassettes.iter().chain(&["winamp-ember"]) {
        look::set_active(crate::looks::dress(&looks, id, None, &dir));
        let v = cinder_ui::np5::shown(Size::Big, cinder_ui::np5::Cover::BySize);
        let mut c = cinder_ui::canvas::Canvas::new();
        let f = cinder_ui::text::FontSet::load();
        cinder_ui::np5::render_line(&mut c, &cinder_ui::theme::Theme::day(), &f, v, "Words");
        assert!(c.buf == cinder_ui::canvas::Canvas::new().buf, "{id}");
    }

    // A theme's own place for the visualiser is in use until it is tapped, whatever the cover's
    // setting says; only its rows are drawn as it moves.
    look::set_active(crate::looks::dress(&looks, "winamp-ember", None, &dir));
    let mut u = fresh();
    let _ = crate::settings::set("v5_viz_on", "0");
    assert!(crate::viz::on());
    u.scene.viz_due = true;
    assert_eq!((u.take_due(), u.take_due()), (Some((75, 103)), None));
    u.tap(100, 90);
    assert!(!crate::viz::on());
    let get = |k| crate::settings::get(k);
    assert_eq!(get("v5_viz_own").as_deref(), Some("0"));
    assert_eq!(get("v5_viz_on").as_deref(), Some("0"));

    // Turned, a finger is where the page says.
    wear("scene-turned");
    let mut u = fresh();
    let sc = cinder_ui::scene::here(u.np()).0;
    let (i, b) = (sc.buttons.iter().enumerate())
        .find_map(|(i, b)| Some((i, b.as_ref()?)))
        .unwrap();
    let (x, y, w, h) = cinder_ui::scene::phys(true, b.rect);
    assert!(!u.scrub_hit(x + w / 2, y + h / 2));
    assert_eq!(u.scene.press, Some(Control::Button(i)));

    // The turned list runs across the panel: a sideways drag scrolls it and skips no song.
    let l = sc.list.unwrap();
    let (x, y, w, h) = cinder_ui::scene::phys(true, l.rect);
    let at = u.q().idx;
    assert!(!u.scrub_hit(x + w / 2, y + h / 2));
    assert!(u.swipe_track(l.row / 2, y + h / 2));
    assert!(u.swipe_track(l.row, y + h / 2));
    assert_eq!(u.swipe(1, x + w / 2, y + h / 2), ACT_NONE);
    // The top row's strip is the panel's right: page (8, list top) is panel (479 - top, 8).
    u.tap(479 - l.rect.1 - 2, l.rect.0 + 8);
    assert_eq!(u.q().idx, at + 1, "one row further");

    // A button on top of a slider is the button; beside it the slider still is.
    look::set_active(
        look::DataLook::parse(
            "over",
            "format = 2\nlayout.all.slider.1 = 24,600 432x40 do seek\n\
             layout.all.button.1 = 200,600 80x40 do next\n",
        )
        .unwrap(),
    );
    let mut u = fresh();
    assert!(!u.scrub_hit(240, 620));
    assert_eq!(u.tap(240, 620), ACT_NEXT);
    assert!(u.scrub_hit(100, 620));
    u.scrub_end();

    // A button over the visualiser: a hold on it is not the visualiser's underneath.
    look::set_active(
        look::DataLook::parse(
            "over-viz",
            "format = 2\nlayout.all.button.1 = 200,200 80x80 do next\n",
        )
        .unwrap(),
    );
    let _ = crate::viz::set_on(true);
    let mut u = fresh();
    assert_eq!(u.hold(240, 240), None);
    assert_eq!(u.sheet, None);
    assert_eq!(u.hold(120, 240), Some(ACT_NONE), "beside it, the chooser");
    let _ = crate::viz::set_on(false);

    // A theme with pictures is asked of the backend once chosen; what was worn stays until it has
    // them, then the theme goes on.
    let mut s = snapshot();
    s.looks = Arc::new(crate::looks::read(&dir));
    let _ = crate::settings::set("v5_theme", "pixel");
    let mut u = player(Size::Big, &Arc::new(s.clone()));
    u.prefs_rev = Some(0);
    u.draw(&Arc::new(s.clone()));
    assert!(u.cmds.iter().any(|c| matches!(c, Cmd::Dress)));
    assert_ne!(look::active().id, "pixel");
    let worn = crate::looks::dress(&s.looks, "pixel", None, &dir);
    Arc::make_mut(&mut s.looks).dressed = Some(worn);
    u.cmds.clear();
    u.draw(&Arc::new(s));
    assert!(!u.cmds.iter().any(|c| matches!(c, Cmd::Dress)));
    assert_eq!(look::active().id, "pixel");
    assert!(look::worn().files.bytes() > 0);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_themes_controls_answer() {
    in_child("ui::scene_ui_tests::scene_ui_worker");
}
