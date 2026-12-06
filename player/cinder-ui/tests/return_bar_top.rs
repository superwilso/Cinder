//! A return bar `at top` takes taps under the header and the list starts below it. Own file: the
//! active theme is process-wide.

use cinder_ui::lib5::{self, LibHit, State};
use cinder_ui::look::{set_active, DataLook};
use cinder_ui::np5::Size;
use cinder_ui::text::FontSet;
use cinder_ui::theme::Theme;

#[test]
fn a_top_bar_opens_now_playing_and_the_list_starts_below_it() {
    let mut d = DataLook::default();
    assert!(d.sizes.set_layout("big.return", "h72 at top").unwrap());
    assert!(d.sizes.set_layout("big.return.play", "right").unwrap());
    set_active(d);
    let (f, t, st) = (FontSet::load(), Theme::day(), State::default());
    let hit = |x, y| lib5::hit(&f, &t, Size::Big, &st, 20, x, y);
    // Header 60 + chips 68 = 128: the bar is 128..200, the first row from 200.
    assert_eq!(hit(200, 130), Some(LibHit::Return));
    assert_eq!(hit(200, 199), Some(LibHit::Return));
    assert_eq!(hit(450, 150), Some(LibHit::PlayPause));
    assert_eq!(hit(200, 201), Some(LibHit::Row(0)));
    assert_eq!(lib5::ret_top(Size::Big), 800, "the list runs to the foot");
}
