//! The arranged Library's drawing (LIBRARY.md §2): words and tabs, the Shuffle bar, the tools
//! line, header icons, the bottom tabs, the front page, and what stands before a list's first row.
//! Where each part is comes from [`page`](super::page) alone.

use super::arrange::{Arrange, ShuffleAt};
use super::page::{self, Part};
use super::*;
use crate::look::skin::Part as Skinned;
use crate::widgets::{center, rule, stroke_rect};
use embedded_graphics::pixelcolor::Rgb888;

/// A list's icon (bottom tabs and the front page's cards).
pub fn icon(c: &mut Canvas, v: View, cx: f32, cy: f32, s: f32, col: Rgb888) {
    let draw = match v {
        View::Songs => icons::note,
        View::Genres => icons::tag,
        View::Albums => icons::album,
        View::Artists => icons::person,
        View::Playlists => icons::queue,
        View::Folders => icons::folder,
        View::Books => icons::books,
        View::Recent => icons::clock,
    };
    draw(c, cx, cy, s, col);
}

fn say(c: &mut Canvas, f: &FontSet, x: i32, base: f32, s: &str, st: &text::TextStyle, w: i32) {
    text::draw(c, f, x as f32, base.round(), &fit(f, s, st, w as f32), st);
}

fn bold(px: f32, col: Rgb888) -> text::TextStyle {
    sty(Family::Sans, Weight::Bold, px, col, 0.0)
}

fn plain(px: f32, col: Rgb888) -> text::TextStyle {
    sty(Family::Sans, Weight::Regular, px, col, 0.0)
}

fn mid(p: &Part) -> (f32, f32) {
    ((p.x + p.w / 2) as f32, (p.y + p.h / 2) as f32)
}

/// What the Shuffle bar says: what it will do, and how much of it.
pub(super) fn shuffle_words(view: View, n: usize) -> (&'static str, String) {
    let text = crate::i18n::text;
    // Genres are counted on their own cards; the bar has no number for them.
    let count = || super::shuffle_count(view, n).unwrap_or_default();
    match view {
        View::Songs => (text("Shuffle all songs"), count()),
        View::Albums => (
            text("Shuffle by album"),
            text("Whole albums, in a random order").into(),
        ),
        View::Artists => (
            text("Shuffle by artist"),
            text("One artist at a time").into(),
        ),
        View::Playlists => (
            text("Shuffle a playlist"),
            text("A random one, shuffled").into(),
        ),
        View::Folders => (text("Shuffle all"), String::new()),
        _ => (text("Shuffle"), count()),
    }
}

/// The wide Shuffle button: the icon, what it does and how much of it.
fn shuffle_bar(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, p: &Part, view: View, n: usize) {
    let g = geo(size);
    let ink = crate::parts5::shuffle(c, t, p.x, p.y, p.w, p.h);
    let (cx, cy) = (p.x + 30, p.y + p.h / 2);
    icons::shuffle(c, cx as f32, cy as f32, g.chip_icon + 2.0, ink);
    let (words, sub) = shuffle_words(view, n);
    let (x, w) = (p.x + 56, p.w - 68);
    let st = bold(g.chip_px + 1.0, ink);
    if sub.is_empty() {
        say(c, f, x, cy as f32 + st.size * 0.35, words, &st, w);
        return;
    }
    say(c, f, x, cy as f32 - 3.0, words, &st, w);
    let small = sty(Family::Sans, Weight::SemiBold, g.chip_px - 4.0, ink, 0.0);
    say(
        c,
        f,
        x,
        cy as f32 + text::scaled(small.size) + 3.0,
        &sub,
        &small,
        w,
    );
}

/// A header icon, or an outlined square holding one.
fn button(c: &mut Canvas, t: &Theme, size: Size, what: LibHit, st: &State, at: (f32, f32)) {
    let g = geo(size);
    let ((x, y), s) = (at, g.search);
    match what {
        LibHit::Search => icons::search(c, x, y, s, t.ink),
        LibHit::Sort => icons::sort(c, x, y, s, t.ink),
        LibHit::Filter => icons::filter(c, x, y, s, if st.filters() > 0 { t.acc } else { t.ink }),
        LibHit::Shuffle => icons::shuffle(c, x, y, s, t.acc),
        LibHit::Menu => crate::page5::dots(c, x as i32, y as i32, t.ink),
        LibHit::Layout => layout_icon(c, t, st.layout, x as i32, y as i32),
        _ => {}
    }
}

