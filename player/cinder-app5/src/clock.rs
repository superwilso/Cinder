//! Settings ▸ Clock and alarm: the hour and minute picked but not set yet, the five words round
//! the one in use, and the line the Settings root shows. The shell does the setting
//! (`CINDER_ACT_CLOCK_SET`, then `cinder_get_clock_epoch`) and arms the alarm itself, once a second,
//! from `cinder_alarm_minutes`.

use crate::settings;
use cinder_ui::alarm::{hhmm, parse_hhmm, DEFAULT_MIN, MIN_STEP};
use cinder_ui::clockset::{fields_from_epoch, F_HOUR, F_MIN};
use cinder_ui::i18n::text;
use cinder_ui::set5::Kind;

/// The shell's "set the clock" action (cinder.h `CINDER_ACT_CLOCK_SET`).
pub const ACT_CLOCK_SET: i32 = 39;
const DRAFT: &str = "clock_draft";

/// Which of the four rows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    ClockH,
    ClockM,
    AlarmH,
    AlarmM,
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

/// The row's five words: this value, two either side, round the day.
pub fn row(p: Part) -> Kind {
    let (v, by, n) = parts(p);
    let words = (-2..=2).map(|d| format!("{:02}", (v + d * by).rem_euclid(n)));
    Kind::Pick(words.collect(), 2)
}

/// The value this row shows, its step, and how many there are.
fn parts(p: Part) -> (i32, i32, i32) {
    let (m, h) = match p {
        Part::ClockH | Part::ClockM => (clock(), p == Part::ClockH),
        _ => (alarm_at(), p == Part::AlarmH),
    };
    if h {
        (m / 60, 1, 24)
    } else {
        // The clock goes by the minute; the alarm by five, as v0.4's.
        (m % 60, if p == Part::ClockM { 1 } else { MIN_STEP }, 60)
    }
}

/// Word `k` of a row was tapped: the clock keeps it as a draft (`Set` writes it), the alarm keeps
/// it at once.
pub fn choose(p: Part, k: usize) -> Vec<settings::Save> {
    let (v, by, n) = parts(p);
    let v = (v + (k as i32 - 2) * by).rem_euclid(n);
    let hour = matches!(p, Part::ClockH | Part::AlarmH);
    let was = if matches!(p, Part::ClockH | Part::ClockM) {
        clock()
    } else {
        alarm_at()
    };
    let m = if hour {
        v * 60 + was % 60
    } else {
        was / 60 * 60 + v
    };
    if matches!(p, Part::ClockH | Part::ClockM) {
        settings::remember(DRAFT, &m.to_string());
        vec![]
    } else {
        settings::set("alarm_at", &hhmm(m as u16))
            .into_iter()
            .collect()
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
        assert_eq!(
            row(Part::ClockH),
            Kind::Pick(["12", "13", "14", "15", "16"].map(String::from).into(), 2)
        );
        choose(Part::ClockH, 4);
        choose(Part::ClockM, 0);
        assert_eq!(take_draft(), Some(16 * 60 + 30));
        assert_eq!(take_draft(), None);
        // The minutes wrap round the hour; the alarm is kept at once, in v0.4's words.
        let _ = settings::set("alarm_at", "23:55");
        choose(Part::AlarmM, 4);
        assert_eq!(settings::get("alarm_at").as_deref(), Some("23:05"));
        choose(Part::AlarmH, 4);
        assert_eq!(settings::get("alarm_at").as_deref(), Some("01:05"));
        assert_eq!(summary(), "14:32, no alarm");
        let _ = settings::set("alarm", "1");
        assert_eq!(summary(), "14:32, alarm at 01:05");
    }
}
