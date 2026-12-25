//! Sound: the effects, the equaliser and the tone, in v0.4's keys. The shell reads every getter
//! here at boot and after a change, and hands the values to Sony's effect service as they are: a
//! value that is missing must answer v0.4's default and one out of range must be clamped (the
//! service zeroes a band that is out of range).

use crate::rg;
use crate::settings::{self, Save};
use crate::sound_pages as pages;
use cinder_ui::advanced::{DSEE_MODES, VINYL_TYPES};
use cinder_ui::data::{EQ_BANDS, EQ_PRESETS};
use cinder_ui::i18n::text;
use cinder_ui::nav::{DC_PHASE_TYPES, VPT_MODES};
use cinder_ui::set5::{Kind, Row};
use cinder_ui::setup::SoundSetup;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Main,
    Eqs,
    Eq,
    Tone,
    More,
    Dac,
    Curve,
    Nc,
    Scapes,
    Presets,
}

/// What a row changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Open(Page),
    /// A heading: nothing to do.
    None,
    /// A plain on/off key (Output's rows): key, default, the shell's action.
    Flag(&'static str, bool, i32),
    /// A bit of `sound`, or of `adv`.
    Fx(u8),
    Adv(u8),
    /// "Off", then a type: the bit, and the key that holds the type.
    FxType(u8, &'static str, usize),
    AdvType(u8, &'static str, usize),
    Balance,
    Mono,
    /// Even the volume: Off, Tags (ReplayGain) or the Normaliser.
    Even,
    /// ReplayGain by the album's gain.
    AlbumGain,
    LineOut,
    Preset,
    Band(usize),
    ToneBand(usize),
    ClearBass,
    // sound_pages.rs
    JackEq,
    DacPreset,
    DacBand(usize),
    CurvePick,
    CurvePoint(usize),
    HpEq,
    Crossfeed,
    NcMode,
    NcModel,
    Scape,
    ScapeAlone,
    ScapeMusic,
    /// presets.rs
    Kept(crate::presets::Act),
}

const ACT_EQ: i32 = 12;
pub const ACT_SOUND: i32 = 14;
const ACT_BALANCE: i32 = 38;
const ACT_MONO: i32 = 46;

const DSEE: u8 = 0;
const VINYL: u8 = 1;
const VPT: u8 = 2;
const DC: u8 = 3;
const NORM: u8 = 4;
const CLEAR_AUDIO: u8 = 5;

/// What the shell reported this player's sound chain cannot do.
static NO_CLEAR_AUDIO: AtomicBool = AtomicBool::new(false);
static W1_CHAIN: AtomicBool = AtomicBool::new(false);
static CLEAR_BASS: AtomicBool = AtomicBool::new(false);

/// ±10 dB in Sony's half-decibels.
const BAND_MAX: i32 = 20;

pub fn bits(key: &str) -> u8 {
    settings::num(key, 0).clamp(0, 63) as u8
}

pub fn bands<const N: usize>(key: &str) -> [i8; N] {
    bands_in(key, -BAND_MAX, BAND_MAX)
}

pub fn bands_in<const N: usize>(key: &str, lo: i32, hi: i32) -> [i8; N] {
    let mut out = [0; N];
    let kept = settings::get(key).unwrap_or_default();
    for (o, v) in out.iter_mut().zip(kept.split(',')) {
        let v = v.trim().parse::<i32>().unwrap_or(0);
        *o = v.clamp(lo, hi) as i8;
    }
    out
}

fn list(v: &[i8]) -> String {
    let words: Vec<String> = v.iter().map(|b| b.to_string()).collect();
    words.join(",")
}

fn index(key: &str, n: usize) -> usize {
    (settings::num(key, 0).max(0) as usize).min(n - 1)
}

/// What Sony's ten bands get: flat while the codec carries the jack's curve (`jack_eq=dac`).
fn eq_for_dsp() -> [i8; 10] {
    if pages::on_codec() && pages::output() == cinder_ui::profile::Output::Jack {
        return [0; 10];
    }
    bands("eq")
}

pub fn title(p: Page) -> &'static str {
    text(match p {
        Page::Main => "Sound",
        Page::Eqs => "Equalizers",
        Page::Eq => "Equalizer",
        Page::Tone => "Tone control",
        Page::More => "More effects",
        Page::Dac => "DAC EQ",
        Page::Curve => "Volume curve",
        Page::Nc => "Noise cancelling",
        Page::Scapes => "Soundscapes",
        Page::Presets => "Presets",
    })
}

/// What is on, in a few words (the Places tile).
pub fn summary() -> String {
    describe(&crate::presets::now())
}

/// A sound in a few words: what is heard, so nothing after the one that overrides the rest.
pub fn describe(s: &SoundSetup) -> String {
    if s.src_direct {
        return text("Source Direct").to_string();
    }
    if s.clear {
        return text("ClearAudio+").to_string();
    }
    let curve = named(&s.eq_bands);
    let all = [
        (s.tone, text("Tone control")),
        (!s.tone && s.eq_bands != [0; 10], &curve),
        (s.dsee, text("DSEE HX")),
        (s.norm, text("Normaliser")),
        (s.vinyl, text("Vinyl")),
        (s.vpt, text("VPT")),
        (s.dc, text("DC Phase")),
    ];
    let words: Vec<&str> = all.iter().filter(|w| w.0).map(|w| w.1).collect();
    match words.is_empty() {
        true => text("No effects").to_string(),
        false => words.join(", "),
    }
}

/// Half-decibels in words.
pub fn db(half: i8) -> String {
    match half {
        0 => "0 dB".to_string(),
        h if h % 2 == 0 => format!("{:+} dB", h / 2),
        h => format!("{:+.1} dB", f32::from(h) / 2.0),
    }
}

pub fn rows(p: Page) -> (Vec<Row>, Vec<Do>) {
    if let Some(rows) = pages::rows(p) {
        return rows.into_iter().unzip();
    }
    let mut out: Vec<(Row, Do)> = Vec::new();
    let mut put = |label: &str, sub: &str, kind: Kind, d: Do| {
        let row = Row {
            label: label.to_string(),
            sub: sub.to_string(),
            kind,
        };
        out.push((row, d));
    };
    let (fx, adv) = (bits("sound"), bits("adv"));
    let on = |set: u8, bit: u8| set & (1 << bit) != 0;
    let nav = || Kind::Nav(String::new());
    // "Off" and then the types: one row where v0.4 had a switch and a cycle.
    let types = |set: u8, bit: u8, key: &str, names: &[&str]| {
        let mut words = vec![text("Off").to_string()];
        words.extend(names.iter().map(|n| text(n).to_string()));
        let at = if on(set, bit) {
            1 + index(key, names.len())
        } else {
            0
        };
        Kind::Pick(words, at)
    };
    let (w1, ca) = (
        W1_CHAIN.load(Ordering::SeqCst),
        !NO_CLEAR_AUDIO.load(Ordering::SeqCst),
    );
    match p {
        Page::Main => {
            put(
                text("Presets"),
                text("Save a sound, compare two"),
                Kind::Nav(crate::presets::word()),
                Do::Open(Page::Presets),
            );
            put(
                text("Equalizers"),
                text("Ten bands, tone, DAC EQ, Clear Bass, volume curve"),
                Kind::Nav(preset_name()),
                Do::Open(Page::Eqs),
            );
            if ca {
                put(
                    text("ClearAudio+"),
                    text("Sony’s own setting for everything below"),
                    Kind::Toggle(on(fx, CLEAR_AUDIO)),
                    Do::Fx(CLEAR_AUDIO),
                );
            }
            put(
                text("DSEE HX"),
                text("Restores detail in compressed files"),
                Kind::Toggle(on(fx, DSEE)),
                Do::Fx(DSEE),
            );
            let even = if rg::mode() > 0 {
                1
            } else if on(fx, NORM) {
                2
            } else {
                0
            };
            let words = ["Off", "Tags", "Normaliser"].map(|w| text(w).to_string());
            put(
                text("Even the volume"),
                text("Tags: ReplayGain from the files. Normaliser: Sony’s own"),
                Kind::Pick(words.into(), even),
                Do::Even,
            );
            if even == 1 {
                put(
                    text("Album gain"),
                    text("Keeps an album’s loud and quiet songs as they are"),
                    Kind::Toggle(rg::mode() == 2),
                    Do::AlbumGain,
                );
            }
            put(
                text("More effects"),
                text("Vinyl, VPT, DC Phase, DSEE types, crossfeed"),
                nav(),
                Do::Open(Page::More),
            );
            let balance = settings::num("balance100", 50).clamp(0, 100);
            let word = match balance {
                50 => text("Centre").to_string(),
                b if b < 50 => format!("L {}", 50 - b),
                b => format!("R {}", b - 50),
            };
            put(
                text("Balance"),
                "",
                Kind::Slider(0, 100, balance, word),
                Do::Balance,
            );
            put(
                text("Mono"),
                text("Both ears hear everything"),
                Kind::Toggle(settings::flag("mono", false)),
                Do::Mono,
            );
            if pages::nc_in() {
                let word = Kind::Nav(pages::nc_word());
                put(text("Noise cancelling"), "", word, Do::Open(Page::Nc));
            }
            put(text("OUTPUT"), "", Kind::Sec, Do::None);
            put(
                text("Volume limit"),
                text("Holds the volume to a level that is safe for long listening"),
                Kind::Toggle(settings::flag("volume_limit", false)),
                Do::Flag("volume_limit", false, 0),
            );
            put(
                text("Line out"),
                text("Locks the jack’s volume for an amplifier"),
                Kind::Toggle(crate::volume::line_out()),
                Do::LineOut,
            );
            put(
                text("Native DSD"),
                text("Sends DSD files to the jack as they are"),
                Kind::Toggle(settings::flag("dsd_native", false)),
                Do::Flag("dsd_native", false, 0),
            );
        }
        Page::Eqs => {
            put(
                text("Equalizer"),
                text("Ten bands"),
                Kind::Nav(preset_name().to_string()),
                Do::Open(Page::Eq),
            );
            put(
                text("Tone control"),
                text("Bass, middle, treble"),
                nav(),
                Do::Open(Page::Tone),
            );
            put(
                text("DAC EQ"),
                text("Five bands in the codec chip, on the headphone jack"),
                Kind::Nav(pages::dac_word()),
                Do::Open(Page::Dac),
            );
            if CLEAR_BASS.load(Ordering::SeqCst) {
                let v = settings::num("clear_bass", 0).clamp(0, 10);
                let kind = Kind::Slider(0, 10, v, v.to_string());
                put(text("Clear Bass"), "", kind, Do::ClearBass);
            }
            let (hp, d) = pages::hpeq_row();
            put(&hp.label, &hp.sub, hp.kind, d);
            put(
                text("Volume curve"),
                text("Your own headphone curve"),
                Kind::Nav(pages::curve_word()),
                Do::Open(Page::Curve),
            );
        }
        Page::Eq => {
            let words = EQ_PRESETS.iter().map(|p| nice(p.0)).collect();
            // With the codec carrying the jack's curve these bands are silent there: say so.
            let sub = match pages::on_codec() {
                true => text("For Bluetooth. The headphone jack uses DAC EQ"),
                false => text("Moving a band makes it your own"),
            };
            put(
                text("Preset"),
                sub,
                Kind::Pick(words, preset().unwrap_or(usize::MAX)),
                Do::Preset,
            );
            let eq: [i8; 10] = bands("eq");
            for (i, (hz, v)) in EQ_BANDS.iter().zip(eq).enumerate() {
                let label = format!("{hz} Hz");
                let kind = Kind::Slider(-BAND_MAX, BAND_MAX, v.into(), db(v));
                put(&label, "", kind, Do::Band(i));
            }
        }
        Page::Tone => {
            put(
                text("Tone control"),
                "",
                Kind::Toggle(on(adv, 4)),
                Do::Adv(4),
            );
            let tone: [i8; 3] = bands("tone");
            let names = ["Bass", "Middle", "Treble"];
            for (i, (name, v)) in names.iter().zip(tone).enumerate() {
                let kind = Kind::Slider(-BAND_MAX, BAND_MAX, v.into(), db(v));
                put(text(name), "", kind, Do::ToneBand(i));
            }
        }
        Page::More => {
            put(
                text("Source Direct"),
                text("Past every effect, as recorded"),
                Kind::Toggle(on(adv, 0)),
                Do::Adv(0),
            );
            let vinyl = types(fx, VINYL, "vinyl_type", &VINYL_TYPES);
            let d = Do::FxType(VINYL, "vinyl_type", VINYL_TYPES.len());
            put(text("Vinyl processor"), "", vinyl, d);
            if !w1 {
                let vpt = types(fx, VPT, "vpt_mode", &VPT_MODES);
                let d = Do::FxType(VPT, "vpt_mode", VPT_MODES.len());
                put(text("VPT surround"), "", vpt, d);
            }
            let dc = types(fx, DC, "dc_type", &DC_PHASE_TYPES);
            let d = Do::FxType(DC, "dc_type", DC_PHASE_TYPES.len());
            put(text("DC Phase Linearizer"), "", dc, d);
            let dsee = types(adv, 3, "dsee_mode", &DSEE_MODES);
            let d = Do::AdvType(3, "dsee_mode", DSEE_MODES.len());
            put(text("DSEE HX custom"), text("With DSEE HX on"), dsee, d);
            if !w1 {
                put(
                    text("DSEE AI"),
                    text("In place of DSEE HX"),
                    Kind::Toggle(on(adv, 2)),
                    Do::Adv(2),
                );
                put(
                    text("Clear Phase"),
                    "",
                    Kind::Toggle(on(adv, 1)),
                    Do::Adv(1),
                );
            }
            put(
                text("Crossfeed"),
                text("Softens hard left and right"),
                Kind::Toggle(settings::flag("crossfeed", false)),
                Do::Crossfeed,
            );
            put(
                text("Linear headphone amplifier"),
                text("Uses more battery"),
                Kind::Toggle(on(adv, 5)),
                Do::Adv(5),
            );
        }
        Page::Dac | Page::Curve | Page::Nc | Page::Scapes | Page::Presets => {}
    }
    out.into_iter().unzip()
}

/// "FLAT" as a word, in the menu language when it has one.
fn nice(name: &str) -> String {
    let said = text(name);
    if said != name {
        return said.to_string();
    }
    let mut it = name.chars();
    let first = it.next().map(String::from).unwrap_or_default();
    format!("{first}{}", it.as_str().to_lowercase())
}

fn preset() -> Option<usize> {
    let eq: [i8; 10] = bands("eq");
    EQ_PRESETS.iter().position(|p| p.1 == eq)
}

fn preset_name() -> String {
    named(&bands("eq"))
}

fn named(eq: &[i8; 10]) -> String {
    let known = EQ_PRESETS.iter().find(|p| p.1 == *eq);
    known.map_or(text("Your own").to_string(), |p| nice(p.0))
}

/// Carry a tap out; `k` is the option, or the slider's value.
pub fn choose(d: Do, k: i32) -> (Vec<Save>, i32) {
    let save = |key: &str, v: String| settings::set(key, &v).into_iter().collect::<Vec<_>>();
    let flip = |key: &str, bit: u8| save(key, (bits(key) ^ (1 << bit)).to_string());
    // Off keeps the type, so On brings the same one back.
    let typed = |set: &str, bit: u8, key: &str, n: usize| {
        let now = bits(set);
        if k <= 0 {
            return save(set, (now & !(1 << bit)).to_string());
        }
        let mut out = save(key, (k as usize - 1).min(n - 1).to_string());
        out.extend(save(set, (now | 1 << bit).to_string()));
        out
    };
    let band = |key: &str, mut all: Vec<i8>, i: usize| {
        // Whole decibels: a finger cannot set halves.
        all[i] = ((k.clamp(-BAND_MAX, BAND_MAX) as f32 / 2.0).round() * 2.0) as i8;
        save(key, list(&all))
    };
    match d {
        Do::Open(_) | Do::None => (vec![], 0),
        Do::Flag(key, d, act) => crate::prefs::flip(key, d, act),
        Do::Fx(bit) => (flip("sound", bit), ACT_SOUND),
        Do::Adv(bit) => (flip("adv", bit), ACT_SOUND),
        Do::FxType(bit, key, n) => (typed("sound", bit, key, n), ACT_SOUND),
        Do::AdvType(bit, key, n) => (typed("adv", bit, key, n), ACT_SOUND),
        Do::Balance => {
            // The middle is easy to find: the last steps before it are it.
            let v = if (47..=53).contains(&k) { 50 } else { k };
            (save("balance100", v.clamp(0, 100).to_string()), ACT_BALANCE)
        }
        Do::Mono => {
            let on = !settings::flag("mono", false);
            (save("mono", (on as u8).to_string()), ACT_MONO)
        }
        Do::Even => {
            let norm = (bits("sound") & !(1 << NORM)) | (u8::from(k == 2) << NORM);
            let mut out = save("replaygain", if k == 1 { "1" } else { "0" }.into());
            out.extend(save("sound", norm.to_string()));
            (out, ACT_SOUND)
        }
        Do::AlbumGain => (
            save(
                "replaygain_album",
                if rg::mode() == 2 { "0" } else { "1" }.into(),
            ),
            0,
        ),
        Do::LineOut => {
            crate::volume::set_line_out(!crate::volume::line_out());
            (vec![], 0)
        }
        Do::Preset => match EQ_PRESETS.get(k as usize) {
            Some(p) => {
                let mut out = pages::pin_jack_eq();
                out.extend(save("eq", list(&p.1)));
                (out, ACT_EQ)
            }
            None => (vec![], 0),
        },
        Do::Band(i) => {
            let all: [i8; 10] = bands("eq");
            let mut out = pages::pin_jack_eq();
            out.extend(band("eq", all.into(), i));
            (out, ACT_EQ)
        }
        Do::ToneBand(i) => {
            let all: [i8; 3] = bands("tone");
            (band("tone", all.into(), i), ACT_SOUND)
        }
        Do::ClearBass => (save("clear_bass", k.clamp(0, 10).to_string()), ACT_SOUND),
        Do::Kept(d) => crate::presets::choose(d, k),
        d => pages::choose(d, k),
    }
}

/// # Safety
/// `out` is NULL or has room for ten.
#[no_mangle]
pub unsafe extern "C" fn cinder_get_eq_bands(out: *mut libc::c_schar) {
    if !out.is_null() {
        // Always all ten: the shell hands its own stack to the DSP.
        for (i, b) in eq_for_dsp().iter().enumerate() {
            *out.add(i) = *b as libc::c_schar;
        }
    }
}

/// # Safety
/// `out` is NULL or has room for three.
#[no_mangle]
pub unsafe extern "C" fn cinder_get_tone_bands(out: *mut libc::c_schar) -> libc::c_int {
    if out.is_null() {
        return 0;
    }
    let tone: [i8; 3] = bands("tone");
    for (i, b) in tone.iter().enumerate() {
        *out.add(i) = *b as libc::c_schar;
    }
    tone.len() as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_get_sound_flags() -> libc::c_int {
    let mut f = bits("sound");
    if NO_CLEAR_AUDIO.load(Ordering::SeqCst) {
        f &= !(1 << CLEAR_AUDIO);
    }
    f.into()
}

#[no_mangle]
pub extern "C" fn cinder_get_adv_flags() -> libc::c_int {
    bits("adv").into()
}

#[no_mangle]
pub extern "C" fn cinder_get_vpt_mode() -> libc::c_int {
    index("vpt_mode", VPT_MODES.len()) as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_get_dc_type() -> libc::c_int {
    index("dc_type", DC_PHASE_TYPES.len()) as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_get_dsee_mode() -> libc::c_int {
    index("dsee_mode", DSEE_MODES.len()) as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_get_vinyl_type() -> libc::c_int {
    index("vinyl_type", VINYL_TYPES.len()) as libc::c_int
}

/// 0 until the shell has said the six-band is in this player's chain.
#[no_mangle]
pub extern "C" fn cinder_get_clear_bass() -> libc::c_int {
    if CLEAR_BASS.load(Ordering::SeqCst) {
        settings::num("clear_bass", 0).clamp(0, 10)
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn cinder_set_clear_bass_available(on: libc::c_int) {
    CLEAR_BASS.store(on != 0, Ordering::SeqCst);
}

#[no_mangle]
pub extern "C" fn cinder_set_clearaudio_supported(on: libc::c_int) {
    NO_CLEAR_AUDIO.store(on == 0, Ordering::SeqCst);
}

#[no_mangle]
pub extern "C" fn cinder_set_w1_chain(on: libc::c_int) {
    W1_CHAIN.store(on != 0, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eq() -> [i8; 10] {
        let mut out = [99 as libc::c_schar; 10];
        unsafe { cinder_get_eq_bands(out.as_mut_ptr()) };
        out
    }

    /// What the shell reads at boot is v0.4's file, clamped; nothing kept is flat and off, never
    /// what was in memory.
    #[test]
    fn the_dsp_gets_the_kept_values_or_flat() {
        let _turn = settings::fresh();
        crate::volume::cinder_set_bt_route(0);
        assert_eq!(eq(), [0; 10], "all ten are written");
        assert_eq!(cinder_get_sound_flags(), 0);
        settings::keep("eq", "8,6,2,0,-2,0,4,6,99,-99");
        settings::keep("sound", "5");
        settings::keep("vpt_mode", "9");
        assert_eq!(eq(), [8, 6, 2, 0, -2, 0, 4, 6, 20, -20]);
        assert_eq!((cinder_get_sound_flags(), cinder_get_vpt_mode()), (5, 3));
        settings::keep("jack_eq", "dac");
        assert_eq!(eq(), [0; 10], "the codec has the jack's curve");
        crate::volume::cinder_set_bt_route(1);
        assert_eq!(eq()[0], 8, "and Bluetooth still has Sony's");
        crate::volume::cinder_set_bt_route(0);
    }

    /// A type row is off, or one of its types; off keeps the type. Presets show by their curve.
    #[test]
    fn choices_are_kept_and_shown() {
        let _turn = settings::fresh();
        settings::keep("jack_eq", "10band");
        let d = Do::FxType(VPT, "vpt_mode", VPT_MODES.len());
        assert_eq!(choose(d, 3).1, ACT_SOUND);
        assert_eq!((cinder_get_sound_flags(), cinder_get_vpt_mode()), (4, 2));
        choose(d, 0);
        assert_eq!((cinder_get_sound_flags(), cinder_get_vpt_mode()), (0, 2));
        choose(Do::Preset, 1);
        assert_eq!(preset_name(), "Rock");
        {
            let _zh = cinder_ui::i18n::enter(cinder_ui::i18n::Language::SimplifiedChinese);
            assert_eq!(preset_name(), "摇滚");
        }
        assert_eq!(choose(Do::Band(0), 7).1, ACT_EQ);
        assert_eq!((eq_for_dsp()[0], preset()), (8, Some(1)), "7 rounds to 8");
        choose(Do::Band(0), -20);
        assert_eq!((eq_for_dsp()[0], preset()), (-20, None));
        choose(Do::Balance, 52);
        assert_eq!(settings::cinder_get_balance(), 50, "the middle holds");
        for p in [Page::Main, Page::Eqs, Page::Eq, Page::Tone, Page::More] {
            let (rows, acts) = rows(p);
            assert_eq!(rows.len(), acts.len());
            assert!(rows.len() > 1);
        }
    }
}