/// The slid rows and the fixed header of Tabs, Tabs below and Slim. `n` is how many items the
/// list holds.
pub(super) fn draw(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    st: &State,
    n: usize,
    parts: &[Part],
) {
    let g = geo(size);
    let how = page::drawn_as(st);
    let fr = page::frame(size, st);
    let under_head = |p: &&Part| p.clip == fr.head;
    // What slides goes first, on a clean band, so the header covers it on its way up.
    let bottom = fr.head + fr.slide - st.up;
    crate::look::clear_page(c, t, fr.head, bottom - fr.head);
    let px = page::tool_px(size);
    for p in parts.iter().filter(under_head) {
        match p.what {
            // Tabs below's Shuffle row is the list's ([`lead`]), though nothing slides over it.
            LibHit::Shuffle if p.w == W as i32 => {}
            // The wide one is the bar, at any height a theme's sizes give it.
            LibHit::Shuffle if p.w > 2 * page::ICON_W => shuffle_bar(c, t, f, size, p, st.view, n),
            LibHit::Search if p.w == p.h => {
                crate::parts5::chip(c, t, p.x, p.y, p.w, p.h, crate::parts5::Chip::Off);
                let t = &crate::look::skin::words(t, Skinned::Chip);
                button(c, t, size, p.what, st, mid(p));
            }
            LibHit::Sort | LibHit::Filter => {
                let k = usize::from(p.what == LibHit::Filter);
                let (cap, val) = page::tool_words(st)[k];
                let x = p.x + if k == 0 { SIDE } else { 10 };
                let base = (p.y + p.h / 2) as f32 + px * 0.35;
                let dim = sty(Family::Sans, Weight::SemiBold, px, t.dim, 0.0);
                let x = text::draw(c, f, x as f32, base.round(), cap, &dim);
                let col = if k == 1 && st.filters() > 0 {
                    t.acc
                } else {
                    t.ink
                };
                text::draw(c, f, x + 8.0, base.round(), val, &bold(px, col));
            }
            _ => button(c, t, size, p.what, st, mid(p)),
        }
    }

    if how == Arrange::Tabs && bottom > fr.head {
        rule(c, 0, bottom - 1, W as i32, t.line);
    }

    // The header.
    let t = &header::band(c, t, g.top, fr.head - g.top);
    match how {
        Arrange::Tabs => {
            let words = page::words(f, size, st);
            for &(k, x, _) in &words {
                let on = k == page::group(st.view);
                let w = if on {
                    Weight::ExtraBold
                } else {
                    Weight::SemiBold
                };
                let s = sty(
                    Family::Sans,
                    w,
                    page::words_px(f, size, st),
                    if on { t.ink } else { t.dim },
                    0.0,
                );
                let base = (g.top + g.switch_h / 2) as f32 + s.size * 0.36;
                text::draw(c, f, x as f32, base.round(), page::word(k), &s);
            }
            if page::group(st.view) == 0 {
                let room = if words.is_empty() {
                    W as i32 - header::clock_w(size)
                } else {
                    W as i32
                };
                let top = fr.head - g.tabs_h;
                // A band of its own: the tab the edge cuts is meant to be, not text that ran off.
                c.set_clip_x(0, W as i32 - 1);
                for (v, x, w) in page::tabs(f, size, st, room) {
                    let on = v == st.view;
                    let (weight, col) = match on {
                        true => (Weight::Bold, t.acc),
                        false => (Weight::SemiBold, t.dim),
                    };
                    let s = sty(Family::Sans, weight, g.title_px - 4.0, col, 0.0);
                    if x + w <= 0 || x >= room {
                        continue;
                    }
                    let base = (top + g.tabs_h / 2) as f32 + s.size * 0.3;
                    let cut = (room - x).min(w + 2);
                    // One that runs off the screen is cut by it, so it reads as more to come.
                    let full = if room == W as i32 { w + 2 } else { cut };
                    say(c, f, x, base, v.name(), &s, full);
                    if on {
                        fill_rect(c, x, fr.head - 3, cut.min(w), 3, t.acc);
                    }
                }
                c.clear_clip_x();
                rule(c, 0, fr.head - 1, W as i32, t.line);
            }
        }
        Arrange::TabsBelow | Arrange::Slim => {
            let slim = how == Arrange::Slim;
            let px = g.head_px - if slim { 3.0 } else { 0.0 };
            let left = parts
                .iter()
                .filter(|p| p.y == g.top && p.w == page::ICON_W)
                .map(|p| p.x)
                .min()
                .unwrap_or(W as i32);
            let s = sty(Family::Sans, crate::look::title_weight(), px, t.ink, 0.0);
            let words = crate::look::cased(st.view.name());
            let caret = if slim { g.caret as i32 + 10 } else { 0 };
            let cy = (g.top + fr.head) / 2;
            let base = cy as f32 + px * 0.36;
            let words = fit(f, &words, &s, (left - SIDE - caret - 8) as f32);
            let end = text::draw(c, f, SIDE as f32, base.round(), &words, &s);
            if slim {
                let x = end + 10.0 + g.caret / 2.0;
                icons::chevron_down(c, x, cy as f32, g.caret, t.acc);
            }
            for p in parts.iter().filter(|p| p.clip == 0 && p.w == page::ICON_W) {
                if p.y == g.top {
                    button(c, t, size, p.what, st, mid(p));
                }
            }
            rule(c, 0, fr.head - 1, W as i32, t.line);
        }
        _ => {}
    }
}

