//! Right-to-left and joined letters, kept out of the app: `libcinder_shape.so`, on the player only
//! with a language that needs it (docs/LOCALIZATION.md).
//!
//! The app says which font each character is drawn in and gets the glyphs back in the order they are
//! drawn. The two are built together and the app opens only the library it was built with
//! (`cinder-ui/src/text/shape.rs`), so the C interface has no version.
//!
//! This is the one part of the player where a Rust panic does not end the app: its profile unwinds
//! and [`cinder_shape`] catches it.

use harfrust::{Buffer, Direction, Font, ShapeOptions, ShaperFont};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Mutex, PoisonError};
use unicode_bidi::BidiInfo;

mod abi;
pub use abi::*;

/// Controls and direction marks: nothing to draw.
fn unseen(c: char) -> bool {
    c.is_control()
        || matches!(c as u32, 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x2069 | 0xfeff)
}

/// A bracket inside right-to-left text faces the other way.
fn mirror(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        '‹' => '›',
        '›' => '‹',
        _ => c,
    }
}

/// The parsed font at an address, kept: the app never lets go of a font file.
fn font(face: &Face) -> Option<&'static Font> {
    static FONTS: Mutex<Option<HashMap<usize, Option<&'static Font>>>> = Mutex::new(None);
    let mut kept = FONTS.lock().unwrap_or_else(PoisonError::into_inner);
    *kept
        .get_or_insert_default()
        .entry(face.data as usize)
        .or_insert_with(|| {
            // SAFETY: the caller of `cinder_shape` promises `len` bytes there until the program ends.
            let bytes: &'static [u8] = unsafe { std::slice::from_raw_parts(face.data, face.len) };
            Font::new(bytes, 0).map(|f| &*Box::leak(Box::new(f)))
        })
}

/// `s` as glyphs in the order they are drawn, and whether it reads right to left. `font_of` has one
/// entry per character: its place in `faces`, or [`NO_FONT`].
pub fn shape(s: &str, font_of: &[u8], faces: &[Face]) -> Option<(Vec<Glyph>, bool)> {
    let mut font_at = vec![NO_FONT; s.len()];
    for ((at, _), &f) in s.char_indices().zip(font_of) {
        font_at[at] = f;
    }
    let bidi = BidiInfo::new(s, None);
    let rtl = bidi.paragraphs.first().is_some_and(|p| p.level.is_rtl());
    let mut out = Vec::new();
    for para in &bidi.paragraphs {
        let (levels, runs) = bidi.visual_runs(para, para.range.clone());
        for run in runs {
            let backwards = levels[run.start].is_rtl();
            // The run, split where the font changes.
            let mut parts: Vec<(u8, Range<usize>)> = Vec::new();
            for (at, c) in s[run.clone()].char_indices() {
                let at = run.start + at;
                match parts.last_mut() {
                    Some(p) if p.0 == font_at[at] => p.1.end = at + c.len_utf8(),
                    _ => parts.push((font_at[at], at..at + c.len_utf8())),
                }
            }
            if backwards {
                parts.reverse();
            }
            for (f, part) in parts {
                match faces.get(f as usize) {
                    Some(face) => {
                        joined(face, f, &s[part.clone()], part.start, backwards, &mut out)?
                    }
                    None => {
                        let from = out.len();
                        out.extend(
                            s[part.clone()]
                                .char_indices()
                                .filter(|&(_, c)| !unseen(c))
                                .map(|(at, c)| Glyph {
                                    at: (part.start + at) as u32,
                                    id: if backwards { mirror(c) } else { c } as u32,
                                    advance: 0,
                                    dx: 0,
                                    dy: 0,
                                    font: NO_FONT,
                                }),
                        );
                        if backwards {
                            out[from..].reverse();
                        }
                    }
                }
            }
        }
    }
    Some((out, rtl))
}

/// One run of one font, by HarfRust: the glyphs come out in the order they are drawn.
fn joined(face: &Face, f: u8, run: &str, at: usize, rtl: bool, out: &mut Vec<Glyph>) -> Option<()> {
    let mut buf = Buffer::new();
    buf.push_str(run);
    buf.guess_segment_properties();
    buf.set_direction(if rtl {
        Direction::RightToLeft
    } else {
        Direction::LeftToRight
    });
    let shaper = ShaperFont::new(font(face)?);
    harfrust::shape(&shaper, &mut buf, ShapeOptions::new()).ok()?;
    out.extend(
        buf.glyph_infos()
            .iter()
            .zip(buf.glyph_positions())
            .map(|(g, p)| Glyph {
                at: (at + g.cluster as usize) as u32,
                id: g.glyph_id,
                advance: p.x_advance,
                dx: p.x_offset,
                dy: p.y_offset,
                font: f,
            }),
    );
    Some(())
}

/// [`shape`] over C. The number of glyphs written to `out`, or -1: not shaped, draw it the old way.
///
/// # Safety
/// `text` is `len` bytes of UTF-8, `font_of` has `chars` entries, `faces` has `face_count` that stay
/// until the program ends, `out` has room for `room` glyphs, and `rtl` can be written.
#[no_mangle]
pub unsafe extern "C" fn cinder_shape(
    text: *const u8,
    len: usize,
    font_of: *const u8,
    chars: usize,
    faces: *const Face,
    face_count: usize,
    out: *mut Glyph,
    room: usize,
    rtl: *mut bool,
) -> i32 {
    std::panic::catch_unwind(|| {
        let text = std::str::from_utf8(std::slice::from_raw_parts(text, len)).ok()?;
        let font_of = std::slice::from_raw_parts(font_of, chars);
        let faces = std::slice::from_raw_parts(faces, face_count);
        let (glyphs, back) = shape(text, font_of, faces)?;
        if glyphs.len() > room {
            return None;
        }
        std::ptr::copy_nonoverlapping(glyphs.as_ptr(), out, glyphs.len());
        *rtl = back;
        Some(glyphs.len() as i32)
    })
    .ok()
    .flatten()
    .unwrap_or(-1)
}

// The app declares it from `abi.rs`: they have to be the same function.
const _: ShapeFn = cinder_shape;

/// Panics inside, as a fault in HarfRust would. -1 if it was caught.
#[cfg(feature = "panic-test")]
#[no_mangle]
pub extern "C" fn cinder_shape_panic_test(deep: i32) -> i32 {
    #[inline(never)]
    fn down(n: i32) -> i32 {
        let kept = vec![n; 8];
        if n == 0 {
            panic!("asked for");
        }
        down(n - 1) + kept[7]
    }
    std::panic::catch_unwind(|| down(deep)).unwrap_or(-1)
}
