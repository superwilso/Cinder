//! Look ▸ Theme with variations: one tile a family, its sheet, and the way back to it.

use super::tests::{draw, test_ui};
use super::*;
use crate::prefs::{self, Group, What};
use crate::settings;
use cinder_ui::set5::{self, Kind, SetHit};
use cinder_ui::theme5::Mini;

/// The built-ins and the bundle, as a player with the bundle lists them.
fn bundled() -> Arc<Snapshot> {
    let mut s = Snapshot::default();
    let none = std::env::temp_dir().join(format!("app5-family-{}", std::process::id()));
    s.looks = Arc::new(crate::looks::read(&none));
    Arc::new(s)
}

fn index(s: &Snapshot, id: &str) -> usize {
    s.looks.themes.iter().position(|t| t.id == id).expect(id)
}

/// The theme page's tiles and the one outlined.
fn tiles(u: &Ui, g: Group) -> (Vec<Mini>, usize) {
    let (mut rows, _) = u.set_rows(g);
    match rows.remove(0).kind {
        Kind::Themes(m, sel) => (m, sel),
        _ => panic!("no tiles"),
    }
}

fn page(u: &mut Ui, s: &Arc<Snapshot>, g: Group) {
    u.prefs_rev = Some(0);
    u.go(Screen::Settings(g));
    draw(u, s);
}

/// Somewhere that taps tile `k` of the theme page.
fn on_tile(u: &mut Ui, g: Group, k: usize) -> (i32, i32) {
    // The rows once: building them for every pixel tried takes minutes.
    let (rows, _) = u.set_rows(g);
    let l = u.set_laid(&rows, true);
    for _ in 0..40 {
        let want = Some(SetHit::Opt(0, k));
        let at = (44..760)
            .step_by(4)
            .flat_map(|y| (4..480).step_by(4).map(move |x| (x, y)))
            .find(|&(x, y)| set5::hit(u.size, &rows, &l, u.page_scroll, x, y) == want);
        if let Some(at) = at {
            return at;
        }
        u.page_scroll += 100;
    }
    panic!("tile {k} is nowhere")
}

/// Somewhere that taps member `j` in the open sheet.
fn on_member(u: &Ui, s: &Snapshot, night: bool, j: usize) -> (i32, i32) {
    let Some(Sheet::Family(k)) = u.sheet else {
        panic!("no sheet, but {:?}", u.sheet)
    };
    let (_, rows, _) = prefs::family_rows(s, night, k.into()).unwrap();
    let l = cinder_ui::set5::lay_tight(&u.fonts, &u.theme, u.size, &rows);
    let want = Some(Some(SetHit::Opt(1, j)));
    (0..800)
        .step_by(4)
        .flat_map(|y| (4..480).step_by(4).map(move |x| (x, y)))
        .find(|&(x, y)| sheet5::rows_hit_at(&rows, &l, x, y, u.pick_scroll) == want)
        .unwrap_or_else(|| panic!("member {j} is nowhere"))
}

/// The tile of the family `id` is in.
fn tile_of(s: &Snapshot, id: &str) -> usize {
    let i = index(s, id);
    cinder_ui::look::families(&s.looks.themes)
        .iter()
        .position(|f| f.contains(&i))
        .unwrap()
}

