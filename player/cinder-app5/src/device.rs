//! What the shell reports about the hardware (`cinder_set_battery_detail`, `…_device_*`,
//! `cinder_set_storage`) and the clock it keeps, shown on Settings ▸ System ▸ Device. A lock and
//! a copy, so the shell's push never waits on the UI; formatting is v0.4's (`cinder_ui::device`).

use cinder_ui::device as d;
use cinder_ui::i18n::text;
use cinder_ui::set5::{Kind, Row};
use std::ffi::c_char;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;

/// Cinder's version, as About and the updater show it. Tests have a fixed one, so the recorded
/// scenes stay right when `tools/release.sh` moves the number.
pub const VERSION: &str = if cfg!(test) {
    "0.5.0-dev"
} else {
    cinder_ui::cinder_version!()
};

/// The commit the build came from (`build.sh` sets `CINDER_BUILD`), so a report names the build.
/// Host builds have none.
const BUILD: Option<&str> = option_env!("CINDER_BUILD");

/// About's line under the version: the build, where there is one.
pub fn build_line() -> String {
    match BUILD.filter(|b| !b.is_empty()) {
        Some(b) => cinder_ui::ui_format!("Build {b}", b = b),
        None => String::new(),
    }
}

struct Data {
    pct: u8,
    status: String,
    health: String,
    mv: i32,
    chg: (i32, i32),
    raw: String,
    temps: (i32, i32, i32),
    cpu: (i32, i32, i32, i32),
    gov: String,
    mem: (i32, i32),
    music: (i32, i32),
    data_free: i32,
    uptime: i32,
    kernel: String,
    storage: String,
}

static DATA: Mutex<Data> = Mutex::new(Data {
    pct: 0,
    status: String::new(),
    health: String::new(),
    mv: d::UNKNOWN,
    chg: (-1, -1),
    raw: String::new(),
    temps: (d::UNKNOWN, d::UNKNOWN, d::UNKNOWN),
    cpu: (d::UNKNOWN, d::UNKNOWN, 0, 0),
    gov: String::new(),
    mem: (0, 0),
    music: (0, 0),
    data_free: d::UNKNOWN,
    uptime: d::UNKNOWN,
    kernel: String::new(),
    storage: String::new(),
});
static CLOCK: AtomicI64 = AtomicI64::new(0);

fn data() -> std::sync::MutexGuard<'static, Data> {
    DATA.lock().unwrap_or_else(|e| e.into_inner())
}

/// The battery's percent and status word ("Charging", "Full"...; "" until the shell has reported).
pub fn battery() -> (u8, String) {
    let v = data();
    (v.pct, v.status.clone())
}

/// The charger as the bolt shows it: Charging, Full, held at 90 % by Battery care, or no cable.
pub fn charge_of(status: &str, charger_state: i32, care: bool) -> cinder_ui::chrome::Charge {
    use cinder_ui::chrome::Charge;
    match status {
        "Charging" => Charge::Charging,
        "Full" => Charge::Full,
        // 4 = no input: the cable is out.
        "Not charging" if charger_state != 4 && care => Charge::Held,
        _ => Charge::None,
    }
}

pub fn charge() -> cinder_ui::chrome::Charge {
    let v = data();
    charge_of(
        &v.status,
        v.chg.0,
        crate::settings::flag("battery_care_now", false),
    )
}

/// The value of Settings ▸ Power ▸ Battery.
pub fn battery_line(pct: u8) -> String {
    use cinder_ui::chrome::Charge;
    match charge() {
        Charge::None => format!("{pct} %"),
        Charge::Charging => cinder_ui::ui_format!("{pct} %, charging", pct = pct),
        Charge::Full => cinder_ui::ui_format!("{pct} %, on the cable", pct = pct),
        Charge::Held => cinder_ui::ui_format!("{pct} %, held there by Battery care", pct = pct),
    }
}

