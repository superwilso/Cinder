//! How a page's tiles are drawn. [`super::lay`] places them.

use super::*;

/// Each side of a toolbar button's name.
const SLOT_PAD: i32 = 5;

/// The toolbar's names share one size: the largest, from the page's down to 12 px, that keeps
/// each one whole on a tile `w` wide.
fn slot_style(f: &FontSet, t: &Theme, s: &Style, names: &[&str], w: i32) -> TextStyle {
    let room = (w - 2 * SLOT_PAD) as f32;
    let mut st = sty(Family::Sans, Weight::SemiBold, s.sub - 3.0, t.ink, 0.0);
    while st.size > 12.0 && names.iter().any(|n| text::measure(f, n, &st) > room) {
        st.size -= 0.5;
    }
    st
}

/// A [`Kind::Slots`] row: Now Playing's toolbar.
pub(super) fn slots(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    s: &Style,
    tools: &[(crate::np5::Tool, String)],
    at: &Laid1,
    y: i32,
) {
    let names: Vec<&str> = tools.iter().map(|t| t.1.as_str()).collect();
    let st = slot_style(f, t, s, &names, at.opts.first().map_or(0, |o| o.2));
    for ((tool, name), &(x, oy, w)) in tools.iter().zip(&at.opts) {
        let y = y + oy;
        let (words, mut st) = (
            crate::parts5::dressed_button(c, t, (x, y, w, at.opt_h), false),
            st,
        );
        st.color = words.map_or(st.color, |w| w.ink);
        if words.is_none() {
            crate::parts5::tile(c, (x, y, w, at.opt_h), t.panel);
            crate::parts5::tile_edge(c, (x, y, w, at.opt_h), t.ctrl(), 1);
        }
        // The tiles' order: the icon top left, the name at the foot.
        tool.icon(
            c,
            (x + SLOT_PAD + 15) as f32,
            (y + 29) as f32,
            ICON_PX,
            t.acc,
        );
        let name = crate::widgets::fit(f, name, &st, (w - 2 * SLOT_PAD) as f32);
        let base = (y + at.opt_h - 16) as f32;
        text::draw(c, f, (x + SLOT_PAD) as f32, base, &name, &st);
    }
}

/// A [`Kind::Icons`] row: a picture over a word, the chosen one filled.
pub(super) fn icons(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    s: &Style,
    (tiles, sel): (&[(Glyph, String)], Option<usize>),
    at: &Laid1,
    y: i32,
) {
    for (k, ((g, name), &(x, oy, w))) in tiles.iter().zip(&at.opts).enumerate() {
        let (y, on) = (y + oy, sel == Some(k));
        let (bg, line, mut ink, mut icon) = match on {
            true => (t.acc, t.acc, t.acc_ink, t.acc_ink),
            false => (t.panel, t.line, t.ink, t.acc),
        };
        match crate::parts5::dressed_button(c, t, (x, y, w, at.opt_h), on) {
            Some(words) => (ink, icon) = (words.ink, words.acc),
            None => {
                crate::parts5::tile(c, (x, y, w, at.opt_h), bg);
                crate::parts5::tile_edge(c, (x, y, w, at.opt_h), line, 1);
            }
        }
        let mid = (x + w / 2) as f32;
        glyph(c, *g, mid, (y + at.opt_h / 2 - 14) as f32, icon);
        let st = sty(Family::Sans, Weight::SemiBold, s.sub - 2.0, ink, 0.0);
        center_in(c, f, (x + 4, w - 8), (y + at.opt_h - 14) as f32, name, &st);
    }
}

