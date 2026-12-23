//! The Sound pages past the effects: DAC EQ, the volume curve, the headphone EQ, crossfeed, noise
//! cancelling and Soundscapes. The same keys, defaults and limits as v0.4 (`cinder-ui` `dac_eq.rs`,
//! `vol_curve.rs`, `hp_eq.rs`, `nc.rs`, `soundscape.rs`), so a rollback finds them as they were.

use crate::settings::{self, Save};
use crate::sound::{bands, bits, Do, Page};
use cinder_core::mono_flags;
use cinder_ui::i18n::text;
use cinder_ui::profile::Output;
use cinder_ui::set5::{Glyph, Kind, Row};
use cinder_ui::soundscape::{self as scape, Route};
use cinder_ui::{dac_eq, hp_eq, nc, vol_curve as vc};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const ACT_DAC_EQ: i32 = 48;
pub const ACT_AMBIENT: i32 = 51;
pub const ACT_VOL_CURVE: i32 = 60;

type Rows = Vec<(Row, Do)>;

fn row(label: &str, sub: &str, kind: Kind, d: Do) -> (Row, Do) {
    let row = Row {
        label: label.to_string(),
        sub: sub.to_string(),
        kind,
    };
    (row, d)
}

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(|w| text(w).to_string()).collect()
}

fn list(v: impl IntoIterator<Item = impl ToString>) -> String {
    let all: Vec<String> = v.into_iter().map(|n| n.to_string()).collect();
    all.join(",")
}

// ── Which equalizer the jack has ───────────────────────────────────────────────────────────────

/// The codec carries the jack's curve (`jack_eq`). A file from before the key has the codec's,
/// unless its ten bands are not flat: v0.4's rule, so an upgrade keeps the curve people hear.
pub fn on_codec() -> bool {
    match settings::get("jack_eq") {
        Some(v) => v != "10band",
        None => bands::<10>("eq") == [0; 10],
    }
}

/// The answer above in writing, before the ten bands move: a first curve would otherwise take the
/// jack off the codec by itself.
pub fn pin_jack_eq() -> Vec<Save> {
    let v = if on_codec() { "dac" } else { "10band" };
    match settings::get("jack_eq") {
        Some(_) => vec![],
        None => settings::set("jack_eq", v).into_iter().collect(),
    }
}

pub fn output() -> Output {
    let dac = crate::usbdac::cinder_get_usb_dac() != 0;
    cinder_ui::profile::output_for(dac, crate::volume::on_bt())
}

#[no_mangle]
pub extern "C" fn cinder_get_profile_output() -> libc::c_int {
    output().idx() as libc::c_int
}

/// Has the output moved on or off the jack since the last call, with the codec carrying the jack's
/// curve? The shell then gives Sony's ten bands and the codec their halves again. Also when the
/// song's album brought a sound of its own.
#[no_mangle]
pub extern "C" fn cinder_take_profile_apply() -> libc::c_int {
    static LAST: AtomicI32 = AtomicI32::new(0);
    let now = cinder_get_profile_output();
    let was = LAST.swap(now, SeqCst);
    let jack = Output::Jack.idx() as libc::c_int;
    let moved = crate::presets::take_moved();
    (moved || was != now && (was == jack || now == jack) && on_codec()) as libc::c_int
}

// ── DAC EQ ─────────────────────────────────────────────────────────────────────────────────────

fn dac() -> [i8; dac_eq::BANDS] {
    crate::sound::bands_in("dac_eq", dac_eq::BAND_MIN.into(), dac_eq::BAND_MAX.into())
}

/// # Safety
/// `out` is NULL or has room for five.
#[no_mangle]
pub unsafe extern "C" fn cinder_get_dac_eq(out: *mut libc::c_schar) -> libc::c_int {
    if out.is_null() {
        return 0;
    }
    for (i, b) in dac().iter().enumerate() {
        *out.add(i) = *b as libc::c_schar;
    }
    dac_eq::BANDS as libc::c_int
}

/// The starting curves: flat, v0.4's four, and the ten-band one brought to five.
fn dac_presets() -> Vec<[i8; dac_eq::BANDS]> {
    let mut all = vec![[0; dac_eq::BANDS]];
    all.extend(dac_eq::PRESETS.iter().map(|p| p.1));
    all.push(dac_eq::fit(bands("eq")));
    all
}

