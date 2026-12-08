//! What the visualiser draws from, shared by v0.4 (`cinder-ffi`) and v0.5 (`cinder-app5`): the
//! band levels, their peak markers and the sample views, fed either by our own FFT over the decoded
//! audio (`pcm_tap`) or by Sony's analyzer bands, and aged out when neither arrives.

use crate::pcm_tap::Tap;
use cinder_ui::spectrum;
use cinder_ui::vizcfg::VizCfg;
use cinder_ui::vizsig::SigState;
use std::time::Instant;

/// A spectrum frame is "current" for this long. Sony's analyzer is asked for 20 Hz, so a live
/// stream delivers one every ~50 ms; 250 ms is five missed frames, comfortably past jitter but
/// short enough that a stopped stream is caught within a frame or two of the user noticing.
const FRESH_MS: u128 = 250;
/// How long the bars take to fall from full to nothing once the stream has stopped. They decay
/// rather than vanishing: bars dropping away reads as "the music stopped", bars blinking out reads
/// as the UI breaking.
const DECAY_MS: f32 = 400.0;
/// How far ahead of the reported position the audible sample is, in ms. 0 until the device run
/// measures it (`DEVICE_CHECKLIST.md` §24); the tuning log line says what it would need to be.
const TAP_LEAD_MS: i64 = 0;
/// The tap counts as live for this long after its last frame. Longer than the analyzer's
/// freshness, because the shell looks at `cinder_viz_wants_analyzer` only once a second: a shorter
/// window would start and stop the analyzer on every hiccup.
const TAP_FRESH_MS: u128 = 1500;
const TAP_LOG_EVERY_S: u64 = 15;

pub struct VizFeed {
    /// PlayerService's decoded-audio queue (`pcm_tap.rs`).
    pub tap: Tap,
    /// Real spectrum bars (0..1); empty = nothing is feeding them.
    pub levels: Vec<f32>,
    /// Peak-hold markers and how long each has been held.
    pub peaks: Vec<f32>,
    held_ms: Vec<f32>,
    /// `Scale::Dynamic`'s slow-decaying peak for the analyzer and, in its own units, for the tap.
    peak: f32,
    tap_peak: f32,
    pub sig: SigState,
    /// When the last frame arrived, from either source.
    at: Instant,
    /// When the tap last produced a frame. While that is recent, Sony's analyzer is not wanted.
    tap_at: Option<Instant>,
    tap_log_at: Option<Instant>,
}

impl VizFeed {
    pub fn new(dir: impl Into<std::path::PathBuf>) -> VizFeed {
        VizFeed {
            tap: Tap::new(dir),
            levels: Vec::new(),
            peaks: Vec::new(),
            held_ms: Vec::new(),
            peak: 0.0,
            tap_peak: 0.0,
            sig: SigState::default(),
            at: Instant::now(),
            tap_at: None,
            tap_log_at: None,
        }
    }

    /// Milliseconds since the previous frame, clamped to something a time constant can use. The
    /// smoothing is attack/decay TIMES, so it needs the real interval: the emit rate is a setting,
    /// and a frame can also be late. The clamp keeps a long gap from being one enormous step.
    pub fn dt_ms(&self) -> f32 {
        (self.at.elapsed().as_millis().min(500) as f32).max(1.0)
    }

    pub fn tap_fresh(&self) -> bool {
        self.tap_at
            .is_some_and(|t| t.elapsed().as_millis() <= TAP_FRESH_MS)
    }

    /// Age out the spectrum. True if anything moved (so the caller repaints). Runs unconditionally,
    /// so that coming back to Now Playing can never show bars left over from the last time.
    pub fn decay(&mut self, dt_ms: u32) -> bool {
        // Empty check FIRST: this runs every frame for the life of the process, and the common
        // state has nothing to decay; `elapsed` is a clock_gettime.
        if self.levels.is_empty() || self.at.elapsed().as_millis() <= FRESH_MS {
            return false;
        }
        decay_levels(&mut self.levels, dt_ms)
    }

