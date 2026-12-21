//! Places ▸ Moods, a mood's songs, and Similar songs (`moods-*`, the board `PlayIt-Moods` 4).

use super::*;
use cinder_ui::page5::{Item, Page};
use cinder_ui::set5::Glyph;

pub(super) fn previews(
    id: &str,
    t: &Theme,
    f: &FontSet,
    np: &NowPlaying,
    size: np5::Size,
    bar: bool,
) {
    let mut lib = cinder_ui::model::Library::sample();
    lib.prepare_order();
    let s = &lib.songs[0];
    let now = preview::playing(Some(s.object_id), &s.title, np.artist);
    let tag = if bar { "huge" } else { "big" };
    let data = preview::AlbumData::new(lib.albums_flat()[0]);
    let save = |name: &str, p: &Page| {
        let c = preview::page_canvas(f, t, np, &lib, p, &now);
        save_png(&c, &format!("v5/{id}-moods-{name}-{tag}"));
    };
    let tile = |(g, name)| Item::Tile(g, name, "511 songs".into());
    let mut items: Vec<Item> = [
        (Glyph::Calm, "Calm"),
        (Glyph::Focus, "Focus"),
        (Glyph::Sun, "Uplifting"),
        (Glyph::Fire, "Energetic"),
        (Glyph::Rain, "Melancholy"),
        (Glyph::Noise, "Dance"),
    ]
    .map(tile)
    .into();
    items.push(Item::Link(Glyph::Gear, "Mood settings"));
    let mut p = Page {
        head: "Moods",
        title: "",
        sub: "",
        facts: &[],
        bare: true,
        links: false,
        chips: &[],
        items: &items,
        ..data.page(size, "", "", "")
    };
    save("tiles", &p);
    let chips = preview::chips(&["Play", "Shuffle", "Play next", "Play later", "Save"]);
    let songs: Vec<Item> = lib
        .songs
        .iter()
        .map(|s| Item::Song(s.object_id, None))
        .collect();
    (p.head, p.sub) = ("Calm", "511 songs · 34 h 12 min");
    (p.chips, p.items) = (&chips, &songs);
    save("songs", &p);
    p.scroll = 60;
    save("songs-scrolled", &p);
    (p.head, p.sub, p.scroll) = ("Similar songs", "Like Atlas Hands", 0);
    save("similar", &p);
}