/// The names [`dac_presets`] goes by.
fn dac_names() -> Vec<String> {
    let mut names = words(&["Flat"]);
    names.extend(dac_eq::PRESETS.iter().map(|p| text(p.0).to_string()));
    names.push(text("Ten bands").to_string());
    names
}

fn dac_at() -> Option<usize> {
    let now = dac();
    dac_presets().iter().position(|p| *p == now)
}

pub fn dac_word() -> String {
    let own = || text("Your own").to_string();
    dac_at().map_or_else(own, |i| dac_names()[i].clone())
}

pub fn dac_rows() -> Rows {
    let direct = bits("adv") & 1 != 0;
    let sub = match (direct, on_codec()) {
        (true, _) => text("Source Direct is on — held flat until it is off"),
        (_, true) => text("In place of the ten bands, which stay for Bluetooth"),
        _ => text("Off: the 10-band runs on the jack too, on the processor"),
    };
    let on = Kind::Toggle(on_codec());
    let mut out = vec![row(text("Use on the headphone jack"), sub, on, Do::JackEq)];
    // The helper that writes the codec's curve is the volume curve's.
    if !CURVE_OK.load(SeqCst) {
        let why = text("Needs the installer's volume curve option");
        out.push(row(why, "", Kind::Note, Do::None));
        return out;
    }
    let kind = Kind::Pick(dac_names(), dac_at().unwrap_or(usize::MAX));
    out.push(row("", "", kind, Do::DacPreset));
    let now = dac();
    for (i, (name, v)) in ["Bass", "400", "1.5k", "4k", "Treble"]
        .iter()
        .zip(now)
        .enumerate()
    {
        let (lo, hi) = (dac_eq::BAND_MIN.into(), dac_eq::BAND_MAX.into());
        let kind = Kind::Slider(lo, hi, v.into(), crate::sound::db(v));
        out.push(row(text(name), "", kind, Do::DacBand(i)));
    }
    out
}

// ── Volume curve ───────────────────────────────────────────────────────────────────────────────

/// `cinder-voltable` is on the player: the installer's volume-curve option.
static CURVE_OK: AtomicBool = AtomicBool::new(false);
/// Your own points while Smooth is in use.
const MINE: &str = "v5_vol_mine";

fn points(key: &str) -> [u8; vc::POINTS] {
    let v = settings::get(key).unwrap_or_default();
    let all: Vec<u8> = v.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    let all = <[u8; vc::POINTS]>::try_from(all).unwrap_or(vc::STRAIGHT);
    if vc::valid(&all) {
        all
    } else {
        vc::STRAIGHT
    }
}

/// The curve in use: Sony's when the owner's is off.
fn curve() -> [u8; vc::POINTS] {
    match settings::flag("vol_curve_on", false) {
        true => points("vol_curve"),
        false => vc::STRAIGHT,
    }
}

const CURVES: [&str; 3] = ["Sony", "Smooth", "Mine"];
fn curve_at() -> usize {
    match settings::flag("vol_curve_on", false) {
        false => 0,
        true if points("vol_curve") == vc::EVERY_STEP => 1,
        true => 2,
    }
}

pub fn curve_word() -> String {
    text(CURVES[curve_at()]).to_string()
}

pub fn curve_rows() -> Rows {
    if !CURVE_OK.load(SeqCst) {
        let why = text("Needs the installer's volume curve option");
        return vec![row(why, "", Kind::Note, Do::None)];
    }
    let mut out = vec![
        row(
            "",
            "",
            Kind::Pick(words(&CURVES), curve_at()),
            Do::CurvePick,
        ),
        row(
            text("Along the bottom: the volume you choose. Upright: how loud it is."),
            "",
            Kind::Note,
            Do::None,
        ),
    ];
    for (i, (at, v)) in vc::STRAIGHT.iter().zip(curve()).enumerate() {
        let kind = Kind::Slider(0, vc::MAX.into(), v.into(), v.to_string());
        out.push(row(&at.to_string(), "", kind, Do::CurvePoint(i)));
    }
    out
}

