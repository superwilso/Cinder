//! The settings page on the themes site shows `cinder_ui::settings_keys`. These tests hold that
//! list to the player: the same words, choices and defaults as the Settings pages, the values the
//! readers really take, and every row that has a line in the files.

use crate::prefs::{self, Group, What};
use crate::settings;
use cinder_ui::settings_keys::{list, Kind, Setting, Ver};

/// The list's entry for `key`. (A bit's key is there once per bit; no row asks for one of those.)
fn entry<'a>(all: &'a [Setting], key: &str) -> Option<&'a Setting> {
    all.iter().find(|s| s.key == key)
}

/// Rows the page leaves out: battery care is the device's, not the file's.
const LEFT_OUT: [&str; 1] = ["battery_care_now"];

#[test]
fn the_page_says_what_the_settings_rows_say() {
    let all = list(Ver::V5);
    let groups = [
        Group::Look,
        Group::Viz,
        Group::Playback,
        Group::Library,
        Group::Moods,
        Group::Controls,
        Group::Power,
        Group::Clock,
        Group::Quick,
    ];
    let mut rows = 0;
    for (label, help, what) in groups.into_iter().flat_map(prefs::lines) {
        let (key, default, options) = match *what {
            What::Flag(key, d, _) => (key, u8::from(d).to_string(), None),
            What::Choice(key, opts, d, _) => (key, opts[d].0.to_string(), Some(opts)),
            What::Steps(key, _, d, _) => (key, d.to_string(), None),
            _ => continue,
        };
        if LEFT_OUT.contains(&key) {
            continue;
        }
        rows += 1;
        let s = entry(&all, key).unwrap_or_else(|| panic!("{key} is not in settings_keys.rs"));
        assert_eq!(s.label, *label, "{key}");
        assert_eq!(s.default, default, "{key}");
        // The page may say more, where a row has no second line.
        assert!(help.is_empty() || s.help == *help, "{key}: {help:?}");
        match (&s.kind, options) {
            (Kind::Choice(got), Some(want)) => {
                let want: Vec<(String, String)> =
                    want.iter().map(|o| (o.0.into(), o.1.into())).collect();
                assert_eq!(*got, want, "{key}");
            }
            (Kind::Slider { lo: 1, hi: 5, .. }, None) => {}
            (Kind::Switch, None) => {}
            (kind, _) => panic!("{key} is a {kind:?}"),
        }
    }
    assert!(rows > 25, "only {rows} rows were compared");
}

/// The rows that are not in `prefs::lines`: each reader takes the page's default and its values.
#[test]
fn the_readers_take_what_the_page_writes() {
    let _turn = settings::fresh();
    let all = list(Ver::V5);
    let write = |key: &str, v: &str| drop(settings::set(key, v));
    let default = |key: &str| entry(&all, key).expect(key).default.clone();
    let options = |key: &str| match &entry(&all, key).expect(key).kind {
        Kind::Choice(o) | Kind::Tools(o) => o.clone(),
        k => panic!("{key} is a {k:?}"),
    };
    // Nothing written: the readers' own defaults.
    assert_eq!(prefs::day_theme_id(), default("v5_theme"));
    assert_eq!(prefs::colours_id(), default("v5_colours"));
    assert_eq!(prefs::accent().index().to_string(), default("accent"));
    assert_eq!(crate::sound::bands::<10>("eq"), [0; 10]);
    assert_eq!(default("eq"), "0,0,0,0,0,0,0,0,0,0");
    assert!(crate::sound_pages::on_codec(), "{}", default("jack_eq"));
    assert_eq!(crate::viz::kind().to_string(), default("viz_kind"));
    assert_eq!(
        settings::cinder_get_bt_codec().to_string(),
        default("bt_codec")
    );
    assert_eq!(
        settings::cinder_get_balance().to_string(),
        default("balance100")
    );

    write("v5_size", "huge");
    assert_eq!(prefs::size(), cinder_ui::np5::Size::Huge);
    for (i, (v, _)) in options("accent").iter().enumerate() {
        write("accent", v);
        assert_eq!(prefs::accent().index(), i);
    }
    let tools: Vec<String> = options("v5_toolbar").into_iter().map(|o| o.0).collect();
    for five in tools.chunks(5) {
        write("v5_toolbar", &five.join(","));
        let got: Vec<&str> = prefs::tools().iter().map(|t| t.token()).collect();
        assert_eq!(got, five);
    }
    for (v, _) in options("v5_usb_cable") {
        write("v5_usb_cable", &v);
        crate::usb::cinder_usb_cable_mode();
    }
    // The theme's switches: every `{theme}` line is one `adjust.rs` reads.
    let t = cinder_ui::look::DataLook::default();
    let adjust: Vec<&Setting> = all.iter().filter(|s| s.key.contains("{theme}")).collect();
    assert_eq!(adjust.len(), crate::adjust::Key::ALL.len());
    for (s, k) in adjust.iter().zip(crate::adjust::Key::ALL) {
        let (label, help, words) = k.row();
        assert_eq!((s.label.as_str(), s.help), (label, help));
        let Kind::Choice(o) = &s.kind else {
            panic!("{}", s.key)
        };
        let words = words.unwrap_or(["Off", "On"]);
        assert_eq!([o[1].1.as_str(), o[2].1.as_str()], words, "{}", s.key);
        for on in [false, true] {
            write(&s.key.replace("{theme}", &t.id), if on { "1" } else { "0" });
            assert_eq!(crate::adjust::on_for(&t, k), on, "{}", s.key);
        }
    }
}