/// Settings ▸ System ▸ Device, as v0.4's Device screen lists it (the battery-care switch is on
/// Power and device).
pub fn rows() -> Vec<Row> {
    let v = data();
    let sec = |l: &str| Row {
        label: text(l).into(),
        sub: String::new(),
        kind: Kind::Sec,
    };
    let info = |l: &str, val: String| Row {
        label: text(l).into(),
        sub: String::new(),
        kind: Kind::Info(val),
    };
    let helper = !v.raw.is_empty() || v.chg.0 >= 0;
    let charger = if helper {
        info("Charger", d::charger_label(v.chg.0, v.chg.1))
    } else {
        Row {
            sub: text("Reinstall with the battery component on").into(),
            ..info("Needs the battery helper", String::new())
        }
    };
    vec![
        sec("BATTERY"),
        info("Battery", d::percent_label(v.pct)),
        info("Status", d::text_or_dash(&v.status, true)),
        info("Voltage", d::volts_label(v.mv)),
        info("Health", d::text_or_dash(&v.health, true)),
        sec("CHARGER"),
        charger,
        sec("TEMPERATURE"),
        info("CPU", d::temp_label(v.temps.0)),
        info("Power IC", d::temp_label(v.temps.1)),
        info("Analog block", d::temp_label(v.temps.2)),
        sec("PROCESSOR"),
        info("Clock", d::clock_label(v.cpu.0)),
        info("Maximum", d::clock_label(v.cpu.1)),
        info("Cores online", d::cores_label(v.cpu.2, v.cpu.3)),
        info("Governor", d::text_or_dash(&v.gov, true)),
        sec("MEMORY"),
        info("RAM", d::mem_label(v.mem.0, v.mem.1)),
        info(
            "Free",
            if v.mem.1 <= 0 {
                "—".into()
            } else {
                format!("{} MB", v.mem.1 / 1024)
            },
        ),
        sec("STORAGE"),
        info("Storage", d::text_or_dash(&v.storage, false)),
        info("Music", d::size_pair(v.music.0, v.music.1)),
        info("Music free", d::mb_label(v.music.1)),
        info("App data free", d::mb_label(v.data_free)),
        sec("SYSTEM"),
        info("Uptime", d::uptime_label(v.uptime)),
        info("Kernel", d::text_or_dash(&v.kernel, false)),
        info(
            "Firmware",
            match BUILD.filter(|b| !b.is_empty()) {
                Some(b) => format!("CINDER {VERSION} ({b})"),
                None => format!("CINDER {VERSION}"),
            },
        ),
        // What Cinder is installed on top of, as v0.4 says it.
        info("Base", cinder_core::net::base_firmware().to_string()),
    ]
}

/// Settings ▸ System ▸ Storage: the player's and the card's use as bars, then what the music is
/// made of by size. The card's is its last answer: this runs while the page draws, and a card can
/// take long to answer (`cinder_core::card`).
pub fn storage_rows(s: &crate::backend::Snapshot) -> Vec<Row> {
    let (sd_total, sd_free) = cinder_core::card::space();
    let music = data().music;
    let bar = |label: &str, (total, free): (i32, i32)| Row {
        label: text(label).into(),
        sub: String::new(),
        kind: Kind::Bar(
            d::size_pair(total, free),
            if total > 0 {
                vec![((total - free.max(0)).max(0) as i64 * 100 / total as i64) as u8]
            } else {
                vec![]
            },
        ),
    };
    let mut rows = vec![bar("Player", music)];
    if sd_total > 0 {
        rows.push(bar("SD card", (sd_total, sd_free)));
    }
    rows.extend(formats_row(s));
    rows
}

/// "FLAC 82, MP3 15, other 3 %": each kind of file's share of the music's bytes, the two biggest
/// named. Taken from what the scanner recorded; none when it recorded nothing.
fn formats_row(s: &crate::backend::Snapshot) -> Option<Row> {
    let mut by: std::collections::BTreeMap<String, u64> = Default::default();
    for (id, path) in &s.files.path {
        let bytes = s.files.file.get(id).map_or(0, |f| f.bytes);
        *by.entry(cinder_ui::storage::format_of(path)).or_default() += bytes;
    }
    let total: u64 = by.values().sum();
    if total == 0 {
        return None;
    }
    let mut by: Vec<_> = by.into_iter().collect();
    by.sort_by_key(|(_, b)| std::cmp::Reverse(*b));
    let pct = |b: u64| (b * 100 / total) as u8;
    let mut shares: Vec<u8> = by.iter().take(2).map(|(_, b)| pct(*b)).collect();
    let mut words: Vec<String> = by
        .iter()
        .zip(&shares)
        .map(|((n, _), p)| format!("{n} {p}"))
        .collect();
    shares.push(100 - shares.iter().sum::<u8>());
    if by.len() > 2 {
        words.push(format!("{} {}", text("other"), shares[2]));
    } else {
        shares.pop();
    }
    Some(Row {
        label: text("Music by format").into(),
        sub: String::new(),
        kind: Kind::Bar(format!("{} %", words.join(", ")), shares),
    })
}

/// The Device page is the screen: the shell reads the sensors only then.
#[no_mangle]
pub extern "C" fn cinder_device_wants_detail() -> libc::c_int {
    use crate::{prefs::Group, ui::Screen};
    let g = crate::ui().lock().unwrap_or_else(|e| e.into_inner());
    g.as_ref()
        .is_some_and(|u| matches!(u.screen, Screen::Settings(Group::Device | Group::Storage)))
        as libc::c_int
}