/// # Safety
/// `out` is NULL or has room for seven.
#[no_mangle]
pub unsafe extern "C" fn cinder_get_vol_curve(out: *mut libc::c_uchar) -> libc::c_int {
    if out.is_null() || !settings::flag("vol_curve_on", false) {
        return 0;
    }
    for (i, p) in points("vol_curve").iter().enumerate() {
        *out.add(i) = *p;
    }
    vc::POINTS as libc::c_int
}

/// 0: no helper. 1: it is there. 2: and the owner's curve is the one applied at start. 3: another
/// one is (an Update chose it), so the switch here goes off.
#[no_mangle]
pub extern "C" fn cinder_set_vol_curve_available(ok: libc::c_int) {
    CURVE_OK.store(ok != 0, SeqCst);
    if ok == 3 && settings::flag("vol_curve_on", false) {
        if let Some(save) = settings::set("vol_curve_on", "0") {
            crate::backend().send(crate::backend::Cmd::Save(save));
        }
    }
}

// ── Headphone EQ and crossfeed: libcinder_mono.so ──────────────────────────────────────────────

/// The library is in Sony's sound service: soundscapes can mix over music.
static HOOK: AtomicBool = AtomicBool::new(false);

#[no_mangle]
pub extern "C" fn cinder_set_mono_shim(on: libc::c_int) {
    HOOK.store(on != 0, SeqCst);
}

struct HpEq {
    /// The profiles on the drive, and when they were listed.
    names: Vec<String>,
    at: Option<Instant>,
    /// The choice last handed to the library, and what was wrong with it.
    done: Option<String>,
    error: String,
}

static HPEQ: Mutex<HpEq> = Mutex::new(HpEq {
    names: Vec::new(),
    at: None,
    done: None,
    error: String::new(),
});

fn hpeq_dir() -> Option<std::path::PathBuf> {
    settings::dir().map(|d| d.join(hp_eq::DIR))
}

/// Once a second, and after a change: hand the library the crossfeed and the profile when they are
/// not what it has. The first call also clears what a crash left behind.
pub fn sync() {
    if !settings::loaded() {
        return;
    }
    mono_flags::crossfeed(settings::flag("crossfeed", false));
    let want = settings::get("hpeq").unwrap_or_default();
    let mut h = HPEQ.lock().unwrap();
    if h.done.as_ref() != Some(&want) {
        h.error = match mono_flags::hpeq_play(hpeq_dir().as_deref(), &want) {
            Ok(()) => String::new(),
            Err(e) => format!("{}: {e}", hp_eq::label(&want)),
        };
        // One that failed is tried again: at start the drive may not be there yet.
        h.done = h.error.is_empty().then_some(want);
    }
}

/// The page asks on every drawing: the folder is listed again only after a few seconds.
fn profiles() -> (Vec<String>, String) {
    let mut h = HPEQ.lock().unwrap();
    if h.at.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
        h.names = mono_flags::hpeq_names(hpeq_dir().as_deref());
        h.at = Some(Instant::now());
    }
    (h.names.clone(), h.error.clone())
}

pub fn hpeq_row() -> (Row, Do) {
    let (names, error) = profiles();
    let label = text("Headphone EQ");
    if names.is_empty() {
        let how = text("Copy AutoEQ profiles to cinder_eq");
        return row(label, how, Kind::Info(String::new()), Do::None);
    }
    let cur = settings::get("hpeq").unwrap_or_default();
    let at = names.iter().position(|n| *n == cur).map_or(0, |i| i + 1);
    let mut all = words(&["Off"]);
    all.extend(names.iter().map(|n| hp_eq::label(n).to_string()));
    row(label, &error, Kind::Pick(all, at), Do::HpEq)
}

// ── Noise cancelling ───────────────────────────────────────────────────────────────────────────

/// Sony's NC earphones are in, and the player has Sony's ambient filter.
static NC_PLUG: AtomicBool = AtomicBool::new(false);
static NC_AMBIENT: AtomicBool = AtomicBool::new(false);

pub fn nc_in() -> bool {
    NC_PLUG.load(SeqCst)
}

fn nc_model() -> usize {
    settings::num("nc_model", 0).clamp(0, nc::MODELS.len() as i32 - 1) as usize
}