#[test]
fn a_family_is_one_tile_showing_and_outlining_the_one_in_use() {
    let _turn = settings::fresh();
    let s = bundled();
    let mut u = test_ui();
    page(&mut u, &s, Group::Themes);
    let (minis, sel) = tiles(&u, Group::Themes);
    // Every theme is on one tile: 56 themes, 31 of them variations.
    assert_eq!(minis.len(), s.looks.themes.len() - 31);
    assert_eq!(
        minis.iter().map(|m| m.count).sum::<usize>(),
        s.looks.themes.len()
    );
    let winamp = tile_of(&s, "winamp-ember");
    let named = |m: &Mini| (m.name.clone(), m.count);
    assert_eq!(named(&minis[winamp]), ("Winamp".into(), 4));
    assert_eq!(
        named(&minis[tile_of(&s, "cassette-clear")]),
        ("Cassette".into(), 3)
    );
    assert_eq!(named(&minis[0]), ("Cinder".into(), 4));
    assert_eq!(sel, 0);
    let base = minis[winamp].look;
    // A variation in use: its family's tile is outlined and drawn as it is.
    let _ = settings::set("v5_theme", "winamp-pocket");
    let (minis, sel) = tiles(&u, Group::Themes);
    assert_eq!(sel, winamp);
    assert_ne!(minis[winamp].look, base);
    assert_eq!(named(&minis[winamp]), ("Winamp".into(), 4));
    // Night's page: "Same" first, then the families; Night's own variation outlines its own.
    let (night, sel) = tiles(&u, Group::ThemesNight);
    assert_eq!((night.len(), sel), (minis.len() + 1, 0));
    assert_eq!(named(&night[0]), ("Same".into(), 1));
    let _ = settings::set("v5_theme_night", "cassette-upright");
    let (_, sel) = tiles(&u, Group::ThemesNight);
    assert_eq!(sel, 1 + tile_of(&s, "cassette-upright"));
    let (rows, acts) = u.set_rows(Group::Themes);
    assert_eq!(acts[0], What::ThemeTile);
    // The Adjust row names the theme in full.
    let adjust = rows.iter().find(|r| r.label == "Adjust").unwrap();
    assert_eq!(adjust.kind, Kind::Nav("Winamp Pocket".into()));
}

#[test]
fn a_family_tile_opens_its_sheet_and_a_trial_ends_on_it_again() {
    let _turn = settings::fresh();
    for (size, night) in [
        ("big", false),
        ("huge", false),
        ("big", true),
        ("huge", true),
    ] {
        let _ = settings::set("v5_size", size);
        let _ = settings::set("v5_theme", "cinder");
        let _ = settings::set("v5_theme_night", "");
        let s = bundled();
        let mut u = test_ui();
        u.size = prefs::size();
        let (g, key) = match night {
            false => (Group::Themes, "v5_theme"),
            true => (Group::ThemesNight, "v5_theme_night"),
        };
        let there = Screen::Settings(g);
        let k = tile_of(&s, "winamp-ember");
        page(&mut u, &s, g);
        let (x, y) = on_tile(&mut u, g, k + usize::from(night));
        let scroll = u.page_scroll;
        u.tap(x, y);
        draw(&mut u, &s);
        let open = Some(Sheet::Family(k as u8));
        assert_eq!((u.sheet, &u.screen), (open, &there), "{size} {night}");
        let (title, _, members) = prefs::family_rows(&s, night, k).unwrap();
        assert_eq!((title.as_str(), members.len()), ("Winamp", 4));

        // A member is tried at once; Go back, Back and the seconds' end come back to the sheet.
        let big = members
            .iter()
            .position(|&i| s.looks.themes[i].id == "winamp-ember-big");
        let (x, y) = on_member(&u, &s, night, big.unwrap());
        for way in ["go back", "back", "time"] {
            u.tap(x, y);
            u.canvas.track_text();
            draw(&mut u, &s);
            // The bar names it as the sheet did: "Winamp Ember Big" was cut before the last word.
            let said = u.canvas.text_runs();
            assert!(said.iter().any(|w| w == "Big"), "{size} {night}: {said:?}");
            assert_eq!(u.screen, Screen::NowPlaying, "{way}");
            assert_eq!(u.sheet, None, "{way}");
            assert_eq!(prefs::theme_id(), "winamp-ember-big", "{way}");
            match way {
                "go back" => u.end_trial(false),
                "back" => u.back(),
                _ => {
                    u.trial.at = Some(Instant::now() - Duration::from_secs(16));
                    u.tick();
                }
            }
            draw(&mut u, &s);
            assert_eq!(
                (u.sheet, &u.screen, u.page_scroll),
                (open, &there, scroll),
                "{way}"
            );
        }
        u.end_trial(false);

        // Keep: the folder's name is what is kept, and Back is the page without the sheet.
        u.tap(x, y);
        u.end_trial(true);
        assert_eq!(settings::get(key).as_deref(), Some("winamp-ember-big"));
        u.back();
        draw(&mut u, &s);
        assert_eq!((u.sheet, &u.screen), (None, &there));

        // The one in use, tapped in the sheet, opens its Adjust page, and Back the sheet.
        let (x, y) = on_tile(&mut u, g, k + usize::from(night));
        u.tap(x, y);
        let (x, y) = on_member(&u, &s, night, big.unwrap());
        u.tap(x, y);
        let adjust = if night {
            Group::AdjustNight
        } else {
            Group::Adjust
        };
        assert_eq!((u.sheet, &u.screen), (None, &Screen::Settings(adjust)));
        u.back();
        assert_eq!((u.sheet, &u.screen), (open, &there));
        // Close.
        u.tap(240, 780);
        assert_eq!(u.sheet, None);
    }
}

