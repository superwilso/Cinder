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

/// `{"name": …, "problems": […]}`: no problems and the player would load it.
///
/// # Safety
/// `p` and `n` are text from `alloc`.
#[no_mangle]
pub unsafe extern "C" fn verdict(p: *const u8, n: usize) -> *const u8 {
    let (body, utf8) = text(p, n);
    with(|s| {
        let (d, _, errs) = read(s, body, utf8);
        let errs = list(errs.iter().map(|e| json_str(e)));
        give(
            s,
            format!("{{\"name\":{},\"problems\":{errs}}}", json_str(&d.name)),
        )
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
        let one = |(key, part): (String, cinder_ui::slots::Spot)| {
            let (x, y, w, h) = part.rect;
            format!(
                "{{\"slot\":{},\"key\":{},\"rect\":[{x},{y},{w},{h}],\"value\":{}}}",
                json_str(part.slot),
                json_str(&key),
                json_str(&part.value)
            )
        };
        give(s, list(all.into_iter().map(one)))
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
