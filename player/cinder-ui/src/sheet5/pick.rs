//! "Add to playlist": a New playlist button, then the player's own lists, each with its cover, name
//! and second line. A row is a Library row ([`geo`]); the button takes the first one. Drawing, taps
//! and the scroll end read one [`geom`].

use super::*;
use crate::lib5::{geo, Thumbs};

/// One playlist as the sheet shows it.
pub struct Pick<'a> {
    pub name: &'a str,
    /// "12 songs, edited today".
    pub sub: String,
    pub album: i64,
    pub art: &'a str,
}

/// The sheet's top, its list's top, a row's height and how far the list scrolls.
struct Geom {
    top: i32,
    list: i32,
    row: i32,
    max: i32,
}

/// For `n` playlists: as low as their rows let it be, as the Genre picker.
fn geom(size: Size, n: usize) -> Geom {
    let row = geo(size).row_h;
    let all = (n as i32 + 1) * row;
    let top = (CLOSE_TOP - 20 - HEAD - all).max(52);
    let list = top + 20 + HEAD;
    let max = (all - (CLOSE_TOP - list)).max(0);
    Geom {
        top,
        list,
        row,
        max,
    }
}

pub fn max_scroll(size: Size, n: usize) -> i32 {
    geom(size, n).max
}

/// Item(0) is New playlist, Item(k) is playlist `k - 1` of `n`.
pub fn hit(size: Size, n: usize, scroll: i32, y: i32) -> SheetHit {
    let g = geom(size, n);
    if let Some(h) = common_hit(g.top, y) {
        return h;
    }
    let i = ((y - g.list + scroll) / g.row) as usize;
    if y >= g.list && i <= n {
        SheetHit::Item(i)
    } else {
        SheetHit::Panel
    }
}

pub fn draw(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    thumbs: &Thumbs,
    items: &[Pick],
    scroll: i32,
) {
    let (g, k) = (geom(size, items.len()), geo(size));
    let y0 = panel_with(c, t, f, g.top, "Done");
    let title = crate::i18n::text("Add to playlist");
    kicker_head(c, t, f, size, y0, "", title);
    let tx = SIDE + k.cover + k.gap;
    let room = (W as i32 - SIDE - tx) as f32;
    let name = sty(
        crate::parts5::row_family(),
        crate::look::row_weight(),
        k.title_px,
        t.ink,
        0.0,
    );
    let sub = sty(Family::Sans, Weight::Regular, k.sub_px, t.dim, 0.0);
    c.set_clip_y(g.list, CLOSE_TOP);
    for i in (scroll / g.row) as usize..=items.len() {
        let y = g.list + i as i32 * g.row - scroll;
        if y >= CLOSE_TOP {
            break;
        }
        match i.checked_sub(1).map(|j| &items[j]) {
            None => new_button(c, t, f, (SIDE, y + 8, W as i32 - 2 * SIDE, g.row - 18), k),
            Some(p) => {
                let cy = y + (g.row - k.cover) / 2;
                crate::lib5::cover(c, t, thumbs, p.album, p.art, SIDE, cy, k.cover);
                let s = fit(f, p.name, &name, room);
                text::draw(c, f, tx as f32, (y + k.title_base) as f32, &s, &name);
                let st = shrink(f, &p.sub, &sub, room);
                let s = fit(f, &p.sub, &st, room);
                text::draw(c, f, tx as f32, (y + k.sub_base) as f32, &s, &st);
            }
        }
        crate::parts5::row_rule(c, t, 0, y + g.row - 1, W as i32);
    }
    c.clear_clip();
}

fn new_button(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    (x, y, w, h): (i32, i32, i32, i32),
    k: &crate::lib5::Geo,
) {
    let ink = crate::parts5::button(c, t, x, y, w, h, true);
    let st = sty(Family::Sans, Weight::Bold, k.title_px, ink, 0.0);
    let icon: (Icon, _, _) = (crate::icons::plus, ink, k.title_px as i32);
    let word = crate::i18n::text("New playlist");
    crate::parts5::icon_word(c, f, (x, y, w, h), icon, word, st, (12, 16));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::to_u32;

    /// What is drawn and what a tap finds are the same rows, at both sizes, at both scroll ends.
    #[test]
    fn a_tap_lands_on_the_row_that_is_drawn() {
        let _size = crate::text::scale_guard();
        let f = FontSet::load();
        let t = Theme::night();
        let items: Vec<Pick> = (0..12)
            .map(|_| Pick {
                name: "Road",
                sub: "12 songs".into(),
                album: 0,
                art: "Road",
            })
            .collect();
        let n = items.len();
        for size in [Size::Big, Size::Huge] {
            let g = geom(size, n);
            assert!(g.max > 0, "twelve lists scroll");
            assert_eq!(max_scroll(size, n), g.max);
            for scroll in [0, 37, g.max] {
                let mut c = Canvas::new();
                draw(&mut c, &t, &f, size, &Thumbs::default(), &items, scroll);
                let at = |x: i32, y: i32| c.buf[y as usize * W + x as usize];
                // The rules between rows, in the margin where nothing else is drawn.
                let rules: Vec<i32> = (g.list..CLOSE_TOP)
                    .filter(|&y| at(2, y) == to_u32(t.line))
                    .collect();
                assert!(rules.len() >= 4, "{size:?}: {rules:?}");
                for y in rules.into_iter().filter(|&y| y + 1 < CLOSE_TOP) {
                    let SheetHit::Item(i) = hit(size, n, scroll, y) else {
                        panic!("{size:?}: no row under the rule at {y}");
                    };
                    assert_eq!((y - g.list + scroll + 1) % g.row, 0, "{size:?} {y}");
                    assert_eq!(hit(size, n, scroll, y + 1), SheetHit::Item(i + 1));
                }
                for y in g.list..CLOSE_TOP {
                    if at(SIDE + 8, y) == to_u32(t.acc) {
                        assert_eq!(hit(size, n, scroll, y), SheetHit::Item(0), "{y}");
                    }
                }
            }
            // The button's fill is there at the top, and the last list is reached at the end.
            let mut c = Canvas::new();
            draw(&mut c, &t, &f, size, &Thumbs::default(), &items, 0);
            let mid = (g.list + g.row / 2) as usize;
            assert_eq!(c.buf[mid * W + SIDE as usize + 8], to_u32(t.acc));
            assert_eq!(hit(size, n, 0, g.list + 1), SheetHit::Item(0));
            assert_eq!(hit(size, n, g.max, CLOSE_TOP - 2), SheetHit::Item(n));
            assert_eq!(hit(size, n, 0, g.top - 1), SheetHit::Close);
            assert_eq!(hit(size, n, 0, g.top + 10), SheetHit::Panel);
        }
    }
}
