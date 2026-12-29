//! Built-in, battery-efficient scrobbler — appends an Audioscrobbler/1.1 `.scrobbler.log`
//! (the same format the standalone `unknown321/scrobbler` and Rockbox write, so existing
//! upload tools work unchanged). No network, no daemon, no extra process: we already know the
//! now-playing track (resolved from the library DB) and tick once a second from the pump, so
//! scrobbling is a few bytes appended on each track change — negligible power cost.
//!
//! Submission rule (Last.fm portable-player logging): a track counts as *listened* ("L") once
//! it has been the current track, while playing, for at least half its length OR 240 s,
//! whichever comes first, and it is longer than 30 s. Shorter/abandoned tracks are dropped.
//!
//! Fields per line (tab-separated, AS/1.1):
//!   artist \t album \t title \t track_no \t length_s \t rating \t start_unix \t musicbrainz_id

use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

// #TZ/UNKNOWN, NOT #TZ/UTC — AND THAT IS A BUG FIX, NOT A PREFERENCE. The AS/1.1 spec gives the
// two headers different meanings: `UTC` asserts "the device knows its timezone and has already
// converted", while `UNKNOWN` says "the device knows the time but not the zone, so the PC-side
// uploader must apply its own timezone".
//
// This device is the second case and has no way of being the first. There is no timezone setting
// anywhere in Cinder, and `clockset::epoch_from_fields` builds the epoch as
// `days_from_civil(y,m,d)*86400 + h*3600 + …` — i.e. it takes the wall-clock time the user typed
// and treats it AS IF it were UTC. So the numbers in this log are local time wearing a UTC label,
// and declaring `#TZ/UTC` told every uploader not to correct them. Result: every scrobble landed
// offset by the user's UTC offset (reported 2026-09-06 as "the scrobble time clock is wrong").
//
// `unknown321/scrobbler`, written for this exact hardware, declares `#TZ/UNKNOWN` for the same
// reason — see `audioscrobbler.go`. Matching it is the fix.
//
// NOTE this only affects logs written from EMPTY: `append` writes the header once, and only when
// the file has zero length, so an existing `.scrobbler.log` keeps whatever header it already has.
// Upload and clear the old file to get the corrected one.
const HEADER: &str = "#AUDIOSCROBBLER/1.1\n#TZ/UNKNOWN\n";

/// Metadata for the track being timed (owned; sanitised at format time).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub artist: String,
    pub album: String,
    pub title: String,
    pub track_no: u32,
    pub length_s: u32,
}

struct Pending {
    track: Track,
    start_unix: u64,
    played_ms: u64, // accumulated REAL play time; seconds are derived from it
    logged: bool,   // already written this play (don't double-log if it crosses the threshold)
}

pub struct Scrobbler {
    path: PathBuf,
    client: String,
    cur: Option<Pending>,
    /// Lines still to be written, oldest first.
    unwritten: Vec<String>,
}

/// A track is a "listen" once it's played for half its length or 240 s (whichever first),
/// and is longer than 30 s.
pub fn is_listened(length_s: u32, played_s: u32) -> bool {
    length_s >= 30 && played_s >= (length_s / 2).min(240)
}

/// Strip tab/newline from a field (the format is tab/newline delimited).
fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| *c != '\t' && *c != '\n' && *c != '\r')
        .collect()
}

/// Build one AS/1.1 log line (no trailing newline). `rating` is "L" or "S".
pub fn format_line(t: &Track, rating: &str, start_unix: u64) -> String {
    let track_no = if t.track_no > 0 {
        t.track_no.to_string()
    } else {
        String::new()
    };
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t",
        clean(&t.artist),
        clean(&t.album),
        clean(&t.title),
        track_no,
        t.length_s,
        rating,
        start_unix
    )
}

