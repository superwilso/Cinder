//! FM radio (`docs/PLAN_v0.5.md` feature map: FM), from the PlayIt board's `fm` page. The tuner,
//! recording and the Bluetooth leg are the shell's (`cinder-home/src/main.cpp`); this keeps what it
//! reports, the rows the screen shows, and answers v0.4's calls and action codes unchanged.
//!
//! The dial position and the stations are the settings store's own `fm_khz` and `fm_stations`
//! (v0.4's keys), so what the shell reports is what is saved.

use crate::settings;
use cinder_ui::fm::{MAX_KHZ, MIN_KHZ, STEP_KHZ};
use cinder_ui::fm5::{Tuner, TunerHit};
use cinder_ui::i18n::text;
use cinder_ui::parts5::Chip;
use cinder_ui::set5::{Kind, Row};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

/// v0.4's action codes (`cinder-ffi`), which the shell acts on.
pub const ACT_POWER: i32 = 40;
pub const ACT_TUNE: i32 = 41;
pub const ACT_SEEK: i32 = 42;
pub const ACT_SCAN: i32 = 43;
pub const ACT_BT_OUT: i32 = 44;
pub const ACT_RECORD: i32 = 59;

struct Live {
    /// What the screen shows, and what the shell last asked for: they differ until the shell
    /// reports back (v0.4's `fm_playing` / `fm_power`, `fm_bt_out` / `fm_bt`).
    playing: bool,
    power: bool,
    bt_out: bool,
    bt_ask: bool,
    rec_ask: bool,
    seek_dir: i32,
    antenna: bool,
    /// The chip's RSSI, or negative with no meter.
    signal: i32,
    stereo: bool,
    hw: bool,
    rec_available: bool,
    /// Seconds recorded, or negative when not recording.
    rec_secs: i32,
    scanning: bool,
    scan_pct: u8,
}

impl Default for Live {
    fn default() -> Self {
        Live {
            playing: false,
            power: false,
            bt_out: false,
            bt_ask: false,
            rec_ask: false,
            seek_dir: 1,
            antenna: false,
            signal: -1,
            stereo: false,
            hw: false,
            rec_available: false,
            rec_secs: -1,
            scanning: false,
            scan_pct: 0,
        }
    }
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static REV: AtomicU64 = AtomicU64::new(0);
/// The dial or the stations moved since they were last written (a seek or a scan the shell
/// reported): the clock tick writes them ([`due`]).
static UNSAVED: AtomicBool = AtomicBool::new(false);

/// Bumped when something the screen shows changed.
pub fn rev() -> u64 {
    REV.load(Ordering::SeqCst)
}

fn with<R>(f: impl FnOnce(&mut Live) -> R) -> R {
    f(LIVE.lock().unwrap().get_or_insert_with(Live::default))
}

/// Change something and tell the screen, only when it moved (the meter is polled).
fn change<T: PartialEq>(get: impl Fn(&mut Live) -> &mut T, v: T) {
    let moved = with(|s| std::mem::replace(get(s), v) != *get(s));
    if moved {
        REV.fetch_add(1, Ordering::SeqCst);
    }
}

pub fn title() -> &'static str {
    text("FM radio")
}

/// The radio is on, or about to be.
pub fn on() -> bool {
    with(|s| s.playing)
}

/// Something else takes the sound: the tuner is off (its power action follows).
pub fn off() {
    with(|s| (s.playing, s.power) = (false, false));
    REV.fetch_add(1, Ordering::SeqCst);
}

/// The dial, in kHz.
pub fn khz() -> i32 {
    settings::num("fm_khz", 97_300).clamp(MIN_KHZ, MAX_KHZ)
}

fn set_khz(k: i32) {
    settings::keep("fm_khz", &k.clamp(MIN_KHZ, MAX_KHZ).to_string());
    UNSAVED.store(true, Ordering::SeqCst);
    REV.fetch_add(1, Ordering::SeqCst);
}

