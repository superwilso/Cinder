//! The settings. v0.4's file is shared: a change rewrites that key's line and leaves every other
//! line as it was, so v0.4 finds its settings the same after a rollback. Keys only v0.5 knows
//! (`v5_…`) live in `cinder_v5.conf` beside it.
//!
//! Reading is a lock and a lookup, so the shell's getters answer at once; the file is written on
//! the backend thread (`Cmd::Save`). Getters return exactly what v0.4 writes under its key
//! (`cinder-ffi/src/settings_io.rs`), or v0.4's default: a 0 here once meant a dark screen,
//! Bluetooth off and the balance hard left.

use cinder_core::settings::{read_settings, settings_mirror};
use std::collections::HashMap;
use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Default)]
struct Store {
    /// v0.4's file; empty until the shell names it.
    path: String,
    map: HashMap<String, String>,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);
/// Bumped on every change, so the UI knows to apply them.
static REV: AtomicU64 = AtomicU64::new(1);

pub fn rev() -> u64 {
    REV.load(Ordering::SeqCst)
}

fn parse(body: &str) -> impl Iterator<Item = (String, String)> + '_ {
    body.lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
}

/// The shell has named the file and it was read (not a test or a host preview).
pub fn loaded() -> bool {
    STORE
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|s| !s.path.is_empty())
}

pub fn get(key: &str) -> Option<String> {
    let s = STORE.lock().unwrap();
    s.as_ref()?.map.get(key).cloned()
}

/// A whole number, or `default` when it is missing or junk.
pub fn num(key: &str, default: i32) -> i32 {
    get(key).and_then(|v| v.parse().ok()).unwrap_or(default)
}

pub fn flag(key: &str, default: bool) -> bool {
    num(key, default as i32) != 0
}

fn clamped(key: &str, default: i32, lo: i32, hi: i32) -> libc::c_int {
    match get(key).and_then(|v| v.parse::<i32>().ok()) {
        Some(v) => v.clamp(lo, hi),
        None => default,
    }
}

/// Change a setting now; the answer is the file write to hand the backend, if there is a file.
#[must_use = "the write goes to the backend"]
pub fn set(key: &str, value: &str) -> Option<Save> {
    put(vec![(key.to_string(), value.to_string())], vec![])
}

/// Change many at once, in one write: `gone`'s lines are taken out, then `lines` are put in. All
/// of them belong to the same file.
#[must_use = "the write goes to the backend"]
pub fn put(lines: Vec<(String, String)>, gone: Vec<String>) -> Option<Save> {
    let mut s = STORE.lock().unwrap();
    let s = s.get_or_insert_with(Store::default);
    for k in &gone {
        s.map.remove(k);
    }
    s.map.extend(lines.iter().cloned());
    REV.fetch_add(1, Ordering::SeqCst);
    if s.path.is_empty() {
        return None;
    }
    let first = lines.first().map(|l| &l.0).or(gone.first())?;
    let file = if first.starts_with("v5_") {
        own(&s.path)
    } else {
        s.path.clone()
    };
    Some(Save { file, lines, gone })
}

/// Every setting whose key starts with `prefix`: the rest of the key, and the value.
pub fn group(prefix: &str) -> Vec<(String, String)> {
    let s = STORE.lock().unwrap();
    let map = s.iter().flat_map(|s| &s.map);
    map.filter_map(|(k, v)| Some((k.strip_prefix(prefix)?.to_string(), v.clone())))
        .collect()
}

/// The folder the settings file is in: `/contents`, where the theme and palette folders are.
pub fn dir() -> Option<std::path::PathBuf> {
    let s = STORE.lock().unwrap();
    let path = std::path::Path::new(&s.as_ref()?.path);
    Some(path.parent()?.to_path_buf()).filter(|p| !p.as_os_str().is_empty())
}

fn own(path: &str) -> String {
    match path.rfind('/') {
        Some(i) => format!("{}/cinder_v5.conf", &path[..i]),
        None => "cinder_v5.conf".into(),
    }
}

/// Lines of one file to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Save {
    file: String,
    lines: Vec<(String, String)>,
    /// Keys whose lines the write takes out first.
    gone: Vec<String>,
}

