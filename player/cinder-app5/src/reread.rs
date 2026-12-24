//! A computer gave the drive back: take the settings files, the bookmarks and the songs kept
//! together again, so what was changed there (by hand, with the settings page on the themes site or
//! by a backup put back) is in force without a restart. The library brings the rest.

use crate::settings;

/// What the player itself has changed since the file was written, or what only a start may set:
/// the volume above all (a file from last week must not make it jump), what is playing, the
/// Bluetooth radio (its switch would say one thing and the radio another) and a theme on trial.
const LIVE: [&str; 7] = [
    "volume",
    "bt_volume127",
    "shuffle",
    "repeat",
    "line_out",
    "bt_on",
    "v5_theme_trial",
];

/// The shell's action for a changed key: the one its own row hands over (`prefs.rs`, `sound.rs`,
/// `sound_pages.rs`, `bt.rs`, `receiver.rs`). Most keys need none, they are read where they matter.
fn action(key: &str) -> Option<i32> {
    Some(match key {
        // The whole chain: effects, ten bands, balance, mono and the DAC EQ, each written only
        // where it differs from what was last sent.
        "eq" | "sound" | "adv" | "tone" | "jack_eq" | "dac_eq" | "clear_bass" | "vpt_mode"
        | "dc_type" | "dsee_mode" | "vinyl_type" | "balance100" | "mono" | "replaygain" => {
            crate::sound::ACT_SOUND
        }
        "vol_curve" | "vol_curve_on" => crate::sound_pages::ACT_VOL_CURVE,
        "ambient" | "ambient_on" | "ambient_levels" => crate::sound_pages::ACT_AMBIENT,
        "brightness" => crate::prefs::ACT_BRIGHTNESS,
        "bt_codec" | "bt_ldac_quality" => crate::bt::ACT_CODEC,
        "bt_enhanced" => crate::bt::ACT_ENHANCED,
        "rx_codec" => crate::receiver::ACT_CODEC,
        _ => return None,
    })
}

/// The shell calls this once the drive is back. `acts` gets the actions to carry out, one of each;
/// the answer is how many.
///
/// # Safety
/// `acts` is NULL or has room for `n` ints.
#[no_mangle]
pub unsafe extern "C" fn cinder_settings_reread(
    acts: *mut libc::c_int,
    n: libc::c_int,
) -> libc::c_int {
    crate::backend().send(crate::backend::Cmd::ReloadMoods);
    // Read once a start otherwise. A backup put back would be undone by the next bookmark or join.
    crate::glue::reread();
    crate::books::reread();
    let changed = settings::reread(|k| LIVE.contains(&k));
    let mut all: Vec<i32> = changed.iter().filter_map(|k| action(k)).collect();
    all.sort_unstable();
    all.dedup();
    if acts.is_null() {
        return 0;
    }
    all.truncate(n.max(0) as usize);
    for (i, a) in all.iter().enumerate() {
        *acts.add(i) = *a;
    }
    all.len() as libc::c_int
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reread() -> Vec<i32> {
        let mut acts = [0; 8];
        let n = unsafe { cinder_settings_reread(acts.as_mut_ptr(), 8) };
        acts[..n as usize].to_vec()
    }

    #[test]
    fn a_file_changed_on_a_computer_applies_and_leaves_the_volume() {
        let _turn = settings::fresh();
        let dir = std::env::temp_dir().join(format!("app5-reread-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (main, own) = (dir.join("cinder_settings.conf"), dir.join("cinder_v5.conf"));
        let body = "volume=20\nshuffle=0\nbt_on=1\neq=0,0,0,0,0,0,0,0,0,0\nmono=0\nbrightness=3\n";
        std::fs::write(&main, body).unwrap();
        std::fs::write(&own, "v5_size=big\n").unwrap();
        let path = std::ffi::CString::new(main.to_str().unwrap()).unwrap();
        unsafe { settings::cinder_settings_load(path.as_ptr()) };
        // The volume moved on the player since, and so did shuffle.
        settings::keep("volume", "31");
        settings::keep("shuffle", "1");
        let rev = settings::rev();
        // Nothing changed on the computer: nothing to do, and nothing drawn again.
        assert_eq!(reread(), []);
        assert_eq!(settings::rev(), rev);

        let edited = body
            .replace("eq=0,", "eq=6,")
            .replace("mono=0", "mono=1")
            .replace("brightness=3", "brightness=5")
            .replace("volume=20", "volume=110")
            .replace("bt_on=1", "bt_on=0");
        std::fs::write(&main, edited).unwrap();
        std::fs::write(&own, "v5_size=huge\nv5_theme=terminal\n").unwrap();
        // One action for the two sound keys.
        assert_eq!(
            reread(),
            [crate::sound::ACT_SOUND, crate::prefs::ACT_BRIGHTNESS]
        );
        assert!(settings::rev() > rev, "the screen applies them");
        assert_eq!(settings::num("volume", 0), 31);
        assert!(settings::flag("shuffle", false));
        assert!(
            settings::flag("bt_on", false),
            "only a start turns the radio off"
        );
        assert_eq!(crate::sound::bands::<10>("eq")[0], 6);
        assert_eq!(crate::prefs::size(), cinder_ui::np5::Size::Huge);
        assert_eq!(crate::prefs::day_theme_id(), "terminal");

        // Emptied, broken or gone: what was in force stays.
        let rev = settings::rev();
        std::fs::write(&main, "").unwrap();
        assert_eq!(reread(), []);
        std::fs::write(&main, b"\xff\xfe broken").unwrap();
        assert_eq!(reread(), []);
        std::fs::remove_file(&main).unwrap();
        std::fs::remove_file(&own).unwrap();
        assert_eq!(reread(), []);
        assert_eq!(settings::rev(), rev);
        assert_eq!(crate::sound::bands::<10>("eq")[0], 6);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
