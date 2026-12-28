//! The arranged Library's pages: what is drawn answers where it stands.

use super::arrange::{Arrange, Headings};
use super::*;
use crate::model::GenreRow;

const LAYOUTS: [Arrange; 4] = [
    Arrange::Tabs,
    Arrange::TabsBelow,
    Arrange::Front,
    Arrange::Slim,
];

fn sample() -> Library {
    let mut l = Library::sample();
    l.genres = (1..4)
        .map(|id| GenreRow {
            id,
            name: format!("Genre {id}"),
            tracks: 3,
        })
        .collect();
    l.prepare_order();
    l
}

fn at(layout: Arrange, view: View) -> State {
    let mut st = State::default();
    st.set_view(view);
    st.layout = Layout::List;
    st.choice.layout = Some(layout);
    (st.folders_on, st.books_on, st.search) = (true, true, true);
    st
}

fn src<'a>(lib: &'a Library, thumbs: &'a Thumbs, books: &'a Books) -> Src<'a> {
    static NONE: std::sync::OnceLock<std::collections::BTreeSet<i64>> = std::sync::OnceLock::new();
    Src {
        lib,
        thumbs,
        liked: NONE.get_or_init(Default::default),
        playlists: &lib.playlists,
        grid: thumbs,
        joined: &[],
        picked: &[],
        heads: &[],
        books,
        recent: &[0, 1, 2],
    }
}

/// Every layout and list, at Big and Huge, with and without a library: it draws, each part is
/// big enough for a finger and a tap on its middle is that part, and the first row is row 0.
#[test]
fn every_part_of_every_layout_answers_where_it_stands() {
    let _scale = crate::text::scale_guard();
    // At a theme's smallest letters (`size.text`) too: its rows and bands come down with them.
    for pct in [100, 70] {
        let body = format!("name = S\nformat = 2\nsize.text = {pct}\n");
        let (look, errs) = crate::look::DataLook::parse_lenient("s", &body);
        assert!(errs.is_empty(), "{errs:?}");
        crate::look::with_active(&look, || {
            for bar in [true, false] {
                set_top_bar(bar);
                every_part();
            }
        });
    }
    // The bar is every test's: back as it starts.
    crate::chrome::set_bare_bar(false);
}

fn every_part() {
    let (f, t, thumbs, books) = (
        FontSet::load(),
        Theme::day(),
        Thumbs::default(),
        Books::default(),
    );
    let full = sample();
    let now = Playing {
        id: None,
        art: "",
        title: "Song",
        artist: "Artist",
        album: 0,
        cover: None,
        playing: false,
        ends: false,
        elapsed: "",
        progress: 0.0,
        up_new: 0,
    };
    for (lib, size) in [&full, &Library::default()]
        .into_iter()
        .flat_map(|l| [(l, Size::Big), (l, Size::Huge)])
    {
        for layout in LAYOUTS {
            for view in View::ALL {
                let st = at(layout, view);
                let src = src(lib, &thumbs, &books);
                let mut o = Order::default();
                let rows = o.update(&src, &st).to_vec();
                let mut c = Canvas::new();
                render(&mut c, &t, &f, &src, &rows, &st, size, &now);
                let what = |x, y| hit(&f, &t, size, &st, &o, x, y);
                let under = page::foot(size, &st);
                for p in page::parts(&f, size, &st) {
                    let top = p.y.max(p.clip);
                    let (x, y) = (p.x + p.w / 2, (top + p.y + p.h) / 2);
                    // The front page scrolls: what is below the list's room is not on screen.
                    if layout == Arrange::Front && y >= under {
                        continue;
                    }
                    assert_eq!(what(x, y), Some(p.what), "{layout:?} {view:?} {size:?}");
                    let big = p.w >= 44 && p.h >= 44;
                    assert!(
                        big,
                        "{layout:?} {view:?} {size:?}: {:?} {}x{}",
                        p.what, p.w, p.h
                    );
                }
                let front = page::front_page(&st);
                if !front && !rows.is_empty() {
                    let y = page::list_top(size, &st) + page::frame(size, &st).lead + 1;
                    assert_eq!(what(150, y), Some(LibHit::Row(0)), "{layout:?} {view:?}");
                }
            }
        }
    }
}

