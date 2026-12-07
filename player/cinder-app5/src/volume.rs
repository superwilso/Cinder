//! The volume: the jack's level (Sony's 0..=120) and Bluetooth's (AVRCP's 0..=127), kept apart end
//! to end, and which one the buttons move. The shell writes the hardware after each step.
//!
//! The levels live in the settings (v0.4's keys). A step answers at once and is written to the
//! file when the buttons have been still for a moment: a held button is fifty steps.
// ponytail: whole steps only over Bluetooth; v0.4's half-dB fine volume joins with its screen.

use crate::backend::Cmd;
use crate::settings;
use cinder_ui::overlay::{BT_VOL_MAX, VOL_MAX};
use std::sync::atomic::{AtomicBool, Ordering};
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
    if on_bt() {
        ("bt_volume127", BT_VOL_MAX)
    } else {
        ("volume", VOL_MAX)
    }
}

pub fn step(up: bool) {
    if held() {
        return;
    }
    let (key, max) = key();
    let now = settings::num(key, 0).clamp(0, max as i32);
    let next = (now + if up { 1 } else { -1 }).clamp(0, max as i32);
    settings::keep(key, &next.to_string());
    *MOVED.lock().unwrap() = Some(Instant::now());
}

/// The level on the readout's 0..=120, whichever output it is.
pub fn shown() -> u8 {
    let (key, max) = key();
    let now = settings::num(key, 0).clamp(0, max as i32);
    (now * VOL_MAX as i32 / max as i32) as u8
}

/// The writes that are due: none while the buttons still move.
pub fn due() -> Vec<Cmd> {
    let mut m = MOVED.lock().unwrap();
    if m.is_none_or(|at| at.elapsed() < STILL) {
        return Vec::new();
    }
    *m = None;
    let keys = ["volume", "bt_volume127"];
    let saves = keys.iter().filter_map(|k| settings::save_of(k));
    saves.map(Cmd::Save).collect()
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
    BT.store(on != 0, Ordering::SeqCst);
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