/// The artist a play is logged under, and the guests to name in its title.
///
/// Last.fm keeps one artist per play, so a credit like "Ezra Collective, Olivia Dean" makes an
/// artist page of its own. The main artist is taken only where the tags say who it is, never by
/// splitting at commas or "&" (AC/DC; Earth, Wind & Fire; Bob Marley & The Wailers):
/// 1. several artist values (`ARTIST` repeated, or Picard's `ARTISTS`): the first;
/// 2. a credit that starts with the album artist and then a joiner: the album artist;
/// 3. a credit with "feat." / "ft." / "featuring": what comes before it;
/// 4. otherwise the credit as it is, with no guests.
pub fn main_artist(values: &[String], credit: &str, album_artist: &str) -> (String, String) {
    let values: Vec<&str> = values
        .iter()
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .collect();
    if let [first, rest @ ..] = values.as_slice() {
        if !rest.is_empty() {
            return (first.to_string(), join_names(rest));
        }
    }
    let credit = credit.trim();
    let aa = album_artist.trim();
    if !aa.is_empty() && credit.len() > aa.len() && !aa.eq_ignore_ascii_case("various artists") {
        if let Some(tail) = credit.strip_prefix(aa) {
            const JOIN: [&str; 8] = [
                ", ",
                " & ",
                " x ",
                " and ",
                " with ",
                " feat. ",
                " ft. ",
                " featuring ",
            ];
            let low = tail.to_lowercase();
            if let Some(j) = JOIN.iter().find(|j| low.starts_with(*j)) {
                return (aa.to_string(), tail[j.len()..].trim().to_string());
            }
        }
    }
    let low = credit.to_lowercase();
    for k in [" feat. ", " feat ", " ft. ", " featuring "] {
        if let Some(at) = low.find(k) {
            return (
                credit[..at].trim().to_string(),
                credit[at + k.len()..].trim().to_string(),
            );
        }
    }
    (credit.to_string(), String::new())
}

/// "A", "A & B", "A, B & C".
fn join_names(n: &[&str]) -> String {
    match n {
        [] => String::new(),
        [one] => one.to_string(),
        [head @ .., last] => format!("{} & {last}", head.join(", ")),
    }
}

/// The title with its guests, "Title (feat. B)", unless it already names one.
pub fn with_guests(title: &str, guests: &str) -> String {
    let low = title.to_lowercase();
    let named = ["feat.", "feat ", "ft.", "featuring", "(with ", "[with "]
        .iter()
        .any(|k| low.contains(k));
    if guests.is_empty() || named {
        title.to_string()
    } else {
        format!("{title} (feat. {guests})")
    }
}

impl Scrobbler {
    pub fn new(path: impl Into<PathBuf>, client: impl Into<String>) -> Self {
        Scrobbler {
            path: path.into(),
            client: client.into(),
            cur: None,
            unwritten: Vec::new(),
        }
    }

    /// Open the log in `slot`. The shell opens it again after USB storage, which is how room is
    /// made on a full drive, so what waits to be written comes across.
    pub fn reopen(slot: &mut Option<Self>, path: impl Into<PathBuf>, client: impl Into<String>) {
        let mut new = Self::new(path, client);
        new.unwritten = slot.take().map_or_else(Vec::new, |old| old.unwritten);
        *slot = Some(new);
    }

    /// Advance the play clock by one second (call once a second from the pump). Only counts
    /// time while actually playing; a paused track doesn't accrue listen time.
    /// Advance the play clock by REAL elapsed time. Takes milliseconds rather than assuming one
    /// call per second: the caller is the shell's housekeeping block, which fires when *at least*
    /// a second has passed — and its loop drops to 10 Hz while the panel is dark, so "1000 ms" is
    /// really 1000–1100 ms there. Assuming a fixed +1 s made the scrobble clock run up to 10% slow
    /// exactly when the screen is off, which is the normal way this device gets listened to.
    pub fn tick_ms(&mut self, playing: bool, elapsed_ms: u64) {
        if !playing {
            return;
        }
        if let Some(p) = self.cur.as_mut() {
            p.played_ms = p.played_ms.saturating_add(elapsed_ms);
            let played_s = (p.played_ms / 1000) as u32;
            if !p.logged && is_listened(p.track.length_s, played_s) {
                // write as soon as the threshold is crossed, so a sudden power-off still logs it
                let line = format_line(&p.track, "L", p.start_unix);
                p.logged = true;
                let _ = self.append(&line);
            }
        }
    }

