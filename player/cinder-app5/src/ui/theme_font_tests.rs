//! Look ▸ Theme says when the chosen theme's font is not installed.

use super::tests::{draw, test_ui};
use super::*;
use crate::prefs::Group;
use cinder_ui::look::DataLook;

const NOTE: &str = "This theme’s font needs the installer’s “Fonts for themes” option";

/// The line is there exactly when the theme's face cannot be drawn. tools/test_parts_files.sh runs
/// this a second time with an empty parts folder, where it has to be there.
#[test]
fn the_theme_page_says_when_its_font_is_not_installed() {
    let _turn = crate::settings::fresh();
    let mut s = Snapshot::default();
    let serif = DataLook::parse("serif", "format = 2\ntype.font = serif\n").unwrap();
    // One part alone asks for a face too.
    let title = DataLook::parse("title", "format = 2\ntype.title.font = serif\n").unwrap();
    Arc::make_mut(&mut s.looks).themes.extend([serif, title]);
    let s = Arc::new(s);
    let gone = cfg!(not(feature = "bundled-parts"))
        && std::env::var_os("CINDER_PARTS_DIR").is_none_or(|d| {
            !std::path::Path::new(&d)
                .join("CinderSerif-Regular.ttf")
                .exists()
        });
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    for (theme, asks) in [("serif", true), ("title", true), ("cinder", false)] {
        let _ = crate::settings::set("v5_theme", theme);
        u.go(Screen::Settings(Group::Themes));
        draw(&mut u, &s);
        let (rows, _) = u.set_rows(Group::Themes);
        let says = rows.iter().any(|r| r.label == NOTE);
        assert_eq!(says, asks && gone, "{theme}");
    }
    // Night's page speaks of night's theme.
    let _ = crate::settings::set("v5_theme", "cinder");
    let _ = crate::settings::set("v5_theme_night", "serif");
    u.go(Screen::Settings(Group::ThemesNight));
    draw(&mut u, &s);
    let (rows, _) = u.set_rows(Group::ThemesNight);
    assert_eq!(rows.iter().any(|r| r.label == NOTE), gone, "night");
}