/// # Safety
/// `status`, `health` and `raw` are NULL or C strings.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_battery_detail(
    pct: libc::c_int,
    status: *const c_char,
    health: *const c_char,
    mv: libc::c_int,
    chg_state: libc::c_int,
    chg_fault: libc::c_int,
    raw: *const c_char,
) {
    let mut v = data();
    v.pct = pct.clamp(0, 100) as u8;
    v.status = crate::words(status);
    v.health = crate::words(health);
    (v.mv, v.chg, v.raw) = (mv, (chg_state, chg_fault), crate::words(raw));
}

#[no_mangle]
pub extern "C" fn cinder_set_device_temps(cpu: libc::c_int, pmic: libc::c_int, abb: libc::c_int) {
    data().temps = (cpu, pmic, abb);
}

/// # Safety
/// `gov` is NULL or a C string.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_device_cpu(
    khz: libc::c_int,
    max_khz: libc::c_int,
    online: libc::c_int,
    total: libc::c_int,
    gov: *const c_char,
) {
    let mut v = data();
    v.cpu = (khz, max_khz, online, total);
    v.gov = crate::words(gov);
}

#[no_mangle]
pub extern "C" fn cinder_set_device_storage(
    mem_total_kb: libc::c_int,
    mem_avail_kb: libc::c_int,
    music_total_mb: libc::c_int,
    music_free_mb: libc::c_int,
    data_free_mb: libc::c_int,
) {
    // The shell calls this whenever storage is reported, and every 2 s while a page shows it.
    cinder_core::card::ask();
    let mut v = data();
    v.mem = (mem_total_kb, mem_avail_kb);
    v.music = (music_total_mb, music_free_mb);
    v.data_free = data_free_mb;
}

/// # Safety
/// `kernel` is NULL or a C string.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_device_system(uptime_s: libc::c_int, kernel: *const c_char) {
    let mut v = data();
    v.uptime = uptime_s;
    v.kernel = crate::words(kernel);
}

/// The music mount's usage label ("12.4 / 58 GB").
///
/// # Safety
/// `label` is NULL or a C string.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_storage(label: *const c_char) {
    data().storage = crate::words(label);
}

#[no_mangle]
pub extern "C" fn cinder_set_clock_epoch(epoch: i64) {
    CLOCK.store(epoch, Ordering::SeqCst);
}

/// The epoch the clock editor would write: the pushed time to the minute, with the hour and
/// minute picked on Settings ▸ Clock and alarm (once), inside the range the setuid helper accepts.
#[no_mangle]
pub extern "C" fn cinder_get_clock_epoch() -> i64 {
    use cinder_ui::clockset::{epoch_from_fields, fields_from_epoch, F_HOUR, F_MIN};
    let shift = crate::zone::take_shift();
    let draft = crate::clock::take_draft();
    if shift != 0 && draft.is_none() {
        // A zone move: the clock as it is now, seconds and all, moved by the difference.
        return now_epoch() + shift;
    }
    let mut f = fields_from_epoch(clock_epoch() + shift);
    if let Some(m) = draft {
        (f[F_HOUR], f[F_MIN]) = (m / 60, m % 60);
    }
    epoch_from_fields(&f)
}

/// The system clock now (the shell's pushed copy can be a second old).
fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or_else(|_| clock_epoch(), |d| d.as_secs() as i64)
}

/// The wall clock as last pushed (UTC seconds).
pub fn clock_epoch() -> i64 {
    CLOCK.load(Ordering::SeqCst)
}

#[no_mangle]
pub extern "C" fn cinder_version() -> *const c_char {
    concat!(cinder_ui::cinder_version!(), "\0").as_ptr().cast()
}

