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
