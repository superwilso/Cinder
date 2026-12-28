//! Where each part of the Library page sits (LIBRARY.md §2). Drawing (`chrome`) and taps both
//! read [`frame`], [`parts`] and the row positions here, so a tap lands on what is drawn.

use super::arrange::{Arrange, Covers, Headings, Lists, ShuffleAt, Spacing};
use super::*;

/// The list opened from somewhere in the Library has Back in its header: a front page's card, a
/// genre, and an open folder outside `name` (which has its own way there).
pub fn has_back(st: &State) -> bool {
    match st.choice.now().arrange() {
        Arrange::Front if st.opened => true,
        l => {
            (st.view == View::Genres && st.genre.is_some())
                || (l != Arrange::Name && st.view == View::Folders && st.folder.is_some())
        }
    }
}

/// The layout drawn now: a list with Back, and folders being picked, are drawn as `name` does.
pub fn drawn_as(st: &State) -> Arrange {
    match has_back(st) || st.picking {
        true => Arrange::Name,
        false => st.choice.now().arrange(),
    }
}

/// The front page itself: cards, not a list.
pub fn front_page(st: &State) -> bool {
    drawn_as(st) == Arrange::Front
}

/// The lists of this layout: what arranged pages add to a list (`name` draws them as before).
pub(crate) fn extras(st: &State) -> bool {
    st.choice.now().arrange() != Arrange::Name
}

/// The lists shown, in order.
pub fn lists(st: &State) -> Lists {
    st.choice.now().shown(st.folders_on, st.books_on)
}

/// The word a list is under: 0 Music, 1 Books, 2 Folders.
pub fn group(v: View) -> u8 {
    match v {
        View::Books => 1,
        View::Folders => 2,
        _ => 0,
    }
}

/// Which of the three words have a list to show.
pub fn groups(st: &State) -> Vec<u8> {
    let l = lists(st);
    (0..3)
        .filter(|&g| l.iter().any(|v| group(v) == g))
        .collect()
}

/// Artist headings stand between the albums (they are sorted by artist).
pub fn headed(st: &State) -> bool {
    st.view == View::Albums
        && st.choice.now().headings == Some(Headings::On)
        && st.view.sorts()[st.sort.min(st.view.sorts().len() - 1)].0 == "Artist"
}

/// A heading's height.
pub(crate) fn head_line(size: Size) -> i32 {
    match size {
        Size::Big => 42,
        Size::Huge => 50,
    }
}

/// The rows' numbers on this page: the theme's, a little closer on the pages with tabs and closer
/// still on Slim (the boards), then Rows and Covers. `name` left alone is the theme's own.
pub(crate) fn row_geo(size: Size, st: &State) -> Geo {
    let mut g = *geo(size);
    let c = st.choice.now();
    let (row, cover, title, sub) = match drawn_as(st) {
        Arrange::Tabs | Arrange::TabsBelow => (8, 8, 2.0, 3.0),
        Arrange::Slim => (22, 16, 4.0, 5.0),
        _ => (0, 0, 0.0, 0.0),
    };
    if row > 0 {
        g.row_h -= row;
        g.cover = (g.cover - cover).max(0);
        g.title_px -= title;
        g.sub_px -= sub;
        g.title_base -= row / 2;
        g.sub_base -= row / 2 + sub as i32 - 1;
    }
    let more = match c.rows.unwrap_or_default() {
        Spacing::Normal => 0,
        Spacing::Roomy => 12,
        Spacing::Close => -10,
    };
    g.row_h = (g.row_h + more).max(44);
    g.title_base += more / 2;
    g.sub_base += more / 2;
    g.cover = g.cover.min(g.row_h - 8);
    if c.covers == Some(Covers::None) {
        (g.cover, g.gap) = (0, 0);
    }
    g
}

/// The page's bands, all px: the fixed header's bottom; the band under it that slides away as the
/// list scrolls; what scrolls at the list's start before its rows; and the tabs over the foot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub head: i32,
    pub slide: i32,
    pub lead: i32,
    pub under: i32,
}

/// The two Playlists buttons' height with the air around them.
fn pair_h(g: &Geo) -> i32 {
    g.chip_h + 28
}

/// The book being listened to, on top of Books: the card, then its two buttons.
pub(crate) fn book_card_h(g: &Geo) -> i32 {
    g.row_h + 24 + 32 + g.chip_h + 28
}

