//! v0.5 Library rail: an A-Z rail for alphabetical sorts, a plain scroll bar for the rest, nothing
//! when the list fits one screen. v0.4's rules (`library::az_*`): letters come from `az_letter`
//! (same folding as the sort), empty letters are dimmed not hidden, `#` is its own bucket.
//!
//! ui.rs: `let rail = rail5::for_list(..)` (keep it while rows/sort are unchanged), then on a touch
//! or drag with `rail5::in_rail(rail, x, y, rail5::area(size))` true, `rail5::hit(rail, rail5::area(size), x, y)`
//! gives a row index: set `scroll_px = row * row_h` clamped to `lib5::max_scroll`.
//! It shows only around a scroll (`hide5`), over the rows' right end: they keep the whole width.

use crate::canvas::{Canvas, W};
use crate::lib5::{Count, Line, Src, State, View, SIDE};
use crate::np5::Size;
use crate::song_lists::{az_letter, AzKey, AZ_LETTERS};
use crate::text::{Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{fill_rect, sty};

/// Hit column width: the strip at the glass's edge, where a thumb lands; a drag that wanders off
/// it keeps scrolling.
/// The letters are drawn on a strip this wide: enough to cover the rows' "•••" whole.
pub const HIT_W: i32 = 42;
/// The status/gesture band the rail never covers.
const TOP_MIN: i32 = 44;

/// What the right edge shows (Settings ▸ Library ▸ Edge bar).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Edge {
    /// A–Z where the sort is by name, else the bar.
    #[default]
    Letters,
    Bar,
    Off,
}

thread_local! {
    static EDGE: std::cell::Cell<Edge> = const { std::cell::Cell::new(Edge::Letters) };
}

/// The app sets the setting here once it changes; the drawing thread reads it.
pub fn set_edge(e: Edge) {
    EDGE.with(|c| c.set(e));
}

fn edge() -> Edge {
    EDGE.with(|c| c.get())
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)] // one short-lived value per list
pub enum Rail {
    None,
    /// `first[i]` = first row filed under `AZ_LETTERS[i]`.
    Letters {
        first: [Option<usize>; 27],
    },
    /// Plain scroll bar: `rows` in the list, `page` rows visible, `row_h` px per row.
    Bar {
        rows: usize,
        page: usize,
        row_h: i32,
    },
}

/// (x, y, w, h) of the hit column: right edge, list top to return bar, below the top band.
pub fn area(size: Size, st: &State) -> (i32, i32, i32, i32) {
    let top = crate::lib5::list_top(size, st).max(TOP_MIN);
    (
        W as i32 - HIT_W,
        top,
        HIT_W,
        crate::lib5::foot(size, st) - top,
    )
}

/// Detail rows have different heights. Use pixels for both the visible and full
/// lengths so the same bar reaches the very last pixel after the tracks and stats.
pub fn for_page(size: Size, max_scroll: i32) -> Rail {
    if max_scroll <= 0 || edge() == Edge::Off {
        return Rail::None;
    }
    let view = crate::lib5::ret_top(size) - crate::page5::top(size);
    rail_from(None, (view + max_scroll) as usize, view as usize, 1)
}

/// Pure core. `buckets` = each row's letter in display order, None when the sort is not
/// alphabetical.
pub fn rail_from(buckets: Option<Vec<u8>>, rows: usize, page: usize, row_h: i32) -> Rail {
    if rows <= page {
        return Rail::None;
    }
    let Some(b) = buckets else {
        return Rail::Bar { rows, page, row_h };
    };
    let mut first = [None; 27];
    for (r, &ch) in b.iter().enumerate() {
        if let Some(i) = AZ_LETTERS.iter().position(|&l| l == ch) {
            first[i].get_or_insert(r);
        }
    }
    Rail::Letters { first }
}

type Key = (
    View,
    usize,
    usize,
    usize,
    usize,
    Option<usize>,
    Option<usize>,
    Size,
    Line,
    Edge,
);

thread_local! {
    static LAST: std::cell::RefCell<Option<(Key, Rail)>> = const { std::cell::RefCell::new(None) };
}

