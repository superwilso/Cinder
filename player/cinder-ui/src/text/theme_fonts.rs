//! The four `type.font` faces a v0.5 theme can pick (serif slab narrow clear; round and pixel failed the hostile names): Latin
//! cuts of OFL fonts, made by `assets/fonts/make_theme_fonts.py`. Each is parsed the first time a
//! theme that uses it draws text, so a player with no such theme holds none of them. Characters
//! they lack take the same road as Hanken's (`FontSet::resolve`).
use super::{Font, Weight};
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
pub(super) fn face(i: u8, w: Weight) -> &'static Font {
    use std::sync::LazyLock;
    macro_rules! f {
        ($n:literal, $w:literal) => {
            LazyLock::new(|| {
                super::parse(include_bytes!(concat!(
                    "../../assets/fonts/",
                    $n,
                    "-",
                    $w,
                    ".ttf"
                )))
            })
        };
    }
    macro_rules! three {
        ($n:literal) => {
            [f!($n, "Regular"), f!($n, "SemiBold"), f!($n, "Bold")]
        };
    }
    static FACES: [[LazyLock<Font>; 3]; 4] = [
        three!("CinderSerif"),
        three!("ZillaSlab"),
        three!("BarlowCondensed"),
        // Atkinson has no SemiBold: Bold stands in.
        [
            f!("AtkinsonHyperlegible", "Regular"),
            f!("AtkinsonHyperlegible", "Bold"),
            f!("AtkinsonHyperlegible", "Bold"),
        ],
    ];
    &FACES[i as usize][slot(w)]
}

/// Never reached: `index` is None without the feature, so no `Family::Theme` exists.
#[cfg(not(feature = "theme-fonts"))]
pub(super) fn face(_: u8, _: Weight) -> &'static Font {
    &super::BUNDLED[0]
}