/// The mode in use: one these earphones cannot run is Off.
fn nc_mode() -> usize {
    let m = settings::num("nc_mode", 0).clamp(0, nc::MODES.len() as i32 - 1) as usize;
    match nc::mode_ok(m, nc_model(), NC_AMBIENT.load(SeqCst)) {
        true => m,
        false => nc::MODE_OFF,
    }
}

pub fn nc_word() -> String {
    text(nc::MODES[nc_mode()].0).to_string()
}

pub fn nc_rows() -> Rows {
    let (model, ambient) = (nc_model(), NC_AMBIENT.load(SeqCst));
    // Ambient sound is the last mode, so leaving it out keeps the others' numbers.
    let modes: Vec<&str> = (0..nc::MODES.len())
        .filter(|&m| nc::mode_ok(m, model, ambient))
        .map(|m| nc::MODES[m].0)
        .collect();
    let why = text(nc::MODES[nc_mode()].1);
    vec![
        row(
            text("Mode"),
            why,
            Kind::Pick(words(&modes), nc_mode()),
            Do::NcMode,
        ),
        row(
            text("Your earphones"),
            text("The plug cannot say which model it is, so pick yours."),
            Kind::Pick(nc::MODELS.map(|m| m.0.to_string()).into(), model),
            Do::NcModel,
        ),
    ]
}

/// The earphones came or went. Going takes the page with them.
#[no_mangle]
pub extern "C" fn cinder_set_nc_plug(plug: libc::c_int, ambient_ok: libc::c_int) {
    let was = NC_PLUG.swap(plug != 0, SeqCst);
    NC_AMBIENT.store(ambient_ok != 0, SeqCst);
    if was != (plug != 0) {
        crate::with_ui(|u| {
            u.nc_plug_changed();
            0
        });
    }
}

/// The two codec items to write, each NUL-terminated in `n` bytes: 1, or 0 with nothing written
/// when no NC earphones are in.
///
/// # Safety
/// `mode` and `model` each point to `n` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn cinder_get_nc(
    mode: *mut libc::c_char,
    model: *mut libc::c_char,
    n: libc::c_int,
) -> libc::c_int {
    let (m, t) = (nc::MODES[nc_mode()].2, nc::MODELS[nc_model()].1);
    if !nc_in() || mode.is_null() || model.is_null() || n as usize <= m.len().max(t.len()) {
        return 0;
    }
    for (dst, src) in [(mode, m), (model, t)] {
        std::ptr::copy_nonoverlapping(src.as_ptr(), dst.cast(), src.len());
        *dst.add(src.len()) = 0;
    }
    1
}

// ── Soundscapes ────────────────────────────────────────────────────────────────────────────────

static ROUTE: AtomicU8 = AtomicU8::new(0);

fn scape_id() -> u8 {
    let id = settings::num("ambient", scape::DEFAULT_SOUND.into());
    match scape::SOUNDS.iter().any(|s| i32::from(s.0) == id) {
        true => id as u8,
        false => scape::DEFAULT_SOUND,
    }
}

fn scape_on() -> bool {
    settings::flag("ambient_on", false)
}

/// The two levels in percent: on its own, and with music.
fn levels() -> (u8, u8) {
    let v = settings::get("ambient_levels").unwrap_or_default();
    let mut it = v.split(',').map(|p| p.trim().parse::<u8>());
    match (it.next(), it.next()) {
        (Some(Ok(a)), Some(Ok(m))) => (a.min(100), m.min(100)),
        _ => (scape::DEFAULT_ALONE, scape::DEFAULT_MUSIC),
    }
}

/// An alarm's soundscape is heard: a level of 0 on its own would be a silent alarm.
pub fn audible_alone() {
    let (a, m) = levels();
    if a == 0 {
        settings::keep("ambient_levels", &list([scape::DEFAULT_ALONE, m]));
    }
}

/// The soundscape picked, by name.
pub fn scape_name() -> &'static str {
    let id = scape_id();
    scape::SOUNDS
        .iter()
        .find(|s| s.0 == id)
        .map_or("", |s| text(s.1))
}