/// The rail for the list on screen. `rows` is `Order::rows` (display order). Kept from the last
/// call while the list is the same, since the letters cost a pass over every row.
// ponytail: keyed on the rows' address, length and ends; a list rebuilt in place with the same
// ends keeps stale letters until it changes again. Key on `Order`'s revision if that bites.
pub fn for_list(src: &Src, rows: &[usize], st: &State, size: Size) -> Rail {
    let key: Key = (
        st.view,
        st.sort,
        src.lib as *const _ as usize,
        rows.as_ptr() as usize,
        rows.len(),
        rows.first().copied(),
        rows.last().copied(),
        size,
        crate::lib5::line(size, st),
        edge(),
    );
    if let Some(r) = LAST.with(|l| {
        l.borrow()
            .as_ref()
            .filter(|(k, _)| *k == key)
            .map(|(_, r)| r.clone())
    }) {
        return r;
    }
    let r = build(src, rows, st, size);
    LAST.with(|l| *l.borrow_mut() = Some((key, r.clone())));
    r
}

fn build(src: &Src, rows: &[usize], st: &State, size: Size) -> Rail {
    let l = crate::lib5::line(size, st);
    let page = crate::lib5::page_lines(size, st);
    let lines = crate::lib5::lines(size, st, rows.len());
    match edge() {
        Edge::Off => return Rail::None,
        Edge::Bar => return rail_from(None, lines, page, l.h),
        Edge::Letters => {}
    }
    let lib = src.lib;
    let name = st.view.sorts()[st.sort.min(st.view.sorts().len() - 1)].0;
    let key = match (st.view, name) {
        (View::Songs, "Title") | (View::Playlists, "Title") => Some(AzKey::Title),
        (View::Songs, "Artist") | (View::Albums, "Artist") => Some(AzKey::Artist),
        (View::Albums, "Title") => Some(AzKey::AlbumName),
        (View::Artists, "Name") => Some(AzKey::Artist),
        (View::Genres, _) => Some(AzKey::Title),
        _ => None,
    };
    let buckets = key.map(|k| {
        let flat = (st.view == View::Albums).then(|| lib.albums_flat());
        rows.iter()
            .map(|&i| {
                let s = match (st.view, k) {
                    (View::Songs, AzKey::Artist) => &lib.songs[i].artist,
                    (View::Songs, _) => &lib.songs[i].title,
                    (View::Albums, AzKey::Artist) => &flat.as_ref().unwrap()[i].artist,
                    (View::Albums, _) => &flat.as_ref().unwrap()[i].name,
                    (View::Artists, _) => &lib.artists[i].name,
                    (View::Playlists, _) => &src.playlists[i].name,
                    (View::Genres, _) if st.song_rows() => &lib.songs[i].title,
                    (View::Genres, _) => &lib.genres[i].name,
                    // No letters for these: folders mix rows, the rest are short or by date.
                    (View::Folders | View::Books | View::Recent, _) => "",
                };
                az_letter(lib, k, s)
            })
            .collect()
    });
    rail_from(buckets, lines, page, l.h)
}

/// Is (x, y) in the rail's hit column (and is there a rail)?
/// Pass the same bounds used for drawing. Album pages have no library chips.
pub fn in_rail(rail: &Rail, x: i32, y: i32, bounds: (i32, i32, i32, i32)) -> bool {
    let (ax, ay, aw, ah) = bounds;
    *rail != Rail::None && x >= ax && x < ax + aw && y >= ay && y < ay + ah
}

/// The row to scroll to for a touch at (x, y); None for no rail or y off the rail. Drags clamp,
/// so y is clamped into the rail first. Letters: the letter's first row, else the next letter with
/// rows (then the previous, past the last). Bar: the row at the top for that thumb position.
pub fn hit(rail: &Rail, area: (i32, i32, i32, i32), _x: i32, y: i32) -> Option<usize> {
    let (_, ay, _, ah) = area;
    let y = (y - ay).clamp(0, ah - 1);
    match rail {
        Rail::None => None,
        Rail::Letters { first } => {
            let i = (y * 27 / ah).clamp(0, 26) as usize;
            first[i..]
                .iter()
                .flatten()
                .next()
                .or_else(|| first[..i].iter().rev().flatten().next())
                .copied()
        }
        Rail::Bar { rows, page, .. } => {
            let last = rows - page;
            Some((y as usize * last + (ah as usize - 1) / 2) / (ah as usize - 1).max(1))
                .map(|r| r.min(last))
        }
    }
}

/// The letter under a touch at `y` on an A–Z rail, for the popup while the finger moves; None
/// on the bar or no rail. The letter touched, even when the list jumps on to the next one with rows.
pub fn letter_at(rail: &Rail, size: Size, st: &State, y: i32) -> Option<u8> {
    let (_, ay, _, ah) = area(size, st);
    matches!(rail, Rail::Letters { .. })
        .then(|| AZ_LETTERS[((y - ay).clamp(0, ah - 1) * 27 / ah).clamp(0, 26) as usize])
}