/// The saved stations, in kHz, low to high: as many as the user keeps (v0.4 kept the six
/// strongest a scan found).
pub fn stations() -> Vec<i32> {
    let v = settings::get("fm_stations").unwrap_or_default();
    let ok = |k: &i32| (MIN_KHZ..=MAX_KHZ).contains(k);
    let all = v.split(',').filter_map(|s| s.trim().parse().ok());
    all.filter(ok).collect()
}

fn keep_stations(mut list: Vec<i32>) {
    list.sort_unstable();
    list.dedup();
    let v: Vec<String> = list.iter().map(i32::to_string).collect();
    settings::keep("fm_stations", &v.join(","));
    UNSAVED.store(true, Ordering::SeqCst);
    REV.fetch_add(1, Ordering::SeqCst);
}

/// A scan's finds join the saved stations; it never drops one the user saved.
fn set_stations(found: &[i32]) {
    let mut list = stations();
    list.extend(found.iter().filter(|k| (MIN_KHZ..=MAX_KHZ).contains(*k)));
    with(|s| (s.scanning, s.scan_pct) = (false, 0));
    keep_stations(list);
}

/// What a tap on a row does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Nothing,
    /// The readout and dial; the part says which.
    Tuner,
    /// −0.1, seek down, seek up, +0.1.
    Steps,
    /// A saved station.
    Preset,
    /// Save the station on the dial, or remove it when it is saved.
    Save,
    Scan,
    Record,
}

fn mhz(k: i32) -> String {
    format!("{}.{}", k / 1000, k % 1000 / 100)
}

fn words(w: &[&str]) -> Vec<String> {
    w.iter().map(|s| text(s).to_string()).collect()
}

/// The screen's rows, and what a tap on each does.
pub fn rows() -> (Vec<Row>, Vec<Do>) {
    let mut out: Vec<(Row, Do)> = Vec::new();
    let mut put = |label: &str, kind: Kind, d: Do| {
        let row = Row {
            label: label.to_string(),
            sub: String::new(),
            kind,
        };
        out.push((row, d));
    };
    let (k, list) = (khz(), stations());
    with(|s| {
        let tuner = Tuner {
            khz: k as u32,
            on: s.playing,
            bt_out: s.bt_out,
            stereo: s.stereo,
            signal: s.signal,
            stations: list.iter().map(|&k| k as u32).collect(),
        };
        put("", Kind::Tuner(tuner), Do::Tuner);
        // An out-of-range choice: four equal chips, none chosen.
        let steps = words(&["\u{2212}0.1", "\u{25C0} Seek", "Seek \u{25B6}", "+0.1"]);
        put("", Kind::Pick(steps, usize::MAX), Do::Steps);
        let saved = list.contains(&k);
        let word = text(["Save station", "Remove station"][saved as usize]);
        put(word, Kind::Button(Chip::Off), Do::Save);
        let (word, chip) = if s.scanning {
            let n = s.scan_pct;
            (format!("{} {n} %", text("Scanning\u{2026}")), Chip::Asking)
        } else {
            (text("Scan the band").to_string(), Chip::Off)
        };
        put(&word, Kind::Button(chip), Do::Scan);
        if s.rec_available {
            let (word, chip) = if s.rec_secs >= 0 {
                let (m, sec) = (s.rec_secs / 60, s.rec_secs % 60);
                (
                    format!("\u{25CF} {} {m}:{sec:02}", text("Recording")),
                    Chip::On,
                )
            } else {
                (text("Record").to_string(), Chip::Off)
            };
            put(&word, Kind::Button(chip), Do::Record);
        }
        if !list.is_empty() {
            let now = list.iter().position(|&x| x == k).filter(|_| s.playing);
            let pick = Kind::Pick(
                list.iter().map(|&k| mhz(k)).collect(),
                now.unwrap_or(usize::MAX),
            );
            put(text("Stations"), pick, Do::Preset);
        }
        if !s.antenna {
            let note = text("No aerial. Plug in wired headphones: their cable is the FM aerial.");
            put(note, Kind::Note, Do::Nothing);
        }
    });
    out.into_iter().unzip()
}

/// A scan is running: only Scan answers, and it cancels.
pub fn scanning() -> bool {
    with(|s| s.scanning)
}

