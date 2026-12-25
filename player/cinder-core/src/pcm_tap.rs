//! The decoded audio, read from the queue PlayerService fills for SoundServiceFw — the visualiser's
//! own PCM tap (`docs/PLAN_pcm_visualiser.md`).
//!
//! Sony's AudioAnalyzerService is twelve IIR bandpasses and nothing more (`spectrum.rs`). But the
//! decoded samples pass between two of Sony's processes through two files in `/dev/shm`, owned by
//! `system` — the user cinder-home runs as — so we can read them and run our own transform:
//!
//! ```text
//! MappedShmHolderTK_MUSIC_PID_<pid>_PKT_131072_QUE_5_<n>          216 B   ring state
//! MappedShmHolderTK_MUSIC_PID_<pid>_PKT_131072_QUE_5_<n>_packet   5 slots of SLOT_BYTES
//! ```
//!
//! Each slot is a 368-byte header and room for 131,072 bytes of audio, filled in turn, 0 to 4 and
//! round again. Read off the player while 16-bit (2026-09-29) and 24-bit (2026-12-23) FLACs played:
//!
//! | Offset | Seen | Meaning |
//! |---|---|---|
//! | +0 | 0, 1 | 0 = audio; 1 = a message, its text at +264: `track::stop`, `track::destroy` |
//! | +4 | 44100 | sample rate |
//! | +8 | 16, 32 | bits a sample takes: a 24-bit song's are the top three bytes of 32 |
//! | +12 | 2 | channels |
//! | +240 | 130127526, 130173967, … | µs of the track, 64-bit; +46441 per slot = 2048 / 44100 s |
//! | +364 | 8192, 16384 | bytes of audio in the slot |
//! | +368 | | interleaved little-endian samples |
//!
//! THE QUEUE IS AHEAD OF THE EAR, by 0.9 to 1.2 s, and holds only a quarter of a second. So
//! everything that passes is copied as it passes, and drawn when `ear_clock.rs` says it is heard.
//! A pause, a seek and a skip each send a stop; the next song of an album follows straight on.
//!
//! IT IS READ ON A THREAD OF ITS OWN, AHEAD OF THE REST. The queue is refilled in bursts, a slot
//! living for some 20 ms, by and for a Sony thread at nice -15 that keeps the core for 40 to 60 ms.
//! Anything at the usual 0 waits that long whenever the core is busy, and lost up to a fifth of the
//! music (2026-12-23).
//!
//! SAFETY RULES, all load-bearing:
//! * `pread`, never `mmap`. If PlayerService shrank or recreated the file under a mapping, the next
//!   read would be SIGBUS, and cinder-home dying leaves the player with no Home app.
//! * Never write, never lock the queue. A packet replaced while it was copied is read again.
//! * The file carries PlayerService's PID and a counter in its name: found by prefix, and looked
//!   for again whenever it goes quiet.

use crate::ear_clock::{self, now_us, EarClock};
use std::collections::VecDeque;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub const SHM_DIR: &str = "/dev/shm";
const ASOUND_DIR: &str = "/proc/asound";
const PREFIX: &str = "MappedShmHolderTK_MUSIC_";
const SUFFIX: &str = "_packet";
pub const SLOTS: usize = 5;
pub const HEADER_BYTES: usize = 368;
pub const PAYLOAD_CAP: usize = 131_072;
pub const SLOT_BYTES: usize = HEADER_BYTES + PAYLOAD_CAP;

/// How much of the newest audio is kept: the longest lead over the ear, and room to spare. Under
/// 400 kB, as nothing is kept above [`KEEP_RATE`].
const HIST_US: i64 = 2_000_000;
/// Faster audio is averaged down to at most this. The bars end at 16 kHz.
const KEEP_RATE: u32 = 48_000;
/// How often the queue is looked at while packets come, and while they do not.
const POLL: Duration = Duration::from_millis(10);
const POLL_QUIET: Duration = Duration::from_millis(20);
/// Before Sony's sound thread (-15). It needs a few ms of the core in a second.
const NICE: i32 = -19;
/// The thread sleeps for good this long after the last [`Tap::want`].
const UNWANTED_US: i64 = 1_000_000;
/// A timestamp further on than this is another song's.
const SAME_SONG_US: i64 = 2_000_000;
/// Drawing and showing a frame takes about this long, so it is drawn for the moment it is seen.
const SCREEN_US: i64 = 20_000;
/// Where a packet was missed, the nearest whole stretch this close is drawn: a picture a moment off
/// for a frame or two is not noticed, one that stops is.
const SLIP_US: i64 = 120_000;

