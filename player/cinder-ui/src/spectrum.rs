//! Spectrum extraction: turn what the audio source gives us into per-bar levels for the
//! visualiser. Two entry points, because there are two sources:
//!
//!   * `from_pcm`: our own FFT over the decoded audio read from PlayerService's queue
//!     (`pcm_tap.rs`) — any number of bands, for library playback;
//!   * `from_bands`: Sony's AudioAnalyzerService band magnitudes (a bank of twelve IIR bandpasses,
//!     no FFT) — the fallback for what the queue does not carry (FM, USB-DAC).
//!
//! Both end in the same place: `bars` values in 0..1, dB-mapped, smoothed with real time
//! constants. The settings that steer them live in `crate::vizcfg`, next to the settings
//! screen that edits them.
//!
//! The FFT is hand-rolled (no rustfft crate — it keeps the ARM/glibc-2.23 cross-build clean).

use crate::vizcfg::{Interp, Scale, VizCfg};

/// The transform size for the PCM tap: 4096 points is 93 ms at 44.1 kHz and gives 10.8 Hz bins. The
/// window weights the middle, so what is seen is the 45 ms round the moment being heard.
pub const PCM_FFT: usize = 4096;
/// A real transform of N points is a complex one of half that.
const HALF: usize = PCM_FFT / 2;

/// What a transform needs that never changes, worked out once: 28 kB.
struct Tables {
    /// Hann, over the whole window.
    window: Vec<f32>,
    /// cos and sin of -2πk/N for the first half turn.
    turn: Vec<(f32, f32)>,
    /// Where each point of the half-size transform goes before it starts.
    order: Vec<u16>,
}

fn tables() -> &'static Tables {
    static T: std::sync::OnceLock<Tables> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let angle = |k: usize| 2.0 * std::f64::consts::PI * k as f64 / PCM_FFT as f64;
        let shift = usize::BITS - HALF.trailing_zeros();
        Tables {
            window: (0..PCM_FFT)
                .map(|i| (0.5 - 0.5 * angle(i).cos()) as f32)
                .collect(),
            turn: (0..HALF)
                .map(|k| (angle(k).cos() as f32, -angle(k).sin() as f32))
                .collect(),
            order: (0..HALF)
                .map(|i| (i.reverse_bits() >> shift) as u16)
                .collect(),
        }
    })
}

/// The power in each of the first half of the bins of `samples` (exactly [`PCM_FFT`] of them),
/// windowed; a full-scale sine reads 1 in its own.
fn power(samples: &[f32]) -> Vec<f32> {
    let t = tables();
    // Even samples as the real part, odd ones as the imaginary: half the work of a complex FFT.
    let mut z: Vec<(f32, f32)> = t
        .order
        .iter()
        .map(|&o| {
            let i = o as usize * 2;
            (samples[i] * t.window[i], samples[i + 1] * t.window[i + 1])
        })
        .collect();
    let mut len = 2;
    while len <= HALF {
        let step = PCM_FFT / len;
        for block in z.chunks_exact_mut(len) {
            let (lo, hi) = block.split_at_mut(len / 2);
            for ((a, b), &(wr, wi)) in lo.iter_mut().zip(hi).zip(t.turn.iter().step_by(step)) {
                let (tr, ti) = (wr * b.0 - wi * b.1, wr * b.1 + wi * b.0);
                *b = (a.0 - tr, a.1 - ti);
                *a = (a.0 + tr, a.1 + ti);
            }
        }
        len <<= 1;
    }
    // Take the two halves apart again. A full-scale sine through the window reads N/4.
    let norm = (4.0 / PCM_FFT as f32).powi(2);
    (0..HALF)
        .map(|k| {
            let (a, b) = (z[k], z[(HALF - k) % HALF]);
            let (er, ei) = ((a.0 + b.0) * 0.5, (a.1 - b.1) * 0.5);
            let (or, oi) = ((a.1 + b.1) * 0.5, (b.0 - a.0) * 0.5);
            let (wr, wi) = t.turn[k];
            let (re, im) = (er + wr * or - wi * oi, ei + wr * oi + wi * or);
            (re * re + im * im) * norm
        })
        .collect()
}

/// The lowest and highest frequencies the PCM bands span. Below 40 Hz a band is one bin of mostly
/// window leakage. 16 kHz: above it most lossy sources have nothing, and a column that never moves
/// reads as broken.
pub const PCM_LO_HZ: f32 = 40.0;
pub const PCM_HI_HZ: f32 = 16_000.0;

