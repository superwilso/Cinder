//! Which moment of the music is being HEARD, worked out from the queue the tap reads
//! (`pcm_tap.rs`), so the visualiser draws what the ear gets.
//!
//! The position Sony's player reports cannot do this. Measured on the player, 2026-12-23: it comes
//! in whole seconds, about once a second, and runs 0.6 to 1.06 s AHEAD of the sound.
//!
//! The queue is a better clock. PlayerService keeps it full, so the packet written last is always
//! the same distance ahead of the ear at the top of each refill: the sound buffer's length plus
//! [`QUEUE_US`]. In between refills it is less, never more. So the largest "newest packet minus
//! now" of the last few seconds, less that lead, is the moment being heard. Against the kernel's
//! own stream clock over eleven starts, seeks, skips and song changes (16-bit with its 1,000 ms
//! buffer, 24-bit with its 697 ms one) that stays within about 15 ms, now and then 50.
//!
//! Better still is that stream clock itself, when the stream was read from its first packet: what is
//! heard is then simply how long the card has been playing. The queue checks it, for a first packet
//! that was missed, and keeps it true over an album, as the card's crystal is not the kernel's.
//!
//! All times are µs. "Stream time" counts the audio in the order it was queued, across songs.

use std::collections::VecDeque;
use std::path::Path;

/// The newest packet's start is this far ahead of the sound buffer once playback has settled
/// (199 ms with the 16-bit buffer, 213 ms with the 24-bit one).
const QUEUE_US: i64 = 206_000;
/// The same while the buffer fills for the first time, brim-full: 268 ms and 320 ms seen.
const QUEUE_FILLING_US: i64 = 290_000;
/// How long after the sound starts that lasts.
const FILLING_US: i64 = 250_000;
/// The whole lead when no sound card is running, which is Bluetooth: its samples go to the radio.
/// ponytail: a guess, not measured. The 16-bit jack lead without the card's extra, plus 150 ms for
/// the headphones. Replace it with a reading from real earbuds (DEVICE_CHECKLIST 24.6).
const LEAD_NO_CARD_US: i64 = 1_150_000;
/// Without a card there is no telling when the sound starts, so its first readings are not used.
const SETTLE_NO_CARD_US: i64 = 1_000_000;
/// Readings are kept this long: several refills (one every 300 ms or so), so the largest is a peak.
const KEEP_US: i64 = 3_000_000;
/// The estimate rises at once (a larger reading is simply a better one) and falls this gently, so
/// the picture never jumps when an old peak is forgotten: 40 ms in a second.
const FALL_PER_S_US: i64 = 40_000;

/// The kernel's monotonic clock in µs: the one `trigger_time` is on.
#[allow(clippy::unnecessary_cast)] // both fields are 32 bits on the player
pub fn now_us() -> i64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `t` is a valid timespec for the call to fill.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    t.tv_sec as i64 * 1_000_000 + t.tv_nsec as i64 / 1000
}

/// The card's start and the queue must agree this closely at first, or packets were missed (each is
/// 46 ms, and they are missed by the ringful).
const AGREE_US: i64 = 90_000;
/// How fast a stream read from its start may leave the card's clock for the queue's: 100 µs in a
/// second, more than two crystals differ by.
const DRIFT_PER_S_US: i64 = 100;

/// The playing sound card, from `/proc/asound`: when it started, and how much it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub started_us: i64,
    pub buffer_us: i64,
}

/// `state: RUNNING` / `trigger_time: 2634.854203925`, as the kernel prints them.
fn started(status: &str) -> Option<i64> {
    let field = |k: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(k)?.trim_start().strip_prefix(':'))
            .map(str::trim)
    };
    if field("state")? != "RUNNING" {
        return None;
    }
    let (s, frac) = field("trigger_time")?.split_once('.')?;
    let us: i64 = frac.get(..6)?.parse().ok()?;
    Some(s.trim().parse::<i64>().ok()? * 1_000_000 + us)
}

