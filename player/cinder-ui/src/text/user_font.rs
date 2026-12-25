//! The listener's own font: `cinder_font.ttf` at the top of the drive, drawn for all Sans text.

use super::{parse_font, FontSet};
use fontdue::Font;
use std::sync::Arc;

/// The largest one loaded: fontdue parses every outline at load, and a CJK font's worth of them is
/// an out-of-memory kill, which here is a restart.
pub const USER_FONT_MAX: usize = 2 * 1024 * 1024;

impl FontSet {
    /// Use `bytes` (a TTF/OTF) for all Sans text. False if it is not a font.
    /// One weight: bold text draws in it too. Characters it lacks draw in Cinder's.
    pub fn set_user_font(&self, bytes: Vec<u8>) -> bool {
        let font = parse_font(bytes).map(Arc::new);
        if let Some(f) = &font {
            self.use_user_font(Some(f));
        }
        font.is_some()
    }

    /// [`set_user_font`](Self::set_user_font) with a font already parsed; None = Cinder's again.
    pub fn use_user_font(&self, font: Option<&Arc<Font>>) {
        if self.user_sans.borrow().map(|f| f as *const Font) == font.map(Arc::as_ptr) {
            return;
        }
        // Leaked like the fallbacks, so `resolve` can hand it out: once for each file brought.
        *self.user_sans.borrow_mut() = font.map(|f| &**Box::leak(Box::new(f.clone())));
        self.glyph_cache.borrow_mut().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;

    fn style(fam: Family) -> TextStyle {
        TextStyle {
            fam,
            weight: Weight::Bold,
            size: 40.0,
            color: Rgb888::new(0, 0, 0),
            tracking: 0.0,
        }
    }

    /// A Latin font without Vietnamese, as a listener's own may be.
    const ATKINSON: &[u8] = include_bytes!("../../assets/fonts/AtkinsonHyperlegible-Regular.ttf");

    #[test]
    fn a_letter_the_listeners_font_lacks_draws_in_cinders_sans_at_that_weight() {
        let _scale = scale_guard();
        let (plain, own) = (FontSet::load(), FontSet::load());
        assert!(own.set_user_font(ATKINSON.to_vec()));
        let st = style(Family::Sans);
        for s in ["ế", "ơ", "ữ"] {
            assert_eq!(measure(&own, s, &st), measure(&plain, s, &st), "{s}");
        }
        assert_ne!(measure(&own, "Wig", &st), measure(&plain, "Wig", &st));
    }

    #[test]
    #[cfg(feature = "theme-fonts")]
    fn a_themes_face_wins_over_the_listeners_font() {
        let _scale = scale_guard();
        let (plain, own) = (FontSet::load(), FontSet::load());
        assert!(own.set_user_font(ATKINSON.to_vec()));
        let st = style(Family::Theme(0));
        assert_eq!(measure(&own, "Wig", &st), measure(&plain, "Wig", &st));
    }

    #[test]
    fn latin_letters_hanken_lacks_are_asked_of_the_sony_font_that_has_them() {
        for ch in ['ḥ', 'ṇ', 'ṣ', 'ṭ'] {
            assert!(fallback_covers_script(3, ch), "{ch}");
            assert!(!fallback_covers_script(0, ch), "SST has no {ch}");
        }
    }
}
