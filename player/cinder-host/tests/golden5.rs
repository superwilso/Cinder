//! v0.5 in Cinder's own theme, pixel for pixel: the theme work must not move it. In a process of
//! its own, because the glyph cache depends on what was drawn before.

#[test]
fn every_v5_preview_matches_its_golden_hash() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_cinder-host"))
        .arg("--check5")
        .output()
        .expect("cinder-host runs");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "{err}\nIf the change is intended, look at the PNGs (cargo run -p cinder-host -- --v5) and \
         record it:\n  cargo run -p cinder-host -- --bless5"
    );
}
