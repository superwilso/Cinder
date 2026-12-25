use super::*;

const FRAMES: usize = 2048;
const STEP_US: i64 = 46_440;
/// What the first packet of every track says (4096 frames, one FLAC block).
const FIRST_US: i64 = 92_879;

/// A slot header laid out exactly as the device's (see the module comment).
fn header(rate: u32, bits: u32, ch: u32, pts_us: i64, bytes: u32) -> [u8; HEADER_BYTES] {
    let mut h = [0u8; HEADER_BYTES];
    let mut put = |o: usize, v: u32| h[o..o + 4].copy_from_slice(&v.to_le_bytes());
    put(4, rate);
    put(8, bits);
    put(12, ch);
    put(240, pts_us as u32);
    put(244, (pts_us >> 32) as u32);
    put(248, 1.0f32.to_bits());
    put(364, bytes);
    h
}

/// The message slot, as dumped.
fn message(text: &[u8]) -> [u8; HEADER_BYTES] {
    let mut h = [0u8; HEADER_BYTES];
    h[0] = 1;
    h[248..252].copy_from_slice(&1.0f32.to_le_bytes());
    h[264..264 + text.len()].copy_from_slice(text);
    h
}

/// PlayerService's side: five slots filled in turn, and a sound card to play them.
struct Player {
    dir: PathBuf,
    file: PathBuf,
    next: usize,
}

