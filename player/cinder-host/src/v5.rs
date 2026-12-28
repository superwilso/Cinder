//! `--v5`: v0.5's previews, one PNG a screen, per theme folder.

use super::*;

mod glue;
mod library;
mod moods;
mod play_for;
use cinder_ui::now_playing::NowPlaying;
use cinder_ui::np5;
use cinder_ui::parts5::Chip;
use cinder_ui::preview::{self, stat, stat_busy};
use cinder_ui::theme::Theme;

/// `--v5`: each theme folder in `cinder-ui/themes`, refused with its reasons or drawn as the kit
/// sheet, day and night. `--v5 cinder` draws that one alone.
pub fn previews(only: Option<&str>) {
    draw(|id| only.is_none_or(|o| o == id));
}

/// The name and pixel hash of each of Cinder's own previews: what a change to the theme code must
/// not move. The other themes are examples and change on purpose.
pub fn hashes() -> Vec<(String, u64)> {
    // As `super::hashes`: the bundled fonts only.
    std::env::remove_var("CINDER_FONT_DIR");
    cinder_ui::text::set_scale_pct(100);
    *HASHES.lock().unwrap() = Some(Vec::new());
    draw(|id| id == "cinder" || PREVIEW.iter().any(|(p, _)| *p == id));
    HASHES.lock().unwrap().take().unwrap_or_default()
}

/// Preview-only themes, drawn after the folders: every v0.5 part variant the owner picked on the
/// parts board (12-02), so the goldens hold them too; Picks Pill also sets two size keys (T3).
/// Not shipped.
const PREVIEW: [(&str, &str); 6] = [
    // The look-wide keys (T5): mono, capitals, dashed rules, round sheets, cells and bracket words.
    (
        "zz-look-term",
        "name = Look term\nformat = 2\ntype.font = mono\ntype.title.case = upper\n\
         shape.line = 1 dashed\nshape.sheet = 16\nheader = caps\nrail = cells\n\
         toolbar = text\nplay = text\n",
    ),
    (
        "zz-look-wide",
        "name = Look wide\nformat = 2\nshape.line = 2 dashed\nshape.sheet = 24\n\
         header = center\nrail = edge\ntoolbar = caps\n",
    ),
    (
        "zz-picks",
        "name = Picks\nformat = 2\nrow = plain\nchip = fill\nswitch = pill\nrail = thin\n\
         toolbar = icons\nreturn = slim\n",
    ),
    (
        "zz-picks-pill",
        "name = Picks Pill\nformat = 2\nrow = plain\nchip = fill\nswitch = pill\n\
         rail = thin\ntoolbar = pill\nreturn = slim\n\
         size.now_playing.big.title_px = 36\nsize.library.big.row_h = 104\n",
    ),
    // Cinder's own look with Look ▸ Top bar on (12-02 night).
    ("zz-topbar", "name = Top bar\nformat = 2\n"),
    // Now Playing's slots (T4, 12-06): the LayoutSlots board's lines at Big; at Huge the title
    // beside a small cover, the transport above the seek bar and no times.
    (
        "zz-slots",
        "name = Slots\nformat = 2\n\
         layout.big.page = cover 432 @ 24,52 lyrics top-right\n\
         layout.big.title = 24,494 w368 align center size 34\n\
         layout.big.like = 400,498\n\
         layout.big.rail = 24,590 w432\n\
         layout.big.times = remaining\n\
         layout.big.transport = 624 pitch 104 ends repeat,shuffle\n\
         layout.huge.page = cover 240 @ 24,60\n\
         layout.huge.title = 280,100 w176\n\
         layout.huge.like = 396,240\n\
         layout.huge.transport = 330\n\
         layout.huge.rail = 24,500 w432\n\
         layout.huge.times = none\n\
         layout.big.lock.date = 240,180 size 22 align center\n\
         layout.big.lock.time = 240,330 size 140 align center\n\
         layout.big.lock.cover = 160 @ 24,560\n\
         layout.big.lock.title = 204,590 w252 size 26\n\
         layout.big.lock.artist = 204,630 w252\n\
         layout.big.lock.hint = 240,770\n\
         layout.huge.lock.cover = 480x300 @ 0,172\n\
         layout.huge.lock.time = none\n\
         layout.huge.lock.title = 24,540 w432\n\
         layout.huge.lock.artist = 24,580 w432\n\
         layout.big.return = h64 at top\n\
         layout.big.return.up = none\n\
         layout.huge.return = h72 at bottom\n\
         layout.huge.return.cover = none\n\
         layout.huge.return.play = left\n\
         layout.huge.return.up = none\n\
         layout.huge.return.lines = title, time\n\
         layout.huge.return.progress = top\n\
         layout.big.row.cover = none\n\
         layout.big.row.second = artist · album\n\
         layout.big.row.playing = bar\n\
         layout.huge.row.more = none\n\
         layout.huge.row.cover = right 56\n\
         layout.big.places.tiles = 9 cols 3 h104 icon top sub none\n\
         layout.big.places.list = cols 1 h64\n\
         layout.huge.places.tiles = 4 cols 1 h72 icon left\n",
    ),
];

/// The hashes being taken; None: the previews are written as PNGs.
static HASHES: std::sync::Mutex<Option<Vec<(String, u64)>>> = std::sync::Mutex::new(None);

/// `--audit5`: what is wrong with the text of each preview so far. None: not auditing.
static FAULTS: std::sync::Mutex<Option<Vec<(String, String)>>> = std::sync::Mutex::new(None);

/// Every preview of Cinder's own theme with text past the panel's side or over other text, as
/// (preview, problem). Words cut short start with "cut": a long name is meant to be, ours are not.
pub fn audit() -> Vec<(String, String)> {
    std::env::remove_var("CINDER_FONT_DIR");
    cinder_ui::text::set_scale_pct(100);
    *FAULTS.lock().unwrap() = Some(Vec::new());
    cinder_ui::canvas::audit_new_canvases(true);
    draw(|id| id == "cinder");
    cinder_ui::canvas::audit_new_canvases(false);
    FAULTS.lock().unwrap().take().unwrap_or_default()
}

fn save_png(c: &Canvas, name: &str) {
    if let Some(out) = &mut *FAULTS.lock().unwrap() {
        let mut say = |what: String| out.push((name.to_string(), what));
        if c.oob_x() > 0 {
            say(format!("{} px past the side", c.oob_x()));
        }
        for (a, b, px) in c.text_collisions() {
            say(format!("{a:?} runs into {b:?} ({px} px)"));
        }
        for run in c.text_runs().iter().filter(|r| r.ends_with('\u{2026}')) {
            say(format!("cut {run:?}"));
        }
        return;
    }
    match &mut *HASHES.lock().unwrap() {
        Some(got) => got.push((name.to_string(), pixel_hash(c))),
        None => super::save_png(c, name),
    }
}