impl Save {
    /// Put the lines in the file, touching no other. The file is read again here, so a line v0.4
    /// or a person put there since stays. A read that fails is not an empty file: nothing is
    /// written over what could not be read.
    pub fn write(&self) {
        if let Err(e) = self.write_with_mirror(settings_mirror(&self.file)) {
            eprintln!("cinder-app5: setting {} not saved: {e}", self.file);
        }
    }

    fn write_with_mirror(&self, mirror: Option<&str>) -> std::io::Result<()> {
        use std::io::ErrorKind::NotFound;
        // Read, change, write as one: the backend, the drive's own thread and a theme trial write.
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        // If a boot used the mirror, a missing primary must not turn that whole file into
        // a single setting. Never overwrite an existing file we could not read.
        let (body, missing) = match std::fs::read_to_string(&self.file) {
            Ok(b) => (b, false),
            Err(e) if e.kind() == NotFound => {
                let saved = match mirror.map(std::fs::read_to_string).transpose() {
                    Ok(b) => b.unwrap_or_default(),
                    Err(e) if e.kind() == NotFound => String::new(),
                    Err(e) => return Err(e),
                };
                (saved, true)
            }
            Err(e) => return Err(e),
        };
        let mut new = body.clone();
        if !self.gone.is_empty() {
            new = without_lines(&new, &self.gone);
        }
        for (key, value) in &self.lines {
            new = with_line(&new, key, value);
        }
        if missing || new != body {
            cinder_core::write_atomic(&self.file, &new)?;
        }
        if let Some(m) = mirror {
            if std::fs::read_to_string(m).ok().as_deref() != Some(&new) {
                cinder_core::write_atomic(m, &new)?;
            }
        }
        Ok(())
    }
}

fn without_lines(body: &str, keys: &[String]) -> String {
    let mut out: Vec<&str> = body
        .lines()
        .filter(|l| {
            !l.split_once('=')
                .is_some_and(|(k, _)| keys.iter().any(|g| g == k.trim()))
        })
        .collect();
    out.push("");
    out.join("\n")
}

/// What Settings ▸ System ▸ Reset settings leaves alone: the Shelf's pins, the volume, what is
/// playing (shuffle, repeat), the intro already seen, the FM dial and its scanned stations, the
/// saved sounds (presets and the album sounds), the device's battery care and the Adjust carry
/// mark. Those are things the owner made or the device holds, not preferences.
fn kept_by_reset(key: &str) -> bool {
    // pin0, v5_pin2: a pin's number ends it.
    let stem = key.trim_end_matches(|c: char| c.is_ascii_digit());
    let pin = stem != key && stem.ends_with("pin");
    pin || key.starts_with("preset")
        || key.starts_with("album_prev_")
        || key.ends_with("_carried")
        || [
            "volume",
            "bt_volume127",
            "shuffle",
            "repeat",
            "onboarding",
            "v5_intro",
            "v5_zone_file",
            "fm_khz",
            "fm_stations",
            ALBUM_SOUND,
            "battery_care_now",
        ]
        .contains(&key)
}

/// Reset settings: every setting not in [`kept_by_reset`] goes back to its default, which is its
/// line taken out of `cinder_settings.conf` and `cinder_v5.conf` (a missing key reads as its
/// default). The library, Up Next, the Shelf and the playing queue are other files and are not
/// touched. The answer is the file writes for the backend.
#[must_use = "the writes go to the backend"]
pub fn reset() -> Vec<Save> {
    let mut s = STORE.lock().unwrap();
    let Some(s) = s.as_mut() else {
        return vec![];
    };
    let gone: Vec<String> = s
        .map
        .keys()
        .filter(|k| !kept_by_reset(k))
        .cloned()
        .collect();
    for k in &gone {
        s.map.remove(k);
    }
    REV.fetch_add(1, Ordering::SeqCst);
    if s.path.is_empty() {
        return vec![];
    }
    let (v5, v4): (Vec<String>, Vec<String>) = gone.into_iter().partition(|k| k.starts_with("v5_"));
    [(own(&s.path), v5), (s.path.clone(), v4)]
        .into_iter()
        .filter(|(_, g)| !g.is_empty())
        .map(|(file, gone)| Save {
            file,
            lines: vec![],
            gone,
        })
        .collect()
}

/// The one key v0.4 writes many lines of: in the store they are one value, a line each.
pub const ALBUM_SOUND: &str = "album_sound";