/// A tap on a row: `k` is the chip of a choice, `part` the readout's part. The answer is the
/// action code for the shell, or `None` when the tap does nothing.
pub fn choose(d: Do, k: usize, part: Option<TunerHit>) -> Option<i32> {
    if scanning() && d != Do::Scan {
        return None;
    }
    let tune = |khz: i32| {
        set_khz(khz);
        Some(ACT_TUNE)
    };
    match (d, part) {
        (Do::Tuner, Some(TunerHit::Power)) => {
            with(|s| {
                s.playing = !s.playing;
                s.power = s.playing;
            });
            REV.fetch_add(1, Ordering::SeqCst);
            Some(ACT_POWER)
        }
        (Do::Tuner, Some(TunerHit::BtOut)) => {
            with(|s| {
                s.bt_out = !s.bt_out;
                s.bt_ask = s.bt_out;
            });
            REV.fetch_add(1, Ordering::SeqCst);
            Some(ACT_BT_OUT)
        }
        (Do::Tuner, Some(TunerHit::Dial(k))) => tune(k as i32),
        (Do::Steps, _) => match k {
            0 => tune(khz() - STEP_KHZ),
            1 | 2 => {
                with(|s| s.seek_dir = if k == 1 { -1 } else { 1 });
                Some(ACT_SEEK)
            }
            3 => tune(khz() + STEP_KHZ),
            _ => None,
        },
        (Do::Preset, _) => stations().get(k).copied().and_then(tune),
        // Nothing for the shell: the list is the screen's and the settings store's.
        (Do::Save, _) => {
            let (k, mut list) = (khz(), stations());
            match list.iter().position(|&x| x == k) {
                Some(i) => _ = list.remove(i),
                None => list.push(k),
            }
            keep_stations(list);
            None
        }
        (Do::Scan, _) => {
            with(|s| {
                s.scanning = !s.scanning;
                s.scan_pct = 0;
            });
            REV.fetch_add(1, Ordering::SeqCst);
            Some(ACT_SCAN)
        }
        (Do::Record, _) => {
            // The shell owns the recording; this only asks, and the button lights when it
            // reports seconds.
            with(|s| s.rec_ask = s.rec_secs < 0);
            Some(ACT_RECORD)
        }
        _ => None,
    }
}

/// Next and back on Now Playing: tune to the saved station after (or before) the dial, round the
/// ends. None with no station saved.
pub fn step(dir: i32) -> Option<i32> {
    let (k, mut list) = (khz(), stations());
    list.sort_unstable();
    let to = match dir > 0 {
        true => list.iter().position(|&x| x > k).unwrap_or(0),
        false => list
            .iter()
            .rposition(|&x| x < k)
            .unwrap_or(list.len().saturating_sub(1)),
    };
    let at = stations().iter().position(|x| Some(x) == list.get(to))?;
    choose(Do::Preset, at, None)
}

/// The writes of the dial and the stations, once each after they move (a tap, or the shell's
/// seek and scan reports on the clock tick); none when nothing moved.
pub fn due() -> Vec<settings::Save> {
    if !UNSAVED.swap(false, Ordering::SeqCst) {
        return Vec::new();
    }
    ["fm_khz", "fm_stations"]
        .iter()
        .filter_map(|k| settings::save_of(k))
        .collect()
}

// The shell's calls (v0.4's `cinder_fm_*`, same meaning).

#[no_mangle]
pub extern "C" fn cinder_dev_fm(on: libc::c_int) -> libc::c_int {
    with(|s| (s.playing, s.power) = (on != 0, on != 0));
    REV.fetch_add(1, Ordering::SeqCst);
    1
}

#[no_mangle]
pub extern "C" fn cinder_fm_khz() -> libc::c_int {
    khz()
}

#[no_mangle]
pub extern "C" fn cinder_fm_seek_dir() -> libc::c_int {
    with(|s| s.seek_dir)
}

#[no_mangle]
pub extern "C" fn cinder_fm_playing() -> libc::c_int {
    with(|s| s.power as libc::c_int)
}

#[no_mangle]
pub extern "C" fn cinder_fm_bt_out() -> libc::c_int {
    with(|s| s.bt_ask as libc::c_int)
}