/// One slot's header, as far as the tap needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub rate: u32,
    pub bits: u32,
    pub channels: u32,
    /// The packet's place in the track, in µs. Only differences between packets are used: the
    /// first of a track says 92,879, not 0.
    pub pts_us: i64,
    pub bytes: usize,
}

impl Slot {
    /// Only what has been seen on the device: 16-bit samples, or 24-bit ones in 32, one or two
    /// channels, a sane rate and a payload that is whole frames. Anything else — DSD, a header this
    /// does not understand — is refused, and the analyzer draws instead.
    pub fn parse(h: &[u8]) -> Option<Slot> {
        if h.len() < HEADER_BYTES {
            return None;
        }
        let i32_at = |o: usize| i32::from_le_bytes([h[o], h[o + 1], h[o + 2], h[o + 3]]);
        let s = Slot {
            rate: i32_at(4) as u32,
            bits: i32_at(8) as u32,
            channels: i32_at(12) as u32,
            pts_us: (i32_at(244) as i64) << 32 | i32_at(240) as u32 as i64,
            bytes: i32_at(364) as u32 as usize,
        };
        let ok = i32_at(0) == 0
            && matches!(s.bits, 16 | 32)
            && (1..=2).contains(&s.channels)
            && (8_000..=384_000).contains(&s.rate)
            && s.bytes > 0
            && s.bytes <= PAYLOAD_CAP
            && s.bytes.is_multiple_of(s.frame_bytes());
        ok.then_some(s)
    }

    fn frame_bytes(&self) -> usize {
        (self.bits as usize / 8) * self.channels as usize
    }

    /// How many of its frames make one kept frame.
    fn thin(&self) -> usize {
        self.rate.div_ceil(KEEP_RATE) as usize
    }

    /// The payload as 16-bit left and right, thinned. One channel is both sides.
    fn frames(&self, payload: &[u8]) -> Vec<[i16; 2]> {
        let (wide, thin) = (self.bits as usize / 8, self.thin());
        // The top 16 bits: 96 dB, and the bars show 72 at most.
        let top = |f: &[u8], ch: usize| {
            let end = (ch.min(self.channels as usize - 1) + 1) * wide;
            i16::from_le_bytes([f[end - 2], f[end - 1]]) as i32
        };
        payload
            .chunks_exact(self.frame_bytes() * thin)
            .map(|group| {
                let mean = |ch| {
                    let sum: i32 = group
                        .chunks_exact(self.frame_bytes())
                        .map(|f| top(f, ch))
                        .sum();
                    (sum / thin as i32) as i16
                };
                [mean(0), mean(1)]
            })
            .collect()
    }
}

/// Is this slot the message that ends a stream? A pause, a seek, a skip and a change of format all
/// send one.
fn is_stop(h: &[u8]) -> bool {
    let says = |word: &[u8]| h[256..].windows(word.len()).any(|w| w == word);
    h[..4] == [1, 0, 0, 0] && (says(b"track::stop") || says(b"track::destroy"))
}

/// The queue file, if PlayerService has one: the newest `…_packet` with the prefix.
pub fn find(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name();
            n.to_str()
                .is_some_and(|n| n.starts_with(PREFIX) && n.ends_with(SUFFIX))
        })
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

/// A window of the audio round the moment being heard.
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub rate: u32,
    /// Mono, (L + R) / 2: what the spectrum and the scope use.
    pub samples: Vec<f32>,
    /// The two channels, frame for frame with `samples`.
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

/// One packet as kept: where it starts in the stream, in kept frames, and its audio.
struct Packet {
    at: i64,
    pcm: Vec<[i16; 2]>,
}

impl Packet {
    fn end(&self) -> i64 {
        self.at + self.pcm.len() as i64
    }
}

/// Reads the queue and keeps what passed. Runs on the tap's thread; the tests drive it by hand.
struct Reader {
    dir: PathBuf,
    asound: PathBuf,
    file: Option<(PathBuf, File)>,
    searched_us: i64,
    /// Each slot's header when it was last read, and the slot filled last.
    was: [[u8; HEADER_BYTES]; SLOTS],
    tail: Option<usize>,
    /// Nothing is known about what the slots hold: the reader has only just started to look.
    cold: bool,
    /// The stream since the last stop, oldest first, at `rate`; and the newest packet's own time.
    hist: VecDeque<Packet>,
    rate: u32,
    newest_pts_us: i64,
    clock: EarClock,
    stopped_us: i64,
    card_checked_us: i64,
    /// When a packet last came, and how many went by unread since the log line last asked.
    packet_us: i64,
    lost: u32,
}