impl Player {
    fn new(tag: &str) -> Player {
        let dir = std::env::temp_dir().join(format!("cinder-pcmtap-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("asound/card0/pcm4p/sub0")).unwrap();
        let mut p = Player {
            file: PathBuf::new(),
            dir,
            next: 0,
        };
        p.queue_file(1);
        p
    }

    fn queue_file(&mut self, n: u32) {
        let _ = std::fs::remove_file(&self.file);
        let name = format!("{PREFIX}PID_334_PKT_131072_QUE_5_{n}{SUFFIX}");
        self.file = self.dir.join(name);
        std::fs::write(&self.file, vec![0; SLOTS * SLOT_BYTES]).unwrap();
        self.next = 0;
    }

    fn put(&mut self, h: &[u8], payload: &[u8]) {
        let f = File::options().write(true).open(&self.file).unwrap();
        let at = (self.next * SLOT_BYTES) as u64;
        f.write_all_at(h, at).unwrap();
        f.write_all_at(payload, at + HEADER_BYTES as u64).unwrap();
        self.next = (self.next + 1) % SLOTS;
    }

    /// One packet at `pts_us` holding `level` on both sides, 16-bit 44.1 kHz.
    fn packet(&mut self, pts_us: i64, level: i16) {
        let h = header(44_100, 16, 2, pts_us, (FRAMES * 4) as u32);
        self.put(&h, &level.to_le_bytes().repeat(FRAMES * 2));
    }

    fn card_starts(&self, at_us: i64) {
        let sub = self.dir.join("asound/card0/pcm4p/sub0");
        let (s, us) = (at_us / 1_000_000, at_us % 1_000_000);
        let status = format!("state: RUNNING\ntrigger_time: {s}.{us:06}000\n");
        std::fs::write(sub.join("status"), status).unwrap();
        let params = "rate: 44100 (44100/1)\nbuffer_size: 44100\n";
        std::fs::write(sub.join("hw_params"), params).unwrap();
    }

    fn reader(&self) -> Reader {
        Reader::new(self.dir.clone(), self.dir.join("asound"))
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Packet `i` of a stream carries this level, so a picture says which moment it shows.
fn level(i: i64) -> i16 {
    (i * 100) as i16
}

/// Play packets `first..=last` from `start` µs on, one every 46 ms, `pts` giving each its time in
/// its song. The queue runs 1.2 s ahead, as on the player, so packet `i` is heard 1.2 s after it
/// is queued.
fn play(
    p: &mut Player,
    r: &mut Reader,
    start: i64,
    (first, last): (i64, i64),
    pts: impl Fn(i64) -> i64,
) {
    for i in first..=last {
        p.packet(pts(i), level(i));
        let at = start + i * STEP_US;
        for us in (0..STEP_US).step_by(10_000) {
            r.step(at + us);
        }
    }
}

const LEAD_NO_CARD: i64 = 1_150_000; // `ear_clock`'s, for a stream with no card
const LEAD_US: i64 = 1_206_000; // the card's second, and the queue's part

fn shown(r: &Reader, now: i64) -> Option<f32> {
    let w = r.window(now - SCREEN_US, 64)?;
    Some(w.samples[32] * 32768.0 / 100.0)
}

/// What is drawn is what is HEARD, not what is queued: 1.2 s of the music later.
#[test]
fn the_picture_is_the_packet_being_heard() {
    let mut p = Player::new("heard");
    let mut r = p.reader();
    r.step(4_000_000); // looks once: whatever lay there is not to be trusted
    p.card_starts(5_000_000);
    play(&mut p, &mut r, 5_000_000, (0, 80), |i| {
        FIRST_US + i * STEP_US
    });
    let now = 5_000_000 + 81 * STEP_US;
    let heard = (now - 5_000_000 - LEAD_US) / STEP_US;
    let got = shown(&r, now).expect("a picture");
    assert!((got - heard as f32).abs() <= 1.0, "{got}, not {heard}");
    assert!(got < 60.0, "the newest packet, 80, is a second away yet");
}

/// The next song of an album starts its timestamps again. The end of the old song is still to be
/// heard then, and is drawn; the new one follows with no gap.
#[test]
fn a_gapless_change_draws_the_old_songs_end_and_runs_on() {
    let mut p = Player::new("gapless");
    let mut r = p.reader();
    r.step(4_000_000);
    p.card_starts(5_000_000);
    let song = |i: i64| FIRST_US + if i < 60 { 200 + i } else { i - 60 } * STEP_US;
    play(&mut p, &mut r, 5_000_000, (0, 65), song);
    let now = 5_000_000 + 66 * STEP_US;
    assert!(shown(&r, now).unwrap() < 42.0, "the old song's end");
    play(&mut p, &mut r, 5_000_000, (66, 95), song);
    for i in 50..70 {
        let at = 5_000_000 + 96 * STEP_US + (i - 70) * STEP_US;
        assert!(shown(&r, at).is_some(), "a hole at packet {i}");
    }
    assert_eq!(r.lost, 0);
}

/// A song shorter than the two seconds that tell songs apart is still a song of its own: what
/// follows it is not laid over it.
#[test]
fn a_short_song_in_an_album_keeps_its_place() {
    let mut p = Player::new("short");
    let mut r = p.reader();
    r.step(4_000_000);
    p.card_starts(5_000_000);
    let song = |i: i64| {
        let first = [0, 100, 121].into_iter().rfind(|f| *f <= i).unwrap();
        FIRST_US + (i - first) * STEP_US
    };
    play(&mut p, &mut r, 5_000_000, (0, 200), song);
    assert_eq!(r.hist.back().unwrap().at, 200 * FRAMES as i64);
    let now = 5_000_000 + 201 * STEP_US;
    let heard = (now - 5_000_000 - LEAD_US) / STEP_US;
    let got = shown(&r, now).expect("a picture");
    assert!((got - heard as f32).abs() <= 1.0, "{got}, not {heard}");
}

/// The first two packets of a song read the wrong way round are not two songs.
#[test]
fn a_songs_first_packets_can_come_out_of_order() {
    let p = Player::new("swap");
    let mut r = p.reader();
    for i in [1, 0, 2] {
        let h = header(44_100, 16, 2, FIRST_US + i * STEP_US, (FRAMES * 4) as u32);
        let pcm = level(i).to_le_bytes().repeat(FRAMES * 2);
        r.take(1_000_000, &Slot::parse(&h).unwrap(), &pcm);
    }
    let kept: Vec<i16> = r.hist.iter().map(|p| p.pcm[0][0]).collect();
    assert_eq!(kept, [0, 100, 200]);
}

/// The screen was off while a new album began. The card it plays on is known as soon as the reader
/// looks again.
#[test]
fn a_new_file_found_on_waking_is_not_a_stop() {
    let mut p = Player::new("wake");
    let mut r = p.reader();
    r.step(1_000_000);
    p.packet(FIRST_US, level(1));
    r.step(1_010_000);
    p.queue_file(2);
    p.card_starts(50_000_000);
    r.wake();
    play(&mut p, &mut r, 90_000_000, (0, 40), |i| i * STEP_US);
    assert!(r.clock.card().is_some());
}

/// A shorter packet can start before the previous one ends. That overlap isn't a gap.
#[test]
fn an_overlap_does_not_change_the_missed_packet_count() {
    let p = Player::new("overlap");
    let mut r = p.reader();
    for (pts, frames) in [
        (0, FRAMES),
        (2 * STEP_US, FRAMES), // one missing packet
        (2 * STEP_US + STEP_US / 2, FRAMES / 4),
    ] {
        let h = header(44_100, 16, 2, pts, (frames * 4) as u32);
        r.take(0, &Slot::parse(&h).unwrap(), &vec![0; frames * 4]);
    }
    assert_eq!(r.lost, 1);
}

/// A packet that overlaps the stretch drawn is not part of it: B then C are drawn, not A then B.
#[test]
fn an_overlapped_stretch_is_read_from_its_own_packets() {
    let p = Player::new("stretch");
    let mut r = p.reader();
    // (timestamp, first frame): each frame's sample is its own place in the stream.
    for (pts, first) in [(0, 0i16), (23_220, 1024), (69_660, 3072)] {
        let pcm: Vec<u8> = (first..first + FRAMES as i16)
            .flat_map(|f| [f.to_le_bytes(), (-f).to_le_bytes()].concat())
            .collect();
        let h = header(44_100, 16, 2, pts, pcm.len() as u32);
        r.take(0, &Slot::parse(&h).unwrap(), &pcm);
    }
    r.clock = EarClock::default();
    r.clock.queued(0, 0);
    r.clock
        .queued(2_000_000, LEAD_NO_CARD + 3072 * 1_000_000 / 44_100);
    r.clock.tick(2_000_000);
    let w = r.window(2_000_000 - SCREEN_US, 4096).expect("a window");
    let ints = |side: &[f32]| -> Vec<i16> { side.iter().map(|v| (v * 32768.0) as i16).collect() };
    assert!(ints(&w.left).into_iter().eq(1024..5120));
    assert!(ints(&w.right).into_iter().eq((1024..5120).map(|f| -f)));
}

/// The visualiser turned on half way through a song, for the first time or after one at another
/// rate: the card has been playing since before the reader looked, and is still this stream's.
#[test]
fn a_start_half_way_through_a_song_finds_the_card() {
    for (rate_before, bits) in [(0, 16), (0, 32), (48_000, 16)] {
        let mut p = Player::new("half-way");
        let mut r = p.reader();
        r.rate = rate_before;
        p.card_starts(5_000_000);
        r.wake();
        let bytes = FRAMES * 2 * bits as usize / 8;
        for i in 0..40 {
            let h = header(44_100, bits, 2, 60_000_000 + i * STEP_US, bytes as u32);
            p.put(&h, &vec![0; bytes]);
            r.step(65_000_000 + i * STEP_US);
        }
        assert!(r.clock.card().is_some(), "{bits}-bit after {rate_before}");
    }
}

/// Whatever the timestamps say, a picture is `n` samples or none: the caller slices it.
#[test]
fn senseless_timestamps_never_give_a_short_window() {
    let mut seed = 99u64;
    let mut rnd = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for _ in 0..100 {
        let p = Player::new("odd");
        let mut r = p.reader();
        for _ in 0..40 {
            let bytes = 4 * (1 + rnd(16_384)) as u32;
            let h = header(44_100, 16, 2, rnd(3_000_000) as i64, bytes);
            r.take(0, &Slot::parse(&h).unwrap(), &vec![0; bytes as usize]);
            let end = r.hist.back().unwrap().end();
            for k in 0..30 {
                r.clock = EarClock::default();
                r.clock.queued(0, 0);
                let heard = (end - k * 3000) * 1_000_000 / 44_100;
                r.clock.queued(2_000_000, LEAD_NO_CARD + heard);
                r.clock.tick(2_000_000);
                if let Some(w) = r.window(2_000_000 - SCREEN_US, 4096) {
                    assert_eq!(w.samples.len(), 4096);
                }
            }
        }
    }
}

/// A seek or a skip sends a stop: nothing of the old place is drawn, and nothing at all until the
/// new sound starts.
#[test]
fn a_stop_ends_the_picture_until_the_next_sound() {
    let mut p = Player::new("stop");
    let mut r = p.reader();
    r.step(4_000_000);
    p.card_starts(5_000_000);
    play(&mut p, &mut r, 5_000_000, (0, 60), |i| i * STEP_US);
    let now = 5_000_000 + 61 * STEP_US;
    assert!(shown(&r, now).is_some());
    p.put(&message(b"track::stop"), &[]);
    r.step(now);
    assert_eq!(shown(&r, now), None, "the old place is gone");
    // The new place is queued; the card still shows the OLD stream's start time.
    p.packet(200_092_879, level(1));
    r.step(now + 100_000);
    assert_eq!(shown(&r, now + 100_000), None, "queued, not heard");
    p.card_starts(now + 300_000);
    for i in 2..40 {
        p.packet(200_092_879 + (i - 1) * STEP_US, level(i));
        r.step(now + 100_000 + i * STEP_US);
    }
    assert!(shown(&r, now + 100_000 + 40 * STEP_US).is_some());
}

/// A new file takes over at a skip to another album; its packets are read from the first.
#[test]
fn a_new_queue_file_is_followed() {
    let mut p = Player::new("file");
    let mut r = p.reader();
    r.step(4_000_000);
    p.packet(FIRST_US, level(1));
    r.step(4_300_000);
    assert_eq!(r.hist.len(), 1);
    // Its goodbye is not seen: the file was gone before the next look.
    p.queue_file(2);
    p.packet(FIRST_US, level(5));
    p.packet(FIRST_US + STEP_US, level(6));
    r.step(4_600_000);
    let kept: Vec<i16> = r.hist.iter().map(|p| p.pcm[0][0]).collect();
    assert_eq!(kept, [500, 600]);
}

/// What the slots held before the reader first looked may be from before a skip.
#[test]
fn what_lay_in_the_queue_before_the_first_look_is_left() {
    let mut p = Player::new("cold");
    p.packet(9_000_000, level(9));
    let mut r = p.reader();
    r.step(1_000_000);
    assert!(r.hist.is_empty());
    p.packet(9_046_440, level(10));
    r.step(1_010_000);
    assert_eq!(r.hist.len(), 1);
}

/// A missed packet leaves a hole of its own length: nothing after it moves, and it is not drawn over.
#[test]
fn a_missed_packet_is_a_hole_not_a_shift() {
    let mut p = Player::new("hole");
    let mut r = p.reader();
    r.step(0);
    for i in [0, 1, 2, 4] {
        p.packet(FIRST_US + i * STEP_US, level(i));
        r.step(1_000_000 + i * 10_000);
    }
    let at: Vec<i64> = r.hist.iter().map(|p| p.at).collect();
    assert_eq!(at, [0, 2048, 4096, 8192]);
    assert_eq!(r.lost, 1);
    // Heard: the middle of the hole. The nearest whole stretch is drawn, not a stopped picture.
    let hear = |r: &mut Reader, frame: i64| {
        r.clock = EarClock::default();
        r.clock.queued(0, 0);
        r.clock
            .queued(2_000_000, LEAD_NO_CARD + frame * 1_000_000 / 44_100);
        r.clock.tick(2_000_000);
    };
    hear(&mut r, 7000);
    let w = r.window(2_000_000 - SCREEN_US, 256).expect("a neighbour");
    assert!(w.samples.iter().all(|s| (s * 32768.0) as i16 == level(2)));
    hear(&mut r, 7400);
    let w = r.window(2_000_000 - SCREEN_US, 256).expect("a neighbour");
    assert!(w.samples.iter().all(|s| (s * 32768.0) as i16 == level(4)));
    // Far from anything kept there is nothing true to draw.
    hear(&mut r, 20_000);
    assert_eq!(r.window(2_000_000 - SCREEN_US, 256), None);
}

/// The ring went right round between two looks: the older packets are put where they belong.
#[test]
fn packets_read_out_of_order_are_put_in_order() {
    let mut p = Player::new("lap");
    let mut r = p.reader();
    r.step(0);
    p.packet(FIRST_US, level(0));
    r.step(10_000);
    for i in 1..=7 {
        p.packet(FIRST_US + i * STEP_US, level(i));
    }
    r.step(50_000);
    let kept: Vec<i16> = r.hist.iter().map(|p| p.pcm[0][0]).collect();
    assert_eq!(kept, [0, 300, 400, 500, 600, 700]);
    assert_eq!(r.lost, 2);
    assert_eq!(r.newest_pts_us, FIRST_US + 7 * STEP_US);
    // And the reader knows where the ring stands: the next one, and a stop, are seen at once.
    p.packet(FIRST_US + 8 * STEP_US, level(8));
    r.step(60_000);
    assert_eq!(r.hist.back().unwrap().pcm[0][0], 800);
    p.put(&message(b"track::stop"), &[]);
    r.step(70_000);
    assert!(r.hist.is_empty());
}

/// The header values read off the player parse, both widths, and past the 32-bit turn at 71 minutes.
#[test]
fn the_devices_headers_parse() {
    let s = Slot::parse(&header(44_100, 16, 2, 130_127_526, 8192)).unwrap();
    assert_eq!((s.rate, s.frame_bytes(), s.thin()), (44_100, 4, 1));
    let s = Slot::parse(&header(44_100, 32, 2, 5_000_000_000, 16_384)).unwrap();
    assert_eq!((s.frame_bytes(), s.pts_us), (8, 5_000_000_000));
    assert!(is_stop(&message(b"track::stop")) && is_stop(&message(b"track::destroy")));
    assert!(!is_stop(&message(b"track::start")));
    assert!(!is_stop(&header(44_100, 16, 2, 0, 8192)));
    assert_eq!(Slot::parse(&message(b"track::stop")), None);
}

#[test]
fn anything_not_seen_on_the_device_is_refused() {
    for (rate, bits, ch, bytes) in [
        (44100, 24, 2, 8190),    // packed 24-bit: not how the player sends it
        (44100, 1, 2, 8192),     // DSD-like
        (44100, 16, 6, 8196),    // six channels
        (0, 16, 2, 8192),        // no rate
        (44100, 16, 2, 0),       // empty
        (44100, 16, 2, 200_000), // past the slot
        (44100, 16, 2, 8190),    // not whole frames
        (44100, 32, 2, 8196),    // not whole frames, 24-bit
    ] {
        let h = header(rate, bits, ch, 0, bytes);
        assert_eq!(Slot::parse(&h), None, "{rate} {bits} {ch} {bytes}");
    }
    assert_eq!(Slot::parse(&[0u8; 20]), None, "a short read");
}

/// 24-bit samples sit in the top of 32 (dumped: `00 a2 9a f8`), fast ones are averaged down, and one
/// channel is both sides.
#[test]
fn samples_are_read_at_every_width_and_rate() {
    let s = Slot::parse(&header(44_100, 32, 2, 0, 8)).unwrap();
    let dumped = [0x00, 0xa2, 0x9a, 0xf8, 0x00, 0x7a, 0x81, 0xff];
    assert_eq!(s.frames(&dumped), [[0xf89au16 as i16, 0xff81u16 as i16]]);
    let s = Slot::parse(&header(96_000, 16, 2, 0, 16)).unwrap();
    let pcm = [100i16, -100, 300, -300, 5, 6, 7, 8];
    let bytes: Vec<u8> = pcm.iter().flat_map(|v| v.to_le_bytes()).collect();
    assert_eq!(s.frames(&bytes), [[200, -200], [6, 7]]);
    let s = Slot::parse(&header(44_100, 16, 1, 0, 4)).unwrap();
    assert_eq!(s.frames(&bytes[..4]), [[100, 100], [-100, -100]]);
    for (rate, kept) in [
        (48_000, 48_000),
        (88_200, 44_100),
        (176_400, 44_100),
        (192_000, 48_000),
    ] {
        let s = Slot::parse(&header(rate, 32, 2, 0, 8)).unwrap();
        assert_eq!(rate / s.thin() as u32, kept);
    }
}

/// Two seconds are kept, no more, however long the album.
#[test]
fn what_is_kept_does_not_grow() {
    let mut p = Player::new("bound");
    let mut r = p.reader();
    r.step(0);
    play(&mut p, &mut r, 1_000_000, (0, 200), |i| i * STEP_US);
    let frames: usize = r.hist.iter().map(|p| p.pcm.len()).sum();
    assert!((88_200..96_000).contains(&frames), "{frames}");
}

/// The real thing: the thread starts when wanted, reads, and says so. No queue is no error.
#[test]
fn the_thread_reads_while_it_is_wanted() {
    let mut p = Player::new("thread");
    let mut tap = Tap::new(&p.dir);
    assert!(!tap.receiving(1500), "nobody asked yet");
    let mut came = false;
    for i in 0..200 {
        tap.want();
        p.packet(FIRST_US + i * STEP_US, level(i));
        std::thread::sleep(Duration::from_millis(10));
        came |= tap.shared.reader().packet_us > 0;
        if came {
            break;
        }
    }
    assert!(came);
    let mut none = Tap::new(p.dir.join("not-there"));
    none.want();
    std::thread::sleep(Duration::from_millis(30));
    assert!(!none.receiving(20) && none.window(64).is_none());
}

/// Seen on the player 12-25: the screen woke with the visualiser on, the tap had not read a packet
/// yet, and Sony's analyzer was started and stopped for nothing, 223 ms of it on the screen's loop.
#[test]
fn a_tap_that_has_only_just_begun_to_look_is_given_time_to_find_the_music() {
    let mut tap = Tap::new("/nonexistent");
    assert!(!tap.receiving(1500), "nobody has asked it to look");
    tap.want();
    assert!(tap.receiving(1500));
    std::thread::sleep(Duration::from_millis(30));
    assert!(!tap.receiving(20), "it found nothing: the analyzer's turn");
}