/// Did the user just ask to start (1) or stop (0) a recording? Valid right after the record action.
#[no_mangle]
pub extern "C" fn cinder_fm_record() -> libc::c_int {
    with(|s| s.rec_ask as libc::c_int)
}

#[no_mangle]
pub extern "C" fn cinder_fm_set_rec_available(on: libc::c_int) {
    change(|s| &mut s.rec_available, on != 0);
}

/// Seconds recorded so far, or -1 when not recording.
#[no_mangle]
pub extern "C" fn cinder_fm_report_rec(secs: libc::c_int) {
    change(|s| &mut s.rec_secs, secs.max(-1));
}

#[no_mangle]
pub extern "C" fn cinder_fm_report_bt_out(on: libc::c_int) {
    change(|s| &mut s.bt_out, on != 0);
}

/// What the tuner holds: the dial follows a live seek, and a rejected tune shows as it was.
#[no_mangle]
pub extern "C" fn cinder_fm_report_khz(khz: libc::c_int) {
    set_khz(khz);
}

#[no_mangle]
pub extern "C" fn cinder_fm_report_playing(on: libc::c_int) {
    change(|s| &mut s.playing, on != 0);
}

#[no_mangle]
pub extern "C" fn cinder_fm_report_antenna(present: libc::c_int) {
    change(|s| &mut s.antenna, present != 0);
}

/// The chip's `STATUS_RSSI`, negative when there is no register path (then no meter).
#[no_mangle]
pub extern "C" fn cinder_fm_report_signal(rssi: libc::c_int, stereo: libc::c_int, hw: libc::c_int) {
    change(|s| &mut s.signal, rssi);
    change(|s| &mut s.stereo, stereo != 0);
    change(|s| &mut s.hw, hw != 0);
}

#[no_mangle]
pub extern "C" fn cinder_fm_report_scan_progress(pct: libc::c_int) {
    change(|s| &mut s.scan_pct, pct.clamp(0, 100) as u8);
}

/// # Safety
/// `khz` must point to `n` readable ints.
#[no_mangle]
pub unsafe extern "C" fn cinder_fm_report_stations(khz: *const libc::c_int, n: libc::c_int) {
    let list: &[i32] = if khz.is_null() || n <= 0 {
        &[]
    } else {
        std::slice::from_raw_parts(khz, n as usize)
    };
    set_stations(list);
}

