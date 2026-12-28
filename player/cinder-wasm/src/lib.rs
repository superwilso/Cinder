//! The theme editor's module: numbers in, numbers out, no imports. Text goes in as UTF-8 at an
//! address from `alloc`; JSON and pixels come back as an address, valid until the next call, with
//! `len` giving the JSON's length. One thread, so the state is thread-local.
//!
//! A look is leaked each time the theme's meaning changes (`look::set_active`), a few KB each: the
//! editor's own keystrokes that change nothing (comments, spaces) and every redraw of the same
//! theme cost nothing, but a long session of real edits grows by that much per edit. Pictures and a
//! font are not in it: the ones before go when a file or its name changes.

// The player's own PNG reader, as a file: cinder-core itself (SQLite, libc) does not build for wasm.
#[path = "../../cinder-core/src/png_rgba.rs"]
mod png_rgba;

use cinder_ui::json::json_str;
use cinder_ui::look::files::{self, Files};
use cinder_ui::look::DataLook;
use cinder_ui::np5::{self, Cover, Size};
use cinder_ui::preview::{self, Shot, SCREENS};
use cinder_ui::scene::sheets::SheetDef;
use cinder_ui::text::FontSet;
use cinder_ui::theme::Tokens;
use cinder_ui::{hostile, palette};
use std::cell::RefCell;
use std::collections::BTreeMap;

struct State {
    fonts: Option<FontSet>,
    palettes: Vec<palette::Palette>,
    /// The last text read, what it parsed to and what was wrong with it.
    theme: Option<(String, DataLook, Vec<String>)>,
    /// The files handed over with `file`, by name.
    files: BTreeMap<String, Vec<u8>>,
    /// What they were read as, for the names the theme had then: reading a font on every keystroke
    /// would be slow.
    loaded: Option<Loaded>,
    pixels: Vec<u8>,
    json: String,
}

struct Loaded {
    files: Files,
    /// The sheets as the text named them, and as they were read.
    asked: Vec<SheetDef>,
    sheets: Vec<SheetDef>,
    problems: Vec<String>,
    missing: Vec<String>,
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State {
        fonts: None,
        palettes: Vec::new(),
        theme: None,
        files: BTreeMap::new(),
        loaded: None,
        pixels: Vec::new(),
        json: String::new(),
    }) };
}

/// Room for `n` bytes of text going in.
#[no_mangle]
pub extern "C" fn alloc(n: usize) -> *mut u8 {
    Box::leak(vec![0u8; n].into_boxed_slice()).as_mut_ptr()
}

/// # Safety
/// `ptr` and `n` are what `alloc` gave.
// Exported as `free` in the module; on the host that name is libc's, so it keeps its own there.
#[cfg_attr(target_arch = "wasm32", export_name = "free")]
pub unsafe extern "C" fn release(ptr: *mut u8, n: usize) {
    drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, n)));
}

/// The text at `p`: what is not UTF-8 is replaced, and says so.
unsafe fn text(p: *const u8, n: usize) -> (String, bool) {
    let b = std::slice::from_raw_parts(p, n);
    match std::str::from_utf8(b) {
        Ok(s) => (s.to_string(), true),
        Err(_) => (String::from_utf8_lossy(b).into_owned(), false),
    }
}

/// Parse `body` unless it is the text parsed last. Returns the look, its colours and its problems.
fn read(s: &mut State, body: String, utf8: bool) -> (DataLook, Tokens, Vec<String>) {
    if s.palettes.is_empty() {
        s.palettes = palette::builtins();
    }
    if s.theme.as_ref().map(|t| &t.0) != Some(&body) {
        let (mut d, mut errs) = DataLook::parse_lenient("mine", &body);
        if !utf8 {
            errs.insert(0, "the text is not UTF-8".into());
        }
        errs.extend(with_files(s, &mut d));
        s.theme = Some((body, d, errs));
    }
    let (_, d, errs) = s.theme.as_ref().unwrap();
    (d.clone(), d.own_tokens(&s.palettes).0, errs.clone())
}

/// Put the files held into `d`. One it names that is not held is a warning: the text may be all there
/// is to check (the share page).
fn with_files(s: &mut State, d: &mut DataLook) -> Vec<String> {
    if d.files.names.iter().all(Option::is_none) && d.sheets.is_empty() {
        return Vec::new();
    }
    let kept = |l: &Loaded| l.files.names == d.files.names && l.asked == d.sheets;
    if !s.loaded.as_ref().is_some_and(kept) {
        let mut read = d.clone();
        let (problems, missing) =
            files::attach_held(&mut read, &s.files, png_rgba::decode_png_rgba);
        s.loaded = Some(Loaded {
            files: read.files,
            asked: d.sheets.clone(),
            sheets: read.sheets,
            problems,
            missing,
        });
    }
    let l = s.loaded.as_ref().unwrap();
    d.files = Files {
        sticker_at: d.files.sticker_at,
        ..l.files.clone()
    };
    // What `attach_held` read, under the names the text gives them.
    d.sheets.clone_from(&l.sheets);
    let gone = |n| format!("{n} is not added, so it is not shown");
    d.warnings.extend(l.missing.iter().map(gone));
    let mut errs = l.problems.clone();
    errs.extend(files::settle(d, &s.palettes));
    errs
}