/// Where the list scrolls to for a touch at `y` on the rail: px, within the list's reach. A letter
/// gives an item, whose line goes to the top; the bar gives a line.
pub fn scroll_for<'a>(
    rail: &Rail,
    st: &State,
    rows: impl Into<Count<'a>>,
    size: Size,
    y: i32,
) -> Option<i32> {
    let rows: Count = rows.into();
    let l = crate::lib5::line(size, st);
    let at = hit(rail, area(size, st), 0, y)?;
    let px = match rail {
        // Under headings the rows are not evenly spaced.
        _ if !rows.heads.is_empty() => {
            let head_h = crate::lib5::head_line(size);
            crate::lib5::row_top(rows.heads, l.h, head_h, at) - head_h
        }
        // The row goes under whatever of the chips shows.
        Rail::Letters { .. } if at / l.per > 0 => (at / l.per) as i32 * l.h + st.up,
        Rail::Letters { .. } => 0,
        _ => at as i32 * l.h,
    };
    Some(px.min(crate::lib5::max_scroll(size, st, rows)))
}

/// The column a page's scroll bar runs down: under the page's own header, to the return bar.
pub fn page_area(size: Size) -> (i32, i32, i32, i32) {
    let top = crate::page5::top(size);
    (
        W as i32 - HIT_W,
        top,
        HIT_W,
        crate::lib5::ret_top(size) - top,
    )
}

/// Both the Library and album use the same brief fade over the ends of the rows. `at` is the
/// column: [`area`] for the Library, [`page_area`] for a page.
pub fn draw_faded(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    rail: &Rail,
    at: (i32, i32, i32, i32),
    scroll_px: i32,
    opacity: u8,
) {
    if opacity != 0 && *rail != Rail::None {
        let (x, y, w, h) = at;
        c.faded(x, y, w, h, opacity, |c| draw(c, t, f, rail, at, scroll_px));
    }
}

