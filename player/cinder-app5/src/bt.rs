//! Bluetooth: what the shell reports (devices, the scan, a pairing question, what the link uses),
//! the rows its pages show, and what a tap asks the shell for. The radio is the shell's; a row
//! goes back to it as its index in the list the shell gave, never as an address.

use crate::{settings, words};
use cinder_ui::bluetooth as names;
use cinder_ui::i18n::text;
use cinder_ui::parts5::Chip;
use cinder_ui::set5::{Glyph, Kind, Row};
use cinder_ui::ui_format;
use std::ffi::c_char;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Main,
    /// Looking for a new device.
    Pair,
    Quality,
    Forget,
    /// The Bluetooth receiver (`receiver.rs`).
    Receiver,
}

#[derive(Clone, Debug, Default)]
pub struct Device {
    pub name: String,
    pub kind: String,
    pub connected: bool,
}

impl Device {
    /// All there is to tell two apart by: the shell keeps the addresses.
    fn who(&self) -> (String, String) {
        (self.name.clone(), self.kind.clone())
    }
}

/// A pairing question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    /// 1 compare the number, 2 type it on the other device, 3 allow.
    pub kind: i32,
    pub name: String,
    pub code: u32,
}

#[derive(Default)]
struct State {
    paired: Vec<Device>,
    found: Vec<Device>,
    scanning: bool,
    prompt: Option<Prompt>,
    connected: String,
    codec_now: u32,
    aac: bool,
    xq: bool,
    absolute: bool,
    /// The row of the last connect, forget or pair, for the shell to take once.
    row: Option<usize>,
    /// The device Forget was tapped on once, by name and kind: its row can move before the second.
    asked: Option<(String, String)>,
    /// When a connect was asked for. The shell never says one failed, so it ends by itself.
    connecting: Option<Instant>,
    /// The HCI capture is recording (Debug log). Never saved: every start begins with it off, as
    /// in v0.4, so a forgotten switch cannot record across restarts.
    debug_log: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static REV: AtomicU64 = AtomicU64::new(0);

/// Bumped when something a page shows changed.
pub fn rev() -> u64 {
    REV.load(Ordering::SeqCst)
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap();
    f(g.get_or_insert_with(|| State {
        absolute: true,
        ..State::default()
    }))
}

fn change(f: impl FnOnce(&mut State)) {
    with(f);
    REV.fetch_add(1, Ordering::SeqCst);
}

pub fn connected() -> String {
    with(|s| s.connected.clone())
}

pub fn prompt() -> Option<Prompt> {
    with(|s| s.prompt.clone())
}

pub fn scanning() -> bool {
    with(|s| s.scanning)
}

/// Forget was tapped once on row `i`.
pub fn ask_forget(i: usize) {
    change(|s| s.asked = s.paired.get(i).map(Device::who));
}

/// Where the device asked about at row `i` is now, as the list can change between the two taps.
/// None once it is gone, or when two others are just like it.
pub fn asked(i: usize) -> Option<usize> {
    with(|s| {
        let who = s.asked.as_ref()?;
        if s.paired.get(i).is_some_and(|d| d.who() == *who) {
            return Some(i);
        }
        let mut like = (0..s.paired.len()).filter(|&k| s.paired[k].who() == *who);
        like.next().filter(|_| like.next().is_none())
    })
}

/// Looking for devices, or connecting to one: the ring in the status bar (v0.4's rule, and its
/// 30 s for a connect nothing came of).
pub fn busy() -> bool {
    const CONNECT: Duration = Duration::from_secs(30);
    on() && with(|s| s.scanning || s.connecting.is_some_and(|t| t.elapsed() < CONNECT))
}

pub fn set_scanning(on: bool) {
    change(|s| s.scanning = on);
}

pub const ACT_CODEC: i32 = 17;
pub const ACT_TOGGLE: i32 = 26;
const ACT_DISCONNECT: i32 = 27;
const ACT_CONNECT: i32 = 28;
const ACT_FORGET: i32 = 29;
const ACT_PAIRED: i32 = 30;
pub const ACT_SCAN: i32 = 31;
const ACT_PAIR: i32 = 32;
const ACT_YES: i32 = 33;
const ACT_NO: i32 = 34;
pub const ACT_ENHANCED: i32 = 35;
/// The Debug log switch moved: the shell reads `cinder_get_bt_debug_log` (`bt_debug_log.h`).
const ACT_DEBUG_LOG: i32 = 47;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Nothing,
    Switch,
    /// Connect the paired device, or hang up on it.
    Device(usize),
    Forget(usize),
    Scan,
    Pair(usize),
    Codec,
    Ldac,
    Enhanced,
    Fine,
    Answer(bool),
    DebugLog,
    /// One of [`tiles`].
    Tile,
    /// A row of the Receiver page.
    Rx(crate::receiver::Do),
}