    /// The now-playing track changed (or first track). Finalises the previous track if it was
    /// listened-but-not-yet-logged, then starts timing the new one. `now_unix` = current time.
    pub fn set_track(&mut self, track: Track, now_unix: u64) {
        // A NO-OP RE-SET OF THE IDENTICAL TRACK IS IGNORED HERE, not just at the call site. The
        // comment below used to claim this and the code did not do it — the guard lived only in
        // `cinder_render_tick`, which checks `is_current` before calling. That worked, but it made
        // a correctness property of THIS type depend on every caller remembering it, and the cost
        // of forgetting is a duplicate scrobble rather than a visible bug.
        //
        // Why a duplicate is possible at all: a re-set restarts the play clock at zero AND clears
        // `logged`, so a track that has already been written can qualify a second time if it is
        // long enough to cross the threshold twice (threshold is `min(len/2, 240)`, so anything
        // over ~8 minutes has the room). Making the no-op explicit closes that off at the source.
        if self.is_current(&track) {
            return;
        }
        if let Some(p) = self.cur.take() {
            if !p.logged && is_listened(p.track.length_s, (p.played_ms / 1000) as u32) {
                let line = format_line(&p.track, "L", p.start_unix);
                let _ = self.append(&line);
            }
        }
        self.cur = Some(Pending {
            track,
            start_unix: now_unix,
            played_ms: 0,
            logged: false,
        });
    }

    /// Start a new ordinary listen after a preview handoff, including when the URI and metadata
    /// are unchanged. The preview's elapsed time is discarded and cannot qualify this play.
    pub fn restart_track(&mut self, track: Track, now_unix: u64) {
        self.cur = Some(Pending {
            track,
            start_unix: now_unix,
            played_ms: 0,
            logged: false,
        });
    }

    /// True if the current pending track matches `t` (so the caller can avoid re-setting it).
    pub fn is_current(&self, t: &Track) -> bool {
        self.cur.as_ref().map(|p| p.track == *t).unwrap_or(false)
    }

