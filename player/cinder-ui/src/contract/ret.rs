//! The contract for the return bar's slots (`parts5::ret`): the bar on the screen and clear of the
//! status bar, room left for its words. The bar's 56 px and Play's 56 are the library table's checks.

use super::Report;
use crate::sizes::Sizes;

/// What `s` does on this screen that is refused or unusual, added to `out`.
pub(super) fn check(s: &Sizes, out: &mut Report) {
    for (i, size) in ["big", "huge"].iter().enumerate() {
        let (g, sl) = (&s.library[i], &s.ret[i]);
        let key = format!("layout.{size}.return");
        let y = g.bar_y(g.list_top());
        let why = format!("the bar at {y} is not clear of the status bar and the screen");
        if y < 0 || y + g.ret_h > crate::canvas::H as i32 {
            out.refuse(&key, "return", size, why);
        } else if y < crate::chrome::STATUS_H {
            out.warn(&key, "return", size, why);
        }
        let lines = sl.lines.iter().flatten().count() as i32;
        if lines == 3 && g.ret_h < 72 {
            let why = format!("three lines need a bar 72 px high; it is {}", g.ret_h);
            out.warn(&key, "return", size, why);
        }
        let (a, b) =
            super::super::parts5::ret::lay(&super::super::parts5::ret::Frame::full(g, sl)).text;
        if b - a < 120 {
            let why = format!("the parts leave {} px for the words; 120 or more", b - a);
            out.warn(&key, "return", size, why);
        }
    }
}
