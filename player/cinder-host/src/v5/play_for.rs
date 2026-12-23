//! Play for…: the choices over a few songs, in its three states and with no list (`playfor-*`).

use super::*;
use cinder_ui::page5::{Item, Page};
use cinder_ui::set5::{Kind, Row};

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
    let a = lib.albums_flat()[0];
    let data = preview::AlbumData::new(a);

    let row = |label: &str, sub: &str, kind| Row {
        label: label.into(),
        sub: sub.into(),
        kind,
    };
    let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let long = |sel| {
        row(
            "How long",
            "",
            Kind::Pick(words(&["15 min", "30 min", "60 min", "Other"]), sel),
        )
    };
    let from = |sel| Kind::Pick(words(&["Library", "Forgotten", "Unplayed"]), sel);
    let mood = |w: &str, sel| row("", "", Kind::Pick(words(&[w]), sel));
    let acts = || row("", "", Kind::Actions(words(&["Play", "Mix again", "Save"])));
    let step = |v: &str| row("", "", Kind::Stepper(v.into()));
    let total = |l: &str, s: &str| row(l, s, Kind::Total);

    let songs: Vec<Item> = lib
        .songs
        .iter()
        .take(8)
        .map(|s| Item::Song(s.object_id, None))
        .collect();
    let mut joined = vec![false; songs.len()];
    joined[1] = true;
    let save = |name: &str, above: &[Row], items: &[Item], joined: &[bool]| {
        let p = Page {
            head: "Play for…",
            title: "",
            sub: "",
            facts: &[],
            stars: None,
            above,
            items,
            joined,
            chips: &[],
            ..data.page(size, np.album, &a.artist, &a.art)
        };
        let c = preview::page_canvas(f, t, np, &lib, &p, &now);
        save_png(&c, &format!("v5/{id}-playfor-{name}-{tag}"));
    };

    let r30 = [
        long(1),
        row("From", "", from(0)),
        mood("Mood", usize::MAX),
        total("29:55", "8 songs from Library"),
        acts(),
    ];
    save("30", &r30, &songs, &joined);
    let calm = [
        long(1),
        row("From", "", from(usize::MAX)),
        mood("Mood: Calm", 0),
        total("30:00", "6 songs from Calm"),
        acts(),
    ];
    save("mood", &calm, &songs, &joined);
    let other = [
        long(3),
        step("45 min"),
        row("From", "", from(0)),
        total("44:38", "12 songs from Library"),
        acts(),
    ];
    save("other", &other, &songs, &[]);
    let over = [
        long(3),
        step("10 min"),
        row("From", "", Kind::Pick(words(&["Long Pieces"]), 0)),
        row("", "", from(usize::MAX)),
        total("17:20", "1 song from Long Pieces"),
        row(
            "Nothing here is as short as 10 minutes. This is the closest.",
            "",
            Kind::Note,
        ),
        acts(),
    ];
    save("over", &over, &songs[..1], &[]);
    let none = [
        long(1),
        row("From", "", from(0)),
        row("No songs to pick from.", "", Kind::Note),
    ];
    save("none", &none, &[], &[]);
}