/// Headings are nothing's to tap, the rows under them answer, and the list scrolls past them all.
#[test]
fn artist_headings_move_the_rows_down_and_take_no_tap() {
    let _scale = crate::text::scale_guard();
    let (f, t, thumbs, books) = (
        FontSet::load(),
        Theme::day(),
        Thumbs::default(),
        Books::default(),
    );
    // Long enough to scroll without the headings, too.
    let mut lib = sample();
    let more = lib.album_groups.clone();
    lib.album_groups.extend(more.clone());
    lib.album_groups.extend(more);
    let mut st = at(Arrange::Tabs, View::Albums);
    let src = src(&lib, &thumbs, &books);
    let mut plain = Order::default();
    plain.update(&src, &st);
    let without = max_scroll(Size::Big, &st, &plain);
    assert!(without > 0);
    st.choice.headings = Some(Headings::On);
    st.set_sort(
        View::Albums
            .sorts()
            .iter()
            .position(|s| s.0 == "Artist")
            .unwrap(),
    );
    let mut o = Order::default();
    o.update(&src, &st);
    assert_eq!(o.heads.first(), Some(&0));
    let top = page::list_top(Size::Big, &st);
    let head = page::head_line(Size::Big);
    let what = |y| hit(&f, &t, Size::Big, &st, &o, 150, y);
    assert_eq!(what(top + head / 2), None);
    assert_eq!(what(top + head + 1), Some(LibHit::Row(0)));
    // The heading between the first artist and the next.
    let next = o.heads[1] as usize;
    let under = top + page::row_top(&o.heads, line(Size::Big, &st).h, head, next - 1);
    assert_eq!(what(under + line(Size::Big, &st).h + head / 2), None);
    let grown = head * o.heads.len() as i32;
    assert_eq!(max_scroll(Size::Big, &st, &o), without + grown);
}

/// An artist's row has a button that shuffles them, except under `name`.
#[test]
fn arranged_artists_have_a_shuffle_button() {
    let _scale = crate::text::scale_guard();
    let (f, t) = (FontSet::load(), Theme::day());
    for (layout, want) in [
        (Arrange::Tabs, LibHit::Artist(0)),
        (Arrange::Name, LibHit::Row(0)),
    ] {
        let st = at(layout, View::Artists);
        let y = page::list_top(Size::Big, &st) + 1;
        let got = hit(&f, &t, Size::Big, &st, 4, W as i32 - SIDE - 10, y);
        assert_eq!(got, Some(want), "{layout:?}");
    }
}

/// Playlists has its two buttons, and the book on the card its two.
#[test]
fn playlists_and_books_have_their_buttons() {
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    let has = |st: &State, what| {
        let parts = page::parts(&f, Size::Big, st);
        parts.iter().any(|p| p.what == what)
    };
    let st = at(Arrange::Tabs, View::Playlists);
    assert!(has(&st, LibHit::New) && has(&st, LibHit::Rules));
    let mut st = at(Arrange::Tabs, View::Books);
    assert!(!has(&st, LibHit::Resume));
    st.book = true;
    assert!(has(&st, LibHit::Resume) && has(&st, LibHit::Chapters));
}

/// Tabs below's Shuffle is a row like the others, not the bar the other layouts have.
#[test]
fn tabs_below_draws_shuffle_as_a_row() {
    let _scale = crate::text::scale_guard();
    let (f, t, thumbs, books) = (
        FontSet::load(),
        Theme::day(),
        Thumbs::default(),
        Books::default(),
    );
    let lib = sample();
    let st = at(Arrange::TabsBelow, View::Songs);
    let src = src(&lib, &thumbs, &books);
    let mut o = Order::default();
    o.update(&src, &st);
    let mut c = Canvas::new();
    let now = crate::preview::playing(None, "Song", "Artist");
    render(&mut c, &t, &f, &src, &o.rows, &st, Size::Big, &now);
    let y = page::list_top(Size::Big, &st) + 6;
    let px = c.buf[(y * W as i32 + 300) as usize];
    let row = c.buf[((y + geo(Size::Big).shuffle_h) * W as i32 + 300) as usize];
    assert_eq!(px, row, "no bar across the row");
}

#[test]
fn the_words_stop_before_the_clock() {
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    for size in [Size::Big, Size::Huge] {
        let st = at(Arrange::Tabs, View::Songs);
        let (_, x, w) = *page::words(&f, size, &st).last().unwrap();
        assert!(
            x + w <= W as i32 - crate::lib5::header::clock_w(size),
            "{size:?}"
        );
    }
}

/// `size.text` brings the arranged bands down with the rows, and every part still answers.
#[test]
fn a_themes_text_size_shrinks_the_bands() {
    let _scale = crate::text::scale_guard();
    let full = geo(Size::Huge);
    for pct in [70, 100] {
        let (look, errs) = crate::look::DataLook::parse_lenient(
            "s",
            &format!("name = S\nformat = 2\nsize.text = {pct}\n"),
        );
        assert!(errs.is_empty(), "{errs:?}");
        let g = look.sizes.library[1];
        let bands = [g.switch_h, g.tabs_h, g.shuffle_h, g.tools_h];
        let was = [full.switch_h, full.tabs_h, full.shuffle_h, full.tools_h];
        match pct {
            100 => assert_eq!(bands, was),
            _ => assert!(
                bands.iter().zip(was).all(|(a, b)| *a < b && *a >= 44),
                "{bands:?}"
            ),
        }
    }
}