/// Tabs below: the lists' tabs over the return bar.
pub(super) fn bottom(c: &mut Canvas, t: &Theme, f: &FontSet, st: &State, parts: &[Part]) {
    let cells = page::bottom(st);
    let tabs = parts
        .iter()
        .filter(|p| matches!(p.what, LibHit::Tab(_) | LibHit::View) && p.clip == 0 && p.y > 0);
    // Only Tabs below has tabs there; its header's title is not one.
    let tabs: Vec<&Part> = tabs.collect();
    let Some(first) = tabs.first() else {
        return;
    };
    crate::look::clear_page(c, t, first.y, first.h);
    rule(c, 0, first.y, W as i32, t.line);
    for (p, v) in tabs.iter().zip(cells) {
        // More stands for the lists without a cell, so it lights for one of them.
        let on = match v {
            Some(v) => v == st.view,
            None => !page::bottom(st).contains(&Some(st.view)),
        };
        let col = if on { t.acc } else { t.dim };
        let cx = (p.x + p.w / 2) as f32;
        let cy = (p.y + p.h * 34 / 100) as f32;
        let name = match v {
            Some(v) => {
                icon(c, v, cx, cy, 28.0, col);
                v.name()
            }
            None => {
                crate::page5::dots(c, cx as i32, cy as i32, col);
                crate::i18n::text("More")
            }
        };
        let weight = if on { Weight::Bold } else { Weight::SemiBold };
        let s = sty(Family::Sans, weight, 18.0, col, 0.0);
        let base = (p.y + p.h - 17) as f32;
        crate::widgets::center_in(c, f, (p.x + 2, p.w - 4), base, name, &s);
        if on {
            fill_rect(c, p.x, p.y, p.w, 3, t.acc);
        }
    }
}