impl Reader {
    fn new(dir: PathBuf, asound: PathBuf) -> Reader {
        Reader {
            dir,
            asound,
            file: None,
            searched_us: i64::MIN / 2,
            was: [[0; HEADER_BYTES]; SLOTS],
            tail: None,
            cold: true,
            hist: VecDeque::new(),
            rate: 0,
            newest_pts_us: 0,
            clock: EarClock::default(),
            stopped_us: 0,
            card_checked_us: i64::MIN / 2,
            packet_us: i64::MIN / 2,
            lost: 0,
        }
    }

    /// One look at the queue, the sound card and the clock.
    fn step(&mut self, now: i64) {
        self.look_for_file(now);
        if let Some((path, f)) = self.file.take() {
            // A file that cannot be read stays closed, to be looked for again.
            self.file = self.read(now, &f).map(|_| (path, f));
        }
        self.look_for_card(now);
        self.clock.tick(now);
    }

    /// Open the queue file, or the one that has replaced it: a new album or format gets a new file,
    /// and the old one stays readable through the open handle, silent for ever.
    fn look_for_file(&mut self, now: i64) {
        // Just after a stop the new file is due any moment, and its first packets are soon gone.
        let due = now - self.stopped_us < 2_000_000 && self.hist.is_empty();
        let every = if due { 0 } else { 250_000 };
        if now - self.packet_us.max(self.searched_us) < every {
            return;
        }
        self.searched_us = now;
        let Some(path) = find(&self.dir) else {
            self.cold = false; // the first song will make it, so all it holds will be new
            return;
        };
        if self.file.as_ref().is_some_and(|(p, _)| *p == path) {
            return;
        }
        let Ok(f) = File::open(&path) else { return };
        if self.file.replace((path, f)).is_some() {
            self.stop(now); // the old one's own message can be gone before it is read
        }
        self.was = [[0; HEADER_BYTES]; SLOTS];
        self.tail = None;
    }

    /// Look again after a while of not looking: whatever plays now began without us.
    fn wake(&mut self) {
        self.stop(0);
        self.clock = EarClock::default();
        self.cold = true;
        // Not kept open: finding it replaced would look like a stop, and the card that has been
        // playing since before that like the old stream's.
        self.file = None;
    }

    /// Take in every slot that has been filled since the last look. None when the read fails.
    fn read(&mut self, now: i64, f: &File) -> Option<()> {
        let mut headers = [[0u8; HEADER_BYTES]; SLOTS];
        for (k, h) in headers.iter_mut().enumerate() {
            f.read_exact_at(h, (k * SLOT_BYTES) as u64).ok()?;
        }
        if std::mem::take(&mut self.cold) {
            // What lies there may be from before a skip nobody saw. Only what comes next is sure.
            self.was = headers;
            return Some(());
        }
        // Oldest first: they are filled in turn. When all five are new the ring may have gone round
        // further than once, and only the timestamps say where it stands.
        let pts = |k: usize| Slot::parse(&headers[k]).map(|s| s.pts_us);
        let turned = (0..SLOTS).all(|k| headers[k] != self.was[k] && pts(k).is_some());
        let last = match self.tail {
            Some(t) if !turned => t,
            _ => (0..SLOTS).max_by_key(|&k| pts(k)).unwrap_or(0),
        };
        let changed = (1..=SLOTS)
            .map(|i| (last + i) % SLOTS)
            .filter(|&k| headers[k] != self.was[k])
            .collect::<Vec<_>>();
        for k in changed {
            let h = &headers[k];
            if let Some(s) = Slot::parse(h) {
                let mut payload = vec![0u8; s.bytes];
                let mut after = [0u8; HEADER_BYTES];
                let base = (k * SLOT_BYTES) as u64;
                f.read_exact_at(&mut payload, base + HEADER_BYTES as u64)
                    .ok()?;
                f.read_exact_at(&mut after, base).ok()?;
                if after != *h {
                    continue; // refilled while it was copied: half of each. The next look has it.
                }
                self.take(now, &s, &payload);
            } else if is_stop(h) {
                self.stop(now);
            }
            self.was[k] = *h;
            self.tail = Some(k);
        }
        Some(())
    }

    /// The stream is over: nothing kept will be heard, and the next one starts its own clock.
    fn stop(&mut self, now: i64) {
        self.hist.clear();
        self.clock = EarClock::from_start();
        self.stopped_us = now;
        self.card_checked_us = i64::MIN / 2;
    }