fn with_line(body: &str, key: &str, value: &str) -> String {
    let lines: Vec<String> = value.split('\n').map(|v| format!("{key}={v}")).collect();
    let line = lines.join("\n");
    let mut done = false;
    let mut out: Vec<&str> = Vec::new();
    for l in body.lines() {
        let mine = l.split_once('=').is_some_and(|(k, _)| k.trim() == key);
        match (mine, done) {
            (true, false) => {
                out.push(&line);
                done = true;
            }
            (true, true) => {}
            _ => out.push(l),
        }
    }
    if !done {
        out.push(&line);
    }
    out.join("\n") + "\n"
}

/// Read the files. Returns 2 when a volume was kept, which the shell then writes to the hardware
/// (v0.4's rule). Not 1, "settings applied": the shell would re-apply EQ and sound, which v0.5 does
/// not own yet.
///
/// # Safety
/// `path` is NULL or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_settings_load(path: *const c_char) -> libc::c_int {
    if path.is_null() {
        return 0;
    }
    let path = CStr::from_ptr(path).to_string_lossy().into_owned();
    load(&path);
    // A theme still on trial at a start: that start may be its fault, so Cinder's.
    if get("v5_theme_trial").is_some_and(|t| !t.is_empty()) {
        eprintln!("cinder-app5: a theme was on trial at the last stop: Cinder's theme");
        for (key, v) in [
            ("v5_theme", "cinder"),
            ("v5_theme_night", ""),
            ("v5_theme_trial", ""),
        ] {
            if let Some(save) = set(key, v) {
                save.write();
            }
        }
    }
    if let Some(dir) = dir() {
        crate::backend().send(crate::backend::Cmd::Looks(dir));
    }
    let mut q = crate::queue();
    q.shuffle = flag("shuffle", false);
    q.repeat = clamped("repeat", 0, 0, crate::queue::REPEAT_ALBUM as i32) as u8;
    drop(q);
    if get("volume").is_some_and(|v| v.parse::<u8>().is_ok()) {
        2
    } else {
        0
    }
}

fn load(path: &str) {
    load_with_mirror(path, settings_mirror(path));
}

fn load_with_mirror(path: &str, mirror: Option<&str>) {
    let main = read_settings(path, mirror).unwrap_or_default();
    let map = read_map(
        &main,
        &std::fs::read_to_string(own(path)).unwrap_or_default(),
    );
    *STORE.lock().unwrap() = Some(Store {
        path: path.to_string(),
        map,
    });
    REV.fetch_add(1, Ordering::SeqCst);
}

/// The two files' lines in one map.
fn read_map(main: &str, own: &str) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    for (k, v) in parse(main) {
        match map.get_mut(&k) {
            Some(all) if k == ALBUM_SOUND => *all = format!("{all}\n{v}"),
            _ => drop(map.insert(k, v)),
        }
    }
    map.extend(parse(own));
    map
}

/// Take the files again after a computer had the drive, except the keys `live` says are the
/// player's own right now. The answer is the keys that changed. A line that is gone keeps its value
/// until the next start, and a file that cannot be read changes nothing.
pub fn reread(live: impl Fn(&str) -> bool) -> Vec<String> {
    let path = match STORE.lock().unwrap().as_ref() {
        Some(s) if !s.path.is_empty() => s.path.clone(),
        _ => return vec![],
    };
    // Not the mirror's copy: that is what the player already has. A good read refreshes it.
    let main = match std::path::Path::new(&path).is_file() {
        true => read_settings(&path, settings_mirror(&path)).unwrap_or_default(),
        false => String::new(),
    };
    let own = std::fs::read_to_string(own(&path)).unwrap_or_default();
    let mut s = STORE.lock().unwrap();
    let Some(s) = s.as_mut() else {
        return vec![];
    };
    let mut changed = Vec::new();
    for (k, v) in read_map(&main, &own) {
        if !live(&k) && s.map.get(&k) != Some(&v) {
            s.map.insert(k.clone(), v);
            changed.push(k);
        }
    }
    if !changed.is_empty() {
        REV.fetch_add(1, Ordering::SeqCst);
    }
    changed
}

macro_rules! getter {
    ($name:ident, $key:literal, $default:expr, $lo:expr, $hi:expr) => {
        #[no_mangle]
        pub extern "C" fn $name() -> libc::c_int {
            clamped($key, $default, $lo, $hi)
        }
    };
}