/// The Places tile's line: what it is connected to, or Off.
pub fn tile_sub() -> String {
    match connected() {
        _ if !on() => text("Off").to_string(),
        name if name.is_empty() => text("Not connected").to_string(),
        name => name,
    }
}

pub fn title(p: Page) -> &'static str {
    text(match p {
        Page::Main => "Bluetooth",
        Page::Pair => "Pair a new device",
        Page::Quality => "Sound quality",
        Page::Forget => "Forget a device",
        Page::Receiver => return crate::receiver::title(),
    })
}

pub fn on() -> bool {
    settings::flag("bt_on", true)
}

/// The pages under the Bluetooth page's tiles, in their order.
pub fn tiles() -> Vec<Page> {
    let mut all = vec![Page::Pair, Page::Quality, Page::Receiver, Page::Forget];
    if with(|s| s.paired.is_empty()) {
        all.pop();
    }
    all
}

/// The codec the headphones play with now, once the link says.
fn codec_now() -> Option<String> {
    let (raw, xq, none) = with(|s| (s.codec_now, s.xq, s.connected.is_empty()));
    let xq = xq && settings::num("bt_codec", 0) as u8 != names::SBC_STD;
    (raw > 0 && !none).then(|| names::link_codec_label(raw as u8, xq).to_string())
}

/// The codecs to choose from, as v0.4 orders them.
fn codecs() -> Vec<u8> {
    let (aac, xq) = with(|s| (s.aac, s.xq));
    names::choices(aac, xq).to_vec()
}