/// Where it is heard right now, which is not the same as being switched on.
fn scape_now() -> &'static str {
    if !scape_on() {
        return text("Off. Tap a sound to start it.");
    }
    text(match Route::from_code(ROUTE.load(SeqCst)) {
        Route::OverMusic => "Playing over the music. Tap it again to stop.",
        Route::AloneJack => "Playing on its own, in the headphones. Tap it again to stop.",
        Route::AloneBt => "Playing on its own, over Bluetooth. Tap it again to stop.",
        Route::OverStream => "Playing over USB-DAC or the radio. Tap it again to stop.",
        Route::NoHook => "Silent while music plays. Over music it needs the installer's mono and soundscapes option.",
        Route::Unavailable => "No output right now.",
        Route::Off | Route::Waiting => "Waiting for the output.",
    })
}

pub fn scape_rows() -> Rows {
    let icons = [
        Glyph::Rain,
        Glyph::Storm,
        Glyph::Beach,
        Glyph::Stream,
        Glyph::Wind,
        Glyph::Fire,
        Glyph::Night,
        Glyph::Noise,
        Glyph::Noise,
        Glyph::Noise,
    ];
    // Short names: five tiles share the width.
    let name = |id: u8, full: &str| match id {
        1 => text("White").to_string(),
        2 => text("Pink").to_string(),
        3 => text("Dark").to_string(),
        _ => text(full).to_string(),
    };
    let tiles = scape::SOUNDS.iter().zip(icons);
    let tiles = tiles.map(|((id, full), g)| (g, name(*id, full))).collect();
    let at = scape::SOUNDS.iter().position(|s| s.0 == scape_id());
    let (alone, music) = levels();
    let level = |v: u8| {
        let step = i32::from(scape::LEVEL_STEP);
        Kind::Slider(0, 100 / step, i32::from(v) / step, format!("{v} %"))
    };
    vec![
        row(
            "",
            "",
            Kind::Icons(tiles, at.filter(|_| scape_on())),
            Do::Scape,
        ),
        row(scape_now(), "", Kind::Note, Do::None),
        row(
            text("On its own"),
            text("While nothing plays"),
            level(alone),
            Do::ScapeAlone,
        ),
        row(text("With music"), "", level(music), Do::ScapeMusic),
    ]
}

/// The sound (0 = off) and its two levels as linear gains in thousandths.
///
/// # Safety
/// Each pointer is NULL or an int's.
#[no_mangle]
pub unsafe extern "C" fn cinder_get_ambient(
    alone: *mut libc::c_int,
    music: *mut libc::c_int,
) -> libc::c_int {
    let (a, m) = levels();
    for (out, pct) in [(alone, a), (music, m)] {
        if !out.is_null() {
            *out = scape::gain_milli(pct).into();
        }
    }
    match scape_on() {
        true => scape_id().into(),
        false => 0,
    }
}

#[no_mangle]
pub extern "C" fn cinder_set_ambient_route(code: libc::c_int) {
    let code = code.clamp(0, 255) as u8;
    if ROUTE.swap(code, SeqCst) != code {
        crate::with_ui(|u| {
            u.sound_changed();
            0
        });
    }
}

// ── Taps and slides ────────────────────────────────────────────────────────────────────────────

