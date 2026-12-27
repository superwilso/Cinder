//! Folders being picked for a playlist (#56): Cancel and Add to playlist stand where Sort, Filter
//! and Shuffle were. The ticks and the header's count are `lib5`'s, from `Src::picked`.

use crate::canvas::{Canvas, H, W};
use crate::lib5::{geo, shuffle_y, SIDE};
use crate::np5::Size;
use crate::text::{Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::sty;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tap {
    Cancel,
    Add,
}

/// Each button's top edge; both are a chip high and the page wide.
fn rows(size: Size) -> [(i32, Tap); 2] {
    let g = geo(size);
    [(g.chips_top(), Tap::Cancel), (shuffle_y(g), Tap::Add)]
}

/// The button at `y`, whatever x: each has its row to itself.
pub fn hit(size: Size, y: i32) -> Option<Tap> {
    let h = geo(size).chip_h;
    let row = rows(size).into_iter().find(|r| (r.0..r.0 + h).contains(&y));
    row.map(|r| r.1)
}

pub(crate) fn buttons(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size) {
    let g = geo(size);
    crate::look::clear_page(c, t, g.chips_top(), g.chips_h.min(H as i32 - g.chips_top()));
    for (y, what) in rows(size) {
        let (kind, word) = match what {
            Tap::Cancel => (crate::parts5::Chip::Off, "Cancel"),
            Tap::Add => (crate::parts5::Chip::On, "Add to playlist"),
        };
        let ink = crate::parts5::chip(c, t, SIDE, y, W as i32 - 2 * SIDE, g.chip_h, kind);
        let st = sty(Family::Sans, Weight::Bold, g.chip_px, ink, 0.0);
        let base = (y + g.chip_h / 2) as f32 + g.chip_px * 0.35;
        crate::widgets::center(c, f, W as f32 / 2.0, base, crate::i18n::text(word), &st);
    }
}
