//! One font file, read a glyph at a time: nothing of it is parsed ahead, so a font costs its bytes
//! and the glyphs drawn from it (the glyph cache in `FontSet`). Every font Cinder draws goes
//! through here: its own, a language's, a theme's, the listener's and Sony's.

use ab_glyph::{Font as _, FontArc, GlyphId, OutlinedGlyph, PxScale};

/// Where a glyph's bitmap goes, in pixels from the pen on the baseline, y up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    pub xmin: i32,
    pub ymin: i32,
    pub width: usize,
    pub height: usize,
    pub advance_width: f32,
}

pub struct Font {
    face: FontArc,
    /// Font units in an em.
    pub(super) em: f32,
    /// Ascent less descent, in font units: what ab_glyph's scale is a multiple of.
    height: f32,
}

/// The most pixels one glyph may cover: over twice the panel. A damaged outline in a font from the
/// drive can ask for gigabytes.
const MAX_GLYPH: f32 = 1024.0 * 1024.0;

impl Font {
    fn new(face: FontArc) -> Option<Self> {
        let (em, height) = (face.units_per_em()?, face.height_unscaled());
        (em > 0.0 && height != 0.0).then_some(Font { face, em, height })
    }

    /// A font that is there until exit.
    pub(super) fn fixed(bytes: &'static [u8]) -> Option<Self> {
        Self::new(FontArc::try_from_slice(bytes).ok()?)
    }

    /// `ch` has a glyph of its own.
    pub fn has(&self, ch: char) -> bool {
        self.face.glyph_id(ch).0 != 0
    }

    pub(super) fn advance(&self, ch: char, px: f32) -> f32 {
        self.advance_of(self.face.glyph_id(ch), px)
    }

    fn advance_of(&self, id: GlyphId, px: f32) -> f32 {
        self.face.h_advance_unscaled(id) * px / self.em
    }

    fn outline(&self, id: GlyphId, px: f32) -> Option<OutlinedGlyph> {
        let scale = PxScale::from(px * self.height / self.em);
        self.face.outline_glyph(id.with_scale(scale))
    }

    /// The glyph for `ch` with `px` pixels to the em, as rows of coverage from the top left.
    pub(super) fn rasterize(&self, ch: char, px: f32) -> (Metrics, Vec<u8>) {
        self.rasterize_id(self.face.glyph_id(ch), px)
    }

