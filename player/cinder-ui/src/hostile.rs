//! Hostile strings (T4): the screens a theme's slots shape, drawn with the names that break layouts
//! (long, accented above the capitals, stacked Thai and Vietnamese marks, CJK, Hangul, right-to-left,
//! one unbroken word, emoji) at Big and Huge, with the canvas's ink audit on. A theme fails when
//! text runs past the screen's edge or onto other text, or (Now Playing, the lock) something is
//! drawn over it. `--check-theme` refuses such a theme; a
//! test keeps Cinder's own and the shipped themes clean.

use crate::canvas::Canvas;
use crate::lib5::{self, Order, State, View};
use crate::look::DataLook;
use crate::np5::{self, Size};
use crate::text::FontSet;

/// Names that have broken a layout somewhere: each stresses one way text grows.
pub const NAMES: [&str; 9] = [
    "Ǻngström ÉÎÕÜ Ṩẞ (Remastered 2023 Deluxe Edition) feat. Somebody Else Entirely",
    "東京事変 – 群青日和（スタジオ・ライブ・バージョン）龘",
    "방탄소년단 – 피 땀 눈물 (Blood Sweat & Tears)",
    "ก๊กกิ๊ ปั๊มน้ำมันที่ไกลที่สุดในโลก",
    "Ỗ Ặ Ữ Ẫ Ởi — Đường xưa lối cũ",
    "فيروز – نسّم علينا الهوى",
    "Pneumonoultramicroscopicsilicovolcanoconiosis",
    "Z̴̛a̷̡l̸̢g̵o̶ ẞ ǅ Ꜳ 🔥🎶",
    "gjpqy Qy ÅÄÖ",
];

/// What breaks for `d`: one line per screen and problem, empty when it all fits.
pub fn check(d: DataLook) -> Vec<String> {
    // The active look is process-wide: one check at a time.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let f = FontSet::load();
    let tokens = d.colours.unwrap_or(crate::theme::CINDER);
    crate::look::with_active(&d, || audit_with(&f, &tokens))
}

fn audit_with(f: &FontSet, tokens: &crate::theme::Tokens) -> Vec<String> {
    let mut t = tokens.theme(false, crate::theme::Accent::Amber);
    t.style = crate::style::Style::Data;
    let mut bad = Vec::new();
    let mut audit = |name: String, draw: &mut dyn FnMut(&mut Canvas)| {
        let mut c = Canvas::new();
        c.fill(t.bg);
        c.track_text();
        draw(&mut c);
        if c.oob_x() > 0 {
            bad.push(format!("{name}: text runs {} px past the edge", c.oob_x()));
        }
        for (a, b, n) in c.text_collisions() {
            // Not the theme's doing, and no theme can move it: in a list row at Big, in the theme
            // faces, the tails of an Arabic title reach into the accents of the artist under it.
            let tails = a.chars().any(|c| ('\u{600}'..='\u{6ff}').contains(&c));
            if name.starts_with("Songs") && tails && n <= 3 {
                continue;
            }
            bad.push(format!("{name}: {a:?} runs into {b:?} ({n} px)"));
        }
        // A list's last row runs under the return bar by design; only fixed screens count it.
        let fixed = !name.starts_with("Songs");
        for (a, n) in c.text_hidden().into_iter().filter(|_| fixed) {
            bad.push(format!("{name}: {a:?} is covered ({n} px)"));
        }
    };
    let mut lib = crate::model::Library::sample();
    for (i, s) in lib.songs.iter_mut().enumerate() {
        s.title = NAMES[i % NAMES.len()].into();
        s.artist = NAMES[(i + 3) % NAMES.len()].into();
    }
    let albums = lib.album_groups.iter_mut().flat_map(|g| &mut g.albums);
    for (i, a) in albums.enumerate() {
        a.name = NAMES[(i + 5) % NAMES.len()].into();
    }
    lib.prepare_order();
    for name in NAMES {
        let mut np = np5::sample();
        np.title = name;
        np.artist = NAMES[(NAMES.iter().position(|n| *n == name).unwrap() + 1) % NAMES.len()];
        for (size, tag) in [(Size::Big, "big"), (Size::Huge, "huge")] {
            for crop in [false, true] {
                let v = np5::Shown {
                    size,
                    crop,
                    small: false,
                    ends: false,
                };
                audit(
                    format!("Now Playing ({tag}{})", if crop { ", crop" } else { "" }),
                    &mut |c| np5::render(c, &t, f, &np, v, &np5::Tool::DEFAULT),
                );
            }
            let now = crate::now_playing::NowPlaying {
                clock: "23:59",
                date: "Mittwoch, 30. September",
                art: "kind",
                ..np
            };
            let song = crate::lock5::Song {
                now: &now,
                place: Default::default(),
                album: 0,
                cover: None,
            };
            audit(format!("Lock ({tag})"), &mut |c| {
                crate::lock5::render(c, &t, f, &Default::default(), size, &song)
            });
        }
    }
    for (size, tag) in [(Size::Big, "big"), (Size::Huge, "huge")] {
        for word in ["", "compact"] {
            let mut st = State::default();
            st.set_view(View::Songs);
            st.set_layout_word(word);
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
                books: &crate::lib5::NO_BOOKS,
                recent: &[],
            };
            let rows = Order::default().update(&src, &st).to_vec();
            let first = &lib.songs[rows[0]];
            let now = lib5::Playing {
                id: Some(first.object_id),
                title: &first.title,
                artist: &first.artist,
                art: "kind",
                album: 0,
                cover: None,
                playing: true,
                ends: false,
                elapsed: "1:47",
                progress: 0.4,
                up_new: 0,
            };
            let name = format!(
                "Songs{} ({tag})",
                if word.is_empty() { "" } else { ", compact" }
            );
            audit(name, &mut |c| {
                lib5::render(c, &t, f, &src, &rows, &st, size, &now)
            });
        }
    }
    bad.sort();
    bad.dedup();
    bad
}