/// What stands before the list's first row and scrolls with it.
pub(super) fn lead(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    src: &Src,
    size: Size,
    st: &State,
    n: usize,
    parts: &[Part],
) {
    let g = geo(size);
    let fr = page::frame(size, st);
    if fr.lead == 0 {
        return;
    }
    let clip = fr.head + fr.slide - st.up;
    let top = page::list_top(size, st) - st.scroll_px;
    if top + fr.lead <= clip {
        return;
    }
    if st.view == View::Books && st.book {
        book_card(c, t, f, src, size, top + fr.lead - page::book_card_h(g));
    }
    for p in parts.iter().filter(|p| p.clip == clip && p.y >= top - 1) {
        match p.what {
            // Tabs below: Shuffle is the first row.
            LibHit::Shuffle if p.w == W as i32 => {
                let side = p.h - 20;
                let y = p.y + 10;
                let ink = crate::parts5::shuffle(c, t, SIDE, y, side, side);
                let mid = p.y + p.h / 2;
                icons::shuffle(c, (SIDE + side / 2) as f32, mid as f32, 28.0, ink);
                let s = bold(g.title_px, t.ink);
                let base = mid as f32 + s.size * 0.35;
                let x = SIDE + side + 16;
                say(c, f, x, base, crate::i18n::text("Shuffle"), &s, 200);
                let small = sty(Family::Mono, Weight::Regular, g.sub_px - 4.0, t.dim, 0.0);
                if let Some(count) = super::shuffle_count(st.view, n) {
                    let right_edge = (W as i32 - SIDE) as f32;
                    right(c, f, right_edge, base.round(), &count, &small);
                }
                rule(c, 0, p.y + p.h - 1, W as i32, t.line);
            }
            LibHit::New => {
                let (x, y, w, h) = (p.x, p.y, W as i32 - 2 * SIDE, p.h);
                stroke_rect(c, x, y, w, h, t.acc, 1);
                fill_rect(c, x + p.w, y, 1, h, t.acc);
                let s = bold(g.chip_px + 1.0, t.acc);
                pair(c, f, p, icons::plus, crate::i18n::text("New playlist"), &s);
            }
            LibHit::Rules => {
                let s = bold(g.chip_px + 1.0, t.acc);
                pair(c, f, p, icons::filter, crate::i18n::text("By rules"), &s);
                rule(c, 0, p.y + p.h + 13, W as i32, t.line);
            }
            LibHit::Resume | LibHit::Chapters => {
                let (kind, word) = match p.what {
                    LibHit::Resume => (crate::parts5::Chip::On, "Resume"),
                    _ => (crate::parts5::Chip::Off, "Chapters"),
                };
                let ink = crate::parts5::chip(c, t, p.x, p.y, p.w, p.h, kind);
                let s = bold(g.chip_px + 1.0, ink);
                let (cx, cy) = mid(p);
                center(c, f, cx, cy + s.size * 0.35, crate::i18n::text(word), &s);
                if p.what == LibHit::Chapters {
                    rule(c, 0, p.y + p.h + 13, W as i32, t.line);
                }
            }
            _ => {}
        }
    }
}

/// An icon and a word, centred together in `p`.
fn pair(
    c: &mut Canvas,
    f: &FontSet,
    p: &Part,
    icon: fn(&mut Canvas, f32, f32, f32, Rgb888),
    words: &str,
    s: &text::TextStyle,
) {
    let s = crate::widgets::shrink(f, words, s, (p.w - 44) as f32);
    let words = fit(f, words, &s, (p.w - 44) as f32);
    let w = text::measure(f, &words, &s);
    let x = p.x as f32 + (p.w as f32 - w - 34.0) / 2.0;
    let cy = (p.y + p.h / 2) as f32;
    icon(c, x + 12.0, cy, 24.0, s.color);
    text::draw(c, f, x + 34.0, (cy + s.size * 0.35).round(), &words, &s);
}

/// The book being listened to: its cover, name, place and how far in.
fn book_card(c: &mut Canvas, t: &Theme, f: &FontSet, src: &Src, size: Size, y: i32) {
    let g = geo(size);
    let Some((i, b)) = src
        .books
        .current
        .and_then(|i| Some((i, src.lib.books.get(i)?)))
    else {
        return;
    };
    let edge = g.row_h + 24;
    let first = b.chapters.first();
    let (album, art) = first.map_or((0, ""), |s| (s.album_id, s.art.as_str()));
    cover(c, t, src.thumbs, album, art, SIDE, y + 16, edge);
    let x = SIDE + edge + 16;
    let w = W as i32 - SIDE - x;
    let cy = y + 16 + edge / 2;
    let s = bold(g.title_px, t.ink);
    say(c, f, x, (cy - 14) as f32, &b.title, &s, w);
    let small = plain(g.sub_px - 3.0, t.dim);
    let place = src.books.subs.get(i).map_or("", |s| s);
    say(c, f, x, (cy + 16) as f32, place, &small, w);
    fill_rect(c, x, cy + 30, w, 6, t.line);
    fill_rect(
        c,
        x,
        cy + 30,
        w * src.books.heard.min(100) as i32 / 100,
        6,
        t.acc,
    );
    rule(c, 0, y + edge + 31, W as i32, t.line);
}