    pub(super) fn rasterize_id(&self, id: GlyphId, px: f32) -> (Metrics, Vec<u8>) {
        let mut m = Metrics {
            advance_width: self.advance_of(id, px),
            ..Metrics::default()
        };
        let Some(o) = self.outline(id, px) else {
            return (m, Vec::new());
        };
        let b = o.px_bounds();
        // `!(… <= …)` so that a NaN is refused too.
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        if !(b.width() * b.height() <= MAX_GLYPH) {
            return (m, Vec::new());
        }
        (m.xmin, m.ymin) = (b.min.x as i32, -(b.max.y as i32));
        (m.width, m.height) = (b.width() as usize, b.height() as usize);
        let mut cov = vec![0u8; m.width * m.height];
        o.draw(|x, y, c| {
            if let Some(px) = cov.get_mut(y as usize * m.width + x as usize) {
                *px = (c.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });
        (m, cov)
    }
}

/// A TTF or OTF from the drive, or None: not a font, or one with nothing to draw (a colour or
/// bitmap font, a file cut short), which would leave the screen without words.
pub fn parse_font(bytes: Vec<u8>) -> Option<Font> {
    let font = Font::new(FontArc::try_from_vec(bytes).ok()?)?;
    let draws = |ch| font.outline(font.face.glyph_id(ch), 16.0).is_some();
    ('!'..='z').any(draws).then_some(font)
}

/// `path`'s bytes until exit, as a view of the file: what is not looked at costs nothing, and the
/// kernel may take back what was. For files nothing writes to while Cinder runs (Sony's fonts, on a
/// partition mounted read-only).
pub(super) fn view(path: &str) -> Option<&'static [u8]> {
    #[cfg(target_os = "linux")]
    {
        use std::ffi::{c_int, c_long, c_void};
        use std::os::fd::AsRawFd as _;
        extern "C" {
            fn mmap(
                at: *mut c_void,
                len: usize,
                prot: c_int,
                flags: c_int,
                fd: c_int,
                offset: c_long,
            ) -> *mut c_void;
        }
        const PROT_READ: c_int = 1;
        const MAP_PRIVATE: c_int = 2;
        let file = std::fs::File::open(path).ok()?;
        let len = usize::try_from(file.metadata().ok()?.len()).ok()?;
        // SAFETY: a new read-only view of an open file, placed by the kernel.
        let at = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                PROT_READ,
                MAP_PRIVATE,
                file.as_raw_fd(),
                0,
            )
        };
        // MAP_FAILED is -1; an empty file cannot be mapped.
        (at as isize != -1)
            // SAFETY: `len` bytes, never unmapped.
            .then(|| unsafe { std::slice::from_raw_parts(at.cast(), len) })
    }
    #[cfg(not(target_os = "linux"))]
    std::fs::read(path).ok().map(|b| &*b.leak())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const MONO: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMono-Light.ttf");

    fn be(b: &[u8], at: usize, n: usize) -> usize {
        b[at..at + n].iter().fold(0, |v, x| v << 8 | *x as usize)
    }

    /// Where a table's entry is, and where its data starts.
    fn record(b: &[u8], tag: &[u8; 4]) -> usize {
        (0..be(b, 4, 2))
            .map(|i| 12 + 16 * i)
            .find(|&r| &b[r..r + 4] == tag)
            .unwrap()
    }
    fn table(b: &[u8], tag: &[u8; 4]) -> usize {
        be(b, record(b, tag) + 8, 4)
    }

    #[test]
    fn a_letters_box_sits_on_the_baseline_and_widths_follow_the_size() {
        let f = Font::fixed(MONO).unwrap();
        let (m, cov) = f.rasterize('H', 40.0);
        assert_eq!(cov.len(), m.width * m.height);
        assert_eq!(m.ymin, 0, "H stands on the baseline");
        assert!((26..=32).contains(&m.height), "{m:?}");
        assert!(cov.contains(&255), "a stem is solid");
        assert!(f.rasterize('g', 40.0).0.ymin < -4, "g goes below it");
        assert!((m.advance_width - 24.0).abs() < 0.01, "600 of 1000 units");
        assert!((f.advance('H', 80.0) - 48.0).abs() < 0.01);
        let (space, none) = f.rasterize(' ', 40.0);
        assert!(none.is_empty() && space.advance_width == m.advance_width);
    }

    #[test]
    fn a_file_that_draws_nothing_is_refused() {
        assert!(parse_font(MONO.to_vec()).is_some());
        assert!(parse_font(b"not a font".to_vec()).is_none());
        assert!(parse_font(Vec::new()).is_none());
        // As a copy that stopped is, and a colour font: letters in the map and none to draw.
        assert!(parse_font(MONO[..MONO.len() / 100].to_vec()).is_none());
        let mut blank = MONO.to_vec();
        let at = record(&blank, b"glyf");
        blank[at..at + 4].copy_from_slice(b"none");
        assert!(parse_font(blank).is_none());
    }

    /// A map claiming four billion characters (fuzzing, 2026-11-11) hung the parser before this.
    #[test]
    fn a_font_claiming_more_characters_than_exist_costs_no_time() {
        let mut bad = MONO.to_vec();
        let cmap = table(&bad, b"cmap");
        let sub = (0..be(&bad, cmap + 2, 2))
            .map(|i| cmap + be(&bad, cmap + 8 + 8 * i, 4))
            .find(|&s| be(&bad, s, 2) == 12)
            .expect("a format-12 map");
        // Its first group's last character.
        bad[sub + 20..sub + 24].copy_from_slice(&[0xff; 4]);
        let t0 = Instant::now();
        if let Some(f) = parse_font(bad) {
            for ch in ['A', 'ế', '中', '\u{10ffff}'] {
                f.rasterize(ch, 40.0);
            }
        }
        assert!(t0.elapsed() < Duration::from_secs(5));
    }

    /// `unitsPerEm` at its least makes every letter sixty times too big.
    #[test]
    fn a_glyph_far_bigger_than_the_panel_is_not_drawn() {
        let mut bad = MONO.to_vec();
        let head = table(&bad, b"head");
        bad[head + 18..head + 20].copy_from_slice(&16u16.to_be_bytes());
        let f = parse_font(bad).unwrap();
        let (m, cov) = f.rasterize('W', 48.0);
        assert!(cov.is_empty() && (m.width, m.height) == (0, 0));
    }

    #[test]
    fn a_file_is_viewed_as_it_is_and_one_not_there_is_none() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/fonts/JetBrainsMono-Light.ttf"
        );
        assert_eq!(view(path), Some(MONO));
        assert_eq!(view("/nowhere/font.ttf"), None);
    }
}