pub fn rows(p: Page, asking: Option<usize>) -> (Vec<Row>, Vec<Do>) {
    let mut out: Vec<(Row, Do)> = Vec::new();
    let mut put = |label: &str, sub: &str, kind: Kind, d: Do| {
        let row = Row {
            label: label.to_string(),
            sub: sub.to_string(),
            kind,
        };
        out.push((row, d));
    };
    match p {
        Page::Main => {
            put(text("Bluetooth"), "", Kind::Toggle(on()), Do::Switch);
            if on() {
                let paired = with(|s| s.paired.clone());
                for (i, d) in paired.iter().enumerate() {
                    let sub = match codec_now().filter(|_| d.connected) {
                        Some(codec) => ui_format!("Connected, {codec}", codec = codec),
                        None if d.connected => text("Connected").to_string(),
                        None if d.kind.is_empty() => text("Paired").to_string(),
                        None => text(&d.kind).to_string(),
                    };
                    let word = text(["Connect", "Disconnect"][d.connected as usize]);
                    let kind = Kind::Card(Glyph::Headphones, word.to_string(), d.connected);
                    put(&d.name, &sub, kind, Do::Device(i));
                }
                let tiles = tiles().into_iter().map(|p| {
                    let (icon, name, sub) = match p {
                        Page::Pair => (Glyph::Plus, "Pair new", "Or touch NFC"),
                        Page::Quality => (Glyph::Noise, "Quality", "Codec and volume"),
                        Page::Forget => (Glyph::Close, "Forget", "A paired device"),
                        _ => (Glyph::Phone, "Receiver", crate::receiver::tile_sub()),
                    };
                    (Some(icon), text(name).to_string(), text(sub).to_string())
                });
                put("", "", Kind::Tiles(tiles.collect(), None), Do::Tile);
                let rec = with(|s| s.debug_log);
                let sub = if rec {
                    text("Recording · switch off to save it to the drive")
                } else {
                    text("Record the radio's traffic for a bug report")
                };
                put(text("Debug log"), sub, Kind::Toggle(rec), Do::DebugLog);
            }
        }
        Page::Pair => {
            let (found, scanning) = with(|s| (s.found.clone(), s.scanning));
            let state = if scanning {
                text("Searching…")
            } else {
                text("Search again")
            };
            let sub = text("Put the headphones in pairing mode, close to the player");
            put(state, "", Kind::Button(Chip::On), Do::Scan);
            put(sub, "", Kind::Note, Do::Nothing);
            for (i, d) in found.iter().enumerate() {
                let kind = Kind::Card(Glyph::Headphones, text("Pair").to_string(), false);
                put(&d.name, text(&d.kind), kind, Do::Pair(i));
            }
        }
        Page::Quality => {
            let all = codecs();
            let now = settings::num("bt_codec", 0) as u8;
            let xq = with(|s| s.xq);
            let words = all
                .iter()
                .map(|c| names::codec_name(*c, xq).to_string())
                .collect();
            let at = all.iter().position(|c| *c == now).unwrap_or(0);
            let sub = names::codec_info(now, xq).0;
            put(text("Codec"), sub, Kind::Pick(words, at), Do::Codec);
            if names::shows_ldac(now) {
                let q = settings::num("bt_ldac_quality", 0).clamp(0, 3) as usize;
                let words = ["Auto", "990", "660", "330"].map(|w| text(w).to_string());
                put(
                    text("LDAC quality"),
                    text("kbps. Auto follows the signal"),
                    Kind::Pick(words.into(), q),
                    Do::Ldac,
                );
            }
            let able = with(|s| s.absolute);
            let sub = if able {
                text("The buttons set the headphones’ own level")
            } else {
                text("These headphones do not take a level from the player")
            };
            put(
                text("Use Enhanced Mode"),
                sub,
                Kind::Toggle(settings::flag("bt_enhanced", true)),
                Do::Enhanced,
            );
            // How much one step is differs between headphones, so the span is a choice.
            let words = ["Off", "1 dB", "2 dB", "3 dB"].map(|w| text(w).to_string());
            put(
                text("Fine volume"),
                text("Splits one press of the headphones’ own steps into half decibels"),
                Kind::Pick(words.into(), crate::volume::fine().into()),
                Do::Fine,
            );
        }
        Page::Receiver => {
            let (rows, acts) = crate::receiver::rows(asking);
            return (rows, acts.into_iter().map(Do::Rx).collect());
        }
        Page::Forget => {
            let paired = with(|s| s.paired.clone());
            let asking = asking.and_then(asked);
            for (i, d) in paired.iter().enumerate() {
                let asks = asking == Some(i);
                let sub = if asks {
                    text("Tap again to forget it")
                } else {
                    ""
                };
                put(&short(&d.name), sub, Kind::Act(asks), Do::Forget(i));
            }
        }
    }
    out.into_iter().unzip()
}

/// A name may be 248 bytes long: cut where something that must stay on the screen follows it.
fn short(name: &str) -> String {
    match name.char_indices().nth(60) {
        Some((end, _)) => format!("{}\u{2026}", &name[..end]),
        None => name.to_string(),
    }
}

/// The pairing question's rows.
pub fn prompt_rows(p: &Prompt) -> (Vec<Row>, Vec<Do>) {
    let row = |label: &str, kind| Row {
        label: label.to_string(),
        sub: String::new(),
        kind,
    };
    let mut rows = vec![(row(&short(&p.name), Kind::Info(String::new())), Do::Nothing)];
    if p.kind != 3 {
        // Six figures, as the other device shows them.
        let code = format!("{:06}", p.code);
        rows.push((row(text("Code"), Kind::Info(code)), Do::Nothing));
    }
    if p.kind != 2 {
        rows.push((row(text("Pair"), Kind::Button(Chip::On)), Do::Answer(true)));
    }
    rows.push((
        row(text("Cancel"), Kind::Button(Chip::Off)),
        Do::Answer(false),
    ));
    rows.into_iter().unzip()
}