/// How fast `Scale::Dynamic`'s top comes down once the music is quieter. Slowly: at the old 5 % a
/// frame (9 to 20 dB a second, by the frame rate) it followed a fade-out all the way down and the
/// bars never sank with it.
const TOP_FALL_DB_S: f32 = 2.0;
/// …and how far, for the PCM tap: 40 dB under full scale. Hiss does not fill the screen.
const PCM_TOP_FLOOR: f32 = 0.01;

/// `Scale::Dynamic`'s top after a frame whose loudest band is `loudest`.
fn follow_top(top: f32, loudest: f32, floor: f32, dt_ms: f32) -> f32 {
    let fallen = top * 10f32.powf(-TOP_FALL_DB_S * dt_ms / 20_000.0);
    loudest.max(fallen).max(floor)
}

/// `bars` levels (0..1) from [`PCM_FFT`] mono samples at `rate`, for the PCM tap (`pcm_tap.rs`).
///
/// The bands are placed in HERTZ, log
/// spaced from `PCM_LO_HZ` to `PCM_HI_HZ`, and each band is the ENERGY inside it. Summed
/// energy is what makes pink noise — the rough shape of music — read level across the display,
/// instead of the treble always sitting low. A band narrower than a bin (the bottom of a 64-band
/// display) is one bin wide round its own centre, shared between the two bins it lies across: no
/// column is empty and no two are copies of each other.
///
/// The scale is the analyzer path's: `Scale::Fixed` puts a full-scale sine at the top, `Dynamic`
/// follows a slow-falling peak (`peak`), and the same attack/decay applies.
pub fn from_pcm(
    samples: &[f32],
    rate: u32,
    bars: usize,
    prev: &[f32],
    peak: &mut f32,
    cfg: &VizCfg,
    dt_ms: f32,
) -> Vec<f32> {
    if samples.len() != PCM_FFT || bars == 0 || rate == 0 {
        return Vec::new();
    }
    // The energy below each bin's lower edge; bin k reaches from k - ½ to k + ½.
    let mut below = Vec::with_capacity(HALF + 1);
    let mut sum = 0.0f32;
    below.push(0.0);
    for p in power(samples) {
        sum += p;
        below.push(sum);
    }
    let up_to = |bin: f32| {
        let x = (bin + 0.5).clamp(0.0, HALF as f32);
        let k = (x as usize).min(HALF - 1);
        below[k] + (below[k + 1] - below[k]) * (x - k as f32)
    };
    let hz_per_bin = rate as f32 / PCM_FFT as f32;
    let hi_hz = PCM_HI_HZ.min(rate as f32 * 0.45);
    let edge = |b: usize| PCM_LO_HZ * (hi_hz / PCM_LO_HZ).powf(b as f32 / bars as f32) / hz_per_bin;
    let mag: Vec<f32> = (0..bars)
        .map(|b| {
            let (f0, f1) = (edge(b), edge(b + 1));
            let (mid, half) = ((f0 + f1) * 0.5, ((f1 - f0) * 0.5).max(0.5));
            (up_to(mid + half) - up_to(mid - half)).max(0.0).sqrt()
        })
        .collect();
    let loudest = mag.iter().fold(0.0f32, |a, &x| a.max(x));
    *peak = follow_top(*peak, loudest, PCM_TOP_FLOOR, dt_ms);
    let reference = match cfg.scale {
        Scale::Dynamic => *peak,
        Scale::Fixed => 1.0,
    };
    mag.iter()
        .enumerate()
        .map(|(b, &m)| {
            let v = to_frac(m, reference, cfg.range_db);
            smooth_dt(v, prev, bars, b, cfg, dt_ms)
        })
        .collect()
}

/// The magnitude that maps to the top of the display in `Scale::Fixed`.
///
/// MEASURED, not guessed: `cinder-probe --vizlab` on device (2026-09-06), with the twelve
/// log-spaced bands at Q = 1.75, reported per-band maxima of 1.8–2.1e9 on loud passages and band
/// averages of 5.6e7 (16 kHz) to 5.7e8 (mid). 2.0e9 therefore puts a loud track's peak bands at the
/// top of the display without clipping them flat, and with the default 60 dB window the floor sits
/// at 2e6 — below the quietest band the analyzer produced on music.
///
/// It only affects the FIXED scale; DYNAMIC derives its reference from the material. And it is
/// specific to our Q: a narrower filter passes less energy, so a band table with a different Q
/// would need this measured again.
pub const FIXED_REF: f32 = 2_000_000_000.0;