/// The Shuffle bar keeps its fill when a theme's sizes make it lower than the tools line.
#[test]
fn a_low_shuffle_bar_is_still_a_bar() {
    let _scale = crate::text::scale_guard();
    let body = "name = S\nformat = 2\nsize.text = 70\n";
    let (look, _) = crate::look::DataLook::parse_lenient("s", body);
    crate::look::with_active(&look, || {
        let (lib, thumbs, books) = (sample(), Thumbs::default(), Books::default());
        let (f, t) = (FontSet::load(), Theme::day());
        let st = at(Arrange::Tabs, View::Songs);
        let src = src(&lib, &thumbs, &books);
        let mut o = Order::default();
        let rows = o.update(&src, &st).to_vec();
        let mut c = Canvas::new();
        let now = crate::preview::playing(None, "Song", "Artist");
        render(&mut c, &t, &f, &src, &rows, &st, Size::Big, &now);
        let parts = page::parts(&f, Size::Big, &st);
        let bar = parts.iter().find(|p| p.what == LibHit::Shuffle).unwrap();
        assert!(bar.h < geo(Size::Big).tools_h, "lower than the tools line");
        // Its far end is filled, not the page.
        let at = |x: i32, y: i32| c.buf[(y * W as i32 + x) as usize];
        assert_ne!(at(bar.x + bar.w - 4, bar.y + 4), at(4, bar.y + 4));
    });
}

/// A swipe lifts the row under the finger, wherever a layout and its headings put it.
#[test]
fn a_swiped_band_is_the_row_under_the_finger() {
    let _scale = crate::text::scale_guard();
    let (lib, thumbs, books) = (sample(), Thumbs::default(), Books::default());
    let (f, t) = (FontSet::load(), Theme::day());
    for layout in [
        Arrange::Name,
        Arrange::Tabs,
        Arrange::TabsBelow,
        Arrange::Slim,
    ] {
        for view in [View::Songs, View::Albums, View::Playlists] {
            let mut st = at(layout, view);
            st.choice.headings = Some(Headings::On);
            if view == View::Albums {
                let by = view.sorts().iter().position(|s| s.0 == "Artist");
                st.set_sort(by.unwrap());
            }
            let src = src(&lib, &thumbs, &books);
            let mut o = Order::default();
            o.update(&src, &st);
            let (top, foot) = crate::swipe5::lib_clip(Size::Big, &st);
            for y in (top..foot).step_by(7) {
                let row = |y| match hit(&f, &t, Size::Big, &st, &o, 150, y) {
                    Some(LibHit::Row(k)) => Some(k),
                    _ => None,
                };
                let Some(k) = row(y) else { continue };
                let band = crate::swipe5::lib_band(Size::Big, &st, &o, y);
                let (by, h) = band.unwrap_or_else(|| panic!("{layout:?} {view:?} {y}"));
                assert!(by <= y && y < by + h, "{layout:?} {view:?} {y}: {by}+{h}");
                assert_eq!(row(by + 1).unwrap_or(k), k, "{layout:?} {view:?} {y}");
            }
        }
    }
}

/// "New smart playlist" is a row under `name` and a button elsewhere, never both.
#[test]
fn arranged_playlists_have_no_new_row() {
    let _scale = crate::text::scale_guard();
    let (thumbs, books, mut lib) = (Thumbs::default(), Books::default(), sample());
    let list = |id| crate::model::PlaylistRow {
        id,
        ..Default::default()
    };
    lib.playlists = vec![list(NEW_LIST), list(1), list(2)];
    for (layout, want) in [(Arrange::Name, 3), (Arrange::Tabs, 2)] {
        let st = at(layout, View::Playlists);
        assert_eq!(build(&src(&lib, &thumbs, &books), &st).len(), want);
    }
}

/// Genres go by name, as the Sort chip says; the library keeps them by how many songs.
#[test]
fn genres_are_in_the_order_the_chip_says() {
    let _scale = crate::text::scale_guard();
    let (thumbs, books, mut lib) = (Thumbs::default(), Books::default(), sample());
    let genre = |id, name: &str| crate::model::GenreRow {
        id,
        name: name.into(),
        tracks: 1,
    };
    lib.genres = vec![genre(1, "Rock"), genre(2, "ambient"), genre(3, "Jazz")];
    let rows = build(
        &src(&lib, &thumbs, &books),
        &at(Arrange::Tabs, View::Genres),
    );
    assert_eq!(rows, [1, 2, 0]);
}

/// Chosen in the middle of a strip that does not fit, a tab leaves the start of the next in sight.
#[test]
fn the_tab_strip_shows_there_is_more() {
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    let mut st = at(Arrange::Tabs, View::Playlists);
    let all = "songs,albums,artists,playlists,genres,recent";
    st.choice.set("lists", all).unwrap();
    for size in [Size::Big, Size::Huge] {
        let t = page::tabs(&f, size, &st, W as i32);
        let i = t.iter().position(|t| t.0 == View::Playlists).unwrap();
        assert!(t[i].1 >= 0 && t[i + 1].1 + 40 <= W as i32, "{t:?}");
    }
}