pub fn prompt_title(p: &Prompt) -> &'static str {
    text(match p.kind {
        1 => "Is this the code it shows?",
        2 => "Type this code on it",
        _ => "Pair with it?",
    })
}

/// Carry a tap out: the settings to write, and the shell's action.
pub fn choose(d: Do, k: usize) -> (Option<settings::Save>, i32) {
    let save = |key: &str, v: String| settings::set(key, &v);
    let flip = |key: &str| {
        let now = !settings::flag(key, true);
        settings::set(key, if now { "1" } else { "0" })
    };
    match d {
        Do::Nothing | Do::Tile => (None, 0),
        Do::Switch => (flip("bt_on"), ACT_TOGGLE),
        Do::Device(i) => {
            let up = with(|s| s.paired.get(i).is_some_and(|d| d.connected));
            change(|s| (s.row, s.connecting) = (Some(i), (!up).then(Instant::now)));
            (None, if up { ACT_DISCONNECT } else { ACT_CONNECT })
        }
        Do::Forget(i) => {
            change(|s| s.row = Some(i));
            (None, ACT_FORGET)
        }
        Do::Pair(i) => {
            change(|s| (s.row, s.connecting) = (Some(i), Some(Instant::now())));
            (None, ACT_PAIR)
        }
        Do::Scan => {
            set_scanning(!scanning());
            (None, ACT_SCAN)
        }
        Do::Codec => {
            let id = codecs().get(k).copied().unwrap_or(0);
            (save("bt_codec", id.to_string()), ACT_CODEC)
        }
        Do::Ldac => (save("bt_ldac_quality", k.min(3).to_string()), ACT_CODEC),
        Do::Enhanced => (flip("bt_enhanced"), ACT_ENHANCED),
        // The shell reads the trim by itself.
        Do::Fine => (crate::volume::set_fine(k.min(3) as u8), 0),
        Do::Answer(yes) => (None, if yes { ACT_YES } else { ACT_NO }),
        Do::DebugLog => {
            change(|s| s.debug_log = !s.debug_log);
            (None, ACT_DEBUG_LOG)
        }
        // The page's own taps carry their words and action (`receiver::choose`).
        Do::Rx(_) => (None, 0),
    }
}

/// What opening a page asks the shell for first.
pub fn opened(p: Page) -> i32 {
    match p {
        Page::Main | Page::Forget => ACT_PAIRED,
        Page::Pair if on() => {
            set_scanning(true);
            ACT_SCAN
        }
        _ => 0,
    }
}

unsafe fn device(name: *const c_char, kind: *const c_char, connected: bool) -> Device {
    let name = words(name);
    Device {
        // A device with no name yet is still one that can be paired, or forgotten.
        name: if name.is_empty() {
            text("(unnamed)").to_string()
        } else {
            name
        },
        kind: words(kind),
        connected,
    }
}

#[no_mangle]
pub extern "C" fn cinder_bt_paired_clear() {
    change(|s| s.paired.clear());
}

/// # Safety
/// The strings are NULL or NUL-terminated.
#[no_mangle]
pub unsafe extern "C" fn cinder_bt_paired_add(
    name: *const c_char,
    kind: *const c_char,
    connected: libc::c_int,
) {
    let d = device(name, kind, connected != 0);
    change(|s| s.paired.push(d));
}

#[no_mangle]
pub extern "C" fn cinder_bt_found_clear() {
    change(|s| s.found.clear());
}

/// # Safety
/// The strings are NULL or NUL-terminated.
#[no_mangle]
pub unsafe extern "C" fn cinder_bt_found_add(name: *const c_char, kind: *const c_char) {
    let d = device(name, kind, false);
    change(|s| s.found.push(d));
}

