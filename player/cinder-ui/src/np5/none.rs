//! Deleting a Now Playing part (`layout.big.title = none`, `layout.big.transport.play = none`):
//! which parts take it, what a part left out means, and the flags drawing and taps both read, so a
//! deleted part has neither a picture nor a target.

use super::slots::{Extras, Slots, Times};
use crate::now_playing::Hit;

pub(crate) const PAGE: u16 = 1;
pub(crate) const TITLE: u16 = 2;
pub(crate) const LIKE: u16 = 4;
pub(crate) const RAIL: u16 = 8;
pub(crate) const TRANSPORT: u16 = 16;
pub(crate) const TOOLBAR: u16 = 32;
pub(crate) const PREV: u16 = 64;
pub(crate) const PLAY: u16 = 128;
pub(crate) const NEXT: u16 = 256;
pub(crate) const SHUFFLE: u16 = 512;
pub(crate) const REPEAT: u16 = 1024;

/// The slots with a flag, as the key's last words name them.
const FLAGS: [(&str, u16); 11] = [
    ("page", PAGE),
    ("title", TITLE),
    ("like", LIKE),
    ("rail", RAIL),
    ("transport", TRANSPORT),
    ("toolbar", TOOLBAR),
    ("transport.prev", PREV),
    ("transport.play", PLAY),
    ("transport.next", NEXT),
    ("transport.shuffle", SHUFFLE),
    ("transport.repeat", REPEAT),
];

/// Slots with a value of their own for none, not a flag.
const OTHERS: [&str; 7] = [
    "times", "codec", "clock", "veil", "elapsed", "facts", "back",
];

/// The five controls, left to right as Cinder has them, with their slot words.
pub(crate) const BUTTONS: [(&str, u16, Hit); 5] = [
    ("transport.shuffle", SHUFFLE, Hit::Shuffle),
    ("transport.prev", PREV, Hit::Prev),
    ("transport.play", PLAY, Hit::PlayPause),
    ("transport.next", NEXT, Hit::Next),
    ("transport.repeat", REPEAT, Hit::Repeat),
];

impl Slots {
    /// Is `bit`'s part deleted?
    pub(crate) fn gone(&self, bit: u16) -> bool {
        self.gone & bit != 0
    }

    /// Is this control deleted, wherever it sits (the transport row, the extras, the title's heart)?
    pub(crate) fn gone_hit(&self, h: Hit) -> bool {
        match h {
            Hit::Like => self.gone(LIKE) || self.extras == Extras::Gone,
            Hit::Shuffle => self.gone(SHUFFLE) || self.extras == Extras::Gone,
            Hit::Repeat => self.gone(REPEAT) || self.extras == Extras::Gone,
            Hit::Prev => self.gone(PREV),
            Hit::PlayPause => self.gone(PLAY),
            Hit::Next => self.gone(NEXT),
            _ => false,
        }
    }
}

/// Does `slot` take `none`?
pub(crate) fn takes(slot: &str) -> bool {
    slot == "extras" || OTHERS.contains(&slot) || FLAGS.iter().any(|f| f.0 == slot)
}

/// Delete `slot` from `s`. False when `slot` is not one that takes it.
pub(crate) fn delete(s: &mut Slots, slot: &str) -> bool {
    if let Some(f) = FLAGS.iter().find(|f| f.0 == slot) {
        s.gone |= f.1;
        return true;
    }
    match slot {
        "times" => s.times = Times::Hidden,
        "extras" => s.extras = Extras::Gone,
        "codec" => s.codec = None,
        "clock" => s.clock = None,
        "veil" => s.veil = None,
        "elapsed" => s.elapsed = None,
        "facts" => s.facts = None,
        "back" => s.back = None,
        _ => return false,
    }
    true
}

/// A slot given a real value is back.
pub(crate) fn restore(s: &mut Slots, slot: &str) {
    if let Some(f) = FLAGS.iter().find(|f| f.0 == slot) {
        s.gone &= !f.1;
    }
}
