//! The theme editor's module: numbers in, numbers out, no imports. Text goes in as UTF-8 at an
//! address from `alloc`; JSON and pixels come back as an address, valid until the next call, with
//! `len` giving the JSON's length. One thread, so the state is thread-local.
//!
//! A look is leaked each time the theme's meaning changes (`look::set_active`), a few KB each: the
//! editor's own keystrokes that change nothing (comments, spaces) and every redraw of the same
//! theme cost nothing, but a long session of real edits grows by that much per edit.

use cinder_ui::json::json_str;
use cinder_ui::look::DataLook;
use cinder_ui::preview::{self, Shot, SCREENS};
use cinder_ui::text::FontSet;
use cinder_ui::theme::Tokens;
use cinder_ui::{hostile, palette};
use std::cell::RefCell;

struct State {
    fonts: Option<FontSet>,
    palettes: Vec<palette::Palette>,
    /// The last text read, what it parsed to and what was wrong with it.
    theme: Option<(String, DataLook, Vec<String>)>,
    pixels: Vec<u8>,
    json: String,
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State {
        fonts: None,
        palettes: Vec::new(),
        theme: None,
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
        let (d, mut errs) = DataLook::parse_lenient("mine", &body);
        if !utf8 {
            errs.insert(0, "the text is not UTF-8".into());
        }
        s.theme = Some((body, d, errs));
    }
    let (_, d, errs) = s.theme.as_ref().unwrap();
    (d.clone(), d.own_tokens(&s.palettes).0, errs.clone())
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

/// The theme at `p` drawn on `screen`: 480 × 800 RGBA. Whatever lines were good are drawn.
///
/// # Safety
/// `p` and `n` are text from `alloc`.
#[no_mangle]
pub unsafe extern "C" fn draw(
    p: *const u8,
    n: usize,
    screen: u32,
    huge: u32,
    night: u32,
    sample: u32,
) -> *const u8 {
    let (body, utf8) = text(p, n);
    with(|s| {
        let (d, tokens, _) = read(s, body, utf8);
        let f = s.fonts.get_or_insert_with(FontSet::load);
        let shot = Shot {
            screen: (screen as usize).min(SCREENS.len() - 1),
            huge: huge != 0,
            night: night != 0,
            sample: sample as usize,
        };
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
        let (d, _, errs) = read(s, body, utf8);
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

/// The parts of Now Playing (`screen` 0) or the lock (4) that a `layout.` key places.
///
/// # Safety
/// `p` and `n` are text from `alloc`.
#[no_mangle]
pub unsafe extern "C" fn parts(
    p: *const u8,
    n: usize,
    screen: u32,
    huge: u32,
    _night: u32,
) -> *const u8 {
    let (body, utf8) = text(p, n);
    with(|s| {
        let (d, _, _) = read(s, body, utf8);
        let all = match screen {
            0 | 4 => d.sizes.parts(screen == 4, huge != 0),
            _ => Vec::new(),
        };
        give(s, cinder_ui::contract::warn::parts_json(&all))
    })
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
    fn the_verdict_carries_warnings_and_marks() {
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
        let json = unsafe {
            let body = "format = 2\nlayout.big.title = none\n";
            let p = parts(body.as_ptr(), body.len(), 0, 0, 0);
            std::str::from_utf8(std::slice::from_raw_parts(p, len()))
                .unwrap()
                .to_string()
        };
        assert!(json.contains("{\"slot\":\"title\",\"key\":\"layout.big.title\",\"rect\":null,\"value\":\"none\",\"default\":\"24,516 w"), "{json}");
    }
}