getter!(cinder_get_brightness, "brightness", 3, 1, 5);
getter!(cinder_get_bt_on, "bt_on", 1, 0, 1);
getter!(cinder_wifi_autostart, "wifi_autostart", 0, 0, 1);
getter!(cinder_wifi_updates, "wifi_updates", 0, 0, 1);
getter!(cinder_get_volume, "volume", 0, 0, 120);
getter!(cinder_get_bt_volume, "bt_volume127", 0, 0, 127);
getter!(cinder_get_balance, "balance100", 50, 0, 100);
getter!(cinder_get_screen_off_s, "screen_off", 30, 0, 86_400);
getter!(cinder_get_auto_off_min, "auto_off", 0, 0, 1_440);
getter!(cinder_get_bt_codec, "bt_codec", 0, 0, 16);
getter!(cinder_get_bt_ldac_quality, "bt_ldac_quality", 0, 0, 3);
getter!(cinder_get_bt_enhanced, "bt_enhanced", 1, 0, 1);
getter!(cinder_get_mono, "mono", 0, 0, 1);
getter!(cinder_get_volume_limit, "volume_limit", 0, 0, 1);
getter!(cinder_get_bt_idle_off, "bt_idle_off", 0, 0, 1);
getter!(cinder_get_hold_buttons, "hold_buttons", 0, 0, 1);
getter!(cinder_get_dsd_native, "dsd_native", 0, 0, 1);

/// Minutes after midnight, -1 when off (v0.4's two keys).
#[no_mangle]
pub extern "C" fn cinder_alarm_minutes() -> libc::c_int {
    let on = get("alarm").is_some_and(|v| v == "1");
    let at = get("alarm_at").and_then(|v| cinder_ui::alarm::parse_hhmm(&v));
    match at {
        Some(m) if on => m as libc::c_int,
        _ => -1,
    }
}

// Battery care is the device's own setting, not the file's: the shell reports it at boot.
getter!(cinder_get_battery_care, "battery_care_now", 0, 0, 1);

#[no_mangle]
pub extern "C" fn cinder_set_battery_care(on: libc::c_int) {
    if on >= 0 {
        remember("battery_care_now", if on != 0 { "1" } else { "0" });
    }
}

/// Change a value without a write and without telling the UI: the volume, step by step.
pub fn keep(key: &str, value: &str) {
    let mut s = STORE.lock().unwrap();
    let s = s.get_or_insert_with(Store::default);
    s.map.insert(key.to_string(), value.to_string());
}

/// The write of a key as it is now.
pub fn save_of(key: &str) -> Option<Save> {
    let s = STORE.lock().unwrap();
    let s = s.as_ref()?;
    let value = s.map.get(key)?.clone();
    (!s.path.is_empty()).then(|| Save {
        file: s.path.clone(),
        lines: vec![(key.to_string(), value)],
        gone: vec![],
    })
}

/// Keep a value for this run only: nothing is written.
pub fn remember(key: &str, value: &str) {
    let mut s = STORE.lock().unwrap();
    let s = s.get_or_insert_with(Store::default);
    s.map.insert(key.to_string(), value.to_string());
    REV.fetch_add(1, Ordering::SeqCst);
}

/// Night, as the Look page's Theme says: on by hand (never kept: every boot starts in day, as in
/// v0.4), or by the clock.
pub fn night() -> bool {
    if flag("night_sched", false) {
        let from = num("night_from", 22 * 60).clamp(0, 1439) as u16;
        let until = num("night_until", 7 * 60).clamp(0, 1439) as u16;
        return cinder_ui::display::in_night_window(minute(), from, until);
    }
    flag("night_now", false)
}