/// `rate: 44100 (44100/1)` and `buffer_size: 30720`, as a length of time.
fn buffer(hw_params: &str) -> Option<i64> {
    let number = |k: &str| -> Option<i64> {
        let v = hw_params.lines().find_map(|l| l.strip_prefix(k))?;
        v.split_whitespace().next()?.parse().ok()
    };
    let rate = number("rate:").filter(|r| *r > 0)?;
    Some(number("buffer_size:")? * 1_000_000 / rate)
}

/// The card that is playing now, under `dir` (`/proc/asound`); the one started last when several are.
pub fn playing_card(dir: &Path) -> Option<Card> {
    let sub = |d: &Path, starts: &str| -> Vec<std::path::PathBuf> {
        let entries = std::fs::read_dir(d).into_iter().flatten().flatten();
        entries
            .filter(|e| e.file_name().to_string_lossy().starts_with(starts))
            .map(|e| e.path())
            .collect()
    };
    let outputs = sub(dir, "card")
        .into_iter()
        .flat_map(|c| sub(&c, "pcm"))
        .filter(|p| p.to_string_lossy().ends_with('p'));
    outputs
        .filter_map(|p| {
            let started_us = started(&std::fs::read_to_string(p.join("sub0/status")).ok()?)?;
            let buffer_us = buffer(&std::fs::read_to_string(p.join("sub0/hw_params")).ok()?)?;
            Some(Card {
                started_us,
                buffer_us,
            })
        })
        .max_by_key(|c| c.started_us)
}

/// The clock of one stream: from a start, seek or skip to the next.
#[derive(Default)]
pub struct EarClock {
    /// (when, how far ahead of `now` the newest packet's stream time was).
    seen: VecDeque<(i64, i64)>,
    first_us: Option<i64>,
    card: Option<Card>,
    /// Stream time minus the clock, and when it was last worked out.
    offset: Option<(i64, i64)>,
    /// The stream was read from its first packet; and the card's clock is being used because of it.
    whole: bool,
    by_card: bool,
    /// How far the queue's own reckoning was from the one in use, for the log.
    apart_us: i64,
}

impl EarClock {
    /// A clock for a stream whose first packet is still to come.
    pub fn from_start() -> EarClock {
        EarClock {
            whole: true,
            ..EarClock::default()
        }
    }

    /// The packet that starts at `stream_us` has just been queued.
    pub fn queued(&mut self, now_us: i64, stream_us: i64) {
        self.first_us.get_or_insert(now_us);
        self.seen.push_back((now_us, stream_us - now_us));
    }

    /// Which card plays this stream. None is Bluetooth, or a card that has not started yet.
    pub fn set_card(&mut self, card: Option<Card>) {
        if self.card.is_some() && self.card != card {
            // Restarted under the stream, or gone over to Bluetooth.
            (self.whole, self.by_card, self.offset) = (false, false, None);
        }
        self.card = card;
    }

    pub fn apart_us(&self) -> i64 {
        self.apart_us
    }

    pub fn card(&self) -> Option<Card> {
        self.card
    }

    /// The stream time of the offset one reading gives, or None for one taken before the sound began.
    fn offset_of(&self, (at, ahead): (i64, i64)) -> Option<i64> {
        match self.card {
            Some(c) if at < c.started_us => None,
            Some(c) if at < c.started_us + FILLING_US => {
                Some(ahead - c.buffer_us - QUEUE_FILLING_US)
            }
            Some(c) => Some(ahead - c.buffer_us - QUEUE_US),
            None if at < self.first_us? + SETTLE_NO_CARD_US => None,
            None => Some(ahead - LEAD_NO_CARD_US),
        }
    }

