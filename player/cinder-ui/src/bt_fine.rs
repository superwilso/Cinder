//! Bluetooth fine volume: the steps between the headphones' steps. One AVRCP step is about 2 dB and
//! there is no finer command, so a press in between turns the sound down at the source, in half
//! decibels on top of the equalizer (the trim), and only every few presses move the headphones.

use crate::overlay::{BT_VOL_MAX, VOL_MAX};

/// The most one step can be split over, in dB (`bt_fine`; 0 = off).
pub const SPAN_MAX: u8 = 3;

/// How many half-decibel steps one AVRCP step is split into. A band already at the service's floor
/// cannot go lower, so the deepest one decides: with none to spare this is 0, whole steps.
pub fn substeps(span: u8, eq: &[i8]) -> i8 {
    let room = crate::eq::BAND_MAX + eq.iter().copied().min().unwrap_or(0);
    (span.min(SPAN_MAX) as i8 * 2).min(room).max(0)
}

/// One press. `level` is the headphones' (0..=127), `trim` the half-decibels taken off at the
/// source, always in (-sub, 0]. True when the headphones have to move.
///
/// Down: the trim deepens until it has spent a step's worth, then the headphones step and it is
/// let go. Up is the mirror. At the headphones' floor the trim is all that is left, so it runs to
/// its full depth rather than refuse the press.
pub fn step(up: bool, level: &mut u8, trim: &mut i8, sub: i8) -> bool {
    if sub == 0 {
        *level = if up {
            (*level + 1).min(BT_VOL_MAX)
        } else {
            level.saturating_sub(1)
        };
        return true;
    }
    if up {
        if *trim < 0 {
            *trim += 1;
            return false;
        }
        if *level < BT_VOL_MAX {
            *level += 1;
            *trim = -(sub - 1);
            return true;
        }
        return false;
    }
    if *trim > -(sub - 1) {
        *trim -= 1;
        return false;
    }
    if *level > 0 {
        *level -= 1;
        *trim = 0;
        return true;
    }
    if *trim > -sub {
        *trim -= 1;
    }
    false
}

/// The level on the readout's 0..=120. The trim is part of what is heard, so it is part of this.
/// A level above the headphones' floor is never shown as 0, which is the readout's MIN.
pub fn shown(level: u8, trim: i8, sub: i8) -> u8 {
    let part = if sub > 0 {
        i32::from(trim) * 1_000 / i32::from(sub)
    } else {
        0
    };
    let at =
        (i32::from(level) * 1_000 + part) * i32::from(VOL_MAX) / (i32::from(BT_VOL_MAX) * 1_000);
    let at = at.clamp(0, VOL_MAX.into()) as u8;
    at.max(u8::from(level > 0))
}
