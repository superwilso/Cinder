//! Keep with next: the brackets in Up Next and on an album page, and the song sheet's row with the
//! scope choice behind it.

use super::*;
use cinder_ui::kit::Row;
use cinder_ui::{icons, lib5, page5, sheet5, up5};

pub(super) fn previews(
    id: &str,
    t: &Theme,
    f: &FontSet,
    np: &NowPlaying,
    size: np5::Size,
    bar: bool,
    base: &dyn Fn() -> Canvas,
) {
    let tag = if bar { "huge" } else { "big" };
    let mut lib = cinder_ui::model::Library::sample();
    lib.prepare_order();
    let ids: Vec<i64> = lib.songs.iter().map(|r| r.object_id).collect();
    let first = &lib.songs[0];

    // Up Next: the playing song kept with the two after it, and a later pair.
    let row = |id: i64| lib.songs.iter().find(|r| r.object_id == id);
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
    cinder_ui::scale::set_big_bar(bar);
    cinder_ui::chrome::status_bar5(&mut c, t, f, np.clock, np.badge, np.battery, None, Some(""));
    cinder_ui::scale::set_big_bar(false);
    let mut u = up5::Up {
        size,
        now: Some(ids[0]),
        next: &ids[1..6],
        hist: &[],
        left: "5 songs  21:04",
        scroll: 0,
        drag: None,
        sure: false,
        list: None,
        joined: &[true, false, false, true, false],
        now_joined: true,
        again: false,
        swipe: true,
        undo: true,
    };
    u.scroll = u.home();
    up5::render(&mut c, t, f, &Default::default(), &row, &u, &now);
    stat(&mut c, t, f, np, size);
    save_png(&c, &format!("v5/{id}-up-linked-{tag}"));

    // An album page, with a run of three and the song sheet's new row.
    let a = lib.albums_flat()[0];
    let data = preview::AlbumData::new(a);
    let mut joined = vec![false; data.items.len()];
    for (i, it) in data.items.iter().enumerate() {
        if matches!(it, page5::Item::Song(..)) && i < 3 {
            joined[i] = true;
        }
    }
    let mut p = data.page(size, np.album, &a.artist, &a.art);
    p.joined = &joined;
    let pnow = preview::playing(Some(first.object_id), &first.title, np.artist);
    let c = preview::page_canvas(f, t, np, &lib, &p, &pnow);
    save_png(&c, &format!("v5/{id}-page-linked-{tag}"));

    // The Library's song list: an Everywhere join drawn in the same margin.
    let mut st = lib5::State::default();
    st.set_view(lib5::View::Songs);
    let mut src = lib5::Src {
        lib: &lib,
        thumbs: &Default::default(),
        liked: &Default::default(),
        playlists: &lib.playlists,
        grid: &Default::default(),
        joined: &[],
        picked: &[],
        heads: &[],
        books: &cinder_ui::lib5::NO_BOOKS,
        recent: &[],
    };
    let rows = lib5::Order::default().update(&src, &st).to_vec();
    src.joined = &[false, true, true, false];
    let mut c = base();
    lib5::render(&mut c, t, f, &src, &rows, &st, size, &now);
    save_png(&c, &format!("v5/{id}-songs-linked-{tag}"));

    let mut a = base();
    let row = |w, icon: cinder_ui::kit::Icon| Row::new(w).icon(Some(icon));
    let rows = [
        row("Play next", icons::queue_next),
        row("Add to Up Next", icons::queue),
        row("Like", icons::heart),
        row("Add to playlist", icons::queue),
        row("Keep with next", icons::chain).sub("Wild Heart of Young"),
        row("Song info and rating", icons::note),
        row("Go to album", icons::folder).sub("Last Smoke Before the Snowstorm"),
        row("Go to artist", icons::person).sub("Benjamin Francis Leftwich"),
    ];
    sheet5::song_actions(&mut a, t, f, size, "SONG", np.title, &rows);
    save_png(&a, &format!("v5/{id}-song-glue-{tag}"));

    // Where the join holds: this album, or everywhere. A linked song shows Unlink and its scope.
    let mut a = base();
    // As cinder-app5's `draw_glue`: where each join holds, under its row.
    let scopes = [
        row("This album", icons::chain).sub("Last Smoke Before the Snowstorm"),
        row("Everywhere", icons::chain).sub("In every list and every shuffle"),
    ];
    sheet5::song_actions(&mut a, t, f, size, "KEEP WITH NEXT", np.title, &scopes);
    save_png(&a, &format!("v5/{id}-song-glue-scope-{tag}"));
    let mut a = base();
    let rows = [
        row("Add to playlist", icons::queue),
        row("Unlink", icons::chain).sub("This album"),
        row("Song info and rating", icons::note),
    ];
    sheet5::song_actions(&mut a, t, f, size, "SONG", np.title, &rows);
    save_png(&a, &format!("v5/{id}-song-glue-unlink-{tag}"));
}