/// Carry one of this file's rows out; `k` is the option, or the slider's value.
pub fn choose(d: Do, k: i32) -> (Vec<Save>, i32) {
    let save = |key: &str, v: String| settings::set(key, &v).into_iter().collect::<Vec<_>>();
    let pick = k.max(0) as usize;
    match d {
        // The codec's curve does not move: only whether Sony's ten bands are flat on the jack, so
        // the whole chain is applied again.
        Do::JackEq => {
            let v = if on_codec() { "10band" } else { "dac" };
            (save("jack_eq", v.into()), crate::sound::ACT_SOUND)
        }
        Do::DacPreset => match dac_presets().get(pick) {
            Some(p) => (save("dac_eq", list(p)), ACT_DAC_EQ),
            None => (vec![], 0),
        },
        Do::DacBand(i) => {
            let mut all = dac();
            let step = f32::from(dac_eq::BAND_STEP);
            all[i] = dac_eq::clamp(((k as f32 / step).round() * step) as i8);
            (save("dac_eq", list(all)), ACT_DAC_EQ)
        }
        Do::CurvePick => {
            let now = points("vol_curve");
            let mut out = Vec::new();
            if curve_at() == 2 && pick != 2 {
                out.extend(save(MINE, list(now)));
            }
            match pick {
                0 => {}
                1 => out.extend(save("vol_curve", list(vc::EVERY_STEP))),
                _ if curve_at() == 2 => return (vec![], 0),
                _ => out.extend(save("vol_curve", list(points(MINE)))),
            }
            out.extend(save("vol_curve_on", u8::from(pick != 0).to_string()));
            (out, ACT_VOL_CURVE)
        }
        Do::CurvePoint(i) => {
            let mut all = curve();
            vc::set(&mut all, i, k.clamp(0, vc::MAX.into()) as u8);
            let mut out = save("vol_curve", list(all));
            out.extend(save("vol_curve_on", "1".into()));
            (out, ACT_VOL_CURVE)
        }
        Do::HpEq => {
            let (names, _) = profiles();
            let stem = pick.checked_sub(1).and_then(|i| names.get(i));
            let out = save("hpeq", stem.cloned().unwrap_or_default());
            sync();
            (out, 0)
        }
        Do::Crossfeed => {
            let on = !settings::flag("crossfeed", false);
            let out = save("crossfeed", (on as u8).to_string());
            sync();
            (out, 0)
        }
        // The shell reads these two every second while the earphones are in.
        Do::NcMode => (save("nc_mode", pick.to_string()), 0),
        Do::NcModel => (save("nc_model", pick.to_string()), 0),
        Do::Scape => {
            let Some((id, _)) = scape::SOUNDS.get(pick) else {
                return (vec![], 0);
            };
            let on = !(scape_on() && scape_id() == *id);
            let mut out = save("ambient", id.to_string());
            out.extend(save("ambient_on", (on as u8).to_string()));
            (out, ACT_AMBIENT)
        }
        Do::ScapeAlone | Do::ScapeMusic => {
            let v = (k * i32::from(scape::LEVEL_STEP)).clamp(0, 100) as u8;
            let (a, m) = levels();
            let pair = if d == Do::ScapeAlone { [v, m] } else { [a, v] };
            (save("ambient_levels", list(pair)), ACT_AMBIENT)
        }
        _ => (vec![], 0),
    }
}

/// These run the setuid helper: once, when the finger lifts, never along the way.
pub fn on_lift(d: Do) -> bool {
    matches!(d, Do::DacBand(_) | Do::CurvePoint(_))
}

