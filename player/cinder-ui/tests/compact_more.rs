//! Songs > Compact takes `row.more`: the ••• and its hit follow the slot. Own file: the active
//! theme is process-wide.

use cinder_ui::lib5::{self, Layout, LibHit, State};
use cinder_ui::look::{set_active, DataLook};
use cinder_ui::np5::Size;
use cinder_ui::text::FontSet;
use cinder_ui::theme::Theme;

#[test]
fn compact_rows_put_the_dots_where_the_theme_says_or_nowhere() {
    let (f, t) = (FontSet::load(), Theme::day());
    let st = State {
        layout: Layout::Compact,
        ..State::default()
    };
    let y = 230; // the first row, under the header (60) and both rows of chips (148)
    let hit = |x| lib5::hit(&f, &t, Size::Big, &st, 5, x, y);
    let with = |more: &str| {
        let mut d = DataLook::default();
        assert!(d.sizes.set_layout("big.row.more", more).unwrap());
        set_active(d);
    };
    set_active(DataLook::default());
    assert!(matches!(hit(450), Some(LibHit::More(_))) && matches!(hit(30), Some(LibHit::Row(_))));
    with("left");
    assert!(matches!(hit(30), Some(LibHit::More(_))) && matches!(hit(450), Some(LibHit::Row(_))));
    with("none");
    assert!(matches!(hit(450), Some(LibHit::Row(_))) && matches!(hit(30), Some(LibHit::Row(_))));
}