/// Convert one raw band magnitude to a 0..1 display fraction against `ref_mag`, over `range_db`.
#[inline]
fn to_frac(mag: f32, ref_mag: f32, range_db: f32) -> f32 {
    if mag <= 0.0 || ref_mag <= 0.0 {
        return 0.0; // log of zero is -inf, and a NaN reaching the renderer draws garbage
    }
    let db = 20.0 * (mag / ref_mag).log10();
    ((db + range_db) / range_db).clamp(0.0, 1.0)
}

/// Resample `src` (already 0..1) to `bars` values.
///
/// Down (more source than bars): average each output bucket's span. Up: interpolate between band
/// CENTRES, because block-averaging twelve bands into thirty-six columns gives three identical
/// bars per band — a staircase of twelve wide steps claiming a resolution the data does not have.
fn resample(src: &[f32], bars: usize, interp: Interp) -> Vec<f32> {
    let n = src.len();
    let mut out = vec![0.0f32; bars];
    if n == 0 || bars == 0 {
        return out;
    }
    if n >= bars {
        for (b, slot) in out.iter_mut().enumerate() {
            let lo = b * n / bars;
            let hi = (((b + 1) * n / bars).max(lo + 1)).min(n);
            let mut s = 0.0f32;
            for &x in &src[lo..hi] {
                s += x;
            }
            *slot = s / (hi - lo) as f32;
        }
        return out;
    }
    let at = |i: isize| -> f32 { src[(i.clamp(0, n as isize - 1)) as usize] };
    for (b, slot) in out.iter_mut().enumerate() {
        let t = if bars > 1 {
            b as f32 * (n - 1) as f32 / (bars - 1) as f32
        } else {
            0.0
        };
        let i0 = (t.floor() as isize).clamp(0, n as isize - 1);
        let f = t - i0 as f32;
        *slot = match interp {
            Interp::Linear => at(i0) * (1.0 - f) + at(i0 + 1) * f,
            Interp::Smooth => {
                // Catmull-Rom through the four surrounding band centres, then CLAMPED to the two
                // it sits between: a spline overshoots on a steep step, and an overshoot here is a
                // bar taller than any band the analyzer actually reported.
                let (p0, p1, p2, p3) = (at(i0 - 1), at(i0), at(i0 + 1), at(i0 + 2));
                let f2 = f * f;
                let f3 = f2 * f;
                let v = 0.5
                    * ((2.0 * p1)
                        + (-p0 + p2) * f
                        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * f2
                        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * f3);
                v.clamp(p1.min(p2), p1.max(p2))
            }
        };
    }
    out
}

/// One-pole smoothing coefficient for a time constant `tau_ms` over an elapsed `dt_ms`.
///
/// This is the frame-rate-independent form. The old code applied a fixed 0.6/0.3 per FRAME, so the
/// display's whole character changed with the analyzer's emit rate — a setting the user can now
/// choose, which would have silently retuned the smoothing every time they touched it.
#[inline]
fn coef(tau_ms: f32, dt_ms: f32) -> f32 {
    if tau_ms <= 0.0 {
        return 1.0;
    }
    1.0 - (-dt_ms.max(0.0) / tau_ms).exp()
}

/// Attack/decay smoothing of `v` against `prev[b]` using time constants rather than per-frame
/// fractions. Rises fast, falls slow — the thing that makes a bar display readable.
#[inline]
fn smooth_dt(v: f32, prev: &[f32], bars: usize, b: usize, cfg: &VizCfg, dt_ms: f32) -> f32 {
    if prev.len() != bars {
        return v.clamp(0.0, 1.0);
    }
    let p = prev[b];
    let k = coef(if v > p { cfg.attack_ms } else { cfg.decay_ms }, dt_ms);
    (p + (v - p) * k).clamp(0.0, 1.0)
}

