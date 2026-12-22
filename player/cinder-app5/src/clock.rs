//! Settings ▸ Clock and alarm: the hour and minute picked but not set yet, their steppers, and the
//! line the Settings root shows. The shell does the setting
//! (`CINDER_ACT_CLOCK_SET`, then `cinder_get_clock_epoch`) and arms the alarm itself, once a second,
//! from `cinder_alarm_minutes`.

use crate::settings;
use cinder_ui::alarm::{hhmm, parse_hhmm, DEFAULT_MIN, MIN_STEP};
use cinder_ui::clockset::{fields_from_epoch, F_HOUR, F_MIN};
use cinder_ui::i18n::text;
use cinder_ui::set5::Kind;
use cinder_ui::step5::Step;

/// The shell's "set the clock" action (cinder.h `CINDER_ACT_CLOCK_SET`).
pub const ACT_CLOCK_SET: i32 = 39;
const DRAFT: &str = "clock_draft";

/// Which time a row of steppers changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    Clock,
    Alarm,
}

fn minutes(f: &[i32; 5]) -> i32 {
    f[F_HOUR] * 60 + f[F_MIN]
}

/// The player's time now, in minutes after midnight, as the clock editor reads it (v0.4's too).
pub fn now() -> i32 {
    minutes(&fields_from_epoch(crate::device::clock_epoch()))
}

/// The time being set: what was picked, else the time now.
fn clock() -> i32 {
    settings::get(DRAFT)
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(now)
}

/// The alarm time kept (v0.4's `alarm_at`).
fn alarm_at() -> i32 {
    settings::get("alarm_at")
        .and_then(|v| parse_hhmm(&v))
        .unwrap_or(DEFAULT_MIN) as i32
}

/// What the shell writes: the picked time, once. None when nothing was picked.
pub fn take_draft() -> Option<i32> {
    let m = settings::get(DRAFT)?.parse().ok();
    settings::remember(DRAFT, "");
    m
}

/// The row: the hour and the minute, each between its − and +.
pub fn row(w: Which) -> Kind {
    let m = time(w);
    let two = |v: i32| Step::round(format!("{v:02}"));
    Kind::Step(vec![two(m / 60), two(m % 60)])
}

fn time(w: Which) -> i32 {
    match w {
        Which::Clock => clock(),
        Which::Alarm => alarm_at(),
    }
}

/// One step of target `k`: the hour's − and +, then the minute's. Each goes round by itself. The
/// clock keeps it as a draft (`Set` writes it); the alarm's is saved with [`keep`].
pub fn step(w: Which, k: usize) {
    let m = time(w);
    let by = if k.is_multiple_of(2) { -1 } else { 1 };
    let m = match (k / 2, w) {
        (0, _) => (m / 60 + by).rem_euclid(24) * 60 + m % 60,
        // The clock goes by the minute; the alarm by five, as v0.4's.
        (_, Which::Clock) => m / 60 * 60 + (m % 60 + by).rem_euclid(60),
        (_, Which::Alarm) => m / 60 * 60 + (m % 60 + by * MIN_STEP).rem_euclid(60),
    };
    match w {
        Which::Clock => settings::remember(DRAFT, &m.to_string()),
        Which::Alarm => settings::remember("alarm_at", &hhmm(m as u16)),
    }
}

/// The alarm time as [`step`] left it, to its file: once, however many steps a held + took.
pub fn keep(w: Which) -> Option<settings::Save> {
    match w {
        Which::Clock => None,
        Which::Alarm => settings::set("alarm_at", &hhmm(alarm_at() as u16)),
    }
}

/// v0.4's "Set the clock" Wi-Fi option (`wifi_clock`): the shell reads it through `cinder_wifi_clock`
/// and asks a time server after every join; turning it on while joined asks at once (action 66).
pub const ACT_WIFI_TIMESYNC: i32 = 66;
pub const NET_KEY: &str = "wifi_clock";

/// What the last tap on "Set from the internet" came to.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Net {
    Idle,
    Asking,
    NoNetwork,
    Set,
    Failed(String),
}
static NET: std::sync::Mutex<Net> = std::sync::Mutex::new(Net::Idle);

fn net() -> std::sync::MutexGuard<'static, Net> {
    NET.lock().unwrap_or_else(|e| e.into_inner())
}

/// The row was tapped: flip the option; on, and joined, ask now.
pub fn net_toggle() -> (Vec<settings::Save>, i32) {
    let on = !settings::flag(NET_KEY, false);
    let saves = settings::set(NET_KEY, if on { "1" } else { "0" });
    let joined = on && crate::wifi::connected();
    *net() = match (on, joined) {
        (false, _) => Net::Idle,
        (true, true) => Net::Asking,
        (true, false) => Net::NoNetwork,
    };
    (
        saves.into_iter().collect(),
        if joined { ACT_WIFI_TIMESYNC } else { 0 },
    )
}

/// The shell's status came back after the ask: the helper's complaint (v0.4's note), or none.
pub fn net_done(note: &str) {
    let mut n = net();
    if *n == Net::Asking {
        *n = if note.is_empty() {
            Net::Set
        } else {
            Net::Failed(sentence(note))
        };
    }
}

/// A note starts with a capital like every other (as `cinder_ui::wifi` makes them).
fn sentence(note: &str) -> String {
    let mut c = note.trim().chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// The row's line: v0.4's words, or what the ask came to.
pub fn net_sub() -> String {
    match &*net() {
        Net::Idle => text("From the internet; keeps your time zone").to_string(),
        Net::Asking => text("Working…").to_string(),
        Net::NoNetwork => text("No network").to_string(),
        Net::Set => text("Clock set").to_string(),
        Net::Failed(note) => note.clone(),
    }
}

/// The Settings root's line: "14:32, alarm at 07:00".
pub fn summary() -> String {
    let t = hhmm(now() as u16);
    if settings::flag("alarm", false) {
        cinder_ui::ui_format!(
            "{time}, alarm at {at}",
            time = t,
            at = hhmm(alarm_at() as u16)
        )
    } else {
        cinder_ui::ui_format!("{time}, no alarm", time = t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_and_minutes_wrap_and_the_draft_is_taken_once() {
        let _turn = settings::fresh();
        crate::device::cinder_set_clock_epoch(14 * 3600 + 32 * 60 + 42);
        assert_eq!(now(), 14 * 60 + 32);
        let two = |h: &str, m: &str| Kind::Step([h, m].map(|v| Step::round(v.into())).into());
        assert_eq!(row(Which::Clock), two("14", "32"));
        step(Which::Clock, 1);
        step(Which::Clock, 2);
        assert_eq!(row(Which::Clock), two("15", "31"));
        assert!(keep(Which::Clock).is_none());
        assert_eq!(take_draft(), Some(15 * 60 + 31));
        assert_eq!(take_draft(), None);
        // The minutes wrap round the hour and leave it; the alarm is kept in v0.4's words.
        let _ = settings::set("alarm_at", "23:55");
        step(Which::Alarm, 3);
        assert_eq!(settings::get("alarm_at").as_deref(), Some("23:00"));
        step(Which::Alarm, 1);
        assert_eq!(settings::get("alarm_at").as_deref(), Some("00:00"));
        step(Which::Alarm, 0);
        step(Which::Alarm, 2);
        assert_eq!(settings::get("alarm_at").as_deref(), Some("23:55"));
        assert_eq!(summary(), "14:32, no alarm");
        let _ = settings::set("alarm", "1");
        assert_eq!(summary(), "14:32, alarm at 23:55");
    }
}