fn draw(want: impl Fn(&str) -> bool) {
    use cinder_ui::look::{self, DataLook};
    use cinder_ui::np5;
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../cinder-ui");
    std::fs::create_dir_all("out/v5").ok();
    let f = FontSet::load();
    cinder_ui::chrome::set_bare_bar(true);
    let mut ids: Vec<String> = std::fs::read_dir(format!("{root}/themes"))
        .expect("themes folder")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    ids.sort();
    ids.extend(PREVIEW.iter().map(|(id, _)| id.to_string()));
    ids.retain(|id| want(id));
    let mut bad = 0;
    for id in ids {
        let body = match PREVIEW.iter().find(|(p, _)| *p == id) {
            Some((_, body)) => body.to_string(),
            None => std::fs::read_to_string(format!("{root}/themes/{id}/{}", look::FILE_NAME))
                .unwrap_or_default(),
        };
        let d = match DataLook::parse(&id, &body) {
            Ok(d) => d,
            Err(p) => {
                eprintln!("{id}: refused:\n  {}", p.join("\n  "));
                bad += 1;
                continue;
            }
        };
        let tokens = match d.own_tokens(&cinder_ui::palette::builtins()) {
            (t, None) => t,
            (_, Some(p)) => {
                eprintln!("{id}: palette `{p}` is not there");
                bad += 1;
                continue;
            }
        };
        look::set_active(d.clone());
        cinder_ui::lib5::set_top_bar(id == "zz-topbar");
        for (size, name, bar) in [
            (np5::Size::Big, "np-big", false),
            (np5::Size::Huge, "np-huge", true),
        ] {
            let t = {
                let mut t = tokens.theme(false, cinder_ui::theme::Accent::Amber);
                t.style = cinder_ui::style::Style::Data;
                t
            };
            let np = np5::sample();
            let shot = |screen| preview::Shot {
                screen,
                huge: bar,
                crop: false,
                night: false,
                sample: 0,
            };
            let base = || preview::draw(&f, &d, &tokens, shot(0));
            save_png(&base(), &format!("v5/{id}-{name}"));
            if id == "cinder" {
                let mut c = preview::draw(&f, &d, &tokens, shot(1));
                cinder_ui::sheet5::toast(
                    &mut c,
                    &t,
                    &f,
                    cinder_ui::lib5::ret_top(size),
                    "Cleared what you played",
                );
                save_png(&c, &format!("v5/{id}-toast-library-{name}"));
            }
            {
                // Look ▸ Cover the other way round.
                let mut c = base();
                let crop = size == np5::Size::Huge;
                let v = np5::Shown {
                    size,
                    crop,
                    small: false,
                    ends: false,
                };
                np5::render(&mut c, &t, &f, &np, v, &np5::Tool::DEFAULT);
                save_png(&c, &format!("v5/{id}-{name}-cover"));
            }
            {
                // USB-DAC: the computer has the transport, so Now Playing keeps only Stop.
                let mut c = base();
                let v = np5::Shown {
                    ends: true,
                    ..np5::shown(size, np5::Cover::BySize)
                };
                let np = NowPlaying {
                    title: "From the PC",
                    artist: "USB-DAC, 96 kHz, 24 bit",
                    album: "",
                    elapsed: "LIVE",
                    remaining: "",
                    progress: 1.0,
                    ..np5::sample()
                };
                np5::render(&mut c, &t, &f, &np, v, &np5::Tool::DEFAULT);
                save_png(&c, &format!("v5/{id}-{name}-usbdac"));
            }
            {
                // Settings ▸ Controls: what toolbar button 2 can do.
                use np5::Tool::*;
                let mut c = base();
                let all = [
                    Library, UpNext, Places, Bluetooth, Sound, Settings, Lyrics, Sleep, Shelf,
                ];
                let sub = |t| match t {
                    Library => "Swaps with button 1",
                    Bluetooth => "Swaps with button 3",
                    Places => "Swaps with button 4",
                    _ => "",
                };
                let rows = all.map(|t| {
                    let row = cinder_ui::kit::Row::new(t.label()).sub(sub(t));
                    row.icon(Some(t.sign())).sel(t == UpNext)
                });
                cinder_ui::sheet5::song_actions(&mut c, &t, &f, size, "", "Button 2", &rows);
                save_png(&c, &format!("v5/{id}-{name}-tool"));
            }
            // The Library (P3): each view, the first song playing.
            {
                use cinder_ui::lib5::{self, Order, State, View};
                let mut lib = cinder_ui::model::Library::sample();
                lib.prepare_order();
                let books = cinder_ui::model::Library {
                    books: lib.books.clone(),
                    ..Default::default()
                };
                // Each view as it opens, then the other layouts (`-{word}`).
                let extra = [
                    (View::Albums, "grid2"),
                    (View::Albums, "grid5"),
                    (View::Songs, "compact"),
                    (View::Artists, "grid1"),
                    (View::Folders, "compact"),
                    (View::Folders, "in"),
                    (View::Songs, "scrolling"),
                    (View::Songs, "fading"),
                    (View::Songs, "scrolled"),
                ];
                // Audiobooks and no music: once, in Cinder's own theme.
                let only = (id == "cinder").then_some((View::Songs, "books"));
                let views = View::ALL.into_iter().take(5).map(|v| (v, "")).chain(extra);
                for (v, word) in views.chain(only) {
                    let lib = if word == "books" { &books } else { &lib };
                    let mut st = State::default();
                    st.set_view(v);
                    st.set_layout_word(word);
                    // `folders-in`: a folder opened (the first of the sample tree's).
                    if word == "in" {
                        st.folder = Some(1);
                    }
                    (st.search, st.empty) = (true, "No music yet");
                    let src = lib5::Src {
                        lib,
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
                    let mut rows = Order::default().update(&src, &st).to_vec();
                    // Half way: the bars leaving, the A–Z rail there. Then both gone, the rail fading
                    // after them.
                    if let "scrolling" | "fading" | "scrolled" = word {
                        rows = rows.repeat(4);
                        st.scroll_px = 300;
                        (st.up, st.rail) = match word {
                            "scrolling" => (30, 255),
                            "fading" => (lib5::hides(size)[0], 110),
                            _ => (lib5::hides(size)[0], 0),
                        };
                        cinder_ui::hide5::set_bar(match word {
                            "scrolling" => 30,
                            _ => lib5::hides(size)[1],
                        });
                    }
                    let c = if (v, word) == (View::Songs, "") {
                        preview::draw(&f, &d, &tokens, shot(1))
                    } else {
                        let at = rows.first().map_or(0, |r| *r);
                        let first = lib.songs.get(at).or(lib.songs.last());
                        let now = lib5::Playing {
                            id: first.map(|s| s.object_id),
                            title: first.map_or(np.title, |s| &s.title),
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
                        cinder_ui::chrome::status_bar5(
                            &mut c,
                            &t,
                            &f,
                            np.clock,
                            np.badge,
                            np.battery,
                            None,
                            Some(""),
                        );
                        cinder_ui::scale::set_big_bar(false);
                        lib5::render(&mut c, &t, &f, &src, &rows, &st, size, &now);
                        cinder_ui::hide5::set_bar(0);
                        stat(&mut c, &t, &f, &np, size);
                        c
                    };
                    let tag = if bar { "huge" } else { "big" };
                    save_png(
                        &c,
                        &format!(
                            "v5/{id}-lib-{}{}{word}-{tag}",
                            format!("{v:?}").to_lowercase(),
                            if word.is_empty() { "" } else { "-" }
                        ),
                    );
                }
            }
            if id == "cinder" || id == "zz-topbar" {
                library::arranged(&id, &t, &f, &np, size, bar);
            }
            up_next(&id, &t, &f, &np, size, bar);
            glue::previews(&id, &t, &f, &np, size, bar, &base);
            play_for::previews(&id, &t, &f, &np, size, bar);
            moods::previews(&id, &t, &f, &np, size, bar);
            pages(&id, &t, &f, &np, size, bar);
            typing(&id, &t, &f, &np, size, bar);
            settings(&id, &t, &f, &np, size, bar, &|| {
                preview::draw(&f, &d, &tokens, shot(5))
            });
            lyrics(&id, &t, &f, &np, size, bar);
            overlays(&id, &t, &f, &np, size, &base(), &|| {
                preview::draw(&f, &d, &tokens, shot(4))
            });
            viz_np(&id, &t, &f, size, bar);
            themes(&id, &t, &f, &np, size, bar, &base());
            if size == np5::Size::Big {
                use cinder_ui::kit::Row;
                use cinder_ui::sheet5;
                let mut a = base();
                sheet5::song_actions(
                    &mut a,
                    &t,
                    &f,
                    cinder_ui::np5::Size::Big,
                    "THIS SONG",
                    np.title,
                    &[
                        Row::new("Lyrics")
                            .icon(Some(cinder_ui::icons::list_view))
                            .sub("Synced, from the file"),
                        Row::new("Track info and rating")
                            .icon(Some(cinder_ui::icons::note))
                            .sub("FLAC · 24-bit / 96 kHz · 4:32"),
                        Row::new("Go to album")
                            .icon(Some(cinder_ui::icons::folder))
                            .sub("Last Smoke Before the Snowstorm"),
                        Row::new("Add to playlist")
                            .icon(Some(cinder_ui::icons::queue))
                            .sub("Or save Up Next as one"),
                        Row::new("Sleep timer")
                            .icon(Some(cinder_ui::icons::moon))
                            .sub("30 min · 24 min left")
                            .sel(true),
                        Row::new("Output")
                            .icon(Some(cinder_ui::icons::bt))
                            .sub("WH-1000XM5 · LDAC 990"),
                    ],
                );
                save_png(&a, &format!("v5/{id}-np-actions"));
                // A song's own menu: most rows have no second line.
                for (z, zn) in [
                    (cinder_ui::np5::Size::Big, "big"),
                    (cinder_ui::np5::Size::Huge, "huge"),
                ] {
                    use cinder_ui::icons as i;
                    let mut a = base();
                    let row = |w, icon: cinder_ui::kit::Icon| Row::new(w).icon(Some(icon));
                    let rows = [
                        row("Play next", i::queue_next),
                        row("Add to Up Next", i::queue),
                        row("Like", i::heart),
                        row("Add to playlist", i::queue),
                        row("Song info and rating", i::note),
                        row("Go to album", i::folder).sub("Last Smoke Before the Snowstorm"),
                        row("Go to artist", i::person).sub("Benjamin Francis Leftwich"),
                    ];
                    sheet5::song_actions(&mut a, &t, &f, z, "SONG", np.title, &rows);
                    save_png(&a, &format!("v5/{id}-song-menu-{zn}"));
                }
                for (huge, zn) in [(false, "np-places"), (true, "np-places-huge")] {
                    let shot = preview::Shot { huge, ..shot(3) };
                    save_png(
                        &preview::draw(&f, &d, &tokens, shot),
                        &format!("v5/{id}-{zn}"),
                    );
                }
                let mut so = base();
                sheet5::sort(
                    &mut so,
                    &t,
                    &f,
                    cinder_ui::np5::Size::Big,
                    ("ALBUMS", "Sort"),
                    &[
                        "Artist",
                        "Title",
                        "Recently added",
                        "Recently played",
                        "Most played",
                        "Release date",
                    ],
                    0,
                    false,
                    Some(["A to Z, newest, most", "Reversed"]),
                );
                save_png(&so, &format!("v5/{id}-lib-sort"));
                let mut fi = base();
                sheet5::filter(
                    &mut fi,
                    &t,
                    &f,
                    cinder_ui::np5::Size::Big,
                    ("ARTISTS", "Filter"),
                    &[
                        sheet5::Switch {
                            label: "Hi-Res",
                            sub: "Better than CD: 24-bit, or above 48 kHz",
                            on: Some(true),
                        },
                        sheet5::Switch {
                            label: "Genre",
                            sub: "Any",
                            on: None,
                        },
                    ],
                );
                save_png(&fi, &format!("v5/{id}-lib-filter"));
                let mut ge = base();
                let names: Vec<String> = (1..30).map(|i| format!("Genre {i}")).collect();
                let mut items: Vec<(&str, u32)> = vec![("Any genre", 0)];
                items.extend(
                    names
                        .iter()
                        .map(|n| (n.as_str(), 300 - n.len() as u32 * 10)),
                );
                sheet5::genres(
                    &mut ge,
                    &t,
                    &f,
                    cinder_ui::np5::Size::Big,
                    ("", "Genre"),
                    &items,
                    0,
                    30,
                );
                save_png(&ge, &format!("v5/{id}-lib-genre"));
            }
        }
        for night in [false, true] {
            let mut t = tokens.theme(night, cinder_ui::theme::Accent::Amber);
            t.style = cinder_ui::style::Style::Data;
            save_png(
                &look::kit_preview(&t, &f),
                &format!("v5/{id}{}", if night { "-night" } else { "" }),
            );
            if night {
                night_np(&id, &t, &f);
            } else {
                np_extras(&id, &t, &f);
            }
        }
    }
    cinder_ui::lib5::set_top_bar(false);
    if bad > 0 {
        std::process::exit(1);
    }
}

/// Now Playing in Night: the small cover it starts with, and Big cover at night.
fn night_np(id: &str, t: &Theme, f: &FontSet) {
    let np = np5::sample();
    for (size, tag, bar) in [
        (np5::Size::Big, "big", false),
        (np5::Size::Huge, "huge", true),
    ] {
        for (small, next, line, kind) in [
            (true, false, false, "small"),
            (true, true, false, "next"),
            (true, true, true, "lyrics"),
            (false, false, false, "full"),
        ] {
            let mut c = Canvas::new();
            c.fill(t.bg);
            cinder_ui::scale::set_big_bar(bar);
            cinder_ui::chrome::status_bar5(
                &mut c,
                t,
                f,
                np.clock,
                np.badge,
                np.battery,
                None,
                Some(""),
            );
            cinder_ui::scale::set_big_bar(false);
            // As the app: a theme whose cover is already small keeps its layout at night.
            let small = small && !np5::small_cover(&cinder_ui::look::active().sizes);
            let v = np5::Shown {
                small,
                ..np5::shown(size, np5::Cover::BySize)
            };
            np5::render(&mut c, t, f, &np, v, &np5::Tool::DEFAULT);
            if line {
                np5::render_line(&mut c, t, f, v, "Atlas hands, atlas hands");
            }
            if next {
                let songs = [
                    ("Pictures", "Benjamin Francis Leftwich"),
                    ("Shine", "Benjamin Francis Leftwich"),
                    ("Butterfly Culture", "Benjamin Francis Leftwich"),
                ];
                np5::render_next(&mut c, t, f, v, line, &songs);
            }
            save_png(&c, &format!("v5/{id}-night-np-{kind}-{tag}"));
            if id == "cinder" && kind == "next" {
                use cinder_ui::swipe5;
                let (_, y, _, h) = np5::next_rows(v, line).next().unwrap();
                swipe5::paint(&mut c, t, f, (y, h), (y, y + h), -156, swipe5::Kind::Up);
                save_png(&c, &format!("v5/{id}-night-remove-{tag}"));
            }
            if id == "cinder" && kind == "small" {
                cinder_ui::sheet5::toast_with(
                    &mut c,
                    t,
                    f,
                    np5::toolbar_top(v),
                    "Kept this song",
                    "Undo",
                );
                save_png(&c, &format!("v5/{id}-night-toast-{tag}"));
            }
        }
    }
}

/// Adjust’s Now Playing extras all on (owner 12-03): Cover tint (the accent stands in for a cover), Track number,
/// and the Lyrics line, whole and cropped.
fn np_extras(id: &str, t: &Theme, f: &FontSet) {
    let np = np5::sample();
    let t = &t.tinted(t.acc);
    for (size, tag, bar) in [
        (np5::Size::Big, "big", false),
        (np5::Size::Huge, "huge", true),
    ] {
        for cover in [np5::Cover::BySize, np5::Cover::Crop] {
            let mut c = Canvas::new();
            c.fill(t.bg);
            cinder_ui::scale::set_big_bar(bar);
            cinder_ui::chrome::status_bar5(
                &mut c,
                t,
                f,
                np.clock,
                np.badge,
                np.battery,
                None,
                Some(""),
            );
            cinder_ui::scale::set_big_bar(false);
            let v = np5::shown(size, cover);
            np5::render(&mut c, t, f, &np, v, &np5::Tool::DEFAULT);
            np5::render_count(&mut c, t, f, v, np.elapsed, (3, 12));
            np5::render_line(&mut c, t, f, v, "Atlas hands, atlas hands");
            let crop = if v.crop { "-crop" } else { "" };
            save_png(&c, &format!("v5/{id}-np-extras-{tag}{crop}"));
        }
    }
}

/// Up Next: the list, a row in the hand with Clear asking, and nothing after the song.
fn up_next(id: &str, t: &Theme, f: &FontSet, np: &NowPlaying, size: np5::Size, bar: bool) {
    use cinder_ui::{lib5, up5};
    let mut lib = cinder_ui::model::Library::sample();
    lib.prepare_order();
    let ids: Vec<i64> = lib.songs.iter().map(|r| r.object_id).collect();
    let row = |id: i64| lib.songs.iter().find(|r| r.object_id == id);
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
    let tag = if bar { "huge" } else { "big" };
    let save = |name: &str, u: &up5::Up| {
        let mut c = Canvas::new();
        c.fill(t.bg);
        cinder_ui::scale::set_big_bar(bar);
        cinder_ui::chrome::status_bar5(
            &mut c,
            t,
            f,
            np.clock,
            np.badge,
            np.battery,
            None,
            Some(""),
        );
        cinder_ui::scale::set_big_bar(false);
        up5::render(&mut c, t, f, &Default::default(), &row, u, &now);
        stat(&mut c, t, f, np, size);
        save_png(&c, &format!("v5/{id}-up-{name}-{tag}"));
    };
    let mut u = up5::Up {
        size,
        now: Some(ids[0]),
        next: &ids[1..4],
        hist: &ids[4..6],
        left: "466 songs  29:42:19",
        scroll: 0,
        drag: None,
        sure: false,
        list: None,
        joined: &[],
        now_joined: false,
        again: false,
        swipe: true,
    };
    save("history", &u);
    u.scroll = u.home();
    save("list", &u);
    let y = up5::list_top(size) + 200;
    u.drag = u.pick_up(20, y, false).map(|d| u.drag_to(d, y + 110));
    u.sure = true;
    save("drag", &u);
    (u.drag, u.sure, u.next, u.hist, u.left) = (None, false, &[], &[], "");
    u.scroll = 0;
    save("empty", &u);
    (u.next, u.now, u.list, u.sure) = (&ids[..4], None, Some("Late favourites"), true);
    save("edit", &u);
}

/// The album, artist and Song info pages.
fn pages(id: &str, t: &Theme, f: &FontSet, np: &NowPlaying, size: np5::Size, bar: bool) {
    use cinder_ui::page5::{self, Item, Page};
    use cinder_ui::set5::Glyph;
    let mut lib = cinder_ui::model::Library::sample();
    lib.prepare_order();
    let s = &lib.songs[0];
    let now = preview::playing(Some(s.object_id), &s.title, np.artist);
    let chips = preview::chips;
    let tag = if bar { "huge" } else { "big" };
    let save = |name: &str, p: &Page| {
        let c = preview::page_canvas(f, t, np, &lib, p, &now);
        save_png(&c, &format!("v5/{id}-page-{name}-{tag}"));
    };
    let a = lib.albums_flat()[0];
    let data = preview::AlbumData::new(a);
    let items = &data.items;
    let mut p = data.page(size, np.album, &a.artist, &a.art);
    save("album", &p);
    // A book: its buttons, a bookmark, the chapters, and the listening option.
    let chap = |n: u32, t: &str, end: &str, on: bool, del: bool| Item::Row {
        num: n,
        title: t.to_string(),
        end: end.to_string(),
        on,
        del,
    };
    let book_items = [
        Item::Sec("BOOKMARKS"),
        chap(2, "The Mountain \u{b7} 12:40", "", false, true),
        Item::Sec("CHAPTERS"),
        chap(1, "Anarres", "Heard", false, false),
        chap(2, "The Mountain", "Heard", false, false),
        chap(3, "The City of the Sea", "41 %", true, false),
        chap(4, "Odo's Ways", "22 min", false, false),
        chap(5, "The Dispossessed", "19 min", false, false),
        chap(6, "Urras", "31 min", false, false),
        Item::Sec("LISTENING"),
        Item::Toggle("Sleep at chapter end", false),
    ];
    let book_facts = ["6 chapters, 1 h 2 min left".to_string()];
    let book_chips = chips(&["Resume", "Bookmark"]);
    let mut bp = Page {
        head: "Audiobook",
        title: "The Dispossessed",
        sub: "Ursula K. Le Guin",
        facts: &book_facts,
        links: false,
        chips: &book_chips,
        items: &book_items,
        ..p
    };
    save("book", &bp);
    bp.scroll = page5::lay(f, t, &bp).max_scroll(size);
    save("book-foot", &bp);
    // The foot: the numbers.
    let cell = |v: &str, l: &str| (v.to_string(), l.to_string());
    let mut foot = items.clone();
    foot.push(Item::Sec("STATS"));
    foot.push(Item::Stats(vec![
        cell("10", "SONGS"),
        cell("38:12", "LENGTH"),
        cell("75", "PLAYS"),
        cell("Today", "PLAYED"),
        cell("1 yr", "ADDED"),
    ]));
    let fld = |k, v: &str| Item::Field(k, v.to_string());
    let line = |k, v: &str| Item::Line(k, v.to_string());
    p.items = &foot;
    p.scroll = page5::lay(f, t, &p).max_scroll(size);
    save("album-foot", &p);
    p.rail = 255;
    save("album-scroll", &p);
    p.rail = 0;
    // Album info: the same header, the buttons under it, then the facts.
    let btn = chips(&["Play", "Shuffle", "Artist"]);
    let info = [
        fld("Year", "2011"),
        fld("Songs", "10"),
        fld("Length", "38:12"),
        fld("Plays", "75"),
        fld("Format", "FLAC 16/44"),
        fld("Genre", "Folk"),
        fld("Size", "106 MB"),
        fld("Added", "1 yr"),
        line("Hi-Res", "No"),
        line("Last played", "today"),
        line("ReplayGain", "−5.8 dB album"),
        line("Location", "/contents/MUSIC/Benjamin Francis Leftwich"),
    ];
    (p.head, p.chips, p.items, p.scroll) = ("Album info", &btn, &info, 0);
    p.bottom = true;
    save("album-info", &p);
    // With Delete on: its button at the foot, asking, then armed.
    let mut del = info.to_vec();
    del.push(Item::Delete("Delete the album from the player".into()));
    p.items = &del;
    p.scroll = page5::lay(f, t, &p).max_scroll(size);
    save("album-info-delete", &p);
    let mut armed = info.to_vec();
    armed.push(Item::Delete("Tap again to delete 10 songs".into()));
    p.items = &armed;
    save("album-info-delete-armed", &p);
    p.scroll = 0;
    p.items = &info;
    p.bottom = false;
    p.items = items;
    let mut items = vec![Item::Sec("ALBUMS")];
    for a in lib.albums_flat().iter().take(2) {
        items.push(Item::Album(0, a.name.clone(), "2011, 10 songs".into()));
    }
    items.push(Item::Sec("EVERY SONG"));
    items.extend(lib.songs.iter().map(|s| Item::Song(s.object_id, None)));
    let c = chips(&["Play", "Shuffle", "Play next", "Play later"]);
    let one = [
        "Folk · 2011–2015".to_string(),
        "2 albums · 14 songs".to_string(),
    ];
    (p.head, p.title, p.sub, p.links, p.round) = ("Artist", &a.artist, "", false, true);
    (p.chips, p.items, p.facts) = (&c, &items, &one);
    save("artist", &p);
    let btn = chips(&["Play", "Shuffle"]);
    let info = [
        fld("Albums", "2"),
        fld("Songs", "14"),
        fld("Length", "52:10"),
        fld("Plays", "130"),
        fld("Years", "2011–2015"),
        fld("Size", "412 MB"),
        line("Genres", "Folk"),
        line("Last played", "today"),
        line("First added", "1 year ago"),
        line("Location", "/contents/MUSIC/Benjamin Francis Leftwich"),
    ];
    (p.head, p.chips, p.items) = ("Artist info", &btn, &info);
    p.bottom = true;
    save("artist-info", &p);
    (p.round, p.bottom) = (false, false);
    let pl = [
        "14 songs · 52 min".to_string(),
        "Updated 3 days ago".to_string(),
    ];
    let songs: Vec<Item> = lib
        .songs
        .iter()
        .map(|s| Item::Song(s.object_id, None))
        .collect();
    let c = chips(&["Play", "Shuffle", "Play next", "Play later", "Edit"]);
    (p.head, p.title, p.facts, p.chips, p.items) = ("Playlist", "Walk home", &pl, &c, &songs);
    save("playlist", &p);
    let info = [
        fld("Songs", "14"),
        fld("Length", "52:10"),
        fld("Plays", "130"),
        fld("Artists", "6"),
        fld("Albums", "8"),
        fld("Size", "388 MB"),
        fld("Type", "Yours"),
        fld("Updated", "3 d"),
    ];
    let c = chips(&["Play", "Shuffle", "Edit"]);
    (p.head, p.items, p.chips, p.bottom) = ("Playlist info", &info, &c, true);
    save("playlist-info", &p);
    // A smart playlist: the rules in words under the title, Rules where Edit was.
    let (fresh, chips_smart) = (
        ["37 songs · 2 h 4 min".to_string()],
        chips(&["Play", "Shuffle", "Play next", "Play later", "Rules"]),
    );
    let rule = "Added in the last 30 days";
    (p.head, p.title, p.sub, p.facts) = ("Smart playlist", "Added this month", rule, &fresh);
    (p.bottom, p.chips, p.items) = (false, &chips_smart, &songs);
    p.smart = true;
    save("playlist-smart", &p);
    let info = [
        fld("Songs", "37"),
        fld("Length", "2:04:10"),
        fld("Plays", "48"),
        fld("Artists", "9"),
        fld("Albums", "12"),
        fld("Size", "1.1 GB"),
        fld("Type", "Smart"),
    ];
    let c = chips(&["Play", "Shuffle", "Rules"]);
    (p.head, p.items, p.chips, p.bottom) = ("Playlist info", &info, &c, true);
    save("playlist-smart-info", &p);
    p.sub = "";
    p.bottom = true;
    p.facts = &[];
    let fld = |k, v: &str| Item::Field(k, v.to_string());
    let items = [
        Item::Link(Glyph::Similar, "Similar songs"),
        fld("Track", "1 of 10"),
        fld("Year", "2011"),
        fld("Genre", "Folk"),
        fld("Length", "4:32"),
        fld("Format", "FLAC 24/96"),
        fld("Size", "31.4 MB"),
        fld("Plays", "41"),
        fld("Added", "1 yr"),
        line("Album", "Last Smoke Before the Snowstorm"),
        line("Last played", "today"),
        line("ReplayGain", "−6.2 dB song, −5.8 dB album"),
        line(
            "File",
            "/contents/MUSIC/Benjamin Francis Leftwich/Last Smoke Before the Snowstorm/01 Atlas Hands.flac",
        ),
    ];
    let c = chips(&["Play", "Liked", "Playlist", "Album"]);
    (p.head, p.title, p.sub, p.links) = ("Song info", &s.title, &s.artist, true);
    (p.stars, p.chips, p.items) = (Some(4), &c, &items);
    save("info", &p);
    let mut del = items.to_vec();
    del.push(Item::Delete("Delete from the player".into()));
    p.items = &del;
    p.scroll = page5::lay(f, t, &p).max_scroll(size);
    save("info-delete", &p);
    let mut armed = items.to_vec();
    armed.push(Item::Delete("Tap again to delete the file".into()));
    p.items = &armed;
    save("info-delete-armed", &p);
}

/// Search (with the keyboard and without), naming a playlist.
fn typing(id: &str, t: &Theme, f: &FontSet, np: &NowPlaying, size: np5::Size, bar: bool) {
    use cinder_ui::type5::{self, Typed};
    let mut lib = cinder_ui::model::Library::sample();
    lib.prepare_order();
    let s = &lib.songs[0];
    let now = cinder_ui::lib5::Playing {
        id: Some(s.object_id),
        title: &s.title,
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
    let tag = if bar { "huge" } else { "big" };
    let base = || {
        let mut c = Canvas::new();
        c.fill(t.bg);
        cinder_ui::scale::set_big_bar(bar);
        cinder_ui::chrome::status_bar5(
            &mut c,
            t,
            f,
            np.clock,
            np.badge,
            np.battery,
            None,
            Some(""),
        );
        cinder_ui::scale::set_big_bar(false);
        c
    };
    let mut w = Typed {
        text: "be".into(),
        keys: true,
        ..Default::default()
    };
    let rows = type5::results(&lib, &w.text);
    for (name, keys) in [("search", true), ("results", false)] {
        w.keys = keys;
        let mut c = base();
        type5::search(
            &mut c,
            t,
            f,
            &lib,
            &Default::default(),
            size,
            &w,
            &rows,
            0,
            &now,
        );
        save_png(&c, &format!("v5/{id}-{name}-{tag}"));
    }
    w = Typed {
        text: "Late favour".into(),
        keys: true,
        ..Default::default()
    };
    let mut c = base();
    type5::name(
        &mut c,
        t,
        f,
        size,
        &w,
        "New playlist",
        "Its name",
        "Done saves it. Back leaves it as it was.",
    );
    save_png(&c, &format!("v5/{id}-name-{tag}"));
    w = Typed {
        text: "correct horse".into(),
        keys: true,
        ..Default::default()
    };
    let mut c = base();
    type5::name(
        &mut c,
        t,
        f,
        size,
        &w,
        "Password",
        "Its password",
        "Done joins Home network",
    );
    save_png(&c, &format!("v5/{id}-wifi-password-{tag}"));
}

/// A settings page with every kind of row.
fn settings(
    id: &str,
    t: &Theme,
    f: &FontSet,
    np: &NowPlaying,
    size: np5::Size,
    bar: bool,
    eq_page: &dyn Fn() -> Canvas,
) {
    use cinder_ui::set5::{self, Glyph, Kind, Row};
    let now = cinder_ui::lib5::Playing {
        id: None,
        title: np.title,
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
    let row = |label: &str, sub: &str, kind| Row {
        label: label.into(),
        sub: sub.into(),
        kind,
    };
    let words = |w: &[&str], at| Kind::Pick(w.iter().map(|s| s.to_string()).collect(), at);
    let nav = |v: &str| Kind::Nav(v.to_string());
    let home = |v: &str, g| Kind::Entry(v.to_string(), g);
    let groups = [
        row("Size", "Text, rows and buttons", home("Big", Glyph::Size)),
        row("Look", "Brightness, theme, colours", home("", Glyph::Look)),
        row(
            "Sound",
            "Equalizers, effects, output",
            home("", Glyph::Sound),
        ),
        row(
            "Playback",
            "Start screen, the Shelf",
            home("", Glyph::Playback),
        ),
        row(
            "Library",
            "Folders, sorting, rebuild",
            home("", Glyph::Library),
        ),
        row(
            "Controls",
            "Toolbar, pull-down, Hold",
            home("", Glyph::Gestures),
        ),
        row(
            "Power",
            "Battery care, screen off, idle",
            home("", Glyph::Power),
        ),
        row(
            "Clock and alarm",
            "10:42, alarm at 07:00",
            home("", Glyph::Clock),
        ),
        row("System", "Device, about, restart", home("", Glyph::System)),
    ];
    let look = [
        row("Brightness", "", Kind::Steps(5, 3)),
        row("Theme", "Layout, type and shapes", nav("Cinder")),
        row("Colours", "Palette and accent", nav("Theme’s own")),
        row(
            "Day or night",
            "Auto turns Night on by the clock",
            words(&["Day", "Night", "Auto"], 0),
        ),
        row(
            "Night starts",
            "For Auto",
            words(&["20:00", "21:00", "22:00", "23:00"], 2),
        ),
        row(
            "Theme at night",
            "Changes with Night, and back",
            nav("Same"),
        ),
        row(
            "Visualiser",
            "Tap the cover to show it, hold to choose",
            nav("Cover"),
        ),
        row(
            "Top bar",
            "Clock, battery, Places and the Shelf above every screen",
            Kind::Toggle(false),
        ),
        row(
            "Edge bar",
            "Letters to jump by, a scroll bar, or nothing at the list’s right edge",
            words(&["A–Z", "Scroll bar", "Off"], 0),
        ),
    ];
    // Look ▸ Visualiser (owner 12-08), at its defaults.
    let viz = [
        row(
            "Choose a style",
            "13 styles. Holding the cover opens this too",
            nav("Bars"),
        ),
        row(
            "Over the cover",
            "The cover stays, dimmed, behind it",
            Kind::Toggle(false),
        ),
        row("Peak markers", "", Kind::Toggle(false)),
        row(
            "Response",
            "",
            words(&["Raw", "Fast", "Normal", "Smooth"], 2),
        ),
        row("Bands", "", words(&["12", "24", "36", "48", "64"], 2)),
        row("Level scale", "", words(&["Auto", "Fixed"], 0)),
        row("Range", "", words(&["36 dB", "48 dB", "60 dB", "72 dB"], 2)),
        row(
            "Frame rate",
            "Times a second. More costs more battery",
            words(&["20", "30", "45"], 0),
        ),
    ];
    // Look ▸ Theme ▸ Adjust (owner 12-03): Cinder with Crop and Track number changed.
    let adjust = [
        row(
            "Cinder: what you change here is kept for this theme",
            "",
            Kind::Note,
        ),
        row("NOW PLAYING", "", Kind::Sec),
        row("Cover", "Cinder’s own: Whole", words(&["Whole", "Crop"], 1)),
        row("Track number", "Cinder’s own: off", Kind::Toggle(true)),
        row(
            "Cover tint",
            "The background takes the cover’s colour",
            Kind::Toggle(false),
        ),
        row(
            "Lyrics line",
            "The line being sung, over the cover",
            Kind::Toggle(false),
        ),
        row("Volume readout", "", words(&["Full", "Minimal"], 1)),
        row("AT NIGHT", "", Kind::Sec),
        row(
            "Big cover at night",
            "Off: small, with the song beside it",
            Kind::Toggle(false),
        ),
        row(
            "Next songs at night",
            "Off: the middle stays dark",
            Kind::Toggle(false),
        ),
        row(
            "Back to Cinder’s own",
            "Clears what you changed here",
            Kind::Act(false),
        ),
    ];
    let power = [
        row(
            "Battery care",
            "Stops charging at 90 %, so the battery ages slower",
            Kind::Toggle(false),
        ),
        row(
            "Screen off after",
            "",
            words(&["Never", "15 s", "30 s", "1 min", "2 min"], 2),
        ),
        row(
            "Turn off when idle",
            "With nothing playing",
            words(&["Never", "15 min", "30 min", "1 h"], 0),
        ),
        row(
            "Bluetooth off when idle",
            "After ten minutes with the screen off and nothing playing",
            Kind::Toggle(true),
        ),
    ];
    let step = |v: &[&str]| {
        let v = v
            .iter()
            .map(|v| cinder_ui::step5::Step::round(v.to_string()));
        Kind::Step(v.collect())
    };
    let clock = [
        row("CLOCK", "", Kind::Sec),
        row("", "", step(&["14", "32"])),
        row("Set the clock", "", Kind::Button(Chip::On)),
        row("Time zone", "", step(&["UTC+5:30"])),
        row(
            "Set from the internet",
            "From the internet; keeps your time zone",
            Kind::Toggle(true),
        ),
        row("ALARM", "", Kind::Sec),
        row(
            "Alarm",
            "Wakes the player, even from sleep, and plays what was playing",
            Kind::Toggle(true),
        ),
        row("", "", step(&["07", "00"])),
    ];
    let tools = [
        np5::Tool::Library,
        np5::Tool::UpNext,
        np5::Tool::Places,
        np5::Tool::Bluetooth,
        np5::Tool::Sleep,
    ];
    let controls = [
        row("NOW PLAYING TOOLBAR", "", Kind::Sec),
        row(
            "",
            "",
            Kind::Slots(tools.iter().map(|t| (*t, t.label().to_string())).collect()),
        ),
        row("Buttons", "", step(&["5"])),
        row("TOUCH AND BUTTONS", "", Kind::Sec),
        row(
            "Swipe up on Now Playing",
            "",
            words(&["Shelf", "Up Next", "Library"], 0),
        ),
        row(
            "Pull-down panel",
            "Pull down from the top: brightness, Night, sleep, Bluetooth",
            Kind::Toggle(true),
        ),
    ];
    let database = [
        row(
            "4,985 songs",
            "412 albums, 236 artists",
            Kind::Hero(Glyph::Library),
        ),
        row("Rebuild", "", Kind::Button(Chip::Off)),
        row(
            "Reads every file again. About two minutes for 5,000 songs",
            "",
            Kind::Note,
        ),
        row("Player", "", Kind::Bar("3,190 songs".into(), vec![64])),
        row("SD card", "", Kind::Bar("1,795 songs".into(), vec![36])),
    ];
    let storage = [
        row("Player", "", Kind::Bar("11.2 of 14.6 GB".into(), vec![77])),
        row("SD card", "", Kind::Bar("88 of 119 GB".into(), vec![74])),
        row(
            "Music by format",
            "",
            Kind::Bar("FLAC 82, MP3 15, other 3 %".into(), vec![82, 15, 3]),
        ),
        row("Use as USB storage", "", Kind::Button(Chip::Off)),
        row(
            "When a cable is in",
            "From a computer. A charger only charges",
            words(&["Ask", "Storage", "Charge only"], 0),
        ),
    ];
    // The computer has the drives (`cinder-app5/src/usb.rs`).
    let usb = [
        row(
            "Connected to a computer",
            "Music is paused while the computer has the drives",
            Kind::Hero(Glyph::Usb),
        ),
        row("Disconnect", "", Kind::Button(Chip::On)),
    ];
    let system = [
        row("Language", "", nav("English")),
        row("Storage", "", nav("")),
        row("Device", "Battery, temperatures, storage", nav("")),
        row("About", "", nav("")),
        row("Updates", "", nav("Cinder 0.5.1 is ready")),
        row("Restart", "", Kind::Button(Chip::Off)),
        row("Power off", "", Kind::Button(Chip::Off)),
        row(
            "Boot to stock",
            "Restarts into Sony’s player once",
            Kind::Act(false),
        ),
        row(
            "Reset settings",
            "Keeps the library, what is playing and the Shelf",
            Kind::Act(true),
        ),
    ];
    let library = [
        row("Database", "", nav("4,985 songs")),
        row(
            "Swipe a row",
            "Right adds to Up Next, left plays it next. Swapped turns them round",
            words(&["Right adds", "Swapped", "Off"], 0),
        ),
        row(
            "Moving bars",
            "Animate the playing song’s bars",
            Kind::Toggle(true),
        ),
        row(
            "Folders",
            "Browse the music folders as a Library view",
            Kind::Toggle(true),
        ),
        row(
            "Ignore “The” when sorting",
            "The Beatles under B",
            Kind::Toggle(false),
        ),
        row(
            "Delete music from the player",
            "Adds Delete to Song info and Album info",
            Kind::Toggle(true),
        ),
    ];
    let card = |g, action: &str| Kind::Card(g, action.to_string(), false);
    let live = |g, action: &str| Kind::Card(g, action.to_string(), true);
    let tiles = |all: &[(Glyph, &str, &str)]| {
        let own = |t: &(Glyph, &str, &str)| (Some(t.0), t.1.to_string(), t.2.to_string());
        row("", "", Kind::Tiles(all.iter().map(own).collect(), None))
    };
    let bt = [
        row("Bluetooth", "", Kind::Toggle(true)),
        row(
            "WH-1000XM5",
            "Connected, LDAC 990",
            live(Glyph::Headphones, "Disconnect"),
        ),
        row(
            "Car audio",
            "Headphones",
            card(Glyph::Headphones, "Connect"),
        ),
        tiles(&[
            (Glyph::Plus, "Pair new", "Or touch NFC"),
            (Glyph::Noise, "Quality", "Codec and volume"),
            (Glyph::Phone, "Receiver", "A phone plays here"),
            (Glyph::Close, "Forget", "A paired device"),
        ]),
        row(
            "Debug log",
            "Record the radio's traffic for a bug report",
            Kind::Toggle(false),
        ),
    ];
    let wifi = [
        row("Wi-Fi", "", Kind::Toggle(true)),
        row(
            "Home network",
            "Joined, strong",
            live(Glyph::Wifi, "Networks"),
        ),
        tiles(&[
            (Glyph::Note, "AirPlay", "Off"),
            (Glyph::Phone, "Phone", "Off"),
            (Glyph::Radio, "Radio", "6 saved"),
            (Glyph::Server, "Servers", "2 found"),
            (Glyph::Speaker, "Speakers", "Living Room"),
            (Glyph::Gear, "Options", "Art, lyrics, plays"),
        ]),
    ];
    // Internet radio, a search's answer, and Speakers, as `cinder-app5`'s radio and speakers build
    // them.
    let note = |w: &str| row(w, "", Kind::Note);
    let netradio = [
        row("Find a station", "", Kind::Button(Chip::On)),
        row("Add an address", "", Kind::Button(Chip::Off)),
        row(
            "Radio Paradise",
            "Radiohead - Weird Fishes",
            live(Glyph::Radio, "Stop"),
        ),
        row("FIP", "icecast.radiofrance.fr", card(Glyph::Radio, "Play")),
        row(
            "SomaFM Groove Salad",
            "ice2.somafm.com",
            card(Glyph::Radio, "Play"),
        ),
        note("The list is cinder_radio.txt on the player's drive. Edit or remove stations there."),
    ];
    let radio_found = [
        row("Stations for jazz", "", Kind::Sec),
        row(
            "TSF Jazz",
            "France, MP3 128 kbps",
            card(Glyph::Radio, "Save"),
        ),
        row(
            "Jazz24",
            "United States, AAC 256 kbps",
            card(Glyph::Radio, "Saved"),
        ),
        note("Tap a station to play it. Save keeps it in Internet radio."),
        row("Search again", "", Kind::Button(Chip::Off)),
    ];
    // Media servers: the list, none found, and a folder, as `cinder-app5`'s servers build them.
    let servers = [
        row("NAS", "", card(Glyph::Server, "Open")),
        row("Living room PC", "", card(Glyph::Server, "Open")),
        row("Look again", "", Kind::Button(Chip::Off)),
    ];
    let servers_none = [
        row(
            "No media servers found",
            "The player looks for DLNA servers on this Wi-Fi network",
            Kind::Hero(Glyph::Server),
        ),
        note("Check the server is on, and on the same network as the player."),
        row("Look again", "", Kind::Button(Chip::On)),
    ];
    let server_folder = [
        row(
            "Search this server",
            "By title, artist or album",
            Kind::Act(false),
        ),
        row("Albums", "12 items", card(Glyph::Folder, "Open")),
        row(
            "First Light",
            "The Harbour, Tides",
            live(Glyph::Note, "Stop"),
        ),
        row(
            "Long Way Round",
            "The Harbour, Tides",
            card(Glyph::Note, "Play"),
        ),
        row(
            "Old recording",
            "Not a format the player plays",
            card(Glyph::Note, ""),
        ),
        note("Songs stream over Wi-Fi. Nothing is copied to the player."),
    ];
    let speakers = [
        row("Living Room", "Playing", live(Glyph::Speaker, "Stop")),
        row("Volume", "", Kind::Slider(0, 100, 22, "22".into())),
        row("Kitchen", "Sonos One", card(Glyph::Speaker, "Play here")),
        row(
            "Bedroom TV",
            "Chromecast, not answering",
            card(Glyph::Speaker, "Forget"),
        ),
        row(
            "Play on this player",
            "The music goes on here, from the same place",
            Kind::Act(false),
        ),
        note("Up Next plays on the speaker. The volume buttons set its volume."),
        row("Look again", "", Kind::Button(Chip::Off)),
    ];
    // USB-DAC: the panel, Output, Low latency and the round button, as `cinder-app5`'s usbdac builds.
    let dac = |on: bool, title: &str, sub: &str, (time, drops): (&str, &str), bt: bool| {
        let panel = cinder_ui::dac5::Panel {
            on,
            title: title.into(),
            sub: sub.into(),
            time: time.into(),
            drops: drops.into(),
        };
        let out = vec!["Headphone jack".into(), "Bluetooth".into()];
        vec![
            row("", "", Kind::Panel(panel)),
            row("", "", Kind::Pick(out, bt as usize)),
            row(
                "Low latency",
                "About 50 ms, jack only.",
                Kind::Toggle(false),
            ),
            row("", "", Kind::Round(on)),
        ]
    };
    let usbdac = dac(
        true,
        "96 kHz, 24 bit",
        "From the computer to the headphone jack",
        ("0:12:36", "0 drops"),
        false,
    );
    let usbdac_ready = dac(
        false,
        "Ready",
        "Plays your computer’s sound",
        ("", ""),
        false,
    );
    let usbdac_bt = dac(
        true,
        "48 kHz, 24 bit",
        "From the computer to WH-1000XM5",
        ("0:03:02", ""),
        true,
    );
    // The Bluetooth receiver, as `cinder-app5`'s receiver builds it: the switch, one card (or the
    // pairing question), the codec and the way to Sony's own.
    let receiver = |on: bool, card: &[(&str, &str)], pair: bool| {
        let mut r = vec![row(
            "Receiver",
            "A phone or PC plays through the jack. Your music pauses",
            Kind::Toggle(on),
        )];
        r.extend(
            card.iter()
                .map(|(l, sub)| row(l, sub, Kind::Hero(Glyph::Phone))),
        );
        if pair {
            r.push(row("Code", "", Kind::Info("482913".into())));
            r.push(row("Pair", "", Kind::Button(Chip::On)));
            r.push(row("No", "", Kind::Button(Chip::Off)));
        }
        r.push(row("Codec", "", words(&["Auto", "LDAC", "AAC", "SBC"], 0)));
        r.push(row(
            "Use Sony\u{2019}s receiver",
            "Restarts into the Sony player",
            Kind::Act(false),
        ));
        r
    };
    let receiver_off = receiver(false, &[], false);
    let receiver_wait = receiver(
        true,
        &[(
            "Waiting for a phone",
            "Choose \u{201C}Walkman\u{201D} in its Bluetooth list",
        )],
        false,
    );
    let receiver_pair = receiver(
        true,
        &[(
            "Pixel 8 wants to pair",
            "Check the phone shows the same number",
        )],
        true,
    );
    let receiver_play = receiver(
        true,
        &[("Playing from Pixel 8", "LDAC, through the jack")],
        false,
    );
    // FM radio, as `cinder-app5`'s fm builds it.
    let fm = |on: bool, scan: Option<u8>, rec: bool| {
        let tuner = cinder_ui::fm5::Tuner {
            khz: 97_300,
            on,
            bt_out: on,
            stereo: on,
            signal: if on { 14 } else { 0 },
            stations: vec![
                88_100, 89_900, 91_500, 93_700, 97_300, 99_100, 101_700, 104_900, 107_100,
            ],
        };
        let steps = ["\u{2212}0.1", "\u{25C0} Seek", "Seek \u{25B6}", "+0.1"];
        let slots = [
            "88.1", "89.9", "91.5", "93.7", "97.3", "99.1", "101.7", "104.9", "107.1",
        ];
        let pick = |w: &[&str], at| words(w, at);
        let scan_row = match scan {
            Some(n) => row(&format!("Scanning\u{2026} {n} %"), "", {
                Kind::Button(Chip::Asking)
            }),
            None => row("Scan the band", "", Kind::Button(Chip::Off)),
        };
        let mut rows = vec![
            row("", "", Kind::Tuner(tuner)),
            row("", "", pick(&steps, usize::MAX)),
            row("Remove station", "", Kind::Button(Chip::Off)),
            scan_row,
        ];
        if rec {
            rows.push(row("Record", "", Kind::Button(Chip::Off)));
        }
        rows.push(row(
            "Stations",
            "",
            pick(&slots, if on { 4 } else { usize::MAX }),
        ));
        rows
    };
    // Audiobooks, as `cinder-app5`'s books builds it: one book in progress, one not started.
    let books = [
        row("LE GUIN", "", Kind::Sec),
        row(
            "The Dispossessed",
            "Chapter 3 of 6, 42 min left",
            Kind::Heard(42),
        ),
        row(
            "The Left Hand of Darkness",
            "Not started, 6 chapters",
            Kind::Heard(0),
        ),
        row("TOLKIEN \u{b7} THE LORD OF THE RINGS", "", Kind::Sec),
        row(
            "1. The Fellowship of the Ring",
            "Finished, 22 chapters",
            Kind::Heard(100),
        ),
        row("Each book keeps its place.", "", Kind::Note),
    ];
    let books_empty = [
        row(
            "No audiobooks yet",
            "Put books in the LEARNING folder over USB",
            Kind::Hero(cinder_ui::set5::Glyph::Library),
        ),
        row(
            "One folder per book. The player keeps your place in each one.",
            "",
            Kind::Note,
        ),
    ];
    let fm_on = fm(true, None, true);
    let fm_off = fm(false, None, false);
    let fm_scan = fm(true, Some(40), false);
    let wifi_off = [
        row("Wi-Fi", "", Kind::Toggle(false)),
        row(
            "Wi-Fi is off. It uses battery only while it is on.",
            "",
            Kind::Note,
        ),
    ];
    let networks = [
        row("Home network", "Joined", live(Glyph::Wifi, "Forget")),
        row("Cafe guest", "Open", card(Glyph::Wifi, "Join")),
        row(
            "A neighbour with a very long network name",
            "Locked",
            card(Glyph::Lock, "Join"),
        ),
        row("Look again", "", Kind::Button(Chip::Off)),
        row("Add by name", "", Kind::Button(Chip::Off)),
    ];
    let wifi_options = [
        row(
            "Join at start",
            "Turns Wi-Fi on and joins when the player starts",
            Kind::Toggle(true),
        ),
        row("Send plays", "ListenBrainz or Last.fm", Kind::Toggle(true)),
        row(
            "Fetch missing lyrics",
            "From LRCLIB, saved beside the song",
            Kind::Toggle(false),
        ),
        row(
            "Fetch missing album art",
            "From MusicBrainz, saved as cover.jpg",
            Kind::Toggle(false),
        ),
    ];
    let slide = |lo, hi, v, w: &str| Kind::Slider(lo, hi, v, w.to_string());
    let sound = [
        row("Presets", "Save a sound, compare two", nav("Train")),
        row(
            "Equalizers",
            "Ten bands, tone, DAC EQ, Clear Bass, volume curve",
            nav("Rock"),
        ),
        row(
            "ClearAudio+",
            "Sony’s own setting for everything below",
            Kind::Toggle(false),
        ),
        row(
            "DSEE HX",
            "Restores detail in compressed files",
            Kind::Toggle(true),
        ),
        row(
            "Even the volume",
            "Tags: ReplayGain from the files. Normaliser: Sony’s own",
            words(&["Off", "Tags", "Normaliser"], 1),
        ),
        row(
            "Album gain",
            "Keeps an album’s loud and quiet songs as they are",
            Kind::Toggle(false),
        ),
        row(
            "More effects",
            "Vinyl, VPT, DC Phase, DSEE types, crossfeed",
            nav(""),
        ),
        row("Balance", "", slide(0, 100, 50, "Centre")),
        row("Mono", "Both ears hear everything", Kind::Toggle(false)),
        row("OUTPUT", "", Kind::Sec),
        row(
            "Volume limit",
            "Holds the volume to a level that is safe for long listening",
            Kind::Toggle(false),
        ),
        row(
            "Line out",
            "Locks the jack’s volume for an amplifier",
            Kind::Toggle(false),
        ),
        row(
            "Native DSD",
            "Sends DSD files to the jack as they are",
            Kind::Toggle(false),
        ),
    ];
    let eq = preview::eq_rows();
    // Sound's own pages (`cinder-app5/src/sound_pages.rs`).
    let eqs = [
        row("Equalizer", "Ten bands", nav("Rock")),
        row("Tone control", "Bass, middle, treble", nav("")),
        row(
            "DAC EQ",
            "Five bands in the codec chip, on the headphone jack",
            nav("Bass +"),
        ),
        row("Clear Bass", "", slide(0, 10, 3, "3")),
        row(
            "Headphone EQ",
            "",
            words(&["Off", "HD 600", "IER-M7", "MDR-1AM2"], 2),
        ),
        row("Volume curve", "Your own headphone curve", nav("Smooth")),
    ];
    let dac = [
        row(
            "Use on the headphone jack",
            "In place of the ten bands, which stay for Bluetooth",
            Kind::Toggle(true),
        ),
        row(
            "",
            "",
            words(
                &[
                    "Flat",
                    "Bass +",
                    "Treble +",
                    "Treble −",
                    "Voice",
                    "Ten bands",
                ],
                1,
            ),
        ),
        row("Bass", "", slide(-24, 12, 8, "+4 dB")),
        row("400", "", slide(-24, 12, 4, "+2 dB")),
        row("1.5k", "", slide(-24, 12, 0, "0 dB")),
        row("4k", "", slide(-24, 12, -6, "-3 dB")),
        row("Treble", "", slide(-24, 12, 2, "+1 dB")),
    ];
    let curve = [
        row("", "", words(&["Sony", "Smooth", "Mine"], 1)),
        row(
            "Along the bottom: the volume you choose. Upright: how loud it is.",
            "",
            Kind::Note,
        ),
        row("0", "", slide(0, 120, 0, "0")),
        row("20", "", slide(0, 120, 17, "17")),
        row("40", "", slide(0, 120, 33, "33")),
        row("60", "", slide(0, 120, 50, "50")),
        row("80", "", slide(0, 120, 67, "67")),
        row("100", "", slide(0, 120, 83, "83")),
        row("120", "", slide(0, 120, 100, "100")),
    ];
    let nc = [
        row(
            "Mode",
            cinder_ui::nc::MODES[1].1,
            words(&cinder_ui::nc::MODES.map(|m| m.0), 1),
        ),
        row(
            "Your earphones",
            "The plug cannot say which model it is, so pick yours.",
            words(&cinder_ui::nc::MODELS.map(|m| m.0), 0),
        ),
    ];
    let scapes = [
        row(
            "",
            "",
            Kind::Icons(
                [
                    (Glyph::Rain, "Rain"),
                    (Glyph::Storm, "Storm"),
                    (Glyph::Beach, "Beach"),
                    (Glyph::Stream, "Stream"),
                    (Glyph::Wind, "Wind"),
                    (Glyph::Fire, "Fire"),
                    (Glyph::Night, "Night"),
                    (Glyph::Noise, "White"),
                    (Glyph::Noise, "Pink"),
                    (Glyph::Noise, "Dark"),
                ]
                .map(|(g, n)| (g, n.to_string()))
                .into(),
                Some(0),
            ),
        ),
        row(
            "Playing over the music. Tap it again to stop.",
            "",
            Kind::Note,
        ),
        row(
            "On its own",
            "While nothing plays",
            slide(0, 20, 12, "60 %"),
        ),
        row("With music", "", slide(0, 20, 6, "30 %")),
    ];
    // Sound ▸ Presets (`cinder-app5/src/presets.rs`): one in use, and none yet.
    let tiles = |all: &[(&str, &str)], on| {
        let own = |t: &(&str, &str)| (None, t.0.to_string(), t.1.to_string());
        row("", "", Kind::Tiles(all.iter().map(own).collect(), on))
    };
    let button = |label: &str, chip| row(label, "", Kind::Button(chip));
    let side = |at, sub: &str| {
        [
            row(
                "Compare",
                "Two sounds: change one, then switch while you listen",
                words(&["A", "B"], at),
            ),
            row("Copy A to B", sub, Kind::Act(false)),
            row(
                "Keep the jack’s settings too",
                "DAC EQ, mono and the linear amplifier",
                Kind::Toggle(false),
            ),
        ]
    };
    let mut presets = vec![
        tiles(
            &[
                ("Train", "ClearAudio+"),
                ("Home", "Rock, Vinyl"),
                ("Late", "Your own, Normaliser"),
            ],
            Some(0),
        ),
        row(
            "Remember for this album",
            "The Midnight Organ Fight",
            Kind::Toggle(true),
        ),
    ];
    presets.extend(side(0, "B starts as A, to change one thing and compare"));
    presets.push(row("Rename", "Train", Kind::Act(false)));
    presets.push(row("Delete", "Tap again to delete", Kind::Act(true)));
    let mut presets_new = vec![
        tiles(
            &[("Train", "ClearAudio+"), ("As it is now", "Not saved")],
            Some(1),
        ),
        button("Save this sound", Chip::On),
    ];
    presets_new.extend(side(0, "B starts as A, to change one thing and compare"));
    let mut presets_none = vec![
        row(
            "No presets yet",
            "A preset keeps your sound settings under one name",
            Kind::Hero(Glyph::Sound),
        ),
        button("Save this sound", Chip::On),
    ];
    presets_none.extend(side(0, "They are the same now"));
    let quality = [
        row(
            "Codec",
            "The best your headphones support",
            words(
                &["Best", "LDAC", "aptX HD", "aptX", "AAC", "SBC XQ", "SBC"],
                1,
            ),
        ),
        row(
            "LDAC quality",
            "kbps. Auto follows the signal",
            words(&["Auto", "990", "660", "330"], 0),
        ),
        row(
            "Use Enhanced Mode",
            "The buttons set the headphones’ own level",
            Kind::Toggle(true),
        ),
        row(
            "Fine volume",
            "Splits one press of the headphones’ own steps into half decibels",
            words(&["Off", "1 dB", "2 dB", "3 dB"], 2),
        ),
    ];
    // The smart playlist's rules, with a new one's name row (`cinder-app5/src/smart.rs`).
    let rules = [
        row(
            "37 songs match",
            "It keeps itself up to date",
            Kind::Hero(cinder_ui::set5::Glyph::Rules),
        ),
        row(
            "Added",
            "",
            words(&["Any", "7 days", "30 days", "90 days", "Year"], 2),
        ),
        row("Rating", "", words(&["Any", "2+", "3+", "4+", "5"], 3)),
        row(
            "Played",
            "",
            words(&["Any", "Recent", "Not lately", "Never"], 0),
        ),
        row(
            "Format",
            "",
            words(&["Any", "FLAC", "MP3", "M4A", "Hi-Res"], 0),
        ),
        row(
            "Sort",
            "",
            words(&["Title", "Plays", "Played", "Rating", "Added"], 4),
        ),
        row("Name", "", nav("Smart playlist")),
        row("Play", "", Kind::Button(Chip::On)),
        row("Save", "", Kind::Button(Chip::Off)),
    ];
    // System ▸ Updates, one state each (cinder-app5/src/updates.rs).
    let hero = |l: &str, s: &str| row(l, s, Kind::Hero(Glyph::System));
    let auto = row(
        "Check when Wi-Fi connects",
        "Looks for a newer Cinder each time the player joins a network",
        Kind::Toggle(false),
    );
    let btn = |l: &str, c: Chip| row(l, "", Kind::Button(c));
    use cinder_ui::parts5::Chip::{Asking, Off, On};
    let facts = |last: &str| {
        vec![
            auto.clone(),
            row("THIS PLAYER", "", Kind::Sec),
            row("Installed", "", Kind::Info("0.5.0".into())),
            row("Channel", "", Kind::Info("Stable".into())),
            row("Last checked", "", Kind::Info(last.into())),
        ]
    };
    let page = |top: Vec<cinder_ui::set5::Row>, last: &str| {
        let mut v = top;
        v.extend(facts(last));
        v
    };
    let ready = || {
        hero(
            "Cinder 0.5.1 is ready",
            "You have 0.5.0. About 34 MB over Wi-Fi",
        )
    };
    let upd_now = page(
        vec![
            hero("Cinder 0.5.0", "The newest. Checked today over Wi-Fi"),
            btn("Check now", Off),
        ],
        "14:32",
    );
    let upd_ready = page(vec![ready(), btn("Install", On)], "14:32");
    let upd_ask = page(vec![ready(), btn("Tap again to install", Asking)], "14:32");
    let upd_going = page(
        vec![
            hero(
                "Downloading Cinder 0.5.1…",
                "Then the player restarts to install it. Keep it on",
            ),
            row("Downloaded", "", Kind::Bar("12 of 34 MB".into(), vec![35])),
        ],
        "14:32",
    );
    let upd_failed = page(
        vec![
            hero(
                "Cinder 0.5.1 did not install",
                "Nothing on the player changed",
            ),
            btn("Try again", On),
        ],
        "14:32",
    );
    let upd_low = page(
        vec![
            hero("Charge first", "Updating needs 30 % or a cable. Now 18 %"),
            btn("Install", Off),
        ],
        "14:32",
    );
    // The first start, Places ▸ Help and About (cinder-app5/src/prefs.rs, W6).
    let tip = |l: &str, s: &str| row(l, s, Kind::Info(String::new()));
    let two = |a: &str, b: &str| vec![a.to_string(), b.to_string()];
    let welcome = [
        row(
            "Your music, 4,985 songs",
            "Found on the player and the SD card",
            Kind::Hero(Glyph::Library),
        ),
        row(
            "Size",
            "Change it any time in Settings",
            Kind::Pick(two("Big", "Huge"), usize::from(bar)),
        ),
        row(
            "Theme",
            "",
            Kind::Pick(vec!["Day".into(), "Night".into(), "Auto".into()], 0),
        ),
        row("FOUR THINGS TO KNOW", "", Kind::Sec),
        tip("Back", "Swipe in from the left edge"),
        tip("Now Playing", "Tap the clock"),
        tip("Shelf", "Swipe up: what you set aside, and your pins"),
        tip("Quick panel", "Pull down from the top"),
        btn("Start", On),
    ];
    let help = [
        tip("Back", "Swipe in from the left edge"),
        tip("Now Playing", "Tap the clock, or the bar at the foot"),
        tip("Shelf", "Swipe up from the bottom edge"),
        tip("Quick panel", "Pull down from the top edge"),
        tip(
            "Queue a song",
            "Swipe its row right for Up Next, left to play it next",
        ),
        tip(
            "Visualiser",
            "Tap the cover; swipe for the next style, hold to choose",
        ),
        row(
            "First start",
            "The welcome page again",
            Kind::Nav(String::new()),
        ),
    ];
    let about = [
        hero("Cinder 0.5.0-dev", "Build 7be7bdd"),
        row("Installed on", "", Kind::Info("Sony stock".into())),
        row("Songs", "", Kind::Info("4,985".into())),
    ];
    let tag = if bar { "huge" } else { "big" };
    for (name, title, rows) in [
        ("updates", "Updates", &upd_now[..]),
        ("updates-ready", "Updates", &upd_ready[..]),
        ("updates-ask", "Updates", &upd_ask[..]),
        ("updates-going", "Updates", &upd_going[..]),
        ("updates-failed", "Updates", &upd_failed[..]),
        ("updates-low", "Updates", &upd_low[..]),
        ("welcome", "Welcome", &welcome[..]),
        ("help", "Help", &help[..]),
        ("about", "About", &about[..]),
        ("settings", "Settings", &groups[..]),
        ("sound", "Sound", &sound[..]),
        ("presets", "Presets", &presets[..]),
        ("presets-new", "Presets", &presets_new[..]),
        ("presets-none", "Presets", &presets_none[..]),
        ("eq", "Equalizer", &eq[..]),
        ("eqs", "Equalizers", &eqs[..]),
        ("dac-eq", "DAC EQ", &dac[..]),
        ("vol-curve", "Volume curve", &curve[..]),
        ("nc", "Noise cancelling", &nc[..]),
        ("scapes", "Soundscapes", &scapes[..]),
        ("bluetooth", "Bluetooth", &bt[..]),
        ("bt-quality", "Sound quality", &quality[..]),
        ("wifi", "Wi-Fi", &wifi[..]),
        ("wifi-off", "Wi-Fi", &wifi_off[..]),
        ("netradio", "Internet radio", &netradio[..]),
        ("radio-found", "Stations", &radio_found[..]),
        ("speakers", "Speakers", &speakers[..]),
        ("servers", "Media servers", &servers[..]),
        ("servers-none", "Media servers", &servers_none[..]),
        ("server-folder", "NAS", &server_folder[..]),
        ("books", "Audiobooks", &books[..]),
        ("books-empty", "Audiobooks", &books_empty[..]),
        ("fm", "FM radio", &fm_on[..]),
        ("fm-off", "FM radio", &fm_off[..]),
        ("fm-scan", "FM radio", &fm_scan[..]),
        ("wifi-networks", "Networks", &networks[..]),
        ("wifi-options", "Wi-Fi options", &wifi_options[..]),
        ("usbdac", "USB-DAC", &usbdac[..]),
        ("usbdac-ready", "USB-DAC", &usbdac_ready[..]),
        ("usbdac-bt", "USB-DAC", &usbdac_bt[..]),
        ("receiver", "Receiver", &receiver_off[..]),
        ("receiver-wait", "Receiver", &receiver_wait[..]),
        ("receiver-pair", "Receiver", &receiver_pair[..]),
        ("receiver-play", "Receiver", &receiver_play[..]),
        ("look", "Look", &look[..]),
        ("viz", "Visualiser", &viz[..]),
        ("adjust", "Adjust", &adjust[..]),
        ("power", "Power", &power[..]),
        ("clock", "Clock and alarm", &clock[..]),
        ("controls", "Controls", &controls[..]),
        ("database", "Database", &database[..]),
        ("library", "Library", &library[..]),
        ("storage", "Storage", &storage[..]),
        ("usb", "USB storage", &usb[..]),
        ("system", "System", &system[..]),
        ("rules", "Smart playlist", &rules[..]),
    ] {
        if name == "eq" {
            save_png(&eq_page(), &format!("v5/{id}-{name}-{tag}"));
            continue;
        }
        let mut c = Canvas::new();
        c.fill(t.bg);
        cinder_ui::scale::set_big_bar(bar);
        cinder_ui::chrome::status_bar5(
            &mut c,
            t,
            f,
            np.clock,
            np.badge,
            np.battery,
            None,
            Some(""),
        );
        cinder_ui::scale::set_big_bar(false);
        let l = match name {
            "settings" | "welcome" | "help" | "about" | "look" | "viz" | "adjust" | "power"
            | "clock" | "controls" | "database" | "library" | "storage" | "system" => {
                set5::settings(f, t, size, rows)
            }
            _ if name.starts_with("updates") => set5::settings(f, t, size, rows),
            _ => set5::lay(f, t, size, rows),
        };
        let none = Default::default();
        set5::render(&mut c, t, f, &none, size, title, rows, &l, 0, &now);
        stat(&mut c, t, f, np, size);
        save_png(&c, &format!("v5/{id}-{name}-{tag}"));
    }
}

/// The visualiser on Now Playing (owner 12-08): in the cover's box, over the dimmed cover, with
/// the style's name fading in, a sample style, Night's small-cover band, and the chooser sheet.
fn viz_np(id: &str, t: &Theme, f: &FontSet, size: np5::Size, bar: bool) {
    use cinder_ui::np5::viz;
    use cinder_ui::sheet5::viz::Demo;
    let tag = if bar { "huge" } else { "big" };
    let demo = Demo::at(1.3);
    let sig = demo.signal();
    let scene = |kind: u8, over: bool, small: bool| {
        let mut np = np5::sample();
        np.viz_size = if over { viz::OVER } else { viz::ON };
        np.viz_kind = kind;
        np.viz_levels = Some(demo.levels());
        np.viz_peaks = Some(demo.peaks());
        np.viz_sig = Some(&sig);
        let mut c = Canvas::new();
        c.fill(t.bg);
        cinder_ui::scale::set_big_bar(bar);
        cinder_ui::chrome::status_bar5(
            &mut c,
            t,
            f,
            np.clock,
            np.badge,
            np.battery,
            None,
            Some(""),
        );
        cinder_ui::scale::set_big_bar(false);
        let v = np5::Shown {
            small,
            ..np5::shown(size, np5::Cover::BySize)
        };
        np5::render(&mut c, t, f, &np, v, &np5::Tool::DEFAULT);
        (c, v)
    };
    let (c, _) = scene(0, false, false);
    save_png(&c, &format!("v5/{id}-viz-np-{tag}"));
    let (c, _) = scene(1, true, false);
    save_png(&c, &format!("v5/{id}-viz-over-{tag}"));
    let (mut c, v) = scene(12, false, false);
    viz::render_label(&mut c, t, f, v, 12, 255);
    save_png(&c, &format!("v5/{id}-viz-label-{tag}"));
    let (c, _) = scene(8, false, false);
    save_png(&c, &format!("v5/{id}-viz-scope-{tag}"));
    let (mut c, v) = scene(3, false, true);
    viz::render_label(&mut c, t, f, v, 3, 255);
    save_png(&c, &format!("v5/{id}-viz-small-{tag}"));
    let end = cinder_ui::sheet5::viz::max_scroll();
    for (name, sel, over, scroll) in [("sheet", 3, true, end), ("sheet-cover", 0, false, 0)] {
        let (mut c, _) = scene(2, false, false);
        cinder_ui::sheet5::viz::draw(&mut c, t, f, size, sel, over, (scroll, 1.3));
        save_png(&c, &format!("v5/{id}-viz-{name}-{tag}"));
    }
}

/// Look ▸ Theme and Look ▸ Colours (T1), a theme on trial over Now Playing, and why one did not
/// load.
#[allow(clippy::too_many_arguments)]
fn themes(
    id: &str,
    t: &Theme,
    f: &FontSet,
    np: &NowPlaying,
    size: np5::Size,
    bar: bool,
    np_c: &Canvas,
) {
    use cinder_ui::set5::{self, Kind, Row};
    use cinder_ui::theme5::{self, Mini, Swatch};
    use cinder_ui::{look, palette};
    let tag = if bar { "huge" } else { "big" };
    let pals = palette::builtins();
    let day = |k: cinder_ui::theme::Tokens| k.theme(false, cinder_ui::theme::Accent::Amber);
    let mut minis: Vec<Mini> = look::builtins()
        .iter()
        .map(|d| Mini {
            name: d.name.clone(),
            look: day(d.own_tokens(&pals).0),
            play: d.play,
            sizes: d.sizes.clone(),
            crop: d.np[0],
            refused: false,
        })
        .collect();
    minis.push(Mini {
        name: "Neon Grid".into(),
        look: *t,
        play: Default::default(),
        sizes: Default::default(),
        crop: false,
        refused: true,
    });
    let mut tiles = vec![
        Swatch {
            name: "Theme’s own".into(),
            look: day(cinder_ui::theme::CINDER),
        },
        Swatch {
            name: "Cinder".into(),
            look: day(cinder_ui::theme::CINDER),
        },
    ];
    tiles.extend(pals.iter().map(|p| Swatch {
        name: p.name.clone(),
        look: day(p.tokens),
    }));
    let row = |label: &str, sub: &str, kind| Row {
        label: label.into(),
        sub: sub.into(),
        kind,
    };
    let note = |s: &str| row(s, "", Kind::Note);
    let site =
        "To change every colour, the letters, the shapes and where things sit, use Cinder Themes \
                in a computer’s browser: superwilso.github.io/cinder-themes";
    let grid = cinder_ui::accent5::grid(&cinder_ui::theme::CINDER);
    let pages: [(&str, &str, Vec<Row>); 3] = [
        (
            "accent",
            "Accent",
            vec![row(
                "Your accent",
                "Songs, buttons, switches and bars",
                Kind::Accents(
                    grid.iter().map(|&g| cinder_ui::theme::rgb(g)).collect(),
                    Some(23),
                ),
            )],
        ),
        (
            "themes",
            "Theme",
            vec![
                row("", "", Kind::Themes(minis, 0)),
                row(
                    "Adjust",
                    "Now Playing’s switches for this theme",
                    Kind::Nav("Cinder".into()),
                ),
                note("Copy theme folders to cinder_themes on the player: each holds a theme.conf."),
                note(site),
            ],
        ),
        (
            "colours",
            "Colours",
            vec![
                row("", "", Kind::Swatches(tiles, 0)),
                row(
                    "This palette sets its own accent",
                    "",
                    Kind::Pick(vec!["Keep its own".into(), "Use mine".into()], 1),
                ),
                row(
                    "Accent",
                    "The last dot opens every colour",
                    Kind::Colours(
                        (cinder_ui::theme::Accent::ALL
                            .map(|a| a.swatch(false))
                            .into_iter())
                        .chain([cinder_ui::theme::rgb(0xef6dc9)])
                        .collect(),
                        6,
                    ),
                ),
                row(
                    "Not loaded",
                    "day.faint on day.bg: contrast 1.9, needs 3.0",
                    Kind::Info("neon.palette".into()),
                ),
                note("Copy .palette files to cinder_palettes on the player."),
                note(site),
            ],
        ),
    ];
    let now = cinder_ui::lib5::Playing {
        id: None,
        title: np.title,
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
    // The Accent page wears the colour picked on it.
    let mine = grid[23];
    let worn = cinder_ui::accent5::wear(&cinder_ui::theme::CINDER, mine);
    let worn = Theme {
        style: t.style,
        ..worn.theme(false, Default::default())
    };
    for (name, title, rows) in pages {
        let t = if name == "accent" { &worn } else { t };
        let mut c = Canvas::new();
        c.fill(t.bg);
        cinder_ui::scale::set_big_bar(bar);
        cinder_ui::chrome::status_bar5(
            &mut c,
            t,
            f,
            np.clock,
            np.badge,
            np.battery,
            None,
            Some(""),
        );
        cinder_ui::scale::set_big_bar(false);
        let l = set5::settings(f, t, size, &rows);
        set5::render(
            &mut c,
            t,
            f,
            &Default::default(),
            size,
            title,
            &rows,
            &l,
            0,
            &now,
        );
        stat(&mut c, t, f, np, size);
        save_png(&c, &format!("v5/{id}-{name}-{tag}"));
    }
    let mut c = Canvas::new();
    c.buf.copy_from_slice(&np_c.buf);
    theme5::trial(&mut c, t, f, size, "Paper Soft", "Goes back in 12 s");
    save_png(&c, &format!("v5/{id}-trial-{tag}"));
    {
        let mut c = Canvas::new();
        c.buf.copy_from_slice(&np_c.buf);
        let info = |label: &str| row(label, "", Kind::Info(String::new()));
        let mut rows: Vec<Row> = [
            "line 3: `row` wants rule | card | plain | mono, got `cards`",
            "colours: day.faint on day.bg: contrast 1.9, needs 3.0",
            "cinder_themes/neon-grid/theme.conf",
        ]
        .map(info)
        .into();
        rows[2].sub = "Fix it on a computer".into();
        let l = set5::lay_tight(f, t, size, &rows);
        cinder_ui::sheet5::rows(
            &mut c,
            t,
            f,
            size,
            ("", "Neon Grid did not load", "Close"),
            &rows,
            &l,
        );
        save_png(&c, &format!("v5/{id}-refused-{tag}"));
    }
}

/// Synced lyrics, a line being sung.
fn lyrics(id: &str, t: &Theme, f: &FontSet, np: &NowPlaying, size: np5::Size, bar: bool) {
    use cinder_ui::{lyr5, lyrics};
    let words = [
        "Hold the light a little longer",
        "Count the windows going by",
        "Every street has got a story and most of them are mine",
        "",
        "Rain upon the platform roof",
        "Nobody is asking why",
        "Hold the light a little longer",
        "Till the last train leaves the line",
    ];
    let lines = words.iter().enumerate().map(|(i, s)| lyrics::Line {
        at_ms: Some(i as u32 * 1000),
        text: s.to_string(),
    });
    let l = lyrics::Lyrics {
        lines: lines.collect(),
    };
    let now = cinder_ui::lib5::Playing {
        id: None,
        title: np.title,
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
    let laid = lyr5::lay(f, t, size, &l);
    let mut c = Canvas::new();
    c.fill(t.bg);
    cinder_ui::scale::set_big_bar(bar);
    cinder_ui::chrome::status_bar5(&mut c, t, f, np.clock, np.badge, np.battery, None, Some(""));
    cinder_ui::scale::set_big_bar(false);
    let none = Default::default();
    lyr5::render(&mut c, t, f, &none, size, Some(&laid), Some(2), 0, &now);
    stat(&mut c, t, f, np, size);
    let tag = if bar { "huge" } else { "big" };
    save_png(&c, &format!("v5/{id}-lyrics-{tag}"));
}

/// The lock screen, the quick panel, the power menu.
fn overlays(
    id: &str,
    t: &Theme,
    f: &FontSet,
    np: &NowPlaying,
    size: np5::Size,
    np_c: &Canvas,
    lock: &dyn Fn() -> Canvas,
) {
    use cinder_ui::set5::{self, Kind, Row};
    use cinder_ui::sheet5;
    let row = |label: &str, kind| Row {
        label: label.into(),
        sub: String::new(),
        kind,
    };
    let sleep = ["Off", "15", "30", "45", "60", "Song end"];
    let sleep = Kind::Pick(sleep.map(String::from).into(), 2);
    let quick = [
        row("Brightness", Kind::Steps(5, 3)),
        row("Night", Kind::Toggle(false)),
        row("Sleep timer", sleep),
        Row {
            sub: "WH-1000XM5".into(),
            ..row("Bluetooth", Kind::Door(true))
        },
        Row {
            sub: "Home".into(),
            ..row("Wi-Fi", Kind::Door(true))
        },
    ];
    let power = [
        row("Power off", Kind::Choice(cinder_ui::set5::Glyph::Power)),
        row("Restart", Kind::Choice(cinder_ui::set5::Glyph::System)),
        row("Screen off", Kind::Choice(cinder_ui::set5::Glyph::Night)),
    ];
    let huge = size == np5::Size::Huge;
    let tag = if huge { "huge" } else { "big" };
    let copy = || {
        let mut c = Canvas::new();
        c.buf.copy_from_slice(&np_c.buf);
        c
    };
    let pick = |w: &[&str], at| Kind::Pick(w.iter().map(|s| s.to_string()).collect(), at);
    let layout = [
        row("Layout", pick(&["List", "Compact", "Grid"], 2)),
        row("Across", pick(&["1", "2", "3", "4", "5"], 2)),
    ];
    // A computer was plugged in (`cinder-app5/src/usb.rs`).
    let ask_row = |label: &str, sub: &str, g| cinder_ui::set5::Row {
        label: label.into(),
        sub: sub.into(),
        kind: Kind::Choice(g),
    };
    let ask = [
        ask_row(
            "Use as USB storage",
            "Music pauses while the computer has the drives",
            cinder_ui::set5::Glyph::Usb,
        ),
        ask_row(
            "Charge only",
            "Keep listening",
            cinder_ui::set5::Glyph::Power,
        ),
    ];
    for (name, head, rows) in [
        (
            "usb-ask",
            ("", "A computer is connected", "Close"),
            &ask[..],
        ),
        ("quick", ("", "Quick panel", "Close"), &quick[..]),
        ("power-menu", ("", "Power", "Close"), &power[..]),
        ("lib-layout", ("SONGS", "Layout", "Done"), &layout[..]),
    ] {
        let mut c = copy();
        let l = set5::lay_tight(f, t, size, rows);
        sheet5::rows(&mut c, t, f, size, head, rows, &l);
        save_png(&c, &format!("v5/{id}-{name}-{tag}"));
    }
    {
        use cinder_ui::shelf5;
        let full = shelf5::sample();
        let edit = shelf5::Shelf {
            edit: true,
            ..shelf5::sample()
        };
        let new = shelf5::Shelf {
            here: full.here,
            ..Default::default()
        };
        for (name, s) in [("shelf", &full), ("shelf-edit", &edit), ("shelf-new", &new)] {
            let mut c = copy();
            shelf5::render(&mut c, t, f, &Default::default(), size, s);
            save_png(&c, &format!("v5/{id}-{name}-{tag}"));
        }
    }
    save_png(&lock(), &format!("v5/{id}-lock-{tag}"));
    let mut c = copy();
    cinder_ui::overlay::volume5(&mut c, t, f, 64, None);
    save_png(&c, &format!("v5/{id}-volume-{tag}"));
    let mut c = copy();
    cinder_ui::overlay::volume5(&mut c, t, f, 64, Some(-3));
    save_png(&c, &format!("v5/{id}-volume-fine-{tag}"));
    charge(id, t, f, np, size);
    links(id, t, f, np, size);
}

/// The link icon in every state, one strip a row: Now Playing's bar, a page header and the bar of
/// Look ▸ Top bar. Then Now Playing with it, loading, and the sleep timer running.
fn links(id: &str, t: &Theme, f: &FontSet, np: &NowPlaying, size: np5::Size) {
    use cinder_ui::chrome::{set_link, status_bar5, Radio::*};
    let huge = size == np5::Size::Huge;
    let tag = if huge { "huge" } else { "big" };
    let states = [
        (Linked, Linked, None),
        (Linked, On, Some(0.3)),
        (On, Linked, None),
        (Linked, Off, None),
        (On, Off, Some(0.3)),
        (Off, Linked, None),
        (Off, Off, Some(0.3)),
    ];
    let mut all = Canvas::new();
    all.fill(t.bg);
    let h = cinder_ui::chrome::STATUS_H + 70;
    for (i, (bt, wifi, busy)) in states.into_iter().enumerate() {
        set_link(bt, wifi);
        let mut c = Canvas::new();
        c.fill(t.bg);
        cinder_ui::scale::set_big_bar(huge);
        let sleep = ["45m", ""][i % 2];
        status_bar5(
            &mut c,
            t,
            f,
            np.clock,
            np.badge,
            np.battery,
            busy,
            Some(sleep),
        );
        cinder_ui::scale::set_big_bar(false);
        let (w, bar) = (cinder_ui::canvas::W, cinder_ui::chrome::STATUS_H as usize);
        let at = i * h as usize * w;
        all.buf[at..at + bar * w].copy_from_slice(&c.buf[..bar * w]);
        c.fill(t.bg);
        cinder_ui::lib5::header(&mut c, t, f, size, "Sound quality");
        stat_busy(&mut c, t, f, np, size, busy);
        let at = at + bar * w;
        all.buf[at..at + 68 * w].copy_from_slice(&c.buf[..68 * w]);
    }
    save_png(&all, &format!("v5/{id}-link-states-{tag}"));

    set_link(Linked, Linked);
    for top in [false, true] {
        cinder_ui::lib5::set_top_bar(top);
        let mut c = Canvas::new();
        c.fill(t.bg);
        cinder_ui::scale::set_big_bar(huge);
        let words = ["45m", "END"][usize::from(top)];
        status_bar5(
            &mut c,
            t,
            f,
            np.clock,
            np.badge,
            np.battery,
            Some(0.3),
            Some(words),
        );
        let v = np5::shown(size, np5::Cover::BySize);
        np5::render(&mut c, t, f, np, v, &np5::Tool::DEFAULT);
        cinder_ui::scale::set_big_bar(false);
        let name = ["link-np", "link-topbar"][usize::from(top)];
        save_png(&c, &format!("v5/{id}-{name}-{tag}"));
    }
    cinder_ui::lib5::set_top_bar(false);
    set_link(Off, Off);
}

/// The bolt: Now Playing charging (lit half), a Settings header held by Battery care, the lock
/// screen full.
fn charge(id: &str, t: &Theme, f: &FontSet, np: &NowPlaying, size: np5::Size) {
    use cinder_ui::chrome::{set_charge, Charge};
    use cinder_ui::{lock5, set5};
    let huge = size == np5::Size::Huge;
    let tag = if huge { "huge" } else { "big" };
    let fresh = || {
        let mut c = Canvas::new();
        c.fill(t.bg);
        cinder_ui::scale::set_big_bar(huge);
        c
    };
    set_charge(Charge::Charging, false);
    let mut c = fresh();
    cinder_ui::chrome::status_bar5(&mut c, t, f, np.clock, np.badge, np.battery, None, Some(""));
    let v = np5::shown(size, np5::Cover::BySize);
    np5::render(&mut c, t, f, np, v, &np5::Tool::DEFAULT);
    save_png(&c, &format!("v5/{id}-charge-np-{tag}"));

    set_charge(Charge::Held, false);
    let mut c = fresh();
    cinder_ui::scale::set_big_bar(false);
    let rows = [set5::Row {
        label: "Battery".into(),
        sub: String::new(),
        kind: set5::Kind::Info("90 %, held there by Battery care".into()),
    }];
    let now = cinder_ui::lib5::Playing {
        id: None,
        title: np.title,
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
    let l = set5::settings(f, t, size, &rows);
    set5::render(
        &mut c,
        t,
        f,
        &Default::default(),
        size,
        "Power",
        &rows,
        &l,
        0,
        &now,
    );
    stat(&mut c, t, f, np, size);
    save_png(&c, &format!("v5/{id}-charge-header-{tag}"));

    set_charge(Charge::Full, false);
    let mut c = fresh();
    cinder_ui::chrome::set_no_clock(true);
    cinder_ui::chrome::status_bar5(&mut c, t, f, np.clock, np.badge, 100, None, Some(""));
    cinder_ui::chrome::set_no_clock(false);
    cinder_ui::scale::set_big_bar(false);
    let np = cinder_ui::now_playing::NowPlaying {
        date: "Saturday 6 December",
        art: "kind",
        ..*np
    };
    let song = lock5::Song {
        now: &np,
        place: Default::default(),
        album: 0,
        cover: None,
    };
    lock5::render(&mut c, t, f, &Default::default(), size, &song);
    save_png(&c, &format!("v5/{id}-charge-lock-{tag}"));
    set_charge(Charge::None, false);
}

/// `--check-theme`'s speed budget: ms a frame of Now Playing and the Songs list, at Big and
/// Huge, with `d` in use and its colours. The best of five rounds: the one the host disturbed
/// least.
pub fn frame_ms(d: cinder_ui::look::DataLook) -> f64 {
    use cinder_ui::lib5::{self, Order, State, View};
    let f = FontSet::load();
    let tokens = d.colours.unwrap_or(cinder_ui::theme::CINDER);
    cinder_ui::look::set_active(d);
    let mut t = tokens.theme(false, cinder_ui::theme::Accent::Amber);
    t.style = cinder_ui::style::Style::Data;
    let np = np5::sample();
    let mut lib = cinder_ui::model::Library::sample();
    lib.prepare_order();
    let mut st = State::default();
    st.set_view(View::Songs);
    st.search = true;
    let src = lib5::Src {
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
    let rows = Order::default().update(&src, &st).to_vec();
    let first = &lib.songs[rows[0]];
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
    // As the app: the cover comes baked at its edge, never drawn from scratch each frame.
    let baked = [np5::Size::Big, np5::Size::Huge].map(|size| {
        let e = np5::cover_edge(np5::shown(size, np5::Cover::BySize));
        (size, cinder_ui::art::gradient_image(&t, e, e, np.art, 1.0))
    });
    let mut best = f64::MAX;
    for _ in 0..5 {
        let t0 = std::time::Instant::now();
        for (size, img) in &baked {
            let (size, v) = (*size, np5::shown(*size, np5::Cover::BySize));
            let np = NowPlaying {
                art_full: Some(img),
                ..np
            };
            for _ in 0..4 {
                let mut c = Canvas::new();
                cinder_ui::look::clear_page(&mut c, &t, 0, cinder_ui::canvas::H as i32);
                np5::render(&mut c, &t, &f, &np, v, &np5::Tool::DEFAULT);
                lib5::render(&mut c, &t, &f, &src, &rows, &st, size, &now);
            }
        }
        best = best.min(t0.elapsed().as_secs_f64() * 1000.0 / 8.0);
    }
    cinder_ui::look::set_active(cinder_ui::look::DataLook::default());
    best
}

/// Cinder's frame and `d`'s, in ms: [`frame_ms`] of each, alternating (the other first on every
/// second round) over `ROUNDS` rounds, and the median of each side. A host that slows down or
/// speeds up for a while moves both sides together, so the ratio holds still.
pub fn compare_ms(d: &cinder_ui::look::DataLook) -> (f64, f64) {
    const ROUNDS: usize = 7;
    let (mut ours, mut theirs) = (Vec::new(), Vec::new());
    for i in 0..ROUNDS {
        if i % 2 == 0 {
            ours.push(frame_ms(Default::default()));
            theirs.push(frame_ms(d.clone()));
        } else {
            theirs.push(frame_ms(d.clone()));
            ours.push(frame_ms(Default::default()));
        }
    }
    let median = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    (median(&mut ours), median(&mut theirs))
}
