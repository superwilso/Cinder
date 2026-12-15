//! The six `type.font` faces a v0.5 theme can pick (serif slab narrow clear round pixel): Latin
//! cuts of OFL fonts, made by `assets/fonts/make_theme_fonts.py`. They are read in place from the
//! binary a glyph at a time, like Sony's fonts (`text::Lazy`), so a face costs the glyphs drawn
//! from it (dropped when the theme goes) and no parsed outlines: fontdue's parse was 0.5-0.8 MB a
//! weight. Characters they lack take the same road as Hanken's (`FontSet::resolve`).
use super::Weight;
use crate::look::FontV;

/// The theme face (index into `FACES`) a Sans role takes for this word; None = sans stays sans.
/// Without the `theme-fonts` feature (v0.4) every word draws as sans.
pub(crate) fn index(f: FontV) -> Option<u8> {
    if !cfg!(feature = "theme-fonts") {
        return None;
    }
    Some(match f {
        FontV::Serif => 0,
        FontV::Slab => 1,
        FontV::Narrow => 2,
        FontV::Clear => 3,
        FontV::Round => 4,
        FontV::Pixel => 5,
        FontV::Sans | FontV::Mono => return None,
    })
}

/// 0 Regular (and Light), 1 SemiBold, 2 Bold (and ExtraBold): Hanken's roles on three files.
pub(super) fn slot(w: Weight) -> usize {
    match w {
        Weight::Light | Weight::Regular => 0,
        Weight::SemiBold => 1,
        Weight::Bold | Weight::ExtraBold => 2,
    }
}

#[cfg(feature = "theme-fonts")]
pub(super) fn face(i: u8, w: Weight) -> &'static super::Lazy {
    use std::sync::LazyLock;
    macro_rules! f {
        ($n:literal, $w:literal) => {
            LazyLock::new(|| {
                super::Lazy(
                    ab_glyph::FontRef::try_from_slice(include_bytes!(concat!(
                        "../../assets/fonts/",
                        $n,
                        "-",
                        $w,
                        ".ttf"
                    )))
                    .expect("bundled theme font"),
                )
            })
        };
    }
    macro_rules! three {
        ($n:literal) => {
            [f!($n, "Regular"), f!($n, "SemiBold"), f!($n, "Bold")]
        };
    }
    static FACES: [[LazyLock<super::Lazy>; 3]; 6] = [
        three!("CinderSerif"),
        three!("ZillaSlab"),
        three!("BarlowCondensed"),
        // Atkinson has no SemiBold: Bold stands in.
        [
            f!("AtkinsonHyperlegible", "Regular"),
            f!("AtkinsonHyperlegible", "Bold"),
            f!("AtkinsonHyperlegible", "Bold"),
        ],
        three!("Nunito"),
        three!("PixelifySans"),
    ];
    &FACES[i as usize][slot(w)]
}
