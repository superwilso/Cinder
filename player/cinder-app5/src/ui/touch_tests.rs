//! How big the area is that answers each button, row and chip of v0.5, at both sizes.
//! A finger needs about 52 px on this screen (8 mm).
use super::tests::{draw, test_ui};
use super::*;
use cinder_ui::set5::{self, SetHit};
use std::collections::BTreeMap;
use std::fmt::Debug;

/// What answers under a finger anywhere in `w` × `h`, with the size of each one's area.
fn areas<H: Debug>(h: i32, hit: impl Fn(i32, i32) -> Option<H>) -> Vec<(String, i32, i32)> {
    let mut all: BTreeMap<String, (i32, i32, i32, i32)> = BTreeMap::new();
    for y in (0..h).step_by(2) {
        for x in (0..480).step_by(4) {
            if let Some(k) = hit(x, y) {
                let b = all.entry(format!("{k:?}")).or_insert((x, y, x, y));
                *b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
            }
        }
    }
    let size = |(k, b): (String, (i32, i32, i32, i32))| (k, b.2 - b.0 + 4, b.3 - b.1 + 2);
    all.into_iter().map(size).collect()
}

/// The keyboard is left out: ten letters share a row, so they are 44–48 px wide.
#[test]
fn every_button_and_row_is_big_enough_for_a_finger() {
    let _one = crate::settings::fresh();
    let mut lib = cinder_ui::Library::sample();
    lib.prepare_order();
    let s = Arc::new(Snapshot {
        library: Arc::new(lib),
        ..Snapshot::default()
    });
    for size in [Size::Big, Size::Huge] {
        let mut u = test_ui();
        u.size = size;
        draw(&mut u, &s);
        let show = |name: &str, v: Vec<(String, i32, i32)>| {
            for (k, w, h) in v {
                // The last row of a list is half behind the bar.
                let cut =
                    name.starts_with("Page(") && (k.starts_with("Item") || k.starts_with("More"));
                assert!(w >= 52 && (h >= 52 || cut), "{size:?} {name}: {k} {w}x{h}");
            }
        };
        let rows = |name: &str, rows: Vec<set5::Row>| {
            let l = set5::settings(&u.fonts, &u.theme, size, &rows);
            show(name, areas(l.h, |x, y| set5::rows_hit(&rows, &l, x, y)));
        };
        use crate::prefs::Group::*;
        for g in [
            All,
            Look,
            Playback,
            Library,
            Moods,
            Controls,
            Power,
            Clock,
            System,
            About,
            Device,
            Storage,
            Language,
            Quick,
            Power2,
            Themes,
            ThemesNight,
            Colours,
            Adjust,
            AdjustNight,
            Database,
            Viz,
            Updates,
            Zone,
            Help,
            Welcome,
        ] {
            rows(&format!("{g:?}"), u.set_rows(g).0);
        }
        use crate::wifi::Page as W;
        for p in [
            W::Main,
            W::Networks,
            W::Options,
            W::AirPlay,
            W::Phone,
            W::Radio,
            W::Speakers,
            W::Servers,
        ] {
            rows(&format!("wifi {p:?}"), u.wifi_rows(p).0);
        }
        use crate::{bt, sound::Page as S};
        for p in [
            bt::Page::Main,
            bt::Page::Pair,
            bt::Page::Quality,
            bt::Page::Forget,
            bt::Page::Receiver,
        ] {
            rows(&format!("bt {p:?}"), u.bt_rows(p).0);
        }
        for p in [
            S::Main,
            S::Eqs,
            S::Eq,
            S::Tone,
            S::More,
            S::Dac,
            S::Curve,
            S::Nc,
            S::Scapes,
            S::Presets,
        ] {
            rows(&format!("sound {p:?}"), crate::sound::rows(p).0);
        }
        rows("fm", crate::fm::rows().0);
        rows("usbdac", crate::usbdac::rows().0);
        show(
            "chrome",
            areas(800, |x, y| {
                u.set_hit(All, x, y)
                    .filter(|h| !matches!(h, SetHit::Row(_) | SetHit::Opt(..)))
            }),
        );
        for (view, n) in [
            (View::Songs, s.library.songs.len()),
            (View::Albums, 9),
            (View::Playlists, 9),
        ] {
            u.lib.view = view;
            show(
                &format!("lib {view:?}"),
                areas(800, |x, y| {
                    lib5::hit(&u.fonts, &u.theme, size, &u.lib, n, x, y)
                }),
            );
        }
        let (al, ar) = (&s.library.album_groups[0].albums[0], &s.library.artists[0]);
        let pages = [
            Kind::Album(al.album_id, al.name.clone()),
            Kind::Artist(ar.name.clone()),
        ];
        let ids: Vec<i64> = s.library.songs.iter().map(|r| r.object_id).collect();
        u.play(&ids, 1);
        for to in pages.map(Screen::Page).into_iter().chain([Screen::UpNext]) {
            u.go(to.clone());
            draw(&mut u, &s);
            let name = format!("{to:?}");
            match to {
                Screen::UpNext => show(&name, areas(800, |x, y| u.up_hit(x, y))),
                _ => show(&name, areas(800, |x, y| u.page_hit(x, y))),
            }
        }
        let some = |h| (h != SheetHit::Panel).then_some(h);
        show(
            "song sheet",
            areas(800, |_, y| some(sheet5::song_actions_hit(size, 8, y))),
        );
        show(
            "sort",
            areas(800, |x, y| some(sheet5::sort_hit(size, 6, true, x, y))),
        );
        show("filter", areas(800, |_, y| some(sheet5::filter_hit(3, y))));
        show(
            "genre",
            areas(800, |_, y| some(sheet5::genre_hit(30, 0, y))),
        );
        show(
            "places",
            areas(800, |x, y| some(sheet5::places_hit(size, 6, 6, 0, x, y))),
        );
        show("shelf", areas(800, |x, y| Some(u.shelf_hit(x, y))));
    }
}
