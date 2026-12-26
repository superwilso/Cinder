//! Night's colours follow the Brightness row (v0.4's `NIGHT_LEVEL_PCT`): the shell pins the
//! backlight to its floor at night, so this is all the row has left.

use super::tests::{draw, test_ui};
use super::*;
use crate::prefs::Group;

fn snap() -> Arc<Snapshot> {
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    Arc::new(Snapshot {
        library: std::sync::Arc::new(lib),
        title: "Atlas Hands".into(),
        artist: "Benjamin Francis Leftwich".into(),
        ..Snapshot::default()
    })
}

/// All the light the panel is asked to let through.
fn light(u: &mut Ui, s: &Arc<Snapshot>, level: u8) -> u64 {
    let _ = crate::settings::set("brightness", &level.to_string());
    draw(u, s);
    u.canvas.to_rgb_bytes().iter().map(|&b| u64::from(b)).sum()
}

/// Now Playing, the Library, the Look page, the pull-down and the lock screen.
fn places() -> [(&'static str, Screen, Option<Sheet>, bool); 5] {
    [
        ("now playing", Screen::NowPlaying, None, false),
        ("library", Screen::Library, None, false),
        ("look", Screen::Settings(Group::Look), None, false),
        ("pull-down", Screen::NowPlaying, Some(Sheet::Quick), false),
        ("lock", Screen::NowPlaying, None, true),
    ]
}

#[test]
fn at_night_every_screen_follows_the_brightness_row() {
    let _turn = crate::settings::fresh();
    let s = snap();
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    for night in [false, true] {
        crate::settings::remember("night_now", if night { "1" } else { "0" });
        for (name, screen, sheet, locked) in places() {
            u.go(screen);
            (u.sheet, u.locked) = (sheet, locked);
            let [one, three, five] = [1, 3, 5].map(|k| light(&mut u, &s, k));
            if night {
                assert!(
                    one < three && three < five,
                    "{name}: {one} {three} {five} at night"
                );
            } else {
                // The Look page draws the row itself.
                if name != "look" && name != "pull-down" {
                    assert!(one == three && three == five, "{name} by day");
                }
            }
        }
    }
}

/// The top step is Night as it was drawn before the row did anything.
#[test]
fn nights_top_step_is_the_themes_own_night() {
    let _turn = crate::settings::fresh();
    let s = snap();
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    crate::settings::remember("night_now", "1");
    light(&mut u, &s, 5);
    let own = crate::prefs::chosen(&s)
        .tokens
        .theme(true, crate::prefs::accent());
    assert_eq!(u.theme, own);
    light(&mut u, &s, 1);
    assert_eq!(u.theme, own.scaled(Theme::NIGHT_LEVEL_PCT[0]));
}

/// Where the backlight itself goes under Sony's floor, the colours stop doing its work: the top three
/// steps are the theme's own, and the page takes them as soon as the shell says so.
#[test]
fn a_backlight_that_follows_leaves_the_colours_clearer() {
    let _turn = crate::settings::fresh();
    let s = snap();
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    crate::settings::remember("night_now", "1");
    crate::settings::cinder_night_tick();
    let dim = |u: &mut Ui| {
        [1, 2, 3, 4, 5].map(|k| {
            light(u, &s, k);
            u.theme.dim_pct
        })
    };
    assert_eq!(dim(&mut u), Theme::NIGHT_LEVEL_PCT);
    crate::settings::cinder_set_night_light(1);
    assert_eq!(crate::settings::cinder_night_tick(), ACT_THEME);
    assert_eq!(crate::settings::cinder_night_tick(), ACT_NONE, "once");
    assert_eq!(dim(&mut u), [52, 74, 100, 100, 100]);
    crate::settings::cinder_set_night_light(0);
    assert_eq!(
        crate::settings::cinder_night_tick(),
        ACT_THEME,
        "refused later"
    );
    assert_eq!(dim(&mut u), Theme::NIGHT_LEVEL_PCT);
}

/// Theme tiles and accent dots are colours of their own, not the page's: they follow too.
#[test]
fn at_night_the_tiles_and_dots_follow_too() {
    let _turn = crate::settings::fresh();
    let s = snap();
    let mut u = test_ui();
    crate::settings::remember("night_now", "1");
    let brightest = |u: &mut Ui, level: u8| {
        let _ = crate::settings::set("brightness", &level.to_string());
        u.prefs_rev = Some(0);
        draw(u, &s);
        // Under the status bar and the title.
        u.canvas.to_rgb_bytes()[480 * 3 * 120..]
            .iter()
            .copied()
            .max()
            .unwrap()
    };
    for g in [
        Group::Themes,
        Group::ThemesNight,
        Group::Colours,
        Group::Accent,
    ] {
        u.go(Screen::Settings(g));
        let (one, five) = (brightest(&mut u, 1), brightest(&mut u, 5));
        assert!(
            u32::from(one) <= u32::from(five) * 30 / 100,
            "{g:?}: {one} of {five}"
        );
    }
}

/// Both places the row is: a tap on it repaints, darker, with nothing else happening.
#[test]
fn a_tap_on_the_row_repaints_at_once() {
    use cinder_ui::{set5, set5::SetHit, sheet5};
    let _turn = crate::settings::fresh();
    let s = snap();
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    crate::settings::remember("night_now", "1");
    for quick in [false, true] {
        let _ = crate::settings::set("brightness", "5");
        u.go(Screen::Settings(Group::Look));
        u.sheet = quick.then_some(Sheet::Quick);
        draw(&mut u, &s);
        let g = if quick { Group::Quick } else { Group::Look };
        let (rows, acts) = u.set_rows(g);
        let step = |x, y| match quick {
            false => u.set_hit(g, x, y),
            true => {
                let l = set5::lay_tight(&u.fonts, &u.theme, u.size, &rows);
                sheet5::rows_hit(&rows, &l, x, y).flatten()
            }
        };
        // The dimmest of the five.
        let (x, y) = (44..800)
            .flat_map(|y| (4..480).step_by(4).map(move |x| (x, y)))
            .find(|&(x, y)| {
                matches!(step(x, y), Some(SetHit::Opt(i, 0))
                    if matches!(acts[i], crate::prefs::What::Steps("brightness", ..)))
            })
            .expect("the Brightness row");
        u.dirty = false;
        u.tap(x, y);
        assert!(u.dirty, "quick {quick}: a frame is due");
        draw(&mut u, &s);
        assert_eq!(u.theme.dim_pct, Theme::NIGHT_LEVEL_PCT[0], "quick {quick}");
    }
}