    /// Keep one packet, placed after the last one: by its timestamp within a song, and straight on
    /// when a new song's begins.
    fn take(&mut self, now: i64, s: &Slot, payload: &[u8]) {
        self.packet_us = now;
        let rate = s.rate / s.thin() as u32;
        if rate != self.rate {
            // With nothing kept this is the first packet since a start, a stop or a wake, not a
            // change: the card may have been playing for minutes.
            if !self.hist.is_empty() {
                self.stop(now);
            }
            self.rate = rate;
        }
        let pcm = s.frames(payload);
        let at = match self.hist.back() {
            None => 0,
            Some(last) => {
                let step_us = s.pts_us - self.newest_pts_us;
                let step = (step_us * rate as i64 + step_us.signum() * 500_000) / 1_000_000;
                // Read out of order, a packet is from the same ring. Further back is the start of the
                // next song, however short this one was.
                let ring = (SLOTS * pcm.len().max(last.pcm.len())) as i64;
                let next_song = step_us > SAME_SONG_US || step < -ring;
                // The timestamps are rounded, so a frame either way is still "straight on".
                if next_song || (last.at + step - last.end()).abs() <= 2 {
                    last.end()
                } else {
                    last.at + step
                }
            }
        };
        let packet = Packet { at, pcm };
        let newest = self.hist.back().map(|p| (p.at, p.end()));
        if newest.is_none_or(|(n, _)| at > n) {
            if let Some((_, end)) = newest {
                // Timestamps can overlap. Only a gap can mean we missed packets.
                let gap = (at - end).max(0);
                let missed = gap / packet.pcm.len().max(1) as i64;
                self.lost = self.lost.saturating_add(missed as u32);
            }
            self.newest_pts_us = s.pts_us;
            self.clock.queued(now, at * 1_000_000 / rate as i64);
            self.hist.push_back(packet);
        } else {
            // The ring went right round between two looks, so an older one is read after a newer.
            let i = self.hist.partition_point(|p| p.at < at);
            if self.hist[i].at != at {
                self.hist.insert(i, packet);
                self.lost = self.lost.saturating_sub(1);
            }
        }
        let keep = self.hist.back().map_or(0, |p| p.at) - HIST_US * rate as i64 / 1_000_000;
        while self.hist.front().is_some_and(|p| p.end() < keep) {
            self.hist.pop_front();
        }
    }

    /// Find the sound card this stream plays on: soon after it starts, then a look a second, since
    /// Bluetooth can take over.
    fn look_for_card(&mut self, now: i64) {
        let starting = self.clock.card().is_none() && now - self.stopped_us < 2_000_000;
        let every = if starting { 50_000 } else { 1_000_000 };
        if self.hist.is_empty() || now - self.card_checked_us < every {
            return;
        }
        self.card_checked_us = now;
        // One that started before the stop is still letting go of the old stream.
        let card = ear_clock::playing_card(&self.asound).filter(|c| c.started_us > self.stopped_us);
        self.clock.set_card(card);
    }

    /// `n` frames round the moment heard at `now`, or the nearest unbroken `n` within [`SLIP_US`].
    /// None before the sound starts.
    fn window(&self, now: i64, n: usize) -> Option<Window> {
        let frames = |us: i64| us * self.rate as i64 / 1_000_000;
        let want = frames(self.clock.heard(now + SCREEN_US)?) - n as i64 / 2;
        let (first, from) = self
            .stretches()
            .filter(|(_, start, end)| end - start >= n as i64)
            .map(|(first, start, end)| (first, want.clamp(start, end - n as i64)))
            .min_by_key(|(_, from)| (from - want).abs())
            .filter(|(_, from)| (from - want).abs() <= frames(SLIP_US))?;
        let mut w = Window {
            rate: self.rate,
            samples: Vec::with_capacity(n),
            left: Vec::with_capacity(n),
            right: Vec::with_capacity(n),
        };
        // From the stretch's own packets: one before it can overlap it.
        let skip = usize::try_from(from - self.hist.get(first)?.at).ok()?;
        let kept = self.hist.range(first..).flat_map(|p| &p.pcm);
        for f in kept.skip(skip).take(n) {
            let [l, r] = f.map(|v| v as f32 / 32768.0);
            w.left.push(l);
            w.right.push(r);
            w.samples.push((l + r) * 0.5);
        }
        // Timestamps that make no sense can lay packets over each other. The caller slices `n`.
        (w.samples.len() == n).then_some(w)
    }