pub(crate) fn frame(size: Size, st: &State) -> Frame {
    let g = geo(size);
    let c = st.choice.now();
    let how = drawn_as(st);
    let bar = c.shuffle_at(how) == ShuffleAt::Bar;
    let books = st.view == View::Books;
    let mut lead = 0;
    if extras(st) && st.view == View::Playlists {
        lead += pair_h(g);
    }
    if books && st.book {
        lead += book_card_h(g);
    }
    let shuffle = if bar && !books { g.shuffle_h } else { 0 };
    let mut under = 0;
    let (head, slide) = match how {
        Arrange::Name => {
            let one_row = g.chips_h - g.chip_h - CHIP_GAP;
            let slide = match () {
                _ if st.picking => g.chips_h,
                _ if books => 0,
                _ if bar => g.chips_h,
                _ => one_row,
            };
            (g.chips_top(), slide)
        }
        Arrange::Tabs => {
            let words = if groups(st).len() > 1 { g.switch_h } else { 0 };
            let tabs = if group(st.view) == 0 { g.tabs_h } else { 0 };
            let head = (g.top + words + tabs).max(g.top + 44);
            let slide = if books { 0 } else { shuffle + g.tools_h };
            (head, slide)
        }
        Arrange::TabsBelow => {
            lead += shuffle;
            if lists(st).iter().count() > 1 {
                under = g.tabs_h + 26;
            }
            (g.top + g.head_h + 8, 0)
        }
        Arrange::Slim => (g.top + g.head_h + 4, shuffle),
        Arrange::Front => {
            lead = 0;
            (g.top + g.head_h + 8, 0)
        }
    };
    Frame {
        head,
        slide,
        lead,
        under,
    }
}

/// Where the list's rows start when it is at the top.
pub(crate) fn list_top(size: Size, st: &State) -> i32 {
    let f = frame(size, st);
    f.head + f.slide + geo(size).gap()
}

/// Where the list's room ends, and where its rows on screen end (further down while the return
/// bar is away).
pub(crate) fn foot(size: Size, st: &State) -> i32 {
    geo(size).foot() - frame(size, st).under
}

pub(crate) fn foot_now(size: Size, st: &State) -> i32 {
    geo(size).foot_now() - frame(size, st).under
}

/// Row `k`'s top below the first row's, `h` high, past the headings before and on it (`heads`:
/// the rows that start an artist, in order).
pub(crate) fn row_top(heads: &[u32], h: i32, head_h: i32, k: usize) -> i32 {
    k as i32 * h + heads.partition_point(|&x| x as usize <= k) as i32 * head_h
}

/// The last row that starts at or above `y` (0 when none does); `rows` in all.
pub(crate) fn row_before(heads: &[u32], h: i32, head_h: i32, rows: usize, y: i32) -> usize {
    if heads.is_empty() {
        return (y.max(0) / h.max(1)) as usize;
    }
    let (mut lo, mut hi) = (0, rows);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        match row_top(heads, h, head_h, mid) <= y {
            true => lo = mid,
            false => hi = mid,
        }
    }
    lo
}

/// One tappable part of the page above or around the rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub what: LibHit,
    /// Above this the part is behind the header: neither seen nor tapped.
    pub clip: i32,
}

impl Part {
    pub(crate) fn has(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x)
            && (self.y.max(self.clip)..self.y + self.h).contains(&y)
    }
}

/// The header icons' width, from the right margin in.
pub(crate) const ICON_W: i32 = 56;

fn at(x: i32, y: i32, w: i32, h: i32, what: LibHit) -> Part {
    Part {
        x,
        y,
        w,
        h,
        what,
        clip: 0,
    }
}

/// Header icons, laid from the right edge in the order given.
fn icons(out: &mut Vec<Part>, y: i32, h: i32, what: &[Option<LibHit>]) -> i32 {
    let mut x = W as i32 - 12;
    for w in what.iter().flatten() {
        x -= ICON_W;
        out.push(at(x, y, ICON_W, h, *w));
    }
    x
}