pub fn draw(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    rail: &Rail,
    at: (i32, i32, i32, i32),
    scroll_px: i32,
) {
    let (_, ay, _, ah) = at;
    match rail {
        Rail::None => {}
        Rail::Letters { first } => {
            let step = ah as f32 / 27.0;
            if !crate::look::skin::page(c, t, (W as i32 - HIT_W, ay, HIT_W, ah)) {
                fill_rect(c, W as i32 - HIT_W, ay, HIT_W, ah, t.bg);
            }
            fill_rect(c, W as i32 - HIT_W, ay, 1, ah, t.line);
            let px = (step * 0.78).min(16.0);
            for (i, &ch) in AZ_LETTERS.iter().enumerate() {
                let col = if first[i].is_some() { t.acc } else { t.dim };
                let st = sty(Family::Sans, Weight::Bold, px, col, 0.0);
                let base = ay as f32 + step * (i as f32 + 0.5) + px * 0.35;
                let g = (ch as char).to_string();
                let w = crate::text::measure(f, &g, &st);
                crate::text::draw(c, f, W as f32 - HIT_W as f32 / 2.0 - w / 2.0, base, &g, &st);
            }
        }
        Rail::Bar { rows, page, row_h } => {
            let (total, view) = (*rows as i32 * row_h, *page as i32 * row_h);
            let th = (ah * view / total).max(32).min(ah);
            let span = (total - view).max(1);
            let ty = ay
                + (i64::from(ah - th) * i64::from(scroll_px.clamp(0, span)) / i64::from(span))
                    as i32;
            fill_rect(c, W as i32 - SIDE / 2 - 3, ay, 3, ah, t.line);
            fill_rect(c, W as i32 - SIDE / 2 - 3, ty, 3, th, t.dim);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Library;

    fn letters(s: &str) -> Option<Vec<u8>> {
        Some(s.bytes().collect())
    }

    #[test]
    fn short_list_has_no_rail() {
        assert_eq!(rail_from(letters("ABC"), 3, 6, 88), Rail::None);
        assert_eq!(rail_from(None, 6, 6, 88), Rail::None);
    }

    #[test]
    fn non_alphabetical_sort_is_a_bar_with_ends() {
        let r = rail_from(None, 100, 6, 88);
        assert!(matches!(r, Rail::Bar { .. }));
        let a = area(Size::Big, &Default::default());
        assert_eq!(hit(&r, a, 470, a.1), Some(0));
        assert_eq!(hit(&r, a, 470, a.1 + a.3 - 1), Some(94));
        assert_eq!(hit(&r, a, 470, 0), Some(0)); // drag above clamps
    }

    #[test]
    fn empty_letter_jumps_to_next_non_empty() {
        // rows: # A A C C Z  (B and D..Y empty)
        let r = rail_from(letters("#AACCZ"), 30, 6, 88);
        let Rail::Letters { first } = &r else {
            panic!()
        };
        assert_eq!(first[0], Some(0));
        assert_eq!(first[1], Some(1));
        assert_eq!(first[2], None);
        let a = (0, 0, 48, 27 * 10);
        assert_eq!(hit(&r, a, 0, 15), Some(1)); // letter A
        assert_eq!(hit(&r, a, 0, 25), Some(3)); // B empty -> C
        assert_eq!(hit(&r, a, 0, 65), Some(5)); // F -> Z
        assert_eq!(hit(&r, a, 0, 27 * 10 - 1), Some(5));
    }

    /// Settings ▸ Library ▸ Edge bar: Scroll bar never shows letters, Off shows nothing.
    #[test]
    fn the_edge_setting_is_obeyed() {
        let mut l = Library::sample();
        l.prepare_order();
        let none = std::collections::BTreeSet::new();
        let thumbs = Default::default();
        let src = Src {
            lib: &l,
            thumbs: &thumbs,
            liked: &none,
            playlists: &l.playlists,
            grid: &thumbs,
            joined: &[],
            picked: &[],
            heads: &[],
            books: &crate::lib5::NO_BOOKS,
            recent: &[],
        };
        let mut st = State::default();
        st.set_view(View::Songs);
        let rows: Vec<usize> = (0..200).map(|i| i % l.songs.len()).collect();
        set_edge(Edge::Bar);
        assert!(matches!(
            for_list(&src, &rows, &st, Size::Big),
            Rail::Bar { .. }
        ));
        set_edge(Edge::Off);
        assert_eq!(for_list(&src, &rows, &st, Size::Big), Rail::None);
        set_edge(Edge::Letters);
        assert!(matches!(
            for_list(&src, &rows, &st, Size::Big),
            Rail::Letters { .. }
        ));
    }

    /// The rail and the list agree: letters lit are exactly the ones with rows, on every view and
    /// sort; non-alphabetical sorts give a bar.
    #[test]
    fn rail_agrees_with_rows_and_sort() {
        let mut l = Library::sample();
        l.prepare_order();
        let none = std::collections::BTreeSet::new();
        let thumbs = Default::default();
        let src = Src {
            lib: &l,
            thumbs: &thumbs,
            liked: &none,
            playlists: &l.playlists,
            grid: &thumbs,
            joined: &[],
            picked: &[],
            heads: &[],
            books: &crate::lib5::NO_BOOKS,
            recent: &[],
        };
        for v in View::ALL {
            for s in 0..v.sorts().len() {
                let mut st = State::default();
                st.set_view(v);
                st.set_sort(s);
                let mut ord = crate::lib5::Order::default();
                let rows = ord.update(&src, &st).to_vec();
                let rail = for_list(&src, &rows, &st, Size::Big);
                let alpha = matches!(v.sorts()[s].0, "Title" | "Name")
                    || (matches!(v, View::Songs | View::Albums) && v.sorts()[s].0 == "Artist");
                match rail {
                    Rail::Letters { first } => {
                        assert!(alpha, "{v:?} sort {s}");
                        assert!(first.iter().flatten().all(|&r| r < rows.len()));
                    }
                    Rail::Bar { .. } => assert!(!alpha, "{v:?} sort {s}"),
                    Rail::None => {}
                }
            }
        }
    }

    #[test]
    fn the_popup_names_the_letter_under_the_finger() {
        let (_, ay, _, ah) = area(Size::Big, &Default::default());
        let rail = Rail::Letters {
            first: [Some(0); 27],
        };
        assert_eq!(
            letter_at(&rail, Size::Big, &Default::default(), ay),
            Some(b'#')
        );
        assert_eq!(
            letter_at(&rail, Size::Big, &Default::default(), ay + ah / 2),
            Some(b'M')
        );
        assert_eq!(
            letter_at(&rail, Size::Big, &Default::default(), ay + ah + 50),
            Some(b'Z'),
            "a drag past the foot"
        );
        let bar = Rail::Bar {
            rows: 90,
            page: 6,
            row_h: 88,
        };
        assert_eq!(letter_at(&bar, Size::Big, &Default::default(), ay), None);
    }
}