    /// Append a line to the log, writing the AS/1.1 header on first write. Best-effort: a log
    /// write must never disrupt playback, so I/O errors are swallowed (returned for tests). A play
    /// the drive would not take (full, or read-only) is kept and goes in before the next one.
    // ponytail: kept in memory and tried at the next play only, so it is lost if the player is
    // switched off first; a retry on `unsaved.rs`'s clock would need the file to be named there.
    fn append(&mut self, line: &str) -> std::io::Result<()> {
        self.unwritten.push(line.to_string());
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .read(true)
            .open(&self.path)?;
        // A line a full drive cut short is closed first, or this play is written onto its end and
        // neither is read.
        let mut last = *b"\n";
        if f.seek(SeekFrom::End(-1)).is_ok() {
            f.read_exact(&mut last)?;
        }
        if last != *b"\n" {
            writeln!(f)?;
        }
        while let Some(line) = self.unwritten.first() {
            // The header goes in only on an empty file: an existing log keeps its own.
            let end = f.metadata()?.len();
            let head = if end == 0 {
                format!("{HEADER}#CLIENT/{}\n", self.client)
            } else {
                String::new()
            };
            // What a full drive took of it is taken back, or the next try writes the play twice,
            // or leaves half of one that reads as a play from 1970.
            if let Err(e) = f.write_all(format!("{head}{line}\n").as_bytes()) {
                let _ = f.set_len(end);
                return Err(e);
            }
            self.unwritten.remove(0);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    /// Main artist from the owner's library (11-30): guests move to the title, band names stay.
    #[test]
    fn the_main_artist_comes_from_the_tags_not_from_splitting() {
        let none: [String; 0] = [];
        let m = |c: &str, aa: &str| main_artist(&none, c, aa);
        let pair = |a: &str, g: &str| (a.to_string(), g.to_string());
        assert_eq!(
            m("Ezra Collective, Olivia Dean", "Ezra Collective"),
            pair("Ezra Collective", "Olivia Dean")
        );
        assert_eq!(
            m("Eminem feat. Royce da 5′9″", "Eminem"),
            pair("Eminem", "Royce da 5′9″")
        );
        assert_eq!(
            m("Alicia Keys featuring Lellow", ""),
            pair("Alicia Keys", "Lellow")
        );
        assert_eq!(
            m("Chase & Status feat. Tom Grennan", ""),
            pair("Chase & Status", "Tom Grennan")
        );
        for band in [
            "AC/DC",
            "Earth, Wind & Fire",
            "Bob Marley & The Wailers",
            "Black Country, New Road",
        ] {
            assert_eq!(m(band, band), pair(band, ""), "{band}");
            assert_eq!(m(band, ""), pair(band, ""), "{band}");
        }
        // Not the album artist's credit: left whole.
        assert_eq!(
            m(
                "Fred again.. & Daft Punk",
                "Fred again.. & Thomas Bangalter"
            ),
            pair("Fred again.. & Daft Punk", "")
        );
        assert_eq!(m("A, B", "Various Artists"), pair("A, B", ""));
        // A prefix that is not a whole name: "Earth" is not the album artist of "Earthling".
        assert_eq!(m("Earthling, X", "Earth"), pair("Earthling, X", ""));
        let v = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            main_artist(
                &v(&["Amy Winehouse", "Ade Omotayo", "Zalon Thompson"]),
                "Zalon Thompson",
                ""
            ),
            pair("Amy Winehouse", "Ade Omotayo & Zalon Thompson")
        );
        assert_eq!(
            main_artist(&v(&["Little Simz"]), "Little Simz", ""),
            pair("Little Simz", "")
        );
    }

    #[test]
    fn guests_join_the_title_once() {
        assert_eq!(
            with_guests("Bad Meets Evil", "Royce da 5′9″"),
            "Bad Meets Evil (feat. Royce da 5′9″)"
        );
        assert_eq!(
            with_guests("No One's Watching Me (feat. Olivia Dean)", "Olivia Dean"),
            "No One's Watching Me (feat. Olivia Dean)"
        );
        assert_eq!(with_guests("Woman", ""), "Woman");
    }

    use super::*;

    fn t(len: u32) -> Track {
        Track {
            artist: "Benjamin Francis Leftwich".into(),
            album: "Last Smoke".into(),
            title: "Atlas Hands".into(),
            track_no: 1,
            length_s: len,
        }
    }

    #[test]
    fn listen_threshold() {
        assert!(!is_listened(20, 20)); // < 30s never counts
        assert!(!is_listened(200, 99)); // < half
        assert!(is_listened(200, 100)); // exactly half
        assert!(is_listened(600, 240)); // capped at 240s even though half is 300
        assert!(!is_listened(600, 239));
    }

    #[test]
    fn line_format_is_tab_separated_as11() {
        let line = format_line(&t(272), "L", 1143374412);
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 8); // 7 fields + trailing tab (empty mbid)
        assert_eq!(f[0], "Benjamin Francis Leftwich");
        assert_eq!(f[1], "Last Smoke");
        assert_eq!(f[2], "Atlas Hands");
        assert_eq!(f[3], "1");
        assert_eq!(f[4], "272");
        assert_eq!(f[5], "L");
        assert_eq!(f[6], "1143374412");
        assert_eq!(f[7], ""); // empty musicbrainz id
    }

    #[test]
    fn fields_are_sanitised() {
        let mut tr = t(100);
        tr.title = "Tab\tHere\nNewline".into();
        let line = format_line(&tr, "L", 1);
        assert!(!line.contains("Tab\tHere"));
        assert_eq!(line.split('\t').nth(2).unwrap(), "TabHereNewline");
    }