    /// The markers and the spectrogram's row, after `levels` changed.
    fn after_frame(&mut self, cfg: &VizCfg, dt: f32) {
        self.sig.push_hist(&self.levels);
        let (mut peaks, mut held) = (
            std::mem::take(&mut self.peaks),
            std::mem::take(&mut self.held_ms),
        );
        spectrum::hold_peaks(&mut peaks, &mut held, &self.levels, dt, cfg);
        self.peaks = peaks;
        self.held_ms = held;
    }

    /// One frame from the decoded audio at `pos_ms`. False when the queue does not hold that moment
    /// in a form the tap reads, which leaves the frame to the analyzer.
    pub fn from_tap(&mut self, pos_ms: i64, playing: bool, cfg: &VizCfg) -> bool {
        let Some(w) = self
            .tap
            .window((pos_ms + TAP_LEAD_MS) * 1000, spectrum::PCM_FFT)
        else {
            // SAY WHY, at the tuning line's rate. Until 2026-10-04 a miss was silent, and a whole
            // session of misses looked exactly like a build without the tap.
            if playing && self.log_due() {
                match self.tap.held() {
                    Some((a, b)) => eprintln!(
                        "viz: pcm tap MISS — pos {pos_ms} ms, the queue holds {}..{} ms ({} ms away)",
                        a / 1000,
                        b / 1000,
                        if pos_ms * 1000 < a { (a - pos_ms * 1000) / 1000 } else { (pos_ms * 1000 - b) / 1000 }
                    ),
                    None => eprintln!("viz: pcm tap MISS — pos {pos_ms} ms, no queue in a format the tap reads"),
                }
            }
            return false;
        };
        let dt = self.dt_ms();
        let prev = std::mem::take(&mut self.levels);
        let mut peak = self.tap_peak;
        self.levels = spectrum::from_pcm(&w.samples, w.rate, cfg.bands, &prev, &mut peak, cfg, dt);
        self.tap_peak = peak;
        self.sig.update(&w.samples, &w.left, &w.right, dt);
        self.after_frame(cfg, dt);
        let now = Instant::now();
        self.at = now;
        self.tap_at = Some(now);
        if self.log_due() {
            eprintln!(
                "viz: pcm tap — pos {pos_ms} ms, slot {} holds {}..{} ms ({} ms off), {} Hz, {} bands",
                w.slot,
                w.first_us / 1000,
                w.last_us / 1000,
                w.off_us / 1000,
                w.rate,
                cfg.bands
            );
        }
        true
    }

    fn log_due(&mut self) -> bool {
        let due = self
            .tap_log_at
            .is_none_or(|t| t.elapsed().as_secs() >= TAP_LOG_EVERY_S);
        if due {
            self.tap_log_at = Some(Instant::now());
        }
        due
    }

    /// One frame of Sony's analyzer bands. False, and nothing taken, while the tap is drawing: the
    /// analyzer's last frames before the shell stops it must not be mixed in, or the bars would
    /// flick between two sources for a second.
    pub fn from_bands(&mut self, src: &[i32], cfg: &VizCfg) -> bool {
        if self.tap_fresh() {
            return false;
        }
        let dt = self.dt_ms();
        let prev = std::mem::take(&mut self.levels);
        let mut peak = self.peak;
        self.levels = spectrum::from_bands(src, cfg.bands, &prev, &mut peak, cfg, dt);
        self.peak = peak;
        self.after_frame(cfg, dt);
        self.at = Instant::now();
        true
    }
}

/// The decay itself, split out so it can be tested without a feed. Steps every bar down and clears
/// the buffer once they are all at zero.
pub fn decay_levels(levels: &mut Vec<f32>, dt_ms: u32) -> bool {
    if levels.is_empty() {
        return false;
    }
    // Clamped: a long stall (screen off for an hour) must collapse the bars, not wrap or spike.
    let step = (dt_ms.min(1000) as f32 / DECAY_MS).clamp(0.0, 1.0);
    let mut any = false;
    for v in levels.iter_mut() {
        if *v > 0.0 {
            *v = (*v - step).max(0.0);
            any = true;
        }
    }
    if levels.iter().all(|v| *v <= 0.0) {
        // Fully faded: drop the buffer so the visualiser is simply absent, which is the honest
        // state when nothing is feeding it.
        levels.clear();
        any = true;
    }
    any
}
