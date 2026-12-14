//! Hostile strings (T4): the screens a theme's slots shape, drawn with the names that break layouts
//! (long, accented above the capitals, stacked Thai and Vietnamese marks, CJK, Hangul, right-to-left,
//! one unbroken word, emoji) at Big and Huge, with the canvas's ink audit on. A theme fails when
//! text runs past the screen's edge or onto other text, or (Now Playing, the lock) something is
//! drawn over it. `--check-theme` refuses such a theme; a
//! test keeps Cinder's own and the shipped themes clean.

use cinder_ui::canvas::Canvas;
use cinder_ui::lib5::{self, Order, State, View};
use cinder_ui::look::DataLook;
use cinder_ui::np5::{self, Size};
use cinder_ui::text::FontSet;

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
    let tokens = d.colours.unwrap_or(cinder_ui::theme::CINDER);
    cinder_ui::look::set_active(d);
    let mut t = tokens.theme(false, cinder_ui::theme::Accent::Amber);
    t.style = cinder_ui::style::Style::Data;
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
            bad.push(format!("{name}: {a:?} runs into {b:?} ({n} px)"));
        }
        // A list's last row runs under the return bar by design; only fixed screens count it.
        let fixed = !name.starts_with("Songs");
        for (a, n) in c.text_hidden().into_iter().filter(|_| fixed) {
            bad.push(format!("{name}: {a:?} is covered ({n} px)"));
        }
    };
    let mut lib = cinder_ui::model::Library::sample();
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
                };
                audit(
                    format!("Now Playing ({tag}{})", if crop { ", crop" } else { "" }),
                    &mut |c| np5::render(c, &t, &f, &np, v, &np5::Tool::DEFAULT),
                );
            }
            let song = cinder_ui::lock5::Song {
                title: np.title,
                artist: np.artist,
                art: "kind",
                album: 0,
                cover: None,
            };
            audit(format!("Lock ({tag})"), &mut |c| {
                let none = Default::default();
                let date = "Mittwoch, 30. September";
                cinder_ui::lock5::render(c, &t, &f, &none, size, "23:59", date, &song)
            });
        }
    }
    for (size, tag) in [(Size::Big, "big"), (Size::Huge, "huge")] {
        for word in ["", "compact"] {
            let mut st = State::default();
            st.set_view(View::Songs);
            st.set_layout_word(word);
            let src = lib5::Src {
                lib: &lib,
                thumbs: &Default::default(),
                liked: &Default::default(),
                playlists: &lib.playlists,
                search: true,
                grid: &Default::default(),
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
                elapsed: "1:47",
                progress: 0.4,
            };
            let name = format!(
                "Songs{} ({tag})",
                if word.is_empty() { "" } else { ", compact" }
            );
            audit(name, &mut |c| {
                lib5::render(c, &t, &f, &src, &rows, &st, size, &now)
            });
        }
    }
    cinder_ui::look::set_active(DataLook::default());
    bad.sort();
    bad.dedup();
    bad
}

#[cfg(test)]
mod tests {
    /// Cinder's own look and every shipped theme fit the hostile names.
    #[test]
    fn cinder_and_the_shipped_themes_fit_hostile_names() {
        let _turn = crate::tests::render_turn();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../cinder-ui/themes");
        let mut bad = super::check(Default::default());
        for e in std::fs::read_dir(root).unwrap().flatten() {
            let id = e.file_name().into_string().unwrap();
            let body = std::fs::read_to_string(e.path().join(cinder_ui::look::FILE_NAME)).unwrap();
            let d = cinder_ui::look::DataLook::parse(&id, &body).unwrap();
            bad.extend(super::check(d).into_iter().map(|b| format!("{id}: {b}")));
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Title and artist apart by the contract's reckoning (cap height above the line, a quarter
    /// below), yet "Ǻ" over "gjpqy" touches: the measured check catches what the estimate misses.
    #[test]
    fn accents_on_descenders_are_caught() {
        let _turn = crate::tests::render_turn();
        let body = "name = Tight\nformat = 2\n\
                    layout.big.lock.cover = none\n\
                    layout.big.lock.title = 24,600 size 26\n\
                    layout.big.lock.artist = 24,622 size 19\n";
        let d = cinder_ui::look::DataLook::parse("tight", body).expect("the contract passes it");
        let bad = super::check(d);
        assert!(
            bad.iter()
                .any(|b| b.starts_with("Lock (big)") && b.contains("runs into")),
            "{bad:?}"
        );
    }
}