    /// Bring the estimate up to `now_us`: worked out afresh for a new packet, else 20 times a second.
    pub fn tick(&mut self, now_us: i64) {
        let newest = self.seen.back().map_or(0, |s| s.0);
        if (self.offset).is_some_and(|(_, at)| newest < at && now_us - at < 50_000) {
            return;
        }
        while self.seen.front().is_some_and(|(t, _)| now_us - t > KEEP_US) {
            self.seen.pop_front();
        }
        let Some(best) = self.seen.iter().filter_map(|s| self.offset_of(*s)).max() else {
            return; // nothing new: the last estimate still runs on
        };
        let played = self.card.filter(|_| self.whole).map(|c| -c.started_us);
        let offset = match (self.offset, played) {
            (None, Some(exact)) if (best - exact).abs() <= AGREE_US => {
                self.by_card = true;
                exact
            }
            (Some((was, at)), _) => {
                let may = |per_s: i64| (now_us - at).max(0) * per_s / 1_000_000;
                match self.by_card {
                    true => {
                        let us = may(DRIFT_PER_S_US);
                        best.clamp(was - us, was + us)
                    }
                    false => best.max(was - may(FALL_PER_S_US)),
                }
            }
            _ => best,
        };
        self.apart_us = best - offset;
        self.offset = Some((offset, now_us));
    }

