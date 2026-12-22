//! Settings ▸ Clock and alarm ▸ Time zone. v0.4 has no zone setting: the clock holds LOCAL time
//! and `cinder-wifi timesync` keeps `utc_offset` (/data/cinder/wifi/utc_offset, seconds the clock
//! is ahead of UTC, rounded to 15 min) so a sync keeps the zone. A pick moves the clock by the
//! difference (the shell's set-the-clock action) and is kept in Cinder's own settings (`v5_zone`):
//! the file is root's, so cinder-home cannot write it. The pick is kept with the file's value at
//! that moment ("3600,0"): a sync measures the zone from the clock again and rewrites the file, and
//! once the file differs from what the pick saw, the file wins (a summer-time change by hand, say).
//! Cinder cannot read the file either (its folder is root's 0700: it holds the Wi-Fi passwords;
//! found on the player 12-08), so the value comes from `cinder-wifi status` (`utc_offset=`), which
//! the shell hands over after every Wi-Fi job, and the last one seen is kept (`v5_zone_file`).

use crate::settings;
use std::sync::atomic::{AtomicI64, Ordering};

const KEY: &str = "v5_zone";
/// The file's value as `cinder-wifi status` last showed it.
const SEEN: &str = "v5_zone_file";
static SHIFT: AtomicI64 = AtomicI64::new(0);

/// Every zone in use, in minutes east of UTC (all multiples of 15, inside v0.4's UTC−12..+14).
const ZONES: [i32; 39] = [
    -720, -660, -600, -570, -540, -480, -420, -360, -300, -240, -210, -180, -120, -60, 0, 60, 120,
    180, 210, 240, 270, 300, 330, 345, 360, 390, 420, 480, 525, 540, 570, 600, 630, 660, 720, 765,
    780, 825, 840,
];

/// "UTC−5", "UTC", "UTC+5:30".
fn label(m: i32) -> String {
    if m == 0 {
        return "UTC".into();
    }
    let (h, r) = (m.abs() / 60, m.abs() % 60);
    let sign = if m < 0 { '−' } else { '+' };
    if r == 0 {
        format!("UTC{sign}{h}")
    } else {
        format!("UTC{sign}{h}:{r:02}")
    }
}

/// v0.4's file, as last seen: seconds ahead of UTC, or None.
fn file() -> Option<i64> {
    settings::get(SEEN)?.trim().parse().ok()
}

/// A `cinder-wifi status`: keep its `utc_offset=` when it changed.
pub fn status_seen(status: &str) -> Option<settings::Save> {
    let v = status
        .lines()
        .find_map(|l| l.strip_prefix("utc_offset="))?
        .trim();
    v.parse::<i64>().ok()?;
    if settings::get(SEEN).as_deref() == Some(v) {
        return None;
    }
    settings::set(SEEN, v)
}

/// Seconds the clock is ahead of UTC: the pick while the file is as the pick saw it, else the
/// file, else 0.
fn current() -> i64 {
    picked(settings::get(KEY).as_deref(), file()).unwrap_or(0)
}

/// The kept pick ("secs,file at the pick"; the file part empty when there was none) against the
/// file now.
fn picked(kept: Option<&str>, now: Option<i64>) -> Option<i64> {
    let pick = kept.and_then(|v| {
        let (secs, saw) = v.split_once(',')?;
        Some((secs.parse::<i64>().ok()?, saw.parse::<i64>().ok()))
    });
    match pick {
        Some((secs, saw)) if saw == now => Some(secs),
        _ => now,
    }
}

fn index() -> usize {
    let m = current() / 60;
    (0..ZONES.len())
        .min_by_key(|&i| (ZONES[i] as i64 - m).abs())
        .unwrap_or(0)
}

/// The zone in use between − and +, which stop at the first and the last.
pub fn row() -> cinder_ui::set5::Kind {
    let i = index();
    cinder_ui::set5::Kind::Step(vec![cinder_ui::step5::Step {
        text: label(ZONES[i]),
        less: i > 0,
        more: i + 1 < ZONES.len(),
    }])
}

/// − (0) or + (1): the zone before or after. The clock moves by the difference, which the shell
/// writes, and the pick is kept.
pub fn step(k: usize) -> (Vec<settings::Save>, i32) {
    let to = match k {
        0 => index().checked_sub(1),
        _ => Some(index() + 1),
    };
    let Some(&m) = to.and_then(|i| ZONES.get(i)) else {
        return (vec![], 0);
    };
    let new = m as i64 * 60;
    let by = new - current();
    SHIFT.fetch_add(by, Ordering::SeqCst);
    let saw = file().map_or(String::new(), |f| f.to_string());
    let saves = settings::set(KEY, &format!("{new},{saw}"))
        .into_iter()
        .collect();
    (saves, crate::clock::ACT_CLOCK_SET)
}

/// What the clock is moved by, once (`cinder_get_clock_epoch` adds it).
pub fn take_shift() -> i64 {
    SHIFT.swap(0, Ordering::SeqCst)
}

#[cfg(test)]
pub fn shift_for_test(by: i64) {
    SHIFT.store(by, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown() -> String {
        label(ZONES[index()])
    }

    #[test]
    fn a_pick_moves_the_clock_by_the_difference_once() {
        let _turn = crate::settings::fresh();
        settings::remember(KEY, "");
        take_shift();
        settings::remember(KEY, "3600,");
        assert_eq!(shown(), "UTC+1");
        assert_eq!(step(1).1, crate::clock::ACT_CLOCK_SET);
        assert_eq!(step(1).1, crate::clock::ACT_CLOCK_SET);
        assert_eq!(shown(), "UTC+3");
        assert_eq!(settings::get(KEY).as_deref(), Some("10800,"));
        // Two taps before the shell asked: it moves by both, once.
        assert_eq!(take_shift(), 2 * 3600);
        assert_eq!(take_shift(), 0);
        step(0);
        assert_eq!((shown().as_str(), take_shift()), ("UTC+2", -3600));
        // The last zone has none after it.
        settings::remember(KEY, "50400,");
        assert_eq!((step(1).1, take_shift()), (0, 0));
        assert_eq!(label(-300), "UTC−5");
        assert_eq!(label(0), "UTC");
        settings::remember(KEY, "");
    }

    #[test]
    fn a_sync_that_rewrites_the_file_wins_over_the_pick() {
        // Picked +1 with the file at 0: the pick holds until the file moves.
        assert_eq!(picked(Some("3600,0"), Some(0)), Some(3600));
        assert_eq!(picked(Some("3600,0"), Some(7200)), Some(7200));
        // No file when picked; a sync then writes one.
        assert_eq!(picked(Some("3600,"), None), Some(3600));
        assert_eq!(picked(Some("3600,"), Some(0)), Some(0));
        // Nothing kept, or the test build's bare "0": the file.
        assert_eq!(picked(None, Some(-18000)), Some(-18000));
        assert_eq!(picked(Some("0"), Some(3600)), Some(3600));
        assert_eq!(picked(None, None), None);
    }

    #[test]
    fn the_file_is_read_from_wifi_status() {
        let _turn = crate::settings::fresh();
        settings::remember(KEY, "3600,0");
        settings::remember(SEEN, "0");
        assert_eq!(shown(), "UTC+1");
        assert!(status_seen("state=off\n").is_none());
        status_seen("state=connected\nutc_offset=7200\nmac=x\n");
        assert_eq!(settings::get(SEEN).as_deref(), Some("7200"));
        assert_eq!(shown(), "UTC+2");
        settings::remember(KEY, "");
        settings::remember(SEEN, "");
    }
}
