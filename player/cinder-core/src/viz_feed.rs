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
/// The tap counts as live for this long after the last packet it could read. Longer than the
/// analyzer's freshness, because the shell looks at `cinder_viz_wants_analyzer` only once a second:
/// a shorter window would start and stop the analyzer on every skip, and each start holds the
/// screen for a quarter of a second.
const TAP_FRESH_MS: i64 = 1500;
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
    tap_log_at: Option<Instant>,
    /// Frames drawn from the tap since the last log line.
    drawn: u32,
    /// The longest any of them stood, in ms.
    stood_ms: f32,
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
            tap_log_at: None,
            drawn: 0,
            stood_ms: 0.0,
        }
    }

    /// Milliseconds since the previous frame, clamped to something a time constant can use. The
    /// smoothing is attack/decay TIMES, so it needs the real interval: the emit rate is a setting,
    /// and a frame can also be late. The clamp keeps a long gap from being one enormous step.
    pub fn dt_ms(&self) -> f32 {
        (self.at.elapsed().as_millis().min(500) as f32).max(1.0)
    }

    /// The tap has the music, so Sony's analyzer is not wanted: even in the second before the first
    /// packet is heard, when there is nothing to draw yet.
    pub fn tap_fresh(&self) -> bool {
        self.tap.receiving(TAP_FRESH_MS)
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

    /// One frame of the audio being heard now. False when the tap has none: nothing has sounded yet,
    /// or it is in no form the tap reads, which leaves the frame to the analyzer.
    pub fn from_tap(&mut self, cfg: &VizCfg) -> bool {
        self.tap.want();
        // What the tap sees, drawn or not: a miss must not look like a build without the tap.
        let since = self.tap_log_at.map(|t| t.elapsed());
        if since.is_none_or(|t| t.as_secs() >= TAP_LOG_EVERY_S) {
            self.tap_log_at = Some(Instant::now());
            eprintln!(
                "viz: pcm tap: {}; {} frames in {:.1} s, the longest stood {} ms",
                self.tap.state(),
                std::mem::take(&mut self.drawn),
                since.unwrap_or_default().as_secs_f32(),
                std::mem::take(&mut self.stood_ms)
            );
        }
        let Some(w) = self.tap.window(spectrum::PCM_FFT) else {
            return false;
        };
        let dt = self.dt_ms();
        let prev = std::mem::take(&mut self.levels);
        let mut peak = self.tap_peak;
        self.levels = spectrum::from_pcm(&w.samples, w.rate, cfg.bands, &prev, &mut peak, cfg, dt);
        self.tap_peak = peak;
        // The trace, the stereo field and the meters want the moment itself: the middle half.
        let mid = spectrum::PCM_FFT / 4..spectrum::PCM_FFT * 3 / 4;
        self.sig.update(
            &w.samples[mid.clone()],
            &w.left[mid.clone()],
            &w.right[mid],
            dt,
        );
        self.after_frame(cfg, dt);
        self.at = Instant::now();
        self.drawn += 1;
        self.stood_ms = self.stood_ms.max(dt);
        true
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