    /// The stream time being heard at `now_us`; None until the sound has started.
    pub fn heard(&self, now_us: i64) -> Option<i64> {
        self.offset.map(|(o, _)| now_us + o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kernel's own text, copied off the player while a 24-bit song played (2026-12-23).
    const STATUS: &str = "state: RUNNING\nowner_pid   : 732\ntrigger_time: 2634.854203925\ntstamp      : 2647.739920080\ndelay       : 30720\navail       : 0\navail_max   : 0\n-----\nhw_ptr      : 559104\nappl_ptr    : 589824\n";
    const PARAMS: &str = "access: RW_INTERLEAVED\nformat: S32_LE\nsubformat: STD\nchannels: 2\nrate: 44100 (44100/1)\nperiod_size: 3840\nbuffer_size: 30720\n";

    #[test]
    fn the_playing_card_is_read_from_the_kernels_text() {
        let d = std::env::temp_dir().join(format!("cinder-asound-{}", std::process::id()));
        let put = |pcm: &str, status: &str, params: &str| {
            let p = d.join(pcm).join("sub0");
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("status"), status).unwrap();
            std::fs::write(p.join("hw_params"), params).unwrap();
        };
        put("card0/pcm0p", "closed\n", "closed\n");
        put("card0/pcm1c", &STATUS.replace("2634", "9999"), PARAMS); // a recording is not playback
        assert_eq!(playing_card(&d), None, "nothing plays");
        put("card0/pcm4p", STATUS, PARAMS);
        put("card0/pcm5p", &STATUS.replace("RUNNING", "SETUP"), PARAMS);
        let card = Card {
            started_us: 2_634_854_203,
            buffer_us: 696_598,
        };
        assert_eq!(playing_card(&d), Some(card));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(playing_card(&d), None, "no such folder");
    }

    /// A stream as the player runs one: the sound starts at `start`, the queue is topped up every
    /// 296 ms to `lead` ahead of the ear, a packet at a time in between. Returns the worst error
    /// (µs) once the sound has run for `from`.
    fn worst(c: &mut EarClock, start: i64, lead: i64, filling: i64, from: i64) -> i64 {
        let mut worst = 0;
        for ms in 0..12_000 {
            let now = start + ms * 1000;
            let into = (ms % 296) * 1000;
            // At a refill the newest packet is `lead` ahead; it then comes nearer as time passes.
            if ms % 296 == 0 {
                let ahead = if ms == 0 { filling } else { lead };
                c.queued(now, now - start + ahead);
            } else if into == 100_000 {
                c.queued(now, now - start + lead - 90_000);
            }
            c.tick(now);
            if ms * 1000 >= from {
                let heard = c.heard(now).expect("the sound has started");
                worst = worst.max((heard - (now - start)).abs());
            }
        }
        worst
    }

    #[test]
    fn the_ear_is_followed_on_the_jack_at_both_buffer_lengths() {
        // Buffer, lead at a refill, lead as the buffer first fills: as measured for 16 and 24 bit.
        for (buffer_us, lead, filling) in [
            (1_000_000, 1_199_000, 1_320_000),
            (696_598, 912_000, 965_000),
        ] {
            let mut c = EarClock::default();
            c.queued(4_400_000, 0); // queued before the sound starts
            c.tick(4_400_000);
            c.set_card(Some(Card {
                started_us: 5_000_000,
                buffer_us,
            }));
            c.tick(4_900_000);
            assert_eq!(c.heard(4_900_000), None, "no sound yet, nothing heard");
            let e = worst(&mut c, 5_000_000, lead, filling, 0);
            assert!(e <= 40_000, "off by {e} µs at worst");
            let mut c = EarClock::default();
            c.set_card(Some(Card {
                started_us: 5_000_000,
                buffer_us,
            }));
            let e = worst(&mut c, 5_000_000, lead, filling, 5_000_000);
            assert!(e <= 15_000, "off by {e} µs once settled");
        }
    }

    #[test]
    fn the_estimate_never_steps_back_and_runs_on_between_packets() {
        let mut c = EarClock::default();
        c.set_card(Some(Card {
            started_us: 0,
            buffer_us: 1_000_000,
        }));
        c.queued(1_000_000, 2_230_000); // one high reading…
        c.tick(1_000_000);
        for ms in 1..60 {
            c.queued(1_000_000 + ms * 100_000, 2_200_000 + ms * 100_000); // …then lower ones
        }
        let mut last = c.heard(1_000_000).unwrap();
        for ms in 1..5_000 {
            let now = 1_000_000 + ms * 1000;
            c.tick(now);
            let h = c.heard(now).unwrap();
            assert!(h > last, "the picture never goes back");
            last = h;
        }
        // Forgotten: the lower readings are followed by now.
        assert_eq!(last - 5_999_000, 1_200_000 - 1_000_000 - QUEUE_US);
    }

    /// Read from its first packet, a stream is timed by the card: exact, whatever the queue wavers.
    /// With the first ringful missed the two disagree, and the queue is right.
    #[test]
    fn a_stream_read_from_its_start_is_timed_by_the_card() {
        let card = Some(Card {
            started_us: 5_000_000,
            buffer_us: 696_598,
        });
        let mut c = EarClock::from_start();
        c.set_card(card);
        let e = worst(&mut c, 5_000_000, 860_000, 965_000, 0);
        assert!(e <= 2_000, "off by {e} µs with a queue 50 ms short");
        // 232 ms of the music went by unseen, so the stream's count is short by that.
        let mut c = EarClock::from_start();
        c.set_card(card);
        c.queued(5_000_000, 965_000 - 232_000);
        c.tick(5_000_000);
        let heard = c.heard(5_000_000).unwrap();
        assert!((heard + 232_000).abs() < 40_000, "{heard}");
        // The card starts again under it: its new start says nothing about this stream.
        let mut c = EarClock::from_start();
        c.set_card(card);
        c.queued(5_000_000, 965_000);
        c.tick(5_000_000);
        c.set_card(Some(Card {
            started_us: 7_000_000,
            buffer_us: 696_598,
        }));
        c.queued(7_500_000, 5_000_000);
        c.tick(7_500_000);
        assert_eq!(c.heard(7_500_000), Some(5_000_000 - 696_598 - QUEUE_US));
    }

    /// Bluetooth: no card. The start is not known, so the first second says nothing.
    #[test]
    fn without_a_card_the_first_second_is_not_trusted() {
        let mut c = EarClock::default();
        c.queued(0, 0);
        c.queued(10_000, 1_400_000);
        c.tick(500_000);
        assert_eq!(c.heard(500_000), None);
        c.queued(1_100_000, 2_250_000);
        c.tick(1_100_000);
        assert_eq!(c.heard(1_100_000), Some(2_250_000 - LEAD_NO_CARD_US));
    }
}
