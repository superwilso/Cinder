// What crosses the C interface. `cinder-shape` compiles this file, and so does the app where it
// opens the library instead of linking it (`cinder-ui/src/text/shape.rs`): one layout, no copy.

/// In [`Glyph::font`] and the app's font list: a character of the app's own fonts.
pub const NO_FONT: u8 = 0xff;

/// A font file, whole. It has to stay where it is until the program ends.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Face {
    pub data: *const u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    /// The byte where its cluster starts.
    pub at: u32,
    /// The glyph in `font`, or the character itself for [`NO_FONT`].
    pub id: u32,
    /// In font units.
    pub advance: i32,
    pub dx: i32,
    pub dy: i32,
    pub font: u8,
}

/// `cinder_shape`: text and its length, a font number per character, the faces, room for the glyphs,
/// and whether the text reads right to left. The number of glyphs, or -1.
pub type ShapeFn = unsafe extern "C" fn(
    *const u8,
    usize,
    *const u8,
    usize,
    *const Face,
    usize,
    *mut Glyph,
    usize,
    *mut bool,
) -> i32;