/// The tabs' words: `(list, x, width of the word)`, spread to the margins while they fit, else at
/// their own width and slid so the chosen one shows, with the start of the next one behind it.
pub(crate) fn tabs(f: &FontSet, size: Size, st: &State, room: i32) -> Vec<(View, i32, i32)> {
    let px = geo(size).title_px - 4.0;
    let ws: Vec<(View, i32)> = lists(st)
        .iter()
        .filter(|&v| group(v) == 0)
        .map(|v| {
            let s = sty(Family::Sans, Weight::Bold, px, crate::theme::rgb(0), 0.0);
            (v, text::measure(f, v.name(), &s).ceil() as i32)
        })
        .collect();
    let total: i32 = ws.iter().map(|w| w.1).sum();
    let n = ws.len() as i32;
    let spare = room - 2 * SIDE - total;
    let spread = n > 1 && spare >= 20 * (n - 1);
    let gap = if spread { spare / (n - 1) } else { 20 };
    let mut x = SIDE;
    let mut out: Vec<(View, i32, i32)> = ws
        .into_iter()
        .map(|(v, w)| {
            let t = (v, x, w);
            x += w + gap;
            t
        })
        .collect();
    if !spread {
        if let Some(i) = out.iter().position(|t| t.0 == st.view) {
            let (_, x, w) = out[i];
            let peek = if i + 1 < out.len() { 72 } else { SIDE };
            let over = (x + w + peek - room).max(0);
            out.iter_mut().for_each(|t| t.1 -= over);
        }
    }
    out
}

/// The words' size: the title's, stepped down while they would reach the clock.
pub(crate) fn words_px(f: &FontSet, size: Size, st: &State) -> f32 {
    let full = geo(size).title_px - 2.0;
    let mut px = full;
    let room = W as i32 - header::clock_w(size) - SIDE;
    let wide = |px| {
        let s = sty(
            Family::Sans,
            Weight::ExtraBold,
            px,
            crate::theme::rgb(0),
            0.0,
        );
        let each = groups(st)
            .into_iter()
            .map(|g| text::measure(f, word(g), &s).ceil() as i32 + 20);
        each.sum::<i32>() - 20
    };
    while px > full * 0.7 && wide(px) > room {
        px -= 1.0;
    }
    px
}

/// The Music / Books / Folders words: `(group, x, width)`; none when there is one.
pub(crate) fn words(f: &FontSet, size: Size, st: &State) -> Vec<(u8, i32, i32)> {
    let g = groups(st);
    if g.len() < 2 {
        return Vec::new();
    }
    let s = sty(
        Family::Sans,
        Weight::ExtraBold,
        words_px(f, size, st),
        crate::theme::rgb(0),
        0.0,
    );
    let mut x = SIDE;
    g.into_iter()
        .map(|g| {
            let w = text::measure(f, word(g), &s).ceil() as i32;
            let t = (g, x, w);
            x += w + 20;
            t
        })
        .collect()
}

pub(crate) fn word(group: u8) -> &'static str {
    crate::i18n::text(match group {
        1 => "Books",
        2 => "Folders",
        _ => "Music",
    })
}

/// The bottom tabs' cells: up to five lists, or four and More.
pub(crate) fn bottom(st: &State) -> Vec<Option<View>> {
    let l: Vec<View> = lists(st).iter().collect();
    match l.len() {
        0..=5 => l.into_iter().map(Some).collect(),
        _ => l.into_iter().take(4).map(Some).chain([None]).collect(),
    }
}

/// The Sort and Filter words of the tools line, as drawn: (caption, value).
pub(crate) fn tool_words(st: &State) -> [(&'static str, &'static str); 2] {
    let [_, sort, filter] = chip_words(st);
    [
        (crate::i18n::text("Sort"), sort.0),
        (crate::i18n::text("Filter"), filter.0),
    ]
}

pub(crate) fn tool_px(size: Size) -> f32 {
    geo(size).sub_px - 3.0
}

/// Cards on the front page: two across.
pub(crate) const CARD_GAP: i32 = 8;
pub(crate) const RECENTS: usize = 3;

pub(crate) fn card_h(size: Size) -> i32 {
    geo(size).row_h + 16
}

/// The edge of a Recently added cover: three across.
pub const RECENT_EDGE: i32 = (W as i32 - 2 * SIDE - 2 * 10) / 3;

/// The front page's search field (and the square Shuffle beside or instead of it).
fn field_h() -> i32 {
    crate::sizes::tall(60)
}

