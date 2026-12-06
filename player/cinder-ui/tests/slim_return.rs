//! `return = slim` follows the return slots; with none set it lays out as it always did. Own file:
//! the active theme is process-wide.

use cinder_ui::lib5::{self, LibHit, State};
use cinder_ui::look::{set_active, DataLook};
use cinder_ui::np5::Size;
use cinder_ui::text::FontSet;
use cinder_ui::theme::Theme;

#[test]
fn slim_keeps_its_play_at_the_right_until_a_theme_moves_it() {
    let (f, t, st) = (FontSet::load(), Theme::day(), State::default());
    let y = lib5::ret_top(Size::Big) + 50;
    let hit = |x| lib5::hit(&f, &t, Size::Big, &st, 20, x, y);
    let mut d = DataLook {
        ret: cinder_ui::look::ReturnV::Slim,
        ..Default::default()
    };
    set_active(d.clone());
    // Play's cell: 3/4 of the 56 px disc + 24 = 66 px at the right edge.
    assert_eq!(hit(470), Some(LibHit::PlayPause));
    assert_eq!(hit(480 - 66), Some(LibHit::PlayPause));
    assert_eq!(hit(480 - 67), Some(LibHit::Return));
    assert_eq!(hit(10), Some(LibHit::Return));
    assert!(d.sizes.set_layout("big.return.play", "left").unwrap());
    set_active(d);
    // Up (16..33) and the cover (45..87) come first on the left; Play's cell is 99..165.
    assert_eq!(hit(120), Some(LibHit::PlayPause));
    assert_eq!(hit(470), Some(LibHit::Return));
}