/// # Safety
/// `name` is NULL or NUL-terminated.
#[no_mangle]
pub unsafe extern "C" fn cinder_bt_prompt_set(
    kind: libc::c_int,
    name: *const c_char,
    code: libc::c_uint,
) {
    let name = words(name);
    change(|s| s.prompt = (kind > 0).then_some(Prompt { kind, name, code }));
}

#[no_mangle]
pub extern "C" fn cinder_bt_prompt_clear() {
    change(|s| s.prompt = None);
}

/// Is Debug log switched on? Read after `ACT_DEBUG_LOG`.
#[no_mangle]
pub extern "C" fn cinder_get_bt_debug_log() -> libc::c_int {
    with(|s| s.debug_log) as libc::c_int
}

/// The shell stopped the capture at its size limit and saved it (it says so itself): the switch
/// goes off.
#[no_mangle]
pub extern "C" fn cinder_bt_debug_log_stopped() {
    change(|s| s.debug_log = false);
}

#[no_mangle]
pub extern "C" fn cinder_get_bt_scanning() -> libc::c_int {
    scanning() as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_set_bt_scanning(on: libc::c_int) {
    set_scanning(on != 0);
}

/// Taken once: a forget must never be replayed on whatever device has that row later.
#[no_mangle]
pub extern "C" fn cinder_pending_bt_device() -> libc::c_int {
    with(|s| s.row.take()).map_or(-1, |i| i as libc::c_int)
}

/// # Safety
/// `name` is NULL or NUL-terminated.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_bt_connected(name: *const c_char) {
    let name = words(name);
    let changed = with(|s| {
        // The shell polls the link more often than the paired list. Follow the live peer
        // between list reads, keeping the address-matched row when two names are alike.
        let peer = if name.is_empty() {
            None
        } else {
            s.paired
                .iter()
                .position(|d| d.connected && d.name == name)
                .or_else(|| s.paired.iter().position(|d| d.name == name))
        };
        let mut changed = s.connected != name;
        if changed {
            s.connected = name;
            s.connecting = None;
            s.codec_now = 0;
        }
        for (i, d) in s.paired.iter_mut().enumerate() {
            let up = Some(i) == peer;
            changed |= d.connected != up;
            d.connected = up;
        }
        changed
    });
    if changed {
        REV.fetch_add(1, Ordering::SeqCst);
    }
}

#[no_mangle]
pub extern "C" fn cinder_set_bt_negotiated_codec(raw: libc::c_int) {
    if with(|s| s.codec_now) != raw as u32 {
        change(|s| s.codec_now = raw as u32);
    }
}

#[no_mangle]
pub extern "C" fn cinder_set_bt_codecs(aac: libc::c_int, xq: libc::c_int) {
    change(|s| (s.aac, s.xq) = (aac != 0, xq != 0));
}

#[no_mangle]
pub extern "C" fn cinder_set_bt_enhanced_supported(on: libc::c_int) -> libc::c_int {
    let was = with(|s| std::mem::replace(&mut s.absolute, on != 0));
    let moved = was != (on != 0);
    if moved {
        REV.fetch_add(1, Ordering::SeqCst);
    }
    moved as libc::c_int
}

/// The radio's real state: the switch must not claim what it is not. The file keeps what the
/// listener chose.
#[no_mangle]
pub extern "C" fn cinder_set_bt_on(on: libc::c_int) {
    settings::keep("bt_on", if on != 0 { "1" } else { "0" });
    REV.fetch_add(1, Ordering::SeqCst);
}

