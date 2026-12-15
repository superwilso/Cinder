//! Boot-time settings shared by both player versions.

/// The first frame paints at onPostInitialize, about 10 s into boot, which is inside the window
/// where the USB gadget binds /contents and reads of it fail. So the settings are kept twice: the
/// copy on /data is what a boot reads when /contents cannot be read yet. Only for the real
/// /contents file, so host tests never touch /data.
pub fn settings_mirror(p: &str) -> Option<&'static str> {
    (p == "/contents/cinder_settings.conf").then_some("/data/cinder/cinder_settings.conf")
}

/// The settings file, or its mirror when the file cannot be read. A good read refreshes the
/// mirror, so a file edited over USB is what the next early boot sees.
pub fn read_settings(p: &str, mirror: Option<&str>) -> std::io::Result<String> {
    match (std::fs::read_to_string(p), mirror) {
        (Ok(body), Some(m)) => {
            if std::fs::read_to_string(m).ok().as_deref() != Some(body.as_str()) {
                let _ = crate::write_atomic(m, &body);
            }
            Ok(body)
        }
        (Err(e), Some(m)) => {
            let body = std::fs::read_to_string(m)?;
            eprintln!("cinder-core: {p} could not be read ({e}); settings from {m}");
            Ok(body)
        }
        (res, None) => res,
    }
}