/// Map Sony's `AudioAnalyzerService::OnSpectrumUpdate` band magnitudes (an arbitrary-length
/// `vector<int>`) into `bars` normalised 0..1 levels for the visualiser — NO FFT on our side
/// (Sony's service already ran its filter bank).
///
/// The magnitudes are converted to DECIBELS before anything else touches them. Sony's analyzer
/// reports raw filter amplitudes spanning three decades within a single frame, so a linear
/// mapping — even with a sqrt for liveliness — leaves every band but the loudest one or two pinned
/// to the bottom of the display. The ear is logarithmic; so is the display now.
///
/// `prev` is the last frame (for the attack/decay pair), `peak` is the persistent auto-gain state
/// for `Scale::Dynamic`, and `dt_ms` is the real interval since the previous frame.
pub fn from_bands(
    bands: &[i32],
    bars: usize,
    prev: &[f32],
    peak: &mut f32,
    cfg: &VizCfg,
    dt_ms: f32,
) -> Vec<f32> {
    if bands.is_empty() || bars == 0 {
        return Vec::new();
    }
    let n = bands.len();
    let mut frac = vec![0.0f32; n];
    if bands.iter().any(|&x| x < 0) {
        // dBFS-style values: already logarithmic, so only the window has to be applied.
        for (b, slot) in frac.iter_mut().enumerate() {
            *slot = ((bands[b] as f32 + cfg.range_db) / cfg.range_db).clamp(0.0, 1.0);
        }
    } else {
        let frame_max = bands.iter().fold(0.0f32, |m, &x| m.max(x as f32));
        // Floor of 1.0 keeps silence flat and the division defined.
        *peak = follow_top(*peak, frame_max, 1.0, dt_ms);
        let reference = match cfg.scale {
            Scale::Dynamic => *peak,
            Scale::Fixed => FIXED_REF,
        };
        for (b, slot) in frac.iter_mut().enumerate() {
            *slot = to_frac(bands[b] as f32, reference, cfg.range_db);
        }
    }
    // Interpolate in the DISPLAY domain, not the magnitude domain: halfway between a loud band and
    // a quiet one should look halfway, and in raw amplitudes it does not.
    let raw = resample(&frac, bars, cfg.interp);
    let mut out = vec![0.0f32; bars];
    for (b, slot) in out.iter_mut().enumerate() {
        *slot = smooth_dt(raw[b], prev, bars, b, cfg, dt_ms);
    }
    out
}

