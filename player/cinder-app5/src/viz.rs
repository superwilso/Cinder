//! The visualiser: its settings (v0.4's keys, so a listener's choices carry over), what feeds it
//! (`cinder_core::viz_feed`, the same code v0.4 uses) and the shell's questions about it.
//!
//! Cost matters here: nothing in this file runs for the screen unless the visualiser is on Now
//! Playing; the shell starts Sony's analyzer only while `cinder_viz_wants_analyzer` says so.

use crate::settings;
use cinder_core::viz_feed::VizFeed;
use cinder_ui::vizcfg::{self, Interp, Scale, VizCfg};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

// The Look ▸ Visualiser choices, each as (v0.4's stored value, the word). v0.4's tables have more
// or other values (`vizcfg.rs`): where the design's option is not one of them it keeps the NEAREST
// v0.4 value, so a v0.4 listener's own pick still reads and the file stays one both versions read.
//
// Response: v0.4's presets Normal / Fast / Smooth / Raw (0..=3), quickest first; default Normal.
pub const RESPONSE: &[(&str, &str)] = &[
    ("3", "Raw"),
    ("1", "Fast"),
    ("0", "Normal"),
    ("2", "Smooth"),
];
pub const RESPONSE_D: usize = 2;
// Bands: the 12, 24, 36, 48 or 64 columns v0.4 draws (0..=4); default 36, as v0.4.
pub const BANDS: &[(&str, &str)] = &[
    ("0", "12"),
    ("1", "24"),
    ("2", "36"),
    ("3", "48"),
    ("4", "64"),
];
pub const BANDS_D: usize = 2;
// Level scale: v0.4's Dynamic (the top follows the music, so quiet songs fill the bars) and Fixed.
pub const SCALE: &[(&str, &str)] = &[("0", "Auto"), ("1", "Fixed")];
pub const SCALE_D: usize = 0;
// Range: v0.4's windows 60, 48, 36 and 72 dB (0..=3), smallest first; default 60.
pub const RANGE: &[(&str, &str)] = &[
    ("2", "36 dB"),
    ("1", "48 dB"),
    ("0", "60 dB"),
    ("3", "72 dB"),
];
pub const RANGE_D: usize = 2;
// Frame rate: v0.4's emit rates 20, 30 and 45 per second (0..=2); default 20, as v0.4.
pub const RATE: &[(&str, &str)] = &[("0", "20"), ("1", "30"), ("2", "45")];
pub const RATE_D: usize = 0;

/// The stored value of the option `key` holds in `opts`, or the default option's: the page shows
/// exactly this one.
fn pick(key: &str, opts: &[(&str, &str)], default: usize) -> u8 {
    let v = settings::get(key).unwrap_or_default();
    let o = opts.iter().find(|o| o.0 == v).unwrap_or(&opts[default]);
    o.0.parse().unwrap_or(0)
}

/// The signal settings as `spectrum.rs` wants them.
pub fn cfg() -> VizCfg {
    let (attack_ms, decay_ms, _) =
        vizcfg::response_from_index(pick("viz_response", RESPONSE, RESPONSE_D));
    VizCfg {
        scale: Scale::from_index(pick("viz_scale", SCALE, SCALE_D)),
        range_db: vizcfg::range_from_index(pick("viz_range", RANGE, RANGE_D)),
        attack_ms,
        decay_ms,
        peak_hold_ms: if settings::flag("viz_peaks", false) {
            700.0
        } else {
            0.0
        },
        peak_fall_per_s: 0.9,
        // Not rows in v0.5, but a v0.4 listener's choice stays theirs.
        interp: Interp::from_index(settings::num("viz_interp", 0).clamp(0, 255) as u8),
        bands: vizcfg::bands_from_index(pick("viz_bands", BANDS, BANDS_D)),
    }
}

/// Frames a second the visualiser is drawn at.
pub fn hz() -> u8 {
    vizcfg::rate_from_index(pick("viz_rate", RATE, RATE_D))
}

/// Which style is chosen (0..13).
pub fn kind() -> u8 {
    settings::num("viz_kind", 0).clamp(0, cinder_ui::viz::COUNT as i32 - 1) as u8
}

/// The key that says whether it shows (v0.5's own: v0.4's `viz_size` is the size of its strip over
/// the cover, which v0.5 leaves as it is), and what holds until it is set. In the cover's place it is
/// off. A theme that gives it a place of its own shows it: that place would be empty.
fn key() -> (&'static str, bool) {
    match cinder_ui::scene::has_viz() {
        true => ("v5_viz_own", true),
        false => ("v5_viz_on", false),
    }
}

/// Whether Now Playing shows the visualiser.
pub fn on() -> bool {
    let (key, unset) = key();
    settings::flag(key, unset)
}

/// "Over the cover" (v0.5's own key).
pub fn over() -> bool {
    settings::flag("v5_viz_over", false)
}

/// The tile the chooser shows chosen: 0 is the cover.
pub fn chosen() -> usize {
    match on() {
        true => kind() as usize + 1,
        false => 0,
    }
}