#[cfg(test)]
pub fn reset() {
    *STATE.lock().unwrap() = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_change_updates_the_row_before_the_next_paired_list() {
        let _turn = settings::fresh();
        reset();
        unsafe {
            cinder_bt_paired_add(c"Buds".as_ptr(), c"".as_ptr(), 0);
            cinder_bt_paired_add(c"Buds".as_ptr(), c"".as_ptr(), 1);
            cinder_bt_paired_add(c"Car".as_ptr(), c"".as_ptr(), 0);
            cinder_set_bt_connected(c"Buds".as_ptr());
        }
        assert_eq!(choose(Do::Device(1), 0).1, ACT_DISCONNECT);
        let before = rev();
        unsafe { cinder_set_bt_connected(c"".as_ptr()) };
        assert_ne!(rev(), before);
        assert_eq!(choose(Do::Device(1), 0).1, ACT_CONNECT);
        assert_eq!(cinder_pending_bt_device(), 1);
        unsafe { cinder_set_bt_connected(c"Car".as_ptr()) };
        assert_eq!(choose(Do::Device(2), 0).1, ACT_DISCONNECT);
        let before = rev();
        unsafe { cinder_set_bt_connected(c"Car".as_ptr()) };
        assert_eq!(rev(), before);
        reset();
    }

    #[test]
    fn a_device_connects_and_hangs_up_and_is_forgotten_by_its_row() {
        let _turn = settings::fresh();
        reset();
        unsafe {
            cinder_bt_paired_add(c"Buds".as_ptr(), c"Earphones".as_ptr(), 1);
            cinder_bt_paired_add(c"".as_ptr(), std::ptr::null(), 0);
        }
        let (rows, acts) = super::rows(Page::Main, None);
        let at = |d| acts.iter().position(|a| *a == d).unwrap();
        assert_eq!(rows[at(Do::Device(1))].label, "(unnamed)");
        assert_eq!(choose(Do::Device(0), 0).1, ACT_DISCONNECT);
        assert_eq!(choose(Do::Device(1), 0).1, ACT_CONNECT);
        assert_eq!(cinder_pending_bt_device(), 1);
        assert_eq!(cinder_pending_bt_device(), -1, "taken once");
        assert_eq!(choose(Do::Forget(0), 0).1, ACT_FORGET);
        assert_eq!(cinder_pending_bt_device(), 0);
        // Off: only the switch is left.
        assert_eq!(choose(Do::Switch, 0).1, ACT_TOGGLE);
        assert_eq!(super::rows(Page::Main, None).0.len(), 1);
        assert_eq!(opened(Page::Pair), 0, "no search with the radio off");
        choose(Do::Switch, 0);
        assert_eq!(opened(Page::Pair), ACT_SCAN);
        assert_eq!(cinder_get_bt_scanning(), 1);
        // The codecs this boot has, and LDAC's quality only where it counts.
        cinder_set_bt_codecs(1, 0);
        let all = codecs();
        let sbc = all.iter().position(|c| *c == 3).unwrap();
        assert_eq!(choose(Do::Codec, sbc).1, ACT_CODEC);
        assert_eq!(settings::cinder_get_bt_codec(), 3);
        assert!(!super::rows(Page::Quality, None).1.contains(&Do::Ldac));
        unsafe { cinder_bt_prompt_set(1, c"Buds".as_ptr(), 42) };
        let p = prompt().unwrap();
        let (rows, acts) = prompt_rows(&p);
        assert_eq!(rows[1].kind, Kind::Info("000042".into()));
        assert_eq!(acts[2..], [Do::Answer(true), Do::Answer(false)]);
        unsafe { cinder_bt_prompt_set(2, c"Buds".as_ptr(), 42) };
        let (_, acts) = prompt_rows(&prompt().unwrap());
        assert!(!acts.contains(&Do::Answer(true)), "nothing to say yes to");
        cinder_bt_prompt_clear();
        assert_eq!(prompt(), None);
        // Debug log: a switch on the main page, off at start, off again when the shell stops it.
        let at = |a: Do| super::rows(Page::Main, None).1.iter().position(|d| *d == a);
        assert!(at(Do::DebugLog).is_some());
        assert_eq!(cinder_get_bt_debug_log(), 0);
        assert_eq!(choose(Do::DebugLog, 0), (None, ACT_DEBUG_LOG));
        assert_eq!(cinder_get_bt_debug_log(), 1);
        cinder_bt_debug_log_stopped();
        assert_eq!(cinder_get_bt_debug_log(), 0);
        reset();
    }
}
