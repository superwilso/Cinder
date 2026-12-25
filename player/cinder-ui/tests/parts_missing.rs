//! The v0.5 player with no parts on it: menus are English and the language is not offered. Its own
//! process, because it points `CINDER_PARTS_DIR` somewhere empty (tools/test_parts_files.sh runs it).
#![cfg(not(feature = "bundled-parts"))]

use cinder_ui::i18n::{self, Language};
use cinder_ui::text::{self, FontSet};
use cinder_ui::ui_format;

#[test]
fn without_its_files_a_language_is_english_and_not_offered() {
    let dir = std::env::temp_dir().join(format!("cinder-no-parts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("CINDER_PARTS_DIR", &dir);
    let ticked = dir.join("languages");
    std::fs::write(&ticked, "EN\nZH_CN\n").unwrap();

    assert_eq!(
        i18n::installed(ticked.to_str().unwrap()),
        [Language::English]
    );
    assert!(!Language::SimplifiedChinese.usable());
    let _chinese = i18n::enter(Language::SimplifiedChinese);
    assert_eq!(i18n::text("Settings"), "Settings");
    assert_eq!(ui_format!("Added to {name}", name = "A"), "Added to A");
    // No language font either: a Chinese character takes Sony's fonts, not id 8.
    let fonts = FontSet::load();
    assert_ne!(text::probe_glyph(&fonts, '中'), 8);
    // No shaping library and no script fonts: names are drawn letter after letter, as before.
    #[cfg(feature = "scripts")]
    {
        let st = text::TextStyle {
            fam: text::Family::Sans,
            weight: text::Weight::Regular,
            size: 24.0,
            color: embedded_graphics::pixelcolor::RgbColor::WHITE,
            tracking: 0.0,
        };
        assert!(!text::rtl(&fonts, "אבג", &st));
        let hindi = "हिन्दी";
        assert_eq!(
            text::cuts(&fonts, hindi, &st).count(),
            hindi.chars().count()
        );
    }

    #[cfg(feature = "theme-fonts")]
    theme_faces(&dir);

    std::fs::remove_file(&ticked).unwrap();
    std::fs::remove_dir(&dir).unwrap();
}

/// A theme's face with no file, or a damaged one, is Sans: measured as it is drawn, file by file,
/// and asked of the folder once. Called from the one test here: it changes the folder's files.
#[cfg(feature = "theme-fonts")]
fn theme_faces(dir: &std::path::Path) {
    use cinder_ui::canvas::Canvas;
    use cinder_ui::look::DataLook;
    let fonts = FontSet::load();
    let seen = |fam, weight| {
        let st = text::TextStyle {
            fam,
            weight,
            size: 40.0,
            color: embedded_graphics::pixelcolor::RgbColor::WHITE,
            tracking: 0.0,
        };
        let mut c = Canvas::new();
        text::draw(&mut c, &fonts, 20.0, 200.0, "Wigs & Quay 12", &st);
        (text::measure(&fonts, "Wigs & Quay 12", &st), c.buf)
    };
    let asks = |word| {
        DataLook::parse("x", &format!("format = 2\ntype.font = {word}\n"))
            .unwrap()
            .font_missing()
    };
    use text::{Family::Sans, Family::Theme, Weight::Bold, Weight::Regular};

    // Round (face 4) with its Bold alone, slab with a damaged Regular, the others with nothing.
    let real = |name: &str| format!("{}/assets/fonts/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::copy(real("Nunito-Bold.ttf"), dir.join("Nunito-Bold.ttf")).unwrap();
    std::fs::write(dir.join("ZillaSlab-Regular.ttf"), "not a font").unwrap();

    // Serif (face 0) is Sans at each weight, and so are slab's damaged file and round's absent one.
    for (face, w) in [(0, Regular), (0, Bold), (1, Regular), (4, Regular)] {
        assert!(seen(Theme(face), w) == seen(Sans, w), "{face} {w:?}");
    }
    assert!(
        seen(Theme(4), Bold) != seen(Sans, Bold),
        "Nunito's Bold is there"
    );
    for word in ["serif", "slab", "narrow", "clear", "round", "pixel"] {
        assert!(asks(word), "{word}");
    }
    assert!(!asks("sans") && !asks("mono"));

    std::fs::copy(
        real("CinderSerif-Regular.ttf"),
        dir.join("CinderSerif-Regular.ttf"),
    )
    .unwrap();
    assert!(seen(Theme(0), Regular) == seen(Sans, Regular), "asked once");
    for f in [
        "Nunito-Bold.ttf",
        "ZillaSlab-Regular.ttf",
        "CinderSerif-Regular.ttf",
    ] {
        std::fs::remove_file(dir.join(f)).unwrap();
    }
}