#[test]
fn a_family_with_more_than_the_screen_holds_scrolls() {
    let _turn = settings::fresh();
    let mut s = Snapshot::default();
    let looks = Arc::make_mut(&mut s.looks);
    for i in 0..14 {
        let mut t = cinder_ui::look::DataLook::default();
        (t.id, t.name, t.of) = (
            format!("v{i}"),
            format!("Cinder {i}"),
            Some("cinder".into()),
        );
        looks.themes.push(t);
    }
    let s = Arc::new(s);
    let mut u = test_ui();
    page(&mut u, &s, Group::Themes);
    let (x, y) = on_tile(&mut u, Group::Themes, 0);
    u.tap(x, y);
    draw(&mut u, &s);
    let (_, rows, members) = prefs::family_rows(&s, false, 0).unwrap();
    let l = cinder_ui::set5::lay_tight(&u.fonts, &u.theme, u.size, &rows);
    let max = sheet5::rows_max_scroll(&l);
    assert!(max > 0 && members.len() == 15, "{max} {}", members.len());
    let head = u.canvas.buf[..480 * (sheet5::rows_top(&l) + 80) as usize].to_vec();
    u.drag(100_000);
    draw(&mut u, &s);
    assert_eq!(u.pick_scroll, max);
    // The tiles scrolled away stay off the head, and are not tapped there.
    assert!(
        u.canvas.buf[..head.len()] == head[..],
        "tiles over the head"
    );
    for y in 44..sheet5::rows_top(&l) + 80 {
        let hit = sheet5::rows_hit_at(&rows, &l, 80, y, u.pick_scroll);
        assert_eq!(hit, Some(None), "y={y}");
    }
    // The last is there to try.
    let (x, y) = on_member(&u, &s, false, 14);
    u.tap(x, y);
    assert_eq!(prefs::theme_id(), "v13");
    u.end_trial(false);
    assert_eq!(u.pick_scroll, max, "where it was left");
}

/// With only the themes in use read, a theme page says so, asks for the rest once, and has no tile
/// that could move under a finger.
#[test]
fn a_theme_page_asks_once_for_the_whole_list() {
    let _turn = settings::fresh();
    let dir = std::env::temp_dir().join(format!("app5-asks-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let conf = dir.join("cinder_settings.conf");
    std::fs::write(&conf, "").unwrap();
    let path = std::ffi::CString::new(conf.to_str().unwrap()).unwrap();
    unsafe { settings::cinder_settings_load(path.as_ptr()) };
    let full = bundled();
    let mut s = Snapshot::clone(&full);
    let looks = Arc::make_mut(&mut s.looks);
    looks.themes.truncate(1);
    looks.more = true;
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    let asks = |u: &mut Ui| {
        u.apply_prefs();
        u.cmds
            .drain(..)
            .filter(|c| matches!(c, Cmd::Themes(_)))
            .count()
    };
    u.snap = Arc::new(s);
    assert_eq!(asks(&mut u), 0, "Now Playing needs no list");
    u.screen = Screen::Settings(Group::Themes);
    assert_eq!([asks(&mut u), asks(&mut u)], [1, 0]);
    let (rows, _) = u.set_rows(Group::Themes);
    assert_eq!((rows.len(), rows[0].label.as_str()), (1, "Loading…"));
    u.snap = full;
    assert_eq!(asks(&mut u), 0);
    let (rows, _) = u.set_rows(Group::Themes);
    assert!(matches!(&rows[0].kind, Kind::Themes(m, _) if m.len() > 20));
    std::fs::remove_dir_all(&dir).unwrap();
}
