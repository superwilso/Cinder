//! The arranged Library's previews: each layout's lists, in Cinder's own theme (and with the top
//! bar), its words set as a theme would set them.

use super::*;
use cinder_ui::lib5::arrange::{Arrange, Headings, Lists};
use cinder_ui::lib5::{self, Books, Order, State, View};

pub(super) fn arranged(
    id: &str,
    t: &Theme,
    f: &FontSet,
    np: &NowPlaying,
    size: np5::Size,
    bar: bool,
) {
    // The app pictures drawn before this leave the top bar as the player's setting has it.
    // Put back after, so the previews that follow are as they were.
    let was = lib5::top_bar();
    lib5::set_top_bar(id == "zz-topbar");
    let mut lib = cinder_ui::model::Library::sample();
    lib.genres = ["Ambient", "Folk", "Jazz"]
        .into_iter()
        .zip(1..)
        .map(|(name, id)| cinder_ui::model::GenreRow {
            id,
            name: name.into(),
            tracks: 4,
        })
        .collect();
    // Ids for the sample's artists, so the second cover behind one shows.
    for a in &mut lib.artists {
        a.album_ids = (1..=a.arts.len() as i64).map(|k| -k).collect();
    }
    lib.prepare_order();
    let books = Books {
        current: (!lib.books.is_empty()).then_some(0),
        heard: 40,
        subs: lib
            .books
            .iter()
            .map(|_| "Chapter 3 of 12, 1:20 in".into())
            .collect(),
    };
    let mut recent = cinder_ui::song_lists::album_display_order(&lib, 2);
    recent.truncate(3);
    let shots = [
        (Arrange::Tabs, View::Songs, "songs"),
        (Arrange::Tabs, View::Albums, "albums"),
        (Arrange::Tabs, View::Artists, "artists"),
        (Arrange::Tabs, View::Playlists, "playlists"),
        (Arrange::Tabs, View::Books, "books"),
        (Arrange::Tabs, View::Genres, "genres"),
        (Arrange::TabsBelow, View::Songs, "songs"),
        (Arrange::TabsBelow, View::Albums, "albums"),
        (Arrange::Front, View::Songs, "page"),
        (Arrange::Front, View::Artists, "opened"),
        (Arrange::Slim, View::Songs, "songs"),
    ];
    for (layout, view, word) in shots {
        let mut st = State::default();
        st.set_view(view);
        (st.search, st.folders_on, st.books_on) = (true, true, true);
        st.choice.layout = Some(layout);
        st.choice.lists = Lists::parse("songs albums artists playlists audiobooks folders genres");
        if view == View::Albums {
            st.choice.headings = Some(Headings::On);
            let by = view.sorts().iter().position(|s| s.0 == "Artist");
            st.set_sort(by.unwrap_or(0));
        }
        st.book = view == View::Books && books.current.is_some();
        st.opened = word == "opened";
        let mut src = lib5::Src {
            lib: &lib,
            thumbs: &Default::default(),
            liked: &Default::default(),
            playlists: &lib.playlists,
            grid: &Default::default(),
            joined: &[],
            picked: &[],
            heads: &[],
            books: &books,
            recent: &recent,
        };
        let mut order = Order::default();
        order.update(&src, &st);
        src.heads = &order.heads;
        let rows = &order.rows;
        let first = &lib.songs[0];
        let now = lib5::Playing {
            id: Some(first.object_id),
            title: &first.title,
            artist: np.artist,
            art: "kind",
            album: 0,
            cover: None,
            playing: true,
            ends: false,
            elapsed: "1:47",
            progress: 0.4,
            up_new: 0,
        };
        let mut c = Canvas::new();
        c.fill(t.bg);
        lib5::render(&mut c, t, f, &src, rows, &st, size, &now);
        if lib5::top_bar() || lib5::has_clock(&st) {
            stat(&mut c, t, f, np, size);
        }
        let tag = if bar { "huge" } else { "big" };
        let how = layout.token();
        save_png(&c, &format!("v5/{id}-arr-{how}-{word}-{tag}"));
    }
    lib5::set_top_bar(was);
}