/// Where the pages' names and rows come from, for [`crate::sound`].
pub fn rows(p: Page) -> Option<Rows> {
    Some(match p {
        Page::Dac => dac_rows(),
        Page::Curve => curve_rows(),
        Page::Nc => nc_rows(),
        Page::Scapes => scape_rows(),
        Page::Presets => crate::presets::rows(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::volume::cinder_set_bt_route as bt;

    fn codec() -> [i8; dac_eq::BANDS] {
        let mut out = [99 as libc::c_schar; dac_eq::BANDS];
        assert_eq!(unsafe { cinder_get_dac_eq(out.as_mut_ptr()) }, 5);
        out
    }

    /// v0.4's default is the codec's curve on the jack with Sony's ten bands flat there: without
    /// this one the jack had no equalizer at all.
    #[test]
    fn the_codec_gets_the_jacks_curve_and_a_new_output_is_said_once() {
        let _turn = settings::fresh();
        bt(0);
        cinder_take_profile_apply();
        settings::keep("jack_eq", "dac");
        settings::keep("dac_eq", "9,-4,0,99,-99");
        let top = dac_eq::BAND_MAX;
        assert_eq!(codec(), [9, -4, 0, top, dac_eq::BAND_MIN]);
        assert_eq!(cinder_take_profile_apply(), 0, "still the jack");
        bt(1);
        assert_eq!(cinder_get_profile_output(), 1);
        assert_eq!(
            (cinder_take_profile_apply(), cinder_take_profile_apply()),
            (1, 0)
        );
        bt(0);
        assert_eq!(
            (cinder_take_profile_apply(), cinder_take_profile_apply()),
            (1, 0)
        );
        // The ten bands on the jack too: the same bands everywhere, nothing to apply again.
        settings::keep("jack_eq", "10band");
        bt(1);
        assert_eq!(cinder_take_profile_apply(), 0);
        bt(0);
        cinder_take_profile_apply();
    }

    /// No `jack_eq` line: the codec, unless ten bands are already set. The first band moved does
    /// not change the answer.
    #[test]
    fn the_ten_bands_do_not_move_to_the_jack_by_themselves() {
        let _turn = settings::fresh();
        assert!(on_codec());
        crate::sound::choose(Do::Band(0), 8);
        assert!(on_codec());
        assert_eq!(settings::get("jack_eq").as_deref(), Some("dac"));
        let _ = choose(Do::JackEq, 0);
        assert!(!on_codec());
        let _ = choose(Do::DacPreset, dac_names().len() as i32 - 1);
        assert_eq!(codec(), dac_eq::fit(bands("eq")), "my ten bands, in five");
    }

    #[test]
    fn the_volume_curve_rises_and_mine_comes_back_after_smooth() {
        let _turn = settings::fresh();
        let mut out = [0u8; vc::POINTS];
        let mut get = || match unsafe { cinder_get_vol_curve(out.as_mut_ptr()) } {
            0 => None,
            _ => Some(out),
        };
        assert_eq!(get(), None);
        assert_eq!(choose(Do::CurvePoint(3), 10).1, ACT_VOL_CURVE);
        let mine = get().unwrap();
        assert_eq!((mine[3], vc::valid(&mine)), (40, true));
        let _ = choose(Do::CurvePick, 1);
        assert_eq!(get(), Some(vc::EVERY_STEP));
        let _ = choose(Do::CurvePick, 2);
        assert_eq!(get(), Some(mine));
        let _ = choose(Do::CurvePick, 0);
        assert_eq!(get(), None);
        let _ = choose(Do::CurvePick, 2);
        assert_eq!(get(), Some(mine));
        cinder_set_vol_curve_available(3);
        assert_eq!(get(), None, "an Update chose another curve");
    }

    #[test]
    fn a_soundscape_is_a_tap_on_and_a_tap_off() {
        let _turn = settings::fresh();
        let mut lv = [0, 0];
        let [a, m] = &mut lv;
        let mut get = || unsafe { cinder_get_ambient(a, m) };
        assert_eq!(get(), 0);
        let _ = choose(Do::Scape, 1);
        assert_eq!(get(), scape::SOUNDS[1].0.into());
        let _ = choose(Do::Scape, 2);
        assert_eq!(get(), scape::SOUNDS[2].0.into());
        let _ = choose(Do::Scape, 2);
        assert_eq!(get(), 0);
        let _ = choose(Do::ScapeMusic, 10);
        assert_eq!(settings::get("ambient_levels").as_deref(), Some("60,50"));
        get();
        let want = [60, 50].map(|v| libc::c_int::from(scape::gain_milli(v)));
        assert_eq!(lv, want);
    }

    /// Nothing is written without the plug; a mode the earphones cannot run is Off.
    #[test]
    fn noise_cancelling_waits_for_the_plug() {
        let _turn = settings::fresh();
        let get = || {
            let mut b = [[1u8; 32]; 2];
            let [m, t] = &mut b;
            let n = unsafe { cinder_get_nc(m.as_mut_ptr().cast(), t.as_mut_ptr().cast(), 32) };
            let word = |b: &[u8]| {
                String::from_utf8_lossy(b.split(|c| *c == 0).next().unwrap()).into_owned()
            };
            (n == 1).then(|| (word(&b[0]), word(&b[1])))
        };
        let last = nc::MODES.len() as i32 - 1;
        settings::keep("nc_mode", &last.to_string());
        assert_eq!(get(), None);
        NC_PLUG.store(true, SeqCst);
        NC_AMBIENT.store(false, SeqCst);
        assert_eq!(
            get().unwrap().0,
            nc::MODES[nc::MODE_OFF].2,
            "no ambient filter here"
        );
        NC_AMBIENT.store(true, SeqCst);
        let want = (nc::MODES[last as usize].2, nc::MODELS[0].1);
        assert_eq!(get().unwrap(), (want.0.into(), want.1.into()));
        NC_PLUG.store(false, SeqCst);
    }
}