/// No charging sign (it blinks): `settings::fresh`.
#[cfg(test)]
pub fn reset() {
    data().status.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    fn val(rows: &[Row], label: &str) -> String {
        match &rows.iter().find(|r| r.label == label).unwrap().kind {
            Kind::Info(v) => v.clone(),
            k => panic!("{k:?}"),
        }
    }

    #[test]
    fn status_maps_to_the_bolt() {
        use cinder_ui::chrome::Charge::*;
        assert_eq!(charge_of("Charging", 1, false), Charging);
        assert_eq!(charge_of("Full", 1, false), Full);
        assert_eq!(charge_of("Not charging", 1, true), Held);
        assert_eq!(charge_of("Not charging", 1, false), None);
        assert_eq!(charge_of("Not charging", 4, true), None);
        assert_eq!(charge_of("Discharging", 4, true), None);
    }

    #[test]
    fn battery_detail_reaches_the_page() {
        let _turn = crate::settings::fresh();
        let (s, h, r) = (c"Charging", c"Good", c"10 AC 78");
        unsafe { cinder_set_battery_detail(83, s.as_ptr(), h.as_ptr(), 4091, 1, 0, r.as_ptr()) };
        let rows = rows();
        assert_eq!(val(&rows, "Battery"), "83%");
        assert_eq!(val(&rows, "Status"), "CHARGING");
        assert_eq!(val(&rows, "Voltage"), "4.091 V");
        assert_eq!(val(&rows, "Health"), "GOOD");
        assert_eq!(val(&rows, "Charger"), "CHARGING");
    }

    #[test]
    fn temps_cpu_storage_and_system_reach_the_page() {
        let _turn = crate::settings::fresh();
        cinder_set_device_temps(34400, 39365, 34400);
        unsafe { cinder_set_device_cpu(1_300_000, 1_300_000, 1, 2, c"hotplug".as_ptr()) };
        cinder_set_device_storage(467_512, 159_772, 56_320, 1_024, 13);
        unsafe { cinder_set_device_system(711, c"3.10.26".as_ptr()) };
        unsafe { cinder_set_storage(c"12.4 / 58 GB".as_ptr()) };
        let rows = rows();
        assert_eq!(val(&rows, "CPU"), "34.4 °C");
        assert_eq!(val(&rows, "Power IC"), "39.4 °C");
        assert_eq!(val(&rows, "Clock"), "1300 MHz");
        assert_eq!(val(&rows, "Cores online"), "1 OF 2");
        assert_eq!(val(&rows, "Governor"), "HOTPLUG");
        assert_eq!(val(&rows, "RAM"), "300 / 456 MB");
        assert_eq!(val(&rows, "Music"), "54.0 GB / 55.0 GB");
        assert_eq!(val(&rows, "Music free"), "1.0 GB");
        assert_eq!(val(&rows, "App data free"), "13 MB");
        assert_eq!(val(&rows, "Uptime"), "11m");
        assert_eq!(val(&rows, "Kernel"), "3.10.26");
        assert_eq!(val(&rows, "Storage"), "12.4 / 58 GB");
    }

    #[test]
    fn storage_bars_show_use_and_the_music_by_format() {
        let _turn = crate::settings::fresh();
        cinder_set_device_storage(467_512, 159_772, 56_320, 1_024, 13);
        let mut files = crate::backend::Files::default();
        for (id, path, bytes) in [
            (1, "/contents/a.flac", 820),
            (2, "/contents/b.mp3", 150),
            (3, "/contents/c.m4a", 20),
            (4, "/contents/d.ogg", 10),
        ] {
            files.path.insert(id, path.into());
            files.file.insert(
                id,
                cinder_db::FileFacts {
                    object_id: id,
                    bytes,
                    ..Default::default()
                },
            );
        }
        let snap = crate::backend::Snapshot {
            files: files.into(),
            ..Default::default()
        };
        let rows = storage_rows(&snap);
        let bar = |label: &str| match &rows.iter().find(|r| r.label == label).unwrap().kind {
            Kind::Bar(v, f) => (v.clone(), f.clone()),
            k => panic!("{k:?}"),
        };
        assert_eq!(bar("Player"), ("54.0 GB / 55.0 GB".into(), vec![98]));
        assert_eq!(
            bar("Music by format"),
            ("FLAC 82, MP3 15, other 3 %".into(), vec![82, 15, 3])
        );
    }

    #[test]
    fn the_storage_page_shows_the_cards_last_answer_and_never_asks_it() {
        let _turn = crate::settings::fresh();
        // Until it is the answer: another test's question may still be open.
        let card = |mb: (i32, i32)| {
            while cinder_core::card::space() != mb {
                cinder_core::card::ask_with(move || mb);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            storage_rows(&Default::default())
        };
        let rows = card((244_384, 122_192));
        let bar = rows.iter().find(|r| r.label == "SD card").expect("a bar");
        assert!(matches!(&bar.kind, Kind::Bar(_, f) if *f == [50]));
        assert!(card((0, 0)).iter().all(|r| r.label != "SD card"));
    }

    #[test]
    fn the_clock_round_trips_to_the_minute_and_the_version_is_cinders() {
        let e = 1_700_000_040 + 42;
        let _turn = crate::settings::fresh();
        cinder_set_clock_epoch(e);
        assert_eq!(cinder_get_clock_epoch(), e - 42);
        // A zone move keeps the seconds: it moves the clock as it is now.
        crate::zone::shift_for_test(3600);
        let now = now_epoch();
        let got = cinder_get_clock_epoch();
        assert!((got - now - 3600).abs() <= 1, "{got} vs {now}");
        let v = unsafe { CStr::from_ptr(cinder_version()) };
        // tools/release.sh bumps one place; the updater compares this with the release's tag.
        assert_eq!(v.to_str().unwrap(), cinder_ui::cinder_version!());
    }
}
