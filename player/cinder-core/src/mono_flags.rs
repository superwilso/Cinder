//! The control files libcinder_mono.so reads in Sony's sound service: crossfeed and the headphone
//! EQ. Both apps write them; the library polls them every 250 ms.

use cinder_ui::hp_eq;
use std::path::Path;
use std::sync::atomic::{AtomicI8, Ordering};

/// The library runs as another uid: `Some` writes the file world-readable, `None` removes it.
pub fn tmp_flag(path: &str, body: Option<&[u8]>) -> std::io::Result<()> {
    match body {
        Some(b) => std::fs::write(path, b).and_then(|_| {
            std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o644))
        }),
        None => std::fs::remove_file(path).or_else(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Ok(())
            } else {
                Err(e)
            }
        }),
    }
}

/// Keep `/tmp/cinder_crossfeed` in step with the switch. Written on a change, and once at start so
/// a flag left by a crash never outlives the setting.
pub fn crossfeed(on: bool) {
    static LAST: AtomicI8 = AtomicI8::new(-1);
    if LAST.swap(on as i8, Ordering::Relaxed) == on as i8 {
        return;
    }
    match tmp_flag("/tmp/cinder_crossfeed", on.then_some(b"")) {
        Ok(()) => eprintln!("cinder: crossfeed {}", if on { "on" } else { "off" }),
        Err(e) => eprintln!("cinder: crossfeed flag: {e}"),
    }
}

/// Where the library reads the headphone EQ's filters (`cinder-home/src/hp_eq.h`).
pub const HPEQ_FILE: &str = "/tmp/cinder_hpeq";

/// The headphone EQ profiles in `dir`, by file name without `.txt`.
pub fn hpeq_names(dir: Option<&Path>) -> Vec<String> {
    let names = dir.and_then(|d| std::fs::read_dir(d).ok()).map(|d| {
        d.filter_map(|e| e.ok()?.file_name().into_string().ok())
            .collect::<Vec<_>>()
    });
    hp_eq::profile_names(names.unwrap_or_default())
}

/// Play the profile `stem` ("" = none): write the control file whole, by rename, so the library
/// never reads half of one. A profile that cannot be read or understood plays nothing, and the
/// error says why.
pub fn hpeq_play(dir: Option<&Path>, stem: &str) -> Result<(), String> {
    let profile = if stem.is_empty() {
        Ok(None)
    } else {
        dir.ok_or_else(|| "no drive".to_string())
            .and_then(|d| {
                std::fs::read_to_string(d.join(format!("{stem}.txt"))).map_err(|e| e.to_string())
            })
            .and_then(|t| hp_eq::parse(&t))
            .map(Some)
    };
    let written = match &profile {
        Ok(Some(p)) => {
            let tmp = format!("{HPEQ_FILE}.new");
            tmp_flag(&tmp, Some(hp_eq::control(p).as_bytes()))
                .and_then(|_| std::fs::rename(&tmp, HPEQ_FILE))
        }
        _ => tmp_flag(HPEQ_FILE, None),
    };
    if let Err(e) = written {
        eprintln!("cinder: headphone EQ file: {e}");
    }
    profile.map(|_| ())
}