/// How tall the front page is below its header: what [`parts`] lays out.
pub(crate) fn front_h(size: Size, st: &State) -> i32 {
    let g = geo(size);
    let bar = st.choice.now().shuffle_at(Arrange::Front) == ShuffleAt::Bar;
    let field = if st.search { field_h() + 12 } else { 0 };
    let shuffle = match () {
        _ if bar => g.chip_h + 12,
        _ if !st.search && st.choice.now().shuffle_at(Arrange::Front) == ShuffleAt::Button => {
            field_h() + 12
        }
        _ => 0,
    };
    let rows = lists(st).iter().count().div_ceil(2) as i32;
    field + shuffle + rows * (card_h(size) + CARD_GAP) + 46 + RECENT_EDGE + 36
}

/// The boxes of the parts `is` picks, for the theme editor's marks (`spots5`).
pub(crate) fn chrome_boxes(
    f: &FontSet,
    size: Size,
    st: &State,
    is: fn(LibHit) -> bool,
) -> Vec<crate::slots::Rect> {
    let parts = parts(f, size, st);
    let mine = parts.iter().filter(|p| is(p.what));
    mine.map(|p| (p.x, p.y, p.w, p.h)).collect()
}

/// Every part above and around the rows, where it stands now (slid and scrolled).
pub(crate) fn parts(f: &FontSet, size: Size, st: &State) -> Vec<Part> {
    let g = geo(size);
    let c = st.choice.now();
    let how = drawn_as(st);
    let sh = c.shuffle_at(how);
    let fr = frame(size, st);
    let mut out = Vec::new();
    let books = st.view == View::Books;
    let search = st.search.then_some(LibHit::Search);
    let button = (sh == ShuffleAt::Button && !books).then_some(LibHit::Shuffle);
    let wide = W as i32 - 2 * SIDE;
    // Slid bands go behind the header.
    let mut slid = fr.head - st.up;
    let shuffle_row = |out: &mut Vec<Part>, slid: &mut i32, side: bool| {
        if sh != ShuffleAt::Bar || books || g.shuffle_h == 0 {
            return;
        }
        let (y, h) = (*slid + 12, g.shuffle_h - 12);
        let square = if side && st.search { h + 8 } else { 0 };
        let mut add = |p: Part| out.push(Part { clip: fr.head, ..p });
        add(at(SIDE, y, wide - square, h, LibHit::Shuffle));
        if square > 0 {
            add(at(W as i32 - SIDE - h, y, h, h, LibHit::Search));
        }
        *slid += g.shuffle_h;
    };
    match how {
        Arrange::Name => {}
        Arrange::Tabs => {
            let words = words(f, size, st);
            for &(k, x, w) in &words {
                out.push(at(x - 10, g.top, w + 20, g.switch_h, LibHit::Word(k)));
            }
            if group(st.view) == 0 {
                let top = fr.head - g.tabs_h;
                // With no words row the clock stands at the strip's end.
                let room = if words.is_empty() {
                    W as i32 - header::clock_w(size)
                } else {
                    W as i32
                };
                let t = tabs(f, size, st, room);
                for (i, &(v, x, w)) in t.iter().enumerate() {
                    let from = if i == 0 {
                        0
                    } else {
                        (t[i - 1].1 + t[i - 1].2 + x) / 2
                    };
                    let to = t.get(i + 1).map_or(x + w + SIDE, |n| (x + w + n.1) / 2);
                    out.push(at(from, top, to.min(room) - from, g.tabs_h, LibHit::Tab(v)));
                }
            }
            shuffle_row(&mut out, &mut slid, true);
            if !books && g.tools_h > 0 {
                let px = tool_px(size);
                let s = sty(
                    Family::Sans,
                    Weight::SemiBold,
                    px,
                    crate::theme::rgb(0),
                    0.0,
                );
                let mut x = 0;
                for (k, (cap, val)) in tool_words(st).into_iter().enumerate() {
                    let w = (text::measure(f, cap, &s) + text::measure(f, val, &s)) as i32 + 8;
                    let w = w + if k == 0 { SIDE + 10 } else { 20 };
                    let what = [LibHit::Sort, LibHit::Filter][k];
                    out.push(Part {
                        clip: fr.head,
                        ..at(x, slid, w, g.tools_h, what)
                    });
                    x += w;
                }
                let bare = sh != ShuffleAt::Bar || g.shuffle_h == 0;
                let from = out.len();
                icons(
                    &mut out,
                    slid,
                    g.tools_h,
                    &[Some(LibHit::Layout), search.filter(|_| bare), button],
                );
                out[from..].iter_mut().for_each(|p| p.clip = fr.head);
            }
        }
        Arrange::TabsBelow => {
            let tools = g.tools_h > 0 && !books;
            let x = icons(
                &mut out,
                g.top,
                fr.head - g.top,
                &[
                    search,
                    tools.then_some(LibHit::Filter),
                    tools.then_some(LibHit::Sort),
                    button,
                ],
            );
            out.push(at(0, g.top, x, fr.head - g.top, LibHit::Layout));
            if fr.under > 0 {
                let y = match g.ret_edge {
                    1 => H as i32 - fr.under,
                    _ => g.bar_y(0) - fr.under,
                };
                let cells = bottom(st);
                let w = W as i32 / cells.len() as i32;
                for (i, v) in cells.into_iter().enumerate() {
                    let what = v.map_or(LibHit::View, LibHit::Tab);
                    out.push(at(i as i32 * w, y, w, fr.under, what));
                }
            }
        }
        Arrange::Slim => {
            let x = icons(
                &mut out,
                g.top,
                fr.head - g.top,
                &[
                    (!books).then_some(LibHit::Menu),
                    search,
                    (!books).then_some(LibHit::Sort),
                    button,
                ],
            );
            out.push(at(0, g.top, x, fr.head - g.top, LibHit::View));
            shuffle_row(&mut out, &mut slid, false);
        }
        Arrange::Front => {
            let mut y = fr.head - st.scroll_px;
            let mut add = |x, y, w, h, what| {
                out.push(Part {
                    clip: fr.head,
                    ..at(x, y, w, h, what)
                })
            };
            let h = field_h();
            let square = if sh == ShuffleAt::Button { h + 8 } else { 0 };
            if st.search {
                add(SIDE, y, wide - square, h, LibHit::Search);
                if square > 0 {
                    add(W as i32 - SIDE - h, y, h, h, LibHit::Shuffle);
                }
                y += h + 12;
            } else if square > 0 {
                add(SIDE, y, wide, h, LibHit::Shuffle);
                y += h + 12;
            }
            if sh == ShuffleAt::Bar {
                add(SIDE, y, wide, g.chip_h, LibHit::Shuffle);
                y += g.chip_h + 12;
            }
            let (w, h) = ((wide - CARD_GAP) / 2, card_h(size));
            let shown: Vec<View> = lists(st).iter().collect();
            for (i, v) in shown.iter().enumerate() {
                let (col, row) = (i as i32 % 2, i as i32 / 2);
                let x = SIDE + col * (w + CARD_GAP);
                add(x, y + row * (h + CARD_GAP), w, h, LibHit::Card(*v));
            }
            y += shown.len().div_ceil(2) as i32 * (h + CARD_GAP) + 46;
            for k in 0..RECENTS {
                let x = SIDE + k as i32 * (RECENT_EDGE + 10);
                add(x, y, RECENT_EDGE, RECENT_EDGE + 30, LibHit::Recent(k as u8));
            }
        }
    }
    // What scrolls with the list, before its first row.
    if fr.lead > 0 {
        let clip = fr.head + fr.slide - st.up;
        let mut y = list_top(size, st) - st.scroll_px;
        let mut add = |x, y, w, h, what| {
            out.push(Part {
                clip,
                ..at(x, y, w, h, what)
            })
        };
        if how == Arrange::TabsBelow && sh == ShuffleAt::Bar && !books && g.shuffle_h > 0 {
            add(0, y, W as i32, g.shuffle_h, LibHit::Shuffle);
            y += g.shuffle_h;
        }
        if extras(st) && st.view == View::Playlists {
            // "New playlist" a third wider than "By rules", as the board has them.
            let w = wide * 57 / 100;
            add(SIDE, y + 12, w, g.chip_h, LibHit::New);
            add(SIDE + w, y + 12, wide - w, g.chip_h, LibHit::Rules);
        }
        if books && st.book {
            let y = y + g.row_h + 24 + 32 + 14;
            let w = (wide - 12) / 2;
            add(SIDE, y, w, g.chip_h, LibHit::Resume);
            add(SIDE + w + 12, y, wide - w - 12, g.chip_h, LibHit::Chapters);
        }
    }
    out
}