/// Advance the peak-hold markers against a fresh frame.
///
/// A marker jumps instantly to a bar that exceeds it, sits there for `peak_hold_ms`, then falls at
/// `peak_fall_per_s`. Markers are what let you see a transient that the bar itself has already
/// smoothed away — with a 320 ms decay the bar is a moving average, and the peak is the fact.
///
/// `held_ms` is per-bar state: how long each marker has been sitting at its current value.
pub fn hold_peaks(
    peaks: &mut Vec<f32>,
    held_ms: &mut Vec<f32>,
    levels: &[f32],
    dt_ms: f32,
    cfg: &VizCfg,
) {
    if cfg.peak_hold_ms <= 0.0 || levels.is_empty() {
        peaks.clear();
        held_ms.clear();
        return;
    }
    if peaks.len() != levels.len() {
        *peaks = levels.to_vec();
        *held_ms = vec![0.0; levels.len()];
        return;
    }
    if held_ms.len() != levels.len() {
        *held_ms = vec![0.0; levels.len()];
    }
    for b in 0..levels.len() {
        if levels[b] >= peaks[b] {
            peaks[b] = levels[b];
            held_ms[b] = 0.0;
        } else {
            held_ms[b] += dt_ms;
            if held_ms[b] > cfg.peak_hold_ms {
                peaks[b] = (peaks[b] - cfg.peak_fall_per_s * dt_ms / 1000.0).max(levels[b]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Defaults, with the smoothing turned OFF: every test below is about the MAPPING, and a time
    /// constant applied to a single frame would mean asserting on a value that is deliberately
    /// part-way to the answer. `dt` far larger than the constants makes the first frame land.
    fn cfg() -> VizCfg {
        VizCfg::default()
    }
    const DT: f32 = 5000.0;

    /// The fast transform is the slow one, bin for bin, on a window with something everywhere.
    #[test]
    fn the_transform_matches_the_sum_it_stands_for() {
        let s: Vec<f32> = (0..PCM_FFT)
            .map(|i| ((i * i) as f32 * 0.013).sin() * 0.5 + 0.1)
            .collect();
        let fast = power(&s);
        let n = PCM_FFT as f64;
        for k in [0, 1, 2, 5, 100, 777, 1024, 2000, HALF - 1] {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, x) in s.iter().enumerate() {
                let a = 2.0 * std::f64::consts::PI * i as f64 / n;
                let w = *x as f64 * (0.5 - 0.5 * a.cos());
                re += w * (a * k as f64).cos();
                im -= w * (a * k as f64).sin();
            }
            let slow = (re * re + im * im) * (4.0 / n) * (4.0 / n);
            assert!(
                (fast[k] as f64 - slow).abs() < 1e-6 + slow * 1e-3,
                "bin {k}: {} against {slow}",
                fast[k]
            );
        }
    }

    /// The low columns of 64 bands are narrower than a bin. Each still shows its own place: a note
    /// between two of them does not light a flat block of copies.
    #[test]
    fn low_columns_are_not_copies_of_each_other() {
        let cfg = VizCfg {
            scale: Scale::Fixed,
            ..cfg()
        };
        let mut peak = 0.0;
        let out = from_pcm(&sine(70.0, 44100, 0.5), 44100, 64, &[], &mut peak, &cfg, DT);
        for b in 0..12 {
            assert!((out[b] - out[b + 1]).abs() > 1e-4, "{b}: {:?}", &out[..14]);
        }
    }

    /// Auto: a fade-out sinks on the screen, at any frame rate, and hiss stays small.
    #[test]
    fn a_fade_out_sinks_on_the_auto_scale() {
        let top = |out: Vec<f32>| out.iter().fold(0.0f32, |a, &x| a.max(x));
        for hz in [20.0, 45.0] {
            let dt = 1000.0 / hz;
            let (mut peak, mut last) = (0.0, 0.0);
            // 6 dB a second for 5 s: a song's usual ending.
            for i in 0..(5.0 * hz) as i32 {
                let amp = 10f32.powf(-6.0 * i as f32 / hz / 20.0);
                last = top(from_pcm(
                    &sine(1000.0, 44100, amp),
                    44100,
                    36,
                    &[],
                    &mut peak,
                    &cfg(),
                    dt,
                ));
            }
            // 30 dB down, 10 of them followed: 20 of the window's 60.
            assert!((last - 0.667).abs() < 0.03, "{hz} a second: {last}");
        }
        let mut peak = 0.0;
        let hiss = from_pcm(
            &sine(1000.0, 44100, 0.0002),
            44100,
            36,
            &[],
            &mut peak,
            &cfg(),
            DT,
        );
        assert!(top(hiss) < 0.5, "-74 dB is not the top of the screen");
    }

    #[test]
    fn from_bands_resamples_and_normalises_linear() {
        // 8 linear bands, ascending magnitude -> 4 bars, monotonic-ish, peak bar near 1.0
        let bands = [0, 100, 200, 300, 400, 500, 600, 700];
        let mut peak = 0.0;
        let lv = from_bands(&bands, 4, &[], &mut peak, &cfg(), DT);
        assert_eq!(lv.len(), 4);
        assert!(lv[3] > lv[0], "higher bands should map to higher bars");
        assert!(lv[3] <= 1.0 && lv[0] >= 0.0);
        assert!(
            peak >= 650.0,
            "peak auto-gain should track the resampled frame max"
        );
    }

    #[test]
    fn from_bands_db_scale_maps_floor_to_zero() {
        // dBFS-style: -60 dB -> 0, 0 dB -> 1, -30 dB -> ~0.5
        let bands = [-60, -30, 0];
        let mut peak = 0.0;
        let lv = from_bands(&bands, 3, &[], &mut peak, &cfg(), DT);
        assert_eq!(lv.len(), 3);
        assert!(lv[0] < 0.05, "floor maps to ~0");
        assert!(lv[2] > 0.95, "0 dB maps to ~1");
        assert!((lv[1] - 0.5).abs() < 0.1, "-30 dB maps to ~mid");
    }

    /// Twelve source bands into 36 bars must produce a smooth curve, not 12 groups of three
    /// identical values. A staircase claims a resolution the analyzer does not have.
    #[test]
    fn upsampling_interpolates_instead_of_stepping() {
        // Monotonically rising source: the output must rise at nearly every step.
        let bands: Vec<i32> = (0..12).map(|i| 1000 + i * 1000).collect();
        let mut peak = 0.0;
        let lv = from_bands(&bands, 36, &[], &mut peak, &cfg(), DT);
        assert_eq!(lv.len(), 36);
        let mut equal_runs = 0;
        for w in lv.windows(2) {
            if (w[0] - w[1]).abs() < 1e-6 {
                equal_runs += 1;
            }
        }
        assert!(
            equal_runs <= 2,
            "output is a staircase, not a curve ({equal_runs} flat steps)"
        );
        assert!(lv[35] > lv[0], "rising input must give a rising output");
    }

    /// A frame spanning three decades — which is what Sony's analyzer actually reports — must not
    /// leave every quiet band pinned at the bottom of the display.
    #[test]
    fn a_three_decade_frame_uses_the_whole_display() {
        let bands = [40_000, 100_000, 400_000, 1_000_000, 4_000_000, 8_000_000];
        let mut peak = 0.0;
        let lv = from_bands(&bands, 6, &[], &mut peak, &cfg(), DT);
        // The quietest band is ~-46 dB below the peak: visible, near the floor, but not zero.
        assert!(lv[0] > 0.01, "quietest band vanished: {lv:?}");
        assert!(
            lv[0] < 0.25,
            "quietest band should still read as quiet: {lv:?}"
        );
        assert!(lv[5] > 0.95, "loudest band should be near full: {lv:?}");
        // And the middle of the range should land in the middle of the display, which is the whole
        // point of a log mapping — under the old linear/sqrt form it sat around a fifth.
        assert!(
            lv[3] > 0.55 && lv[3] < 0.95,
            "mid-range band mapped to {:.2}",
            lv[3]
        );
    }

    /// All-zero bands: log(0) is -inf, and a NaN reaching the renderer would draw garbage or panic.
    #[test]
    fn silence_maps_to_zero_not_nan() {
        let mut peak = 0.0;
        let lv = from_bands(&[0, 0, 0, 0], 4, &[], &mut peak, &cfg(), DT);
        assert!(lv.iter().all(|v| v.is_finite() && *v == 0.0), "{lv:?}");
    }

    #[test]
    fn from_bands_empty_is_empty() {
        let mut peak = 0.0;
        assert!(from_bands(&[], 36, &[], &mut peak, &cfg(), DT).is_empty());
    }

    fn sine(hz: f32, rate: u32, amp: f32) -> Vec<f32> {
        (0..PCM_FFT)
            .map(|i| amp * (2.0 * std::f32::consts::PI * hz * i as f32 / rate as f32).sin())
            .collect()
    }

    /// A sine lights the band it is in and leaves the far ones low, at every band count.
    #[test]
    fn a_pcm_sine_lands_in_its_band() {
        let cfg = VizCfg {
            scale: Scale::Fixed,
            ..cfg()
        };
        for bars in [12, 24, 36, 48, 64] {
            for hz in [60.0, 440.0, 3000.0, 12000.0] {
                let mut peak = 0.0;
                let out = from_pcm(&sine(hz, 44100, 1.0), 44100, bars, &[], &mut peak, &cfg, DT);
                assert_eq!(out.len(), bars);
                let top = out
                    .iter()
                    .enumerate()
                    .fold(0, |m, (i, &v)| if v > out[m] { i } else { m });
                let hi = PCM_HI_HZ.min(44100.0 * 0.45);
                let want = ((hz / PCM_LO_HZ).ln() / (hi / PCM_LO_HZ).ln() * bars as f32) as usize;
                assert!(
                    top.abs_diff(want) <= 1,
                    "{bars} bars, {hz} Hz: loudest band {top}, expected {want}"
                );
                assert!(
                    out[top] > 0.9,
                    "{bars} bars, {hz} Hz: full scale reads {}",
                    out[top]
                );
                let far = if want > bars / 2 { 0 } else { bars - 1 };
                assert!(
                    out[far] < 0.5,
                    "{bars} bars, {hz} Hz: band {far} reads {}",
                    out[far]
                );
            }
        }
    }

    /// Silence is flat and a quiet sine is lower than a loud one on the fixed scale; nothing is NaN.
    #[test]
    fn pcm_silence_is_flat_and_level_follows_amplitude() {
        let cfg = VizCfg {
            scale: Scale::Fixed,
            ..cfg()
        };
        let mut peak = 0.0;
        let quiet = from_pcm(&vec![0.0; PCM_FFT], 44100, 48, &[], &mut peak, &cfg, DT);
        assert!(quiet.iter().all(|v| *v == 0.0 && v.is_finite()));
        let loud = from_pcm(
            &sine(1000.0, 44100, 1.0),
            44100,
            48,
            &[],
            &mut peak,
            &cfg,
            DT,
        );
        let soft = from_pcm(
            &sine(1000.0, 44100, 0.01),
            44100,
            48,
            &[],
            &mut peak,
            &cfg,
            DT,
        );
        let max = |v: &[f32]| v.iter().fold(0.0f32, |a, &x| a.max(x));
        assert!(
            max(&soft) < max(&loud) - 0.5,
            "-40 dB reads {} against {}",
            max(&soft),
            max(&loud)
        );
        assert!(
            from_pcm(&[0.5; 10], 44100, 36, &[], &mut peak, &cfg, DT).is_empty(),
            "too few samples"
        );
    }
}