    /// The unbroken stretches of what is kept, as (first packet, start, end).
    fn stretches(&self) -> impl Iterator<Item = (usize, i64, i64)> + '_ {
        let mut i = 0;
        std::iter::from_fn(move || {
            let (at, first) = (i, self.hist.get(i)?);
            let mut end = first.end();
            i += 1;
            while let Some(p) = self.hist.get(i).filter(|p| p.at == end) {
                end = p.end();
                i += 1;
            }
            Some((at, first.at, end))
        })
    }

    /// For the log: how far ahead of the ear the queue is, and what was missed. For a stream read
    /// from its start, "heard" and "played" are the same length.
    fn state(&mut self, now: i64) -> String {
        let ms = |us: i64| us / 1000;
        let lost = std::mem::take(&mut self.lost);
        let Some(newest) = self.hist.back() else {
            return "nothing queued in a format the tap reads".into();
        };
        let newest_us = newest.at * 1_000_000 / self.rate.max(1) as i64;
        let ahead = match self.clock.heard(now) {
            Some(h) => format!(
                "heard {} ms ({:+} by the queue), {} ms more queued",
                ms(h),
                ms(self.clock.apart_us()),
                ms(newest_us - h)
            ),
            None => "nothing heard yet".into(),
        };
        let card = match self.clock.card() {
            Some(c) => format!(
                "the card played {} ms and holds {}",
                ms(now - c.started_us),
                ms(c.buffer_us)
            ),
            None => "no card (Bluetooth)".into(),
        };
        format!("{} Hz, {ahead}, {card}, {lost} packets missed", self.rate)
    }
}

/// The tap: a thread that reads the queue while somebody wants it, and what it has kept.
pub struct Tap {
    shared: Arc<Shared>,
    thread: Option<std::thread::Thread>,
    /// When it last began to look: at its first call, or after a while of not being wanted.
    began_us: i64,
}

struct Shared {
    reader: Mutex<Reader>,
    wanted_us: AtomicI64,
    parked: AtomicBool,
}

impl Shared {
    fn reader(&self) -> MutexGuard<'_, Reader> {
        self.reader.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run(&self) {
        crate::present::renice(NICE);
        loop {
            let now = now_us();
            if now - self.wanted_us.load(Ordering::Relaxed) > UNWANTED_US {
                // No frames either: the screen is off, or the visualiser is.
                crate::present::smooth(false);
                self.parked.store(true, Ordering::Relaxed);
                std::thread::park();
                self.parked.store(false, Ordering::Relaxed);
                self.reader().wake();
                continue;
            }
            let mut r = self.reader();
            r.step(now);
            let quiet = now - r.packet_us > UNWANTED_US;
            drop(r);
            std::thread::sleep(if quiet { POLL_QUIET } else { POLL });
        }
    }
}

impl Tap {
    pub fn new(dir: impl Into<PathBuf>) -> Tap {
        Tap {
            shared: Arc::new(Shared {
                reader: Mutex::new(Reader::new(dir.into(), ASOUND_DIR.into())),
                wanted_us: AtomicI64::new(0),
                parked: AtomicBool::new(false),
            }),
            thread: None,
            began_us: i64::MIN / 2,
        }
    }

    /// Keep reading for another second. Called every frame while the visualiser is switched on, so
    /// that opening its page finds the music already there. Costs a store when the thread runs.
    pub fn want(&mut self) {
        let now = now_us();
        self.shared.wanted_us.store(now, Ordering::Relaxed);
        if self.thread.is_none() {
            self.began_us = now;
            let shared = self.shared.clone();
            let t = std::thread::Builder::new()
                .name("viz-tap".into())
                .spawn(move || shared.run());
            self.thread = t.ok().map(|t| t.thread().clone());
        }
        if self.shared.parked.load(Ordering::Relaxed) {
            self.began_us = now;
            if let Some(t) = &self.thread {
                t.unpark();
            }
        }
    }

    /// `n` frames round the moment being heard.
    pub fn window(&self, n: usize) -> Option<Window> {
        self.shared.reader().window(now_us(), n)
    }

    /// Packets it can read have come lately, so a frame is on its way even if none can be drawn yet.
    /// One that has only just begun to look counts too: starting the analyzer for the moment before
    /// the first packet holds the screen for a quarter of a second.
    pub fn receiving(&self, within_ms: i64) -> bool {
        let last = self.shared.reader().packet_us.max(self.began_us);
        now_us() - last < within_ms * 1000
    }

    /// The sound goes to a card with a long buffer, not to Bluetooth.
    pub fn on_card(&self) -> bool {
        self.shared.reader().clock.card().is_some()
    }

    /// One line on what it sees, for the log.
    pub fn state(&self) -> String {
        self.shared.reader().state(now_us())
    }
}

#[cfg(test)]
mod tests;
