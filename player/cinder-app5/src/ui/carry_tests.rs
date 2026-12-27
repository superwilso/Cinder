//! The first v0.5 start on a player that had v0.4: what of its settings file carries over.

use super::tests::test_ui;
use super::*;
use crate::prefs::{self, Group};
use crate::settings;
use cinder_ui::set5::Kind as Row5;

/// A start on v0.4's file holding `v4`, v0.5's holding `v5` (None: v0.5 never ran). The settings'
/// writes are carried out, as the backend would. Returns the UI and v0.4's file afterwards.
fn start(v4: &str, v5: Option<&str>) -> (Ui, String) {
    let dir = std::env::temp_dir().join(format!("app5-carry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cinder_settings.conf");
    std::fs::write(&path, v4).unwrap();
    if let Some(v5) = v5 {
        std::fs::write(dir.join("cinder_v5.conf"), v5).unwrap();
    }
    unsafe {
        let c = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        settings::cinder_settings_load(c.as_ptr());
    }
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    u.apply_prefs();
    for cmd in u.cmds.drain(..) {
        if let Cmd::Save(save) = cmd {
            save.write();
        }
    }
    let after = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    (u, after)
}

/// The option Settings shows as chosen on the row called `label`.
fn shown(u: &Ui, group: Group, label: &str) -> String {
    let (rows, _) = prefs::rows(group, &u.snap, None);
    let row = rows.iter().find(|r| r.label == label).expect(label);
    match &row.kind {
        Row5::Pick(options, k) => options[*k].clone(),
        _ => panic!("{label} is not a choice"),
    }
}

#[test]
fn only_v04s_largest_text_becomes_huge_and_v05s_own_choice_wins() {
    let _turn = settings::fresh();
    for (scale, size) in [("140", Size::Huge), ("130", Size::Big), ("80", Size::Big)] {
        let (u, _) = start(&format!("big_view=1\nui_scale={scale}\n"), None);
        assert_eq!((u.size, prefs::size()), (size, size), "{scale}");
    }
    let (u, _) = start("ui_scale=140\n", Some("v5_size=big\n"));
    assert_eq!(u.size, Size::Big);
}

#[test]
fn the_first_start_welcomes_and_leaves_v04s_file_alone() {
    let _turn = settings::fresh();
    let file =
        "home_screen=library\nui_scale=140\nnp_swipe_up=menu\nnp_swipe_down=upnext\nstyle=cinder\n";
    let (u, after) = start(file, None);
    assert!(u.screen == Screen::Settings(Group::Welcome));
    assert_eq!(after, file, "byte for byte");
}

#[test]
fn start_on_carries_over() {
    let _turn = settings::fresh();
    let seen = Some("v5_intro=1\n");
    let (u, _) = start("home_screen=library\n", seen);
    assert!(u.screen == Screen::Library);
    let (u, _) = start("home_screen=menu\n", seen);
    assert!(u.sheet == Some(Sheet::Places));
    // Last screen with nothing noted yet: Now Playing.
    for (word, name) in [("now_playing", "Now Playing"), ("last", "Last screen")] {
        let (u, _) = start(&format!("home_screen={word}\n"), seen);
        assert!(
            u.screen == Screen::NowPlaying && u.sheet.is_none(),
            "{word}"
        );
        assert_eq!(shown(&u, Group::Playback, "Start on"), name, "{word}");
    }
}

/// Every word v0.4 could save for a swipe: Controls names what the swipe then does.
#[test]
fn a_v04_swipe_does_what_controls_says() {
    let _turn = settings::fresh();
    let words = [
        "off",
        "menu",
        "sound",
        "eq",
        "upnext",
        "bluetooth",
        "library",
        "folders",
    ];
    for (dy, key, label) in [
        (-200, "np_swipe_up", "Swipe up on Now Playing"),
        (200, "np_swipe_down", "Swipe down on Now Playing"),
    ] {
        for word in words {
            let (mut u, _) = start(&format!("{key}={word}\n"), Some("v5_intro=1\n"));
            let says = shown(&u, Group::Controls, label);
            u.np_swipe(dy);
            let did = match (u.screen, u.sheet) {
                (Screen::UpNext, _) => "Up Next",
                (Screen::Library, _) if u.lib.view == View::Folders => "Folders",
                (Screen::Library, _) => "Library",
                (Screen::Sound(crate::sound::Page::Eq), _) => "Equalizer",
                (Screen::Sound(_), _) => "Sound",
                (Screen::Bt(_), _) => "Bluetooth",
                (_, Some(Sheet::Shelf)) => "Shelf",
                (_, Some(Sheet::Places)) => "Places",
                (Screen::NowPlaying, None) => "Off",
                _ => "?",
            };
            assert_eq!(says, did, "{key}={word}");
        }
    }
}