/// The files changed: read the theme again when it is asked for next.
fn files_changed(s: &mut State) {
    (s.loaded, s.theme) = (None, None);
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

fn give(s: &mut State, json: String) -> *const u8 {
    s.json = json;
    s.json.as_ptr()
}

fn list(items: impl Iterator<Item = String>) -> String {
    format!("[{}]", items.collect::<Vec<_>>().join(","))
}

/// The theme at `p` drawn on `screen`: 480 × 800 RGBA. Whatever lines were good are drawn. `size` is
/// 0 Big, 1 Huge, 2 Big with the cropped cover.
///
/// # Safety
/// `p` and `n` are text from `alloc`.
#[no_mangle]
pub unsafe extern "C" fn draw(
    p: *const u8,
    n: usize,
    screen: u32,
    size: u32,
    night: u32,
    sample: u32,
) -> *const u8 {
    let (body, utf8) = text(p, n);
    with(|s| {
        let (d, tokens, _) = read(s, body, utf8);
        let f = s.fonts.get_or_insert_with(FontSet::load);
        let shot = Shot {
            screen: (screen as usize).min(SCREENS.len() - 1),
            huge: size == 1,
            crop: size == 2,
            night: night != 0,
            sample: sample as usize,
        };
        cinder_ui::samples::play(sample as usize);
        let c = preview::draw(f, &d, &tokens, shot);
        s.pixels.clear();
        for px in &c.buf {
            s.pixels
                .extend([(px >> 16) as u8, (px >> 8) as u8, *px as u8, 255]);
        }
        s.pixels.as_ptr()
    })
}

/// `{"name", "problems", "warnings", "marks"}` (FORMAT v2): no problems and the player would load it.
///
/// # Safety
/// `p` and `n` are text from `alloc`.
#[no_mangle]
pub unsafe extern "C" fn verdict(p: *const u8, n: usize) -> *const u8 {
    let (body, utf8) = text(p, n);
    with(|s| {
        let (mut d, _, errs) = read(s, body, utf8);
        if d.sizes.has_words() {
            let f = s.fonts.get_or_insert_with(FontSet::load);
            cinder_ui::contract::words::add(&mut d, f);
        }
        let json = cinder_ui::contract::warn::verdict_json(&d.name, &errs, &d.warnings, &d.marks);
        give(s, json)
    })
}

/// What breaks with long and unusual names, as a list of lines. Slow: a second or so.
///
/// # Safety
/// `p` and `n` are text from `alloc`.
#[no_mangle]
pub unsafe extern "C" fn names(p: *const u8, n: usize) -> *const u8 {
    let (body, utf8) = text(p, n);
    with(|s| {
        let (d, _, _) = read(s, body, utf8);
        let bad = hostile::check(d);
        give(s, list(bad.iter().map(|b| json_str(b))))
    })
}

/// The parts of a screen a click can select (FORMAT v3), at `size` as in [`draw`].
///
/// # Safety
/// `p` and `n` are text from `alloc`.
#[no_mangle]
pub unsafe extern "C" fn parts(
    p: *const u8,
    n: usize,
    screen: u32,
    size: u32,
    night: u32,
) -> *const u8 {
    let (body, utf8) = text(p, n);
    with(|s| {
        let (d, _, _) = read(s, body, utf8);
        let all = match (screen, size) {
            (0, z) => {
                let (size, cover) = match z {
                    1 => (Size::Huge, Cover::Whole),
                    2 => (Size::Big, Cover::Crop),
                    _ => (Size::Big, Cover::Whole),
                };
                let small = night != 0 && np5::small_at_night(&d);
                d.sizes.parts_of(
                    false,
                    np5::Shown {
                        small,
                        ..np5::shown(size, cover)
                    },
                )
            }
            _ => cinder_ui::spots5::parts(&d, screen as usize, size == 1),
        };
        give(s, cinder_ui::contract::warn::parts_json(&all))
    })
}

/// Keep a file of the theme's folder, in place of any of the same name. Returns the bytes held in all.
///
/// # Safety
/// `name`, `n`, `bytes` and `m` are from `alloc`.
#[no_mangle]
pub unsafe extern "C" fn file(name: *const u8, n: usize, bytes: *const u8, m: usize) -> usize {
    let (name, bytes) = (text(name, n).0, std::slice::from_raw_parts(bytes, m));
    with(|s| {
        s.files.insert(name, bytes.to_vec());
        files_changed(s);
        s.files.values().map(Vec::len).sum()
    })
}

/// Let a file go, or all of them when `n` is 0.
///
/// # Safety
/// `name` and `n` are from `alloc`.
#[no_mangle]
pub unsafe extern "C" fn unfile(name: *const u8, n: usize) {
    let name = text(name, n).0;
    with(|s| {
        if n == 0 {
            s.files.clear();
        } else {
            s.files.remove(&name);
        }
        files_changed(s);
    })
}

/// One more cover for the sample songs, as a square of RGB bytes. Returns 1 if it is one.
///
/// # Safety
/// `rgb` and `n` are from `alloc`.
#[no_mangle]
pub unsafe extern "C" fn cover(rgb: *const u8, n: usize) -> u32 {
    let rgb = std::slice::from_raw_parts(rgb, n).to_vec();
    let side = (n / 3).isqrt();
    if side == 0 || side * side * 3 != n {
        return 0;
    }
    cinder_ui::samples::add(cinder_ui::art::Image {
        w: side,
        h: side,
        rgb,
    });
    1
}

/// `keys.json`.
#[no_mangle]
pub extern "C" fn keys() -> *const u8 {
    with(|s| give(s, cinder_ui::keys::json()))
}

/// The length in bytes of the JSON the last call gave.
#[no_mangle]
pub extern "C" fn len() -> usize {
    with(|s| s.json.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The look being drawn is one value for the whole process, and tests run side by side (the
    /// module itself has one thread): a test that draws holds this.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The module's own answer, as the editor reads it.
    fn ask(f: unsafe extern "C" fn(*const u8, usize) -> *const u8, body: &str) -> String {
        unsafe {
            let p = f(body.as_ptr(), body.len());
            std::str::from_utf8(std::slice::from_raw_parts(p, len()))
                .unwrap()
                .to_string()
        }
    }

    #[test]
    fn a_sheet_handed_over_is_read_and_checked_against_the_lines_as_they_move() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let png = include_bytes!("../../cinder-ui/tests/scene-theme/reel.png");
        let hand =
            |name: &str, b: &[u8]| unsafe { file(name.as_ptr(), name.len(), b.as_ptr(), b.len()) };
        let body = |cut: &str| {
            format!("format = 2\nsheet.reel = reel.png\nlayout.all.pic.1 = 0,0 40x40 sheet reel {cut}\n")
        };
        let json = ask(verdict, &body(""));
        assert!(json.contains("reel.png is not added"), "{json}");
        hand("reel.png", png);
        let json = ask(verdict, &body("at 0,0 8x8"));
        assert!(json.contains("\"problems\":[]"), "{json}");
        assert!(!json.contains("not added"), "{json}");
        // The same files, a cut past the sheet: still refused.
        let json = ask(verdict, &body("at 4000,0 8x8"));
        assert!(json.contains("outside sheet reel"), "{json}");
        unsafe { unfile("".as_ptr(), 0) };
    }

    #[test]
    fn the_verdict_carries_warnings_and_marks() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let json = ask(verdict, "format = 2\nlayout.big.transport.play = none\n");
        assert!(json.contains("\"problems\":[]"), "{json}");
        assert!(
            json.contains("\"warnings\":[\"`transport.play` is deleted"),
            "{json}"
        );
        assert!(
            json.contains("\"marks\":[{\"level\":\"warning\",\"key\":\"layout.big.transport.play\",\"slot\":\"transport.play\",\"size\":\"big\""),
            "{json}"
        );
        // Refused: the problem and its mark.
        let json = ask(verdict, "format = 2\nsize.now_playing.big.bar_top = 800\n");
        assert!(
            json.contains(
                "\"problems\":[\"`size.now_playing.big.bar_top`: 800 leaves the toolbar no room"
            ),
            "{json}"
        );
        assert!(json.contains("\"level\":\"refused\""), "{json}");
    }

    #[test]
    fn parts_lists_a_deleted_part_with_a_null_box() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let json = unsafe {
            let body = "format = 2\nlayout.big.title = none\n";
            let p = parts(body.as_ptr(), body.len(), 0, 0, 0);
            std::str::from_utf8(std::slice::from_raw_parts(p, len()))
                .unwrap()
                .to_string()
        };
        assert!(json.contains("{\"slot\":\"title\",\"key\":\"layout.big.title\",\"rect\":null,\"value\":\"none\",\"default\":\"24,516 w"), "{json}");
    }

    #[test]
    fn parts_at_night_are_where_night_draws_them() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let at = |body: &str, night| {
            let p = unsafe { parts(body.as_ptr(), body.len(), 0, 0, night) };
            let all = unsafe { std::slice::from_raw_parts(p, len()) };
            std::str::from_utf8(all).unwrap().to_string()
        };
        let own = "format = 2\nlayout.big.text.1 = 24,300 w200 size 28 \"Hi\"\n";
        let (day, night) = (at(own, 0), at(own, 1));
        assert!(day.contains("text.1") && !day.contains("np.night_cover"));
        // The cover and the title lead to the choice; the theme's words are not drawn.
        assert_eq!(night.matches("\"key\":\"np.night_cover\"").count(), 2);
        assert!(!night.contains("text.1") && night.contains("layout.big.rail"));
        let big = format!("{own}np.night_cover = big\n");
        assert_eq!(at(&big, 1), at(&big, 0));
    }

    fn hand(name: &str, bytes: &[u8]) -> usize {
        unsafe { file(name.as_ptr(), name.len(), bytes.as_ptr(), bytes.len()) }
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        let px = [255, 0, 0, 255].repeat((w * h) as usize);
        e.write_header().unwrap().write_image_data(&px).unwrap();
        out
    }

    /// The red pixels of Now Playing at Big.
    fn red(body: &str) -> usize {
        let p = unsafe { draw(body.as_ptr(), body.len(), 0, 0, 0, 0) };
        let px = unsafe { std::slice::from_raw_parts(p, 480 * 800 * 4) };
        (px.as_chunks::<4>().0.iter())
            .filter(|p| **p == [255, 0, 0, 255])
            .count()
    }

    #[test]
    fn a_themes_files_are_drawn_and_held_to_the_players_rules() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let body = "format = 2\npicture.sticker.1 = s.png @ 10,60\n";
        // Named, not handed over: it loads, with a warning, and draws without.
        let json = ask(verdict, body);
        assert!(json.contains("\"problems\":[]"), "{json}");
        assert!(json.contains("s.png is not added"), "{json}");
        assert_eq!(red(body), 0);
        // Handed over: drawn where it says, also after an edit that keeps the name.
        assert_eq!(hand("s.png", &png(40, 30)), png(40, 30).len());
        assert!(!ask(verdict, body).contains("not added"));
        assert_eq!(red(body), 1200);
        assert_eq!(red(&body.replace("10,60", "100,90")), 1200);
        // Moved off the panel, the wrong size, not a picture: the player's own words.
        let json = ask(verdict, &body.replace("10,60", "470,60"));
        assert!(json.contains("runs off the screen"), "{json}");
        assert_eq!(red(body), 1200, "and back");
        hand("s.png", &png(300, 30));
        assert!(ask(verdict, body).contains("at most 192 x 192"));
        hand("s.png", b"nope");
        assert!(ask(verdict, body).contains("not a PNG"));
        hand("s.png", &vec![0; (1 << 20) + 1]);
        assert!(ask(verdict, body).contains("far larger"));
        unsafe { unfile("s.png".as_ptr(), 5) };
        assert!(ask(verdict, body).contains("s.png is not added"));
    }

    #[test]
    fn a_themes_font_changes_the_letters() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let font = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cinder-ui/assets/fonts/AtkinsonHyperlegible-Regular.ttf"
        );
        let shot = |b: &str| unsafe {
            std::slice::from_raw_parts(draw(b.as_ptr(), b.len(), 1, 0, 0, 0), 480 * 800 * 4)
                .to_vec()
        };
        let body = "format = 2\ntype.font.file = My.ttf\n";
        let plain = shot(body);
        hand("My.ttf", &std::fs::read(font).unwrap());
        assert!(shot(body) != plain);
        hand("My.ttf", b"not a font");
        assert!(ask(verdict, body).contains("not a font Cinder can read"));
        unsafe { unfile(std::ptr::NonNull::dangling().as_ptr(), 0) };
        assert!(shot(body) == plain);
    }

    #[test]
    fn a_cover_handed_over_is_drawn_and_a_wrong_one_is_not_taken() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let body = "format = 2\n";
        let shot = |sample| unsafe {
            let p = draw(body.as_ptr(), body.len(), 0, 0, 0, sample);
            std::slice::from_raw_parts(p, 480 * 800 * 4).to_vec()
        };
        let blue = [0, 0, 255].repeat(64 * 64);
        let give = |b: &[u8]| unsafe { cover(b.as_ptr(), b.len()) };
        let (plain, none) = (shot(0), shot(3));
        assert_eq!([give(&blue[3..]), give(&[])], [0, 0]);
        assert_eq!(shot(0), plain);
        assert_eq!(give(&blue), 1);
        let at = (200 * 480 + 240) * 4;
        assert_eq!(shot(0)[at..at + 3], [0, 0, 255]);
        assert_eq!(shot(3), none, "a song without a cover still has none");
        cinder_ui::samples::set(vec![]);
        assert_eq!(shot(0), plain);
    }
}