/// A [`Kind::Tiles`] grid: a name and a line, some with an icon.
pub(super) fn tiles(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    s: &Style,
    (tiles, on): (&[Tile], Option<usize>),
    at: &Laid1,
    y: i32,
) {
    for (k, ((icon, name, sub), &(x, oy, w))) in tiles.iter().zip(&at.opts).enumerate() {
        let y = y + oy;
        let (mut nst, mut sst2) = (label_st(t, s, t.ink), sub_st(t, s));
        let (mut bg, mut edge) = (t.panel, t.line);
        if on == Some(k) {
            (bg, edge) = (t.acc, t.acc);
            (nst.color, sst2.color) = (t.acc_ink, t.acc_ink);
        }
        let words = crate::parts5::dressed_button(c, t, (x, y, w, at.opt_h), on == Some(k));
        match words {
            Some(words) => (nst.color, sst2.color) = (words.ink, words.dim),
            None => {
                crate::parts5::tile(c, (x, y, w, at.opt_h), bg);
                crate::parts5::tile_edge(c, (x, y, w, at.opt_h), edge, 1);
            }
        }
        let room = (w - 2 * PAD) as f32;
        let mut base = (y + 20) as f32 + s.label * 0.92;
        if let Some(g) = icon {
            // The Places tiles' order: the icon on top, the words at the foot.
            let ink = match words {
                Some(words) => words.acc,
                None if on == Some(k) => t.acc_ink,
                None => t.acc,
            };
            glyph(c, *g, (x + PAD + 14) as f32, (y + 32) as f32, ink);
            base = (y + at.opt_h - 20) as f32 - s.sub * 1.4;
        }
        let nst = shrink(f, name, &nst, room);
        let name = crate::widgets::fit(f, name, &nst, room);
        text::draw(c, f, (x + PAD) as f32, base, &name, &nst);
        let sst2 = shrink(f, sub, &sst2, room);
        let sub = crate::widgets::fit(f, sub, &sst2, room);
        let base = (y + at.opt_h - 20) as f32;
        text::draw(c, f, (x + PAD) as f32, base, &sub, &sst2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The toolbar's tiles share one row inside the margins, and a tap on one is that slot.
    #[test]
    fn slot_tiles_are_one_row_and_a_tap_opens_one() {
        use crate::np5::Tool;
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        for n in 2..=5 {
            let tools = Tool::ALL[..n].iter().map(|t| (*t, t.label().to_string()));
            let rows = [Row {
                label: String::new(),
                sub: String::new(),
                kind: Kind::Slots(tools.collect()),
            }];
            for size in [Size::Big, Size::Huge] {
                let l = lay(&f, &t, size, &rows);
                let o = &l.rows[0].opts;
                assert_eq!(o.len(), n);
                assert!(o.iter().all(|c| c.1 == o[0].1), "one row");
                for (k, &(x, y, w)) in o.iter().enumerate() {
                    assert!(x >= SIDE && x + w <= W as i32 - SIDE, "tile {k} in bounds");
                    let hit = rows_hit(&rows, &l, x + w / 2, y + SLOT_H / 2);
                    assert_eq!(hit, Some(SetHit::Opt(0, k)));
                }
                let mut c = Canvas::new();
                draw_rows(&mut c, &t, &f, size, &rows, &l, 0, (top(size), H as i32));
            }
        }
    }

    /// Five tiles are the narrowest: every button's name is whole on one, at both sizes.
    #[test]
    fn a_button_s_name_is_whole_with_five_tiles() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let five = crate::np5::Tool::DEFAULT.iter().cycle().take(5);
        let rows = [Row {
            label: String::new(),
            sub: String::new(),
            kind: Kind::Slots(five.map(|t| (*t, String::new())).collect()),
        }];
        for size in [Size::Big, Size::Huge] {
            let w = lay(&f, &t, size, &rows).rows[0].opts[0].2;
            let names = crate::np5::Tool::ALL.map(|t| t.label());
            let st = slot_style(&f, &t, &style(size), &names, w);
            for n in names {
                let wide = text::measure(&f, n, &st);
                assert!(wide <= (w - 2 * SLOT_PAD) as f32, "{n}, {size:?}: {wide}");
            }
        }
    }
}