/// The minute of the local day.
fn minute() -> u16 {
    let t = cinder_core::current_hhmm();
    let (h, m) = t.split_once(':').unwrap_or(("0", "0"));
    h.parse::<u16>().unwrap_or(0) * 60 + m.parse::<u16>().unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn cinder_get_night() -> libc::c_int {
    night() as libc::c_int
}

/// Once a second: the shell's "theme changed" action when the clock turned Night on or off.
#[no_mangle]
pub extern "C" fn cinder_night_tick() -> libc::c_int {
    static WAS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let now = night();
    if WAS.swap(now, Ordering::SeqCst) == now {
        return 0;
    }
    REV.fetch_add(1, Ordering::SeqCst);
    crate::ui::ACT_THEME
}

/// The settings, the charging sign, the sleep timer and a clock change on its way are one per
/// process: tests that use any of them take turns, and start from none.
#[cfg(test)]
pub fn fresh() -> std::sync::MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    *STORE.lock().unwrap() = None;
    crate::device::reset();
    crate::wifi::reset();
    crate::bt::reset(); // a Bluetooth left "connecting" turns the busy ring on every screen
    crate::sleep::Sleep::Off.set();
    crate::zone::take_shift();
    crate::clock::take_draft();
    turn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_early_boot_and_a_usb_edit_keep_both_versions_settings() {
        let _turn = fresh();
        let dir = std::env::temp_dir().join(format!("app5-mirror-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("cinder_settings.conf");
        let mirror = dir.join("mirror");
        let (p, m) = (file.to_str().unwrap(), mirror.to_str());
        assert_eq!(settings_mirror("/contents/cinder_v5.conf"), None);
        assert_eq!(
            settings_mirror("/contents/cinder_settings.conf"),
            Some("/data/cinder/cinder_settings.conf")
        );
        let body = "# keep\nvolume=32\nunknown=42\nalbum_sound=A\nalbum_sound=B\n";
        std::fs::write(p, body).unwrap();
        load_with_mirror(p, m);
        std::fs::remove_file(p).unwrap();
        load_with_mirror(p, m);
        assert_eq!(cinder_get_volume(), 32);
        assert_eq!(get(ALBUM_SOUND).as_deref(), Some("A\nB"));
        set("volume", "41").unwrap().write_with_mirror(m).unwrap();
        set("v5_size", "huge").unwrap().write();
        let saved = body.replace("32", "41");
        assert_eq!(std::fs::read_to_string(&mirror).unwrap(), saved);
        assert_eq!(std::fs::read_to_string(p).unwrap(), saved);
        std::fs::write(p, body.replace("32", "37")).unwrap();
        load_with_mirror(p, m);
        assert_eq!(cinder_get_volume(), 37);
        assert_eq!(get("v5_size").as_deref(), Some("huge"));
        assert_eq!(
            std::fs::read_to_string(&mirror).unwrap(),
            body.replace("32", "37")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_getters_answer_the_file_or_a_safe_default() {
        let _turn = fresh();
        let dir = std::env::temp_dir().join(format!("app5-set-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cinder_settings.conf");
        let body = "brightness=4\nbalance100=61\nbt_on=0\nscreen_off=junk\nalbum_sound=2\tA=B\n";
        std::fs::write(&path, body).unwrap();
        load(path.to_str().unwrap());
        assert_eq!(cinder_get_brightness(), 4);
        assert_eq!(cinder_get_balance(), 61);
        assert_eq!(cinder_get_bt_on(), 0);
        assert_eq!(cinder_get_screen_off_s(), 30, "garbage is the default");
        assert_eq!(
            cinder_get_volume(),
            0,
            "missing volume is silence, never loud"
        );
        // No alarm is -1: 0 is midnight, and the shell arms the clock chip for it.
        assert_eq!(cinder_alarm_minutes(), -1);
        for (on, at, want) in [("0", "07:00", -1), ("1", "07:00", 420), ("1", "x", -1)] {
            keep("alarm", on);
            keep("alarm_at", at);
            assert_eq!(cinder_alarm_minutes(), want, "{on} {at}");
        }
        // A change answers at once and rewrites its own line only; v0.5's go to their own file.
        set("brightness", "2").unwrap().write();
        set("v5_size", "huge").unwrap().write();
        assert_eq!(cinder_get_brightness(), 2);
        let now = std::fs::read_to_string(&path).unwrap();
        assert_eq!(now, body.replace("brightness=4", "brightness=2"));
        let own = std::fs::read_to_string(dir.join("cinder_v5.conf")).unwrap();
        assert_eq!(own, "v5_size=huge\n");
        load(path.to_str().unwrap());
        assert_eq!(get("v5_size").as_deref(), Some("huge"));
        // Unreadable is not empty: nothing is written over it.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        set("brightness", "5").unwrap().write();
        assert!(path.is_dir());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A file of junk changes nothing: every getter answers its default or a clamped value (#66).
    #[test]
    fn a_junk_file_leaves_the_defaults() {
        let _turn = fresh();
        let dir = std::env::temp_dir().join(format!("app5-junk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cinder_settings.conf");
        std::fs::write(
            &path,
            "no equals\n=\nbrightness=zz\nbt_on=yes\nvolume=\nbalance100=zz\nscreen_off=99999999999\nalarm=1\nalarm_at=25:99\nv5_size=gigantic\n",
        )
        .unwrap();
        load(path.to_str().unwrap());
        assert_eq!(cinder_get_brightness(), 3);
        assert_eq!(cinder_get_bt_on(), 1, "a bad switch keeps the default");
        assert_eq!(cinder_get_volume(), 0);
        assert_eq!(cinder_get_balance(), 50);
        assert_eq!(cinder_get_screen_off_s(), 30);
        assert_eq!(cinder_alarm_minutes(), -1);
        assert_eq!(crate::prefs::size(), cinder_ui::np5::Size::Big);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `cinder_settings.example.conf` lists every key v0.5 reads (it is the v0.4 file's sibling:
    /// the v0.4 keys are checked in cinder-ffi, the ones only v0.5 knows here).
    #[test]
    fn the_example_lists_the_keys_v5_reads() {
        const EXAMPLE: &str =
            include_str!("../../../cinder-home/deploy/cinder_settings.example.conf");
        let listed: Vec<&str> = EXAMPLE
            .lines()
            .filter_map(|l| l.strip_prefix('#'))
            .filter_map(|l| l.split_once('=').map(|(k, _)| k))
            .collect();
        let mut want: Vec<String> = Vec::new();
        for src in [
            include_str!("settings.rs"),
            include_str!("prefs.rs"),
            include_str!("shelf.rs"),
            include_str!("ui/layout_ui.rs"),
        ] {
            for lit in src.split('"').skip(1).step_by(2) {
                let key = !lit.is_empty()
                    && lit.starts_with(|c: char| c.is_ascii_lowercase())
                    && lit
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
                if key && lit.starts_with("v5_") && lit != "v5_" {
                    want.push(lit.to_string());
                }
            }
        }
        let missing: Vec<&String> = want
            .iter()
            .filter(|k| !listed.contains(&k.as_str()))
            .collect();
        assert!(
            missing.is_empty(),
            "cinder_settings.example.conf lacks: {missing:?}"
        );
    }

    /// Reset takes every setting out of both files and the store, and keeps the Shelf's pins, the
    /// volume, the dial and the saved sounds.
    #[test]
    fn reset_clears_settings_and_keeps_what_is_not_one() {
        let _turn = fresh();
        let dir = std::env::temp_dir().join(format!("app5-reset-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cinder_settings.conf");
        std::fs::write(
            &path,
            "brightness=5\nvolume=70\npin0=album|x\neq=1,2\npreset1_eq=3\nlanguage=zh-CN\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("cinder_v5.conf"),
            "v5_size=huge\nv5_pin2=fm|97.3\nv5_theme=slate\n",
        )
        .unwrap();
        load(path.to_str().unwrap());
        let rev = rev();
        let saves = reset();
        assert_ne!(rev, self::rev(), "the UI is told");
        assert_eq!(saves.len(), 2);
        for s in &saves {
            s.write();
        }
        assert_eq!(get("brightness"), None);
        assert_eq!(get("volume").as_deref(), Some("70"));
        assert_eq!(cinder_get_brightness(), 3, "back to v0.4's default");
        let v4 = std::fs::read_to_string(&path).unwrap();
        assert_eq!(v4, "volume=70\npin0=album|x\npreset1_eq=3\n");
        let v5 = std::fs::read_to_string(dir.join("cinder_v5.conf")).unwrap();
        assert_eq!(v5, "v5_pin2=fm|97.3\n");
        // A start after it reads the same.
        load(path.to_str().unwrap());
        assert_eq!(get("v5_size"), None);
        assert_eq!(get("pin0").as_deref(), Some("album|x"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_line_is_replaced_once_and_the_rest_stays() {
        let body = "a=1\n# note\nb=2\na=3\n";
        assert_eq!(with_line(body, "a", "9"), "a=9\n# note\nb=2\n");
        assert_eq!(with_line("", "c", "1"), "c=1\n");
    }
}
