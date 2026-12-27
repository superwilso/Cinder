//! The volume: the jack's level (Sony's 0..=120) and Bluetooth's (AVRCP's 0..=127), kept apart end
//! to end, and which one the buttons move. The shell writes the hardware after each step.
//!
//! The levels live in the settings (v0.4's keys). A step answers at once and is written to the
//! file when the buttons have been still for a moment: a held button is fifty steps.

use crate::backend::Cmd;
use crate::settings;
use cinder_ui::bt_fine;
use cinder_ui::overlay::{BT_VOL_MAX, VOL_MAX};
use std::sync::atomic::{AtomicBool, AtomicI8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static BT: AtomicBool = AtomicBool::new(false);
/// Line out (v0.4's `Opt::LineOut`): the jack's level is held. Kept in memory only, never in the
/// file, so every boot starts with it off: earphones plugged in later must not meet line level.
static LINE_OUT: AtomicBool = AtomicBool::new(false);
/// The level pulling the plug drops to when it was higher (v0.4's `LINE_OUT_SAFE`).
const LINE_OUT_SAFE: i32 = 30;

pub fn line_out() -> bool {
    LINE_OUT.load(Ordering::SeqCst)
}

pub fn set_line_out(on: bool) {
    LINE_OUT.store(on, Ordering::SeqCst);
}

/// The buttons cannot move the jack's level: line out holds it.
pub fn held() -> bool {
    line_out() && !on_bt()
}
static MOVED: Mutex<Option<Instant>> = Mutex::new(None);
const STILL: Duration = Duration::from_secs(2);

/// Which output the buttons move: Bluetooth (true) or the jack.
pub fn on_bt() -> bool {
    BT.load(Ordering::SeqCst)
}

fn key() -> (&'static str, u8) {
    key_of(on_bt())
}

/// An output's setting and its highest level.
pub fn key_of(bt: bool) -> (&'static str, u8) {
    if bt {
        ("bt_volume127", BT_VOL_MAX)
    } else {
        ("volume", VOL_MAX)
    }
}

/// Fine volume's half-decibels taken off at the source, always 0 on the jack: it goes through the
/// equalizer, which every output shares.
static TRIM: AtomicI8 = AtomicI8::new(0);

pub fn trim() -> i8 {
    TRIM.load(Ordering::SeqCst)
}

/// The trim for the readout, while fine volume is at work.
pub fn trim_shown() -> Option<i8> {
    (on_bt() && substeps() > 0).then(trim)
}

/// How far one Bluetooth step is split, in dB (0 = off).
pub fn fine() -> u8 {
    settings::num("bt_fine", 0).clamp(0, bt_fine::SPAN_MAX.into()) as u8
}

/// Off, or a new span: the half-decibels start again from the headphones' own level.
pub fn set_fine(span: u8) -> Option<settings::Save> {
    TRIM.store(0, Ordering::SeqCst);
    settings::set("bt_fine", &span.min(bt_fine::SPAN_MAX).to_string())
}

fn substeps() -> i8 {
    bt_fine::substeps(fine(), &crate::sound::bands::<10>("eq"))
}

/// One press. True when the output itself has to move; over Bluetooth with fine volume most
/// presses only move the trim.
pub fn step(up: bool) -> bool {
    if held() {
        return false;
    }
    // The level an alarm set is the user's from this press on: kept, and saved like any other.
    if crate::alarm::user_key(on_bt()) {
        *MOVED.lock().unwrap() = Some(Instant::now());
    }
    let (key, max) = key();
    let mut level = settings::num(key, 0).clamp(0, max.into()) as u8;
    let moved = if on_bt() {
        let mut t = trim();
        let moved = bt_fine::step(up, &mut level, &mut t, substeps());
        TRIM.store(t, Ordering::SeqCst);
        moved
    } else {
        level = match up {
            true => (level + 1).min(max),
            false => level.saturating_sub(1),
        };
        true
    };
    if moved {
        settings::keep(key, &level.to_string());
        *MOVED.lock().unwrap() = Some(Instant::now());
    }
    moved
}

/// Put the jack's level at `to`, as a slider does. False: it is held. The shell clamps it to the
/// region's limit when it writes, as for the buttons.
pub fn set_jack(to: u8) -> bool {
    if held() {
        return false;
    }
    crate::alarm::user_key(false);
    settings::keep("volume", &to.min(VOL_MAX).to_string());
    *MOVED.lock().unwrap() = Some(Instant::now());
    true
}

/// The level on the readout's 0..=120, whichever output it is.
pub fn shown() -> u8 {
    let (key, max) = key();
    let level = settings::num(key, 0).clamp(0, max.into()) as u8;
    match on_bt() {
        true => bt_fine::shown(level, trim(), substeps()),
        false => level,
    }
}

/// The shell adds this to every band it gives Sony's equalizer.
#[no_mangle]
pub extern "C" fn cinder_get_bt_trim_half_db() -> libc::c_int {
    trim().into()
}

/// The writes that are due: none while the buttons still move.
pub fn due() -> Vec<Cmd> {
    let mut m = MOVED.lock().unwrap();
    if m.is_none_or(|at| at.elapsed() < STILL) {
        return Vec::new();
    }
    *m = None;
    writes()
}

/// The write still waiting, now: before an alarm sets a level of its own.
pub fn flush() -> Vec<Cmd> {
    match MOVED.lock().unwrap().take() {
        Some(_) => writes(),
        None => Vec::new(),
    }
}

/// Never the level an alarm holds: a restart then must find the old one.
fn writes() -> Vec<Cmd> {
    let held = crate::alarm::held_key();
    let keys = ["volume", "bt_volume127"];
    let saves = keys.iter().filter(|k| held != Some(**k));
    saves
        .filter_map(|k| settings::save_of(k))
        .map(Cmd::Save)
        .collect()
}

/// The mixer's own level at boot, or what the headphones report: no readout.
#[no_mangle]
pub extern "C" fn cinder_set_volume(level: libc::c_int) {
    let n = level.clamp(0, VOL_MAX as libc::c_int);
    settings::keep("volume", &n.to_string());
}

#[no_mangle]
pub extern "C" fn cinder_set_bt_volume(level: libc::c_int) {
    let n = level.clamp(0, BT_VOL_MAX as libc::c_int);
    if crate::alarm::echo(n) {
        return;
    }
    settings::keep("bt_volume127", &n.to_string());
    // The headphones' own report is the only true reading of their level, so it is kept.
    *MOVED.lock().unwrap() = Some(Instant::now());
}

/// The shell's 1 Hz watch saw the jack's plug change. Line out, when on, ends there, and the level
/// drops if it was high; 1 when it did, which the shell then writes to the codec.
#[no_mangle]
pub extern "C" fn cinder_line_out_jack_change() -> libc::c_int {
    if !LINE_OUT.swap(false, Ordering::SeqCst) {
        return 0;
    }
    // The level to make safe is the user's, not one the alarm holds in its place.
    crate::alarm::jack_changed();
    let was = settings::num("volume", 0).clamp(0, VOL_MAX as i32);
    let now = was.min(LINE_OUT_SAFE);
    settings::keep("volume", &now.to_string());
    *MOVED.lock().unwrap() = Some(Instant::now());
    let words = cinder_ui::i18n::text("Line out off: the plug was pulled");
    if let Some(u) = crate::ui().lock().unwrap().as_mut() {
        u.say(words);
    }
    (now != was) as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_set_bt_route(on: libc::c_int) {
    if BT.swap(on != 0, Ordering::SeqCst) != (on != 0) {
        // Left in place it would play the jack up to 3 dB down.
        TRIM.store(0, Ordering::SeqCst);
    }
}

#[no_mangle]
pub extern "C" fn cinder_get_bt_route() -> libc::c_int {
    on_bt() as libc::c_int
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each output has its own level; a step stays in range; nothing is written mid-ramp.
    #[test]
    fn the_buttons_move_the_output_that_plays() {
        let _turn = settings::fresh();
        cinder_set_bt_route(0);
        cinder_set_volume(119);
        step(true);
        step(true);
        assert_eq!(settings::cinder_get_volume(), 120);
        cinder_set_bt_route(1);
        cinder_set_bt_volume(1);
        step(false);
        step(false);
        assert_eq!(settings::cinder_get_bt_volume(), 0);
        assert_eq!(settings::cinder_get_volume(), 120, "the jack's is its own");
        assert_eq!(shown(), 0);
        assert!(due().is_empty());
        cinder_set_bt_route(0);
        assert_eq!(shown(), 120);
    }

    /// Fine volume: most presses stay in the player, the headphones move once a step, the readout
    /// says every one, and none of it reaches the jack.
    #[test]
    fn fine_volume_splits_a_bluetooth_step() {
        let _turn = settings::fresh();
        cinder_set_bt_route(1);
        cinder_set_bt_volume(40);
        assert!(step(false), "off: every press is a step");
        assert!(set_fine(2).is_none(), "no file in a test");
        let moved: Vec<bool> = (0..4).map(|_| step(false)).collect();
        assert_eq!(moved, [false, false, false, true]);
        assert_eq!((settings::cinder_get_bt_volume(), trim()), (38, 0));
        assert!(!step(false));
        assert_eq!(cinder_get_bt_trim_half_db(), -1);
        settings::keep("eq", "-20,0,0,0,0,0,0,0,0,0");
        assert!(step(false), "no room under this curve: whole steps");
        settings::keep("eq", "");
        step(false);
        assert_ne!(trim(), 0);
        cinder_set_bt_route(0);
        assert_eq!(trim(), 0);
    }

    /// Line out holds the jack's level; pulling the plug ends it and drops a high level.
    #[test]
    fn line_out_holds_the_level_until_the_plug_changes() {
        let _turn = settings::fresh();
        cinder_set_bt_route(0);
        cinder_set_volume(100);
        set_line_out(true);
        step(false);
        assert_eq!(settings::cinder_get_volume(), 100);
        assert_eq!(cinder_line_out_jack_change(), 1);
        assert_eq!((line_out(), settings::cinder_get_volume()), (false, 30));
        assert_eq!(
            cinder_line_out_jack_change(),
            0,
            "off: an edge does nothing"
        );
        step(true);
        assert_eq!(settings::cinder_get_volume(), 31);
    }
}
