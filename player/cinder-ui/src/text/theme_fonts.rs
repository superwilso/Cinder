//! The six `type.font` faces a v0.5 theme can pick (serif slab narrow clear round pixel): Latin
//! cuts of OFL fonts, made by `assets/fonts/make_theme_fonts.py`. Each file is a part (`parts.rs`,
//! the installer's "Fonts for themes"), read when first drawn from, and then a glyph at a time like
//! Sony's fonts (`text::Lazy`): a face costs the glyphs drawn from it (dropped when the theme goes)
//! and no parsed outlines, which in fontdue were 0.5-0.8 MB a weight. Characters they lack take the
//! same road as Hanken's (`FontSet::resolve`). A file that is not there draws as Sans.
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
mod files {
    use crate::parts::Part;
    use crate::text::Lazy;
    use std::sync::OnceLock;

    // tools/generate_locales.py takes the names for parts.list from these lines.
    macro_rules! font {
        ($n:literal) => {
            Part::new($n, include_bytes!(concat!("../../assets/fonts/", $n)))
        };
    }
    #[allow(long_running_const_eval)]
    static PARTS: [Part; 17] = [
        font!("CinderSerif-Regular.ttf"),
        font!("CinderSerif-SemiBold.ttf"),
        font!("CinderSerif-Bold.ttf"),
        font!("ZillaSlab-Regular.ttf"),
        font!("ZillaSlab-SemiBold.ttf"),
        font!("ZillaSlab-Bold.ttf"),
        font!("BarlowCondensed-Regular.ttf"),
        font!("BarlowCondensed-SemiBold.ttf"),
        font!("BarlowCondensed-Bold.ttf"),
        font!("AtkinsonHyperlegible-Regular.ttf"),
        font!("AtkinsonHyperlegible-Bold.ttf"),
        font!("Nunito-Regular.ttf"),
        font!("Nunito-SemiBold.ttf"),
        font!("Nunito-Bold.ttf"),
        font!("PixelifySans-Regular.ttf"),
        font!("PixelifySans-SemiBold.ttf"),
        font!("PixelifySans-Bold.ttf"),
    ];
    /// Each face's Regular, SemiBold and Bold in `PARTS`.
    const FACES: [[usize; 3]; 6] = [
        [0, 1, 2],
        [3, 4, 5],
        [6, 7, 8],
        // Atkinson has no SemiBold: Bold stands in.
        [9, 10, 10],
        [11, 12, 13],
        [14, 15, 16],
    ];

    /// Face `i` at slot `s` (`super::slot`); None when its file is not there or is damaged. Asked
    /// of the folder once, so one log line a file.
    pub(crate) fn face(i: u8, s: usize) -> Option<&'static Lazy> {
        static READ: [OnceLock<Option<Lazy>>; 17] = [const { OnceLock::new() }; 17];
        let n = FACES[i as usize][s];
        let read = || {
            let part = &PARTS[n];
            let face = part
                .read()
                .and_then(|b| ab_glyph::FontRef::try_from_slice(b).ok())
                .map(Lazy);
            // A damaged file has had its line (`parts::right_file`); one not there has none.
            if face.is_none() && !crate::parts::dir().join(part.name).exists() {
                eprintln!("cinder: {} not installed: drawn as Sans", part.name);
            }
            face
        };
        READ[n].get_or_init(read).as_ref()
    }
}
#[cfg(feature = "theme-fonts")]
pub(super) use files::face;

/// Whether the face `f` names has a file that cannot be drawn from here.
pub(crate) fn missing(f: FontV) -> bool {
    #[cfg(feature = "theme-fonts")]
    if let Some(i) = index(f) {
        return (0..3).any(|s| face(i, s).is_none());
    }
    let _ = f;
    false
}