    /// The same file is in Flint's tree, where its reader is tested against it
    /// (`contracts/scrobbler.log`). This is the writer's half: header, a row with no track
    /// number, and a skip, byte for byte.
    #[test]
    fn log_matches_the_shared_contract() {
        let row = |artist: &str, album: &str, title: &str, no, len, rating, at| {
            let t = Track {
                artist: artist.into(),
                album: album.into(),
                title: title.into(),
                track_no: no,
                length_s: len,
            };
            format_line(&t, rating, at) + "\n"
        };
        let body = format!("{HEADER}#CLIENT/Cinder NW-A55 0.1\n")
            + &row(
                "Bonobo",
                "Migration",
                "Break Apart",
                3,
                268,
                "L",
                1_758_300_000,
            )
            + &row("Sigur Rós", "( )", "Untitled 1", 0, 398, "L", 1_758_300_300)
            + &row("Bicep", "Isles", "Atlas", 1, 258, "S", 1_758_300_600);
        assert_eq!(body, include_str!("../../../contracts/scrobbler.log"));
    }

    #[test]
    fn a_play_after_a_cut_line_is_a_line_of_its_own() {
        let path = std::env::temp_dir().join(format!("cinder-scrobble-cut-{}", std::process::id()));
        std::fs::write(&path, "#AUDIOSCROBBLER/1.1\nArtist\tAlbum\tTi").unwrap();
        let mut s = Scrobbler::new(&path, "test");
        s.append("the next play").unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "#AUDIOSCROBBLER/1.1\nArtist\tAlbum\tTi\nthe next play\n"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_play_the_drive_would_not_take_goes_in_before_the_next() {
        let dir = std::env::temp_dir().join(format!("cinder-scrobble-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(".scrobbler.log");
        let mut s = Scrobbler::new(&path, "test");
        assert!(s.append("first").is_err()); // the folder is not there: nothing can be written
        std::fs::create_dir_all(&dir).unwrap();
        s.append("second").unwrap();
        s.append("third").unwrap();
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(
            body.ends_with("#CLIENT/test\nfirst\nsecond\nthird\n"),
            "{body}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A drive with room for only part of a line: what it took comes back off, so the play is
    /// written once and whole when there is room. A file size limit stands in for the full drive
    /// (the write is cut the same way), in a process of its own: the limit holds for all of one.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_play_half_taken_by_a_full_drive_is_written_once_and_whole() {
        const LOG: &str = "CINDER_TEST_FULL_DRIVE";
        let Some(path) = std::env::var_os(LOG) else {
            let path =
                std::env::temp_dir().join(format!("cinder-scrob-full-{}", std::process::id()));
            let _ = std::fs::remove_file(&path);
            let name =
                "scrobble::tests::a_play_half_taken_by_a_full_drive_is_written_once_and_whole";
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name, "--nocapture"])
                .env(LOG, &path)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success() && path.exists(), "{said}");
            let _ = std::fs::remove_file(&path);
            return;
        };
        let room = |bytes: Option<u64>| unsafe {
            let mut l: libc::rlimit = std::mem::zeroed();
            assert_eq!(libc::getrlimit(libc::RLIMIT_FSIZE, &mut l), 0);
            l.rlim_cur = bytes.map_or(l.rlim_max, |b| b as libc::rlim_t);
            assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &l), 0);
        };
        unsafe { libc::signal(libc::SIGXFSZ, libc::SIG_IGN) };
        let read = || std::fs::read_to_string(&path).unwrap();
        let mut s = Scrobbler::new(&path, "test");

        // Room for half the header, on a new log.
        room(Some(10));
        assert!(s.append("first").is_err());
        room(None);
        s.append("second").unwrap();
        let mut want = format!("{HEADER}#CLIENT/test\nfirst\nsecond\n");
        assert_eq!(read(), want);