#[cfg(test)]
pub fn reset() {
    *LIVE.lock().unwrap() = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shells_reports_come_back_through_the_getters_and_rows() {
        let _turn = settings::fresh();
        reset();
        assert_eq!(cinder_fm_khz(), 97_300, "v0.4's default dial");
        assert_eq!(cinder_fm_seek_dir(), 1);
        cinder_fm_report_khz(200_000);
        assert_eq!(cinder_fm_khz(), MAX_KHZ, "clamped into the band");
        cinder_fm_report_khz(98_300);
        assert_eq!(cinder_fm_khz(), 98_300);
        let list = [98_300, 106_200, 91_000];
        unsafe { cinder_fm_report_stations(list.as_ptr(), 3) };
        assert_eq!(stations(), [91_000, 98_300, 106_200], "low to high");
        cinder_fm_report_playing(1);
        let (r, acts) = rows();
        let Kind::Pick(words, sel) = &r[4].kind else {
            panic!("the stations are a Pick")
        };
        assert_eq!(words, &["91.0", "98.3", "106.2"], "no empty slots");
        assert_eq!(*sel, 1, "the one being played");
        assert_eq!(acts[4], Do::Preset);
        cinder_fm_report_rec(-5);
        assert_eq!(with(|s| s.rec_secs), -1);
    }

    #[test]
    fn the_step_clamps_at_the_band_edges_and_seek_sets_its_direction() {
        let _turn = settings::fresh();
        reset();
        cinder_fm_report_khz(MIN_KHZ);
        assert_eq!(choose(Do::Steps, 0, None), Some(ACT_TUNE));
        assert_eq!(khz(), MIN_KHZ);
        cinder_fm_report_khz(MAX_KHZ);
        assert_eq!(choose(Do::Steps, 3, None), Some(ACT_TUNE));
        assert_eq!(khz(), MAX_KHZ);
        assert_eq!(choose(Do::Steps, 3, None), Some(ACT_TUNE));
        cinder_fm_report_khz(97_300);
        choose(Do::Steps, 3, None);
        assert_eq!(khz(), 97_400);
        assert_eq!(choose(Do::Steps, 1, None), Some(ACT_SEEK));
        assert_eq!(cinder_fm_seek_dir(), -1);
        assert_eq!(choose(Do::Steps, 2, None), Some(ACT_SEEK));
        assert_eq!(cinder_fm_seek_dir(), 1);
    }

    #[test]
    fn a_scan_owns_the_screen_until_it_ends_and_a_slot_tunes_only_when_filled() {
        let _turn = settings::fresh();
        reset();
        let list = [91_000];
        unsafe { cinder_fm_report_stations(list.as_ptr(), 1) };
        assert_eq!(choose(Do::Preset, 1, None), None, "past the last: nothing");
        assert_eq!(choose(Do::Preset, 0, None), Some(ACT_TUNE));
        assert_eq!(khz(), 91_000);
        assert_eq!(choose(Do::Scan, 0, None), Some(ACT_SCAN));
        cinder_fm_report_scan_progress(40);
        assert!(rows().0[3].label.contains("40 %"));
        assert_eq!(choose(Do::Steps, 0, None), None);
        assert_eq!(choose(Do::Tuner, 0, Some(TunerHit::Power)), None);
        assert_eq!(choose(Do::Scan, 0, None), Some(ACT_SCAN), "cancels");
        assert!(!scanning());
    }

    #[test]
    fn save_keeps_any_number_and_a_scan_only_adds() {
        let _turn = settings::fresh();
        reset();
        assert_eq!(rows().1[2], Do::Save);
        assert_eq!(rows().0[2].label, "Save station");
        assert!(!rows().1.contains(&Do::Preset), "no stations, no row");
        for k in (0..10).map(|i| 88_000 + i * 2_000) {
            cinder_fm_report_khz(k);
            assert_eq!(choose(Do::Save, 0, None), None, "nothing for the shell");
        }
        assert_eq!(stations().len(), 10, "more than v0.4's six");
        assert_eq!(rows().0[2].label, "Remove station");
        let found = [100_000, 101_100];
        unsafe { cinder_fm_report_stations(found.as_ptr(), 2) };
        assert_eq!(stations().len(), 11, "the saved stay, the new one joins");
        unsafe { cinder_fm_report_stations(std::ptr::null(), 0) };
        assert_eq!(stations().len(), 11, "an empty scan drops nothing");
        cinder_fm_report_khz(100_000);
        choose(Do::Save, 0, None);
        assert!(!stations().contains(&100_000), "removed");
        assert_eq!(rows().0[2].label, "Save station");
        assert!(
            UNSAVED.load(Ordering::SeqCst),
            "written on the next tap or tick"
        );
    }

    #[test]
    fn power_bt_and_record_ask_the_shell() {
        let _turn = settings::fresh();
        reset();
        assert_eq!(choose(Do::Tuner, 0, Some(TunerHit::Power)), Some(ACT_POWER));
        assert_eq!(cinder_fm_playing(), 1);
        assert_eq!(
            choose(Do::Tuner, 0, Some(TunerHit::BtOut)),
            Some(ACT_BT_OUT)
        );
        assert_eq!(cinder_fm_bt_out(), 1);
        assert_eq!(
            rows().0.len(),
            5,
            "no Record without the recorder; the note, no aerial"
        );
        cinder_fm_set_rec_available(1);
        cinder_fm_report_antenna(1);
        assert_eq!(rows().0.len(), 5, "Record, no note");
        assert_eq!(choose(Do::Record, 0, None), Some(ACT_RECORD));
        assert_eq!(cinder_fm_record(), 1);
        cinder_fm_report_rec(12);
        assert_eq!(rows().0[4].label, "\u{25CF} Recording 0:12");
        choose(Do::Record, 0, None);
        assert_eq!(cinder_fm_record(), 0);
    }
}