/// The Look row's value: what Now Playing shows.
pub fn current_name() -> String {
    match on() {
        true => cinder_ui::viz::name(kind()).to_string(),
        false => cinder_ui::i18n::text("Cover").to_string(),
    }
}

/// The saves for turning it on or off.
pub fn set_on(on: bool) -> Option<settings::Save> {
    settings::set(key().0, if on { "1" } else { "0" })
}

pub fn set_kind(k: u8) -> Option<settings::Save> {
    settings::set("viz_kind", &(k % cinder_ui::viz::COUNT).to_string())
}

/// What the analyzer is started with: Hz and the detector window in ms (v0.4's `viz_window`, which
/// keeps its value: the design has no row for it).
pub fn analyzer_params() -> (u8, u16) {
    let window = settings::num("viz_window", 0).clamp(0, 255) as u8;
    (hz(), vizcfg::window_ms_from_index(window))
}

// ── the feed ──────────────────────────────────────────────────────────────────────────────────

fn feed() -> MutexGuard<'static, VizFeed> {
    static F: OnceLock<Mutex<VizFeed>> = OnceLock::new();
    let m = F.get_or_init(|| Mutex::new(VizFeed::new(cinder_core::pcm_tap::SHM_DIR)));
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The feed, for the frame to draw from.
pub fn lock() -> MutexGuard<'static, VizFeed> {
    feed()
}

/// On screen and playing, as the UI last saw it: what the shell's question answers.
static WANT: AtomicBool = AtomicBool::new(false);
/// The analyzer gave a frame since the last draw.
static BANDS_NEW: AtomicBool = AtomicBool::new(false);

pub fn set_wanted(on: bool) {
    WANT.store(on, Ordering::Relaxed);
}

/// Did the analyzer deliver since this was last asked?
pub fn bands_arrived() -> bool {
    BANDS_NEW.swap(false, Ordering::Relaxed)
}

/// One frame of the audio being heard; false when the tap has none (the analyzer's frames draw then).
pub fn from_tap() -> bool {
    let cfg = cfg();
    feed().from_tap(&cfg)
}

/// Let the drawing keep up while the visualiser moves (`present::smooth`). Called every frame, from
/// the thread that draws; the tap turns it off when the frames stop.
pub fn smooth(playing: bool) {
    cinder_core::present::smooth(playing && feed().tap.on_card());
}

/// Keep the tap reading, so that the page opens with the music already in hand.
pub fn keep() {
    feed().tap.want();
}

/// Age the spectrum; true if it moved.
pub fn decay(dt_ms: u32) -> bool {
    feed().decay(dt_ms)
}

/// Does the visualiser want Sony's analyzer streaming? The shell polls this: on screen, playing,
/// and our own FFT is not already drawing it. The analyzer is the fallback for FM, USB-DAC and any
/// format the tap refuses.
#[no_mangle]
pub extern "C" fn cinder_viz_wants_analyzer() -> libc::c_int {
    (WANT.load(Ordering::Relaxed) && !feed().tap_fresh()) as libc::c_int
}

/// The analyzer emit rate in Hz.
#[no_mangle]
pub extern "C" fn cinder_viz_analyzer_rate_hz() -> libc::c_int {
    analyzer_params().0 as libc::c_int
}

/// The detector window in ms; 0 leaves the service's own.
#[no_mangle]
pub extern "C" fn cinder_viz_analyzer_window_ms() -> libc::c_int {
    analyzer_params().1 as libc::c_int
}

/// One frame of Sony's analyzer bands, from its listener thread (behind the shell's guard).
///
/// # Safety
/// `bands` is NULL or points to `n` ints.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_spectrum(bands: *const libc::c_int, n: libc::c_int) {
    if bands.is_null() || n <= 0 || !WANT.load(Ordering::Relaxed) {
        return;
    }
    let src = std::slice::from_raw_parts(bands, n as usize);
    let cfg = cfg();
    if feed().from_bands(src, &cfg) {
        BANDS_NEW.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_save_v04s_keys_and_the_defaults_are_v04s() {
        let _turn = settings::fresh();
        let c = cfg();
        assert_eq!(
            (c.scale, c.range_db, c.bands, hz()),
            (Scale::Dynamic, 60.0, 36, 20)
        );
        assert_eq!((c.attack_ms, c.decay_ms), (40.0, 320.0), "Normal");
        // Every v0.4 value has its option, so a v0.4 listener's pick reads as it was.
        let _ = settings::set("viz_response", "3");
        let _ = settings::set("viz_range", "2");
        let _ = settings::set("viz_bands", "4");
        let _ = settings::set("viz_rate", "2");
        let _ = settings::set("viz_scale", "1");
        let c = cfg();
        assert_eq!(
            (c.scale, c.decay_ms, c.range_db, c.bands, hz()),
            (Scale::Fixed, 60.0, 36.0, 64, 45)
        );
    }
}