        // Room for a line but not its line break, then for half a line.
        for (lost, spare, next) in [("third", 5, "fourth"), ("fifth", 2, "sixth")] {
            room(Some(want.len() as u64 + spare));
            assert!(s.append(lost).is_err());
            assert_eq!(
                read(),
                want,
                "what the drive took of the line is taken back"
            );
            room(None);
            s.append(next).unwrap();
            want += &format!("{lost}\n{next}\n");
            assert_eq!(read(), want);
        }
    }

    /// Room is made on a full drive by plugging it into a computer, and the shell opens the log
    /// again when the drive comes back.
    #[test]
    fn a_log_opened_again_keeps_what_waits() {
        let dir = std::env::temp_dir().join(format!("cinder-scrob-reopen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(".scrobbler.log");
        let mut slot = None;
        Scrobbler::reopen(&mut slot, &path, "test");
        assert!(slot.as_mut().unwrap().append("first").is_err());
        std::fs::create_dir_all(&dir).unwrap();
        Scrobbler::reopen(&mut slot, &path, "test");
        slot.as_mut().unwrap().append("second").unwrap();
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(body.ends_with("#CLIENT/test\nfirst\nsecond\n"), "{body}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_header_then_listened_line() {
        let dir = std::env::temp_dir().join(format!("cinder_scrob_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".scrobbler.log");
        let _ = std::fs::remove_file(&path);
        let mut s = Scrobbler::new(&path, "Cinder NW-A55 0.1");
        s.set_track(t(60), 1000); // 60s track
        for _ in 0..29 {
            s.tick_ms(true, 1000); // 29s — not yet half
        }
        assert!(
            std::fs::read_to_string(&path).is_err()
                || !std::fs::read_to_string(&path).unwrap().contains("Atlas")
        );
        s.tick_ms(true, 1000); // 30s == half of 60 → listened, logged immediately
        let body = std::fs::read_to_string(&path).unwrap();
        // UNKNOWN, not UTC: the device has no timezone, so the PC-side uploader must apply one.
        assert!(body.starts_with("#AUDIOSCROBBLER/1.1\n#TZ/UNKNOWN\n#CLIENT/Cinder NW-A55 0.1\n"));
        assert!(body.contains("Atlas Hands\t1\t60\tL\t1000\t"));
        // a second tick must not double-log
        s.tick_ms(true, 1000);
        let n = body.matches("Atlas Hands").count();
        assert_eq!(n, 1);
        let _ = std::fs::remove_file(&path);
    }

    /// The play clock must track REAL time, not the number of calls. The shell ticks when at least
    /// a second has passed, and its loop runs at 10 Hz while the panel is dark, so the true gap is
    /// 1000-1100 ms — assuming a flat +1 s per call made the clock run up to 10% slow exactly when
    /// the screen is off, which is how this device is normally listened to.
    #[test]
    fn play_clock_follows_real_elapsed_time_not_call_count() {
        let path = std::env::temp_dir().join("cinder_scrob_rate.log");
        let _ = std::fs::remove_file(&path);
        let mut s = Scrobbler::new(&path, "c");
        s.set_track(t(60), 1000); // needs 30 s to count
                                  // 28 ticks of a realistic dark-panel interval already exceed 30 s of real time; a
                                  // call-counting clock would still be sitting at 28 s and would not have logged.
        for _ in 0..28 {
            s.tick_ms(true, 1100);
        }
        let body = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            body.contains("Atlas Hands"),
            "real elapsed time should have crossed the threshold"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn paused_track_does_not_accrue() {
        let mut s = Scrobbler::new(std::env::temp_dir().join("cinder_scrob_pause.log"), "c");
        s.set_track(t(60), 0);
        for _ in 0..100 {
            s.tick_ms(false, 1000); // paused the whole time
        }
        // nothing logged because the play clock stayed at 0
        let p = s.cur.as_ref().unwrap();
        assert_eq!(p.played_ms, 0);
        assert!(!p.logged);
    }
}