/// The front page: search and Shuffle, a card a list, and what was added last.
pub(super) fn front(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    src: &Src,
    size: Size,
    st: &State,
    parts: &[Part],
) {
    let g = geo(size);
    let fr = page::frame(size, st);
    let shuffle = st.choice.now().shuffle_at(Arrange::Front);
    let mut recents = None;
    for p in parts.iter().filter(|p| p.y + p.h > fr.head) {
        match p.what {
            LibHit::Search => {
                crate::parts5::chip(c, t, p.x, p.y, p.w, p.h, crate::parts5::Chip::Off);
                let t = &crate::look::skin::words(t, Skinned::Chip);
                let cy = (p.y + p.h / 2) as f32;
                icons::search(c, (p.x + 30) as f32, cy, g.search, t.dim);
                let s = plain(g.sub_px - 1.0, t.dim);
                let words = crate::i18n::text("Search");
                say(c, f, p.x + 56, cy + s.size * 0.35, words, &s, p.w - 68);
            }
            LibHit::Shuffle if shuffle == ShuffleAt::Bar => {
                shuffle_bar(c, t, f, size, p, View::Songs, src.lib.songs.len())
            }
            LibHit::Shuffle => {
                let ink = crate::parts5::shuffle(c, t, p.x, p.y, p.w, p.h);
                let (cx, cy) = mid(p);
                icons::shuffle(c, cx, cy, g.search, ink);
            }
            LibHit::Card(v) => {
                let card = (p.x, p.y, p.w, p.h);
                let t = &match crate::parts5::dressed_button(c, t, card, false) {
                    Some(words) => words,
                    None => {
                        fill_rect(c, p.x, p.y, p.w, p.h, t.panel);
                        stroke_rect(c, p.x, p.y, p.w, p.h, t.line, 1);
                        *t
                    }
                };
                let cy = p.y + p.h / 2;
                icon(c, v, (p.x + 32) as f32, cy as f32, 32.0, t.acc);
                let (x, w) = (p.x + 62, p.w - 68);
                let s = bold(g.title_px - 3.0, t.ink);
                let mut name = v.name();
                let mut s = crate::widgets::shrink(f, name, &s, w as f32);
                // "Recentl…" at Huge says less than the one word.
                if v == View::Recent && text::measure(f, name, &s) > w as f32 {
                    name = crate::i18n::text("Recent");
                    s = crate::widgets::shrink(f, name, &bold(g.title_px - 3.0, t.ink), w as f32);
                }
                say(c, f, x, (cy - 3) as f32, name, &s, w);
                let small = plain(g.sub_px - 4.0, t.dim);
                say(c, f, x, (cy + 26) as f32, &count(src, v), &small, w);
            }
            LibHit::Recent(k) => {
                if k == 0 {
                    recents = Some(p.y);
                }
                let Some(a) = src
                    .recent
                    .get(k as usize)
                    .and_then(|&i| src.lib.albums_flat().get(i).copied())
                else {
                    continue;
                };
                match src.grid.get(&a.album_id) {
                    Some(img) if img.w == img.h && img.w == page::RECENT_EDGE as usize => {
                        crate::art::draw_image(c, t, p.x, p.y, img, t.art_op())
                    }
                    _ => cover(c, t, src.thumbs, a.album_id, &a.art, p.x, p.y, p.w),
                }
                let s = sty(Family::Sans, Weight::SemiBold, g.sub_px - 4.0, t.ink, 0.0);
                let name = crate::song_lists::album_shown(&a.name);
                say(c, f, p.x, (p.y + p.w + 24) as f32, name, &s, p.w);
            }
            _ => {}
        }
    }
    if let Some(y) = recents.filter(|_| !src.recent.is_empty()) {
        let s = bold(g.sub_px, t.ink);
        let words = crate::i18n::text("Recently added");
        say(c, f, SIDE, (y - 14) as f32, words, &s, W as i32 - 2 * SIDE);
    }
    // The header over what scrolls under it.
    let t = &header::band(c, t, g.top, fr.head - g.top);
    let name = crate::i18n::text("Library");
    header::title(c, t, f, size, name, SIDE, 0);
}

/// A card's second line: how many it holds.
fn count(src: &Src, v: View) -> String {
    let lib = src.lib;
    let n = match v {
        View::Songs | View::Recent => lib.songs.len(),
        View::Albums => lib.album_count(),
        View::Artists => lib.artists.len(),
        View::Playlists => src.playlists.iter().filter(|p| p.id != NEW_LIST).count(),
        View::Books => lib.books.len(),
        View::Genres => lib.genres.len(),
        View::Folders => return crate::i18n::text("By drive").into(),
    };
    crate::song_lists::group_thousands(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bar counts what the list holds in its own word; a row a genre is not a song.
    #[test]
    fn the_bar_counts_no_genres_as_songs() {
        assert_eq!(shuffle_words(View::Genres, 3).1, "");
        assert_eq!(shuffle_words(View::Recent, 3).1, "3 songs");
        assert_eq!(shuffle_words(View::Songs, 1).1, "1 song");
    }
}
