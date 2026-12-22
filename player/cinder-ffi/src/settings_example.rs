//! `cinder_settings.example.conf` lists every key the loader reads (#66). Hand-written, because
//! the allowed values and the grouping are prose; this test is the drift check: add a key to the
//! loader (or an opt-in switch to `Opt`) without listing it and CI fails here.

const EXAMPLE: &str = include_str!("../../../cinder-home/deploy/cinder_settings.example.conf");
const LOADER: &str = include_str!("settings_io.rs");
const PROFILE: &str = include_str!("lib.rs");

/// `"key" =>` and `"a" | "b" =>` arms, which is how the loader names the keys it reads.
fn arm_keys(src: &str, only: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    for line in src.lines() {
        let t = line.trim_start();
        if !t.starts_with('"') || !t.contains("=>") {
            continue;
        }
        for part in t.split("=>").next().unwrap().split('|') {
            let k = part.trim().trim_matches('"');
            let plain = k.starts_with(|c: char| c.is_ascii_lowercase())
                && k.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
            if plain && only(k) {
                out.push(k.to_string());
            }
        }
    }
    out
}

#[test]
fn the_example_lists_every_key_the_loader_reads() {
    let listed: Vec<&str> = EXAMPLE
        .lines()
        .filter_map(|l| l.strip_prefix('#'))
        .filter_map(|l| l.split_once('=').map(|(k, _)| k))
        .collect();
    let mut want = arm_keys(LOADER, |_| true);
    want.extend(arm_keys(PROFILE, |k| k.starts_with("bank_")));
    want.extend(cinder_ui::opt::Opt::ALL.iter().map(|o| o.key().to_string()));
    assert!(want.len() > 80, "the scan found only {} keys", want.len());
    let missing: Vec<&String> = want
        .iter()
        .filter(|k| !listed.contains(&k.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "cinder-home/deploy/cinder_settings.example.conf lacks: {missing:?}"
    );
}

/// Every value the settings page on the themes site offers for v0.4 (`cinder_ui::settings_keys`):
/// loaded from a file, it is saved back as it was, and a file without it saves the default.
#[test]
fn every_value_on_the_settings_page_is_read_and_kept() {
    super::tests::run_child(
        "settings_example::the_settings_page_child",
        "CINDER_SETTINGS_PAGE_CHILD",
    );
}

#[test]
fn the_settings_page_child() {
    use cinder_ui::settings_keys::{list, Kind, Setting, Ver};
    if std::env::var_os("CINDER_SETTINGS_PAGE_CHILD").is_none() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cinder_settings_page_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cinder_settings.conf");
    let path_c = std::ffi::CString::new(path.to_string_lossy().as_bytes()).unwrap();
    // What the player would save after reading a file of `line`.
    let saved = |line: &str| -> std::collections::HashMap<String, String> {
        std::fs::write(&path, line).unwrap();
        super::cinder_render_shutdown();
        assert_eq!(super::cinder_render_init(), 0);
        super::cinder_settings_load(path_c.as_ptr());
        super::settings_body(super::cell().lock().unwrap().as_ref().unwrap())
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    let values = |s: &Setting| -> Vec<String> {
        let same = |names: &[String], v: &str| vec![v; names.len()].join(",");
        match &s.kind {
            Kind::Switch => vec!["0".into(), "1".into()],
            Kind::Bit(b) => vec![(1 << b).to_string()],
            Kind::Choice(o) => o.iter().map(|o| o.0.clone()).collect(),
            Kind::Slider { lo, hi, .. } => vec![lo.to_string(), hi.to_string()],
            Kind::Bands { names, lo, hi, .. } => {
                vec![same(names, &lo.to_string()), same(names, &hi.to_string())]
            }
            Kind::Curve => vec!["0,17,33,50,67,83,100".into()],
            Kind::Each { names, options } => options.iter().map(|o| same(names, &o.0)).collect(),
            Kind::Time => vec!["06:45".into()],
            Kind::Minutes => vec!["1290".into()],
            Kind::Palette | Kind::File(_) => vec!["some-name".into()],
            Kind::Tools(_) | Kind::Theme(_) | Kind::Colours | Kind::Colour => {
                panic!("{} is v0.5's", s.key)
            }
        }
    };
    let start = saved("");
    let mut wrong = Vec::new();
    for s in list(Ver::V4) {
        let now = start.get(&s.key).map_or("", String::as_str);
        let default = match s.kind {
            Kind::Bit(b) => (now.parse::<i32>().unwrap() >> b & 1).to_string(),
            _ => now.to_string(),
        };
        if default != s.default {
            wrong.push(format!("{} starts as {default}, not {}", s.key, s.default));
        }
        for v in values(&s) {
            // Only an installed language can be chosen, and a test has English alone.
            if s.key == "language" && v != "en" {
                continue;
            }
            // Big view has a text size of its own, so its line always goes before that one.
            let big = ["", "big_view=1\n"][usize::from(s.key == "ui_scale")];
            let body = saved(&format!("{big}{}={v}\n", s.key));
            let got = body.get(&s.key).map_or("", String::as_str);
            if got != v {
                wrong.push(format!("{}={v} was saved as {got:?}", s.key));
            }
        }
        if !EXAMPLE.contains(&format!("\n#{}=", s.key)) {
            wrong.push(format!("{} is not in the example file", s.key));
        }
    }
    super::cinder_render_shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
