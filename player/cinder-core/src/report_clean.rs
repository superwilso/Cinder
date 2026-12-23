//! Takes the private parts out of a log before it goes into a report, which people attach to public
//! issues: Bluetooth addresses and the names beside them, the paths and names of songs, speakers,
//! searches, access codes. Sizes, times, error codes, extensions and Cinder's own files stay.
//!
//! It knows the shapes the logs use, so it is no guarantee: the reports still say "look through it".
//!
//! Standard library only, and self-contained: the installer compiles this same file (`#[path]`).
//! Bytes in, bytes out, so a line with nothing to remove comes back exactly, broken UTF-8 and all.

use std::fs;
use std::sync::Mutex;

/// One report's memory: the same address gets the same stand-in in every file of it.
#[derive(Default)]
pub struct Cleaner {
    seen: Vec<Vec<u8>>,
}

/// Where a private stretch ends.
#[derive(Clone, Copy)]
enum End {
    /// The rest of the line.
    Line,
    /// Before the last of these, or the rest of the line when it is not there.
    Last(&'static str),
    /// Before the last of these; a line without it holds nothing private.
    Only(&'static str),
}

/// What the private stretch starts after, and where it ends. When it is unclear, the line's end.
const NAMES: &[(&str, End)] = &[
    ("uri=", End::Line),
    ("airplay: the sender is playing \"", End::Line),
    ("radio find: \"", End::Last("\" -> ")),
    ("radio: \"", End::Last("\" -> ")),
    (": lyrics: ", End::Last(" -> ")),
    (": art: ", End::Only(" -> ")),
    ("peer '", End::Last("'")),
    ("NumericComparison '", End::Last("'")),
    ("Passkey '", End::Last("'")),
    ("SspRequest '", End::Last("'")),
    ("playlist created: ", End::Line),
    ("playlist created from a folder: ", End::Line),
    ("playlist create ", End::Line),
    ("Up Next saved as \"", End::Last("\"")),
    ("save Up Next \"", End::Last("\"")),
    ("PlayBook(", End::Last("): ")),
    ("ShuffleArtist(", End::Last("): ")),
    ("cast: ended on ", End::Line),
    ("cast: could not start on ", End::Line),
    (" found · ", End::Line),
    ("not under a music root, kept: ", End::Line),
    // Never logged today. Here so that a line added later is not a leak.
    ("password=", End::Line),
    ("psk=", End::Line),
    ("token=", End::Line),
    ("Authorization: Token ", End::Line),
    ("session_key=", End::Line),
    ("api_key=", End::Line),
    ("api_secret=", End::Line),
    ("api_sig=", End::Line),
];

const GONE: &[u8] = b"[removed]";

/// Extensions worth keeping when a path goes: the format matters in a bug report.
const EXTS: &[&str] = &[
    "flac", "mp3", "m4a", "mp4", "aac", "wav", "aiff", "aif", "dsf", "dff", "ogg", "oga", "opus",
    "ape", "wma", "oma", "aa3", "jpg", "jpeg", "png", "bmp", "m3u8", "m3u", "pls", "cue", "lrc",
];

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let first = needle[0];
    let mut i = from;
    while i + needle.len() <= hay.len() {
        let at = i + hay[i..=hay.len() - needle.len()]
            .iter()
            .position(|&b| b == first)?;
        if hay[at..].starts_with(needle) {
            return Some(at);
        }
        i = at + 1;
    }
    None
}

fn rfind(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let mut found = None;
    let mut at = from;
    while let Some(i) = find(hay, needle, at) {
        found = Some(i);
        at = i + 1;
    }
    found
}

/// The io error number at a line's end, which a cut must not take.
fn os_error(line: &[u8], from: usize) -> usize {
    match rfind(line, b" (os error ", from) {
        Some(i) if line.ends_with(b")") => i,
        _ => line.len(),
    }
}

/// `line[from..to]` becomes `with`, unless it is empty or only a number.
fn cut(line: &mut Vec<u8>, from: usize, to: usize, with: &[u8]) {
    if from < to && !line[from..to].iter().all(u8::is_ascii_digit) {
        line.splice(from..to, with.iter().copied());
    }
}

fn names(line: &mut Vec<u8>) {
    for &(start, end) in NAMES {
        let Some(at) = find(line, start.as_bytes(), 0) else {
            continue;
        };
        let from = at + start.len();
        let to = match end {
            End::Line => os_error(line, from),
            End::Last(s) => rfind(line, s.as_bytes(), from).unwrap_or(line.len()),
            End::Only(s) => rfind(line, s.as_bytes(), from).unwrap_or(from),
        };
        cut(line, from, to, GONE);
    }
    // "cast: playing 1 of 9 on NAME (MODEL)" and "cast: NAME refused PATH: why".
    if let Some(at) = find(line, b"cast: playing ", 0) {
        if let Some(on) = find(line, b" on ", at) {
            let end = line.len();
            cut(line, on + 4, end, GONE);
        }
    }
    if let Some(at) = find(line, b"cast: ", 0) {
        if let Some(to) = find(line, b" refused ", at) {
            cut(line, at + 6, to, GONE);
        }
    }
    // Every item an AirPlay sender sends, under its debug switch: keep which item and how long.
    if find(line, b"airplay: item ", 0).is_some() {
        if let Some(at) = find(line, b" bytes ", 0) {
            let end = line.len();
            cut(line, at + 7, end, GONE);
        }
    }
    // Network names, from whichever driver or tool says one.
    let lower = line.to_ascii_lowercase();
    if let Some(at) = find(&lower, b"ssid", 0) {
        let rest = &lower[at + 4..];
        if matches!(
            rest.first(),
            Some(b'=' | b':' | b' ' | b'\'' | b'"' | b'[' | b'(')
        ) {
            let end = line.len();
            cut(line, at + 5, end, GONE);
        }
    }
}

/// The Wi-Fi drive's access code, in its own line and in the paths of its trace; a speaker's
/// one-time address. And the player's and its storage's serial numbers from the kernel's command
/// line.
fn codes(line: &mut Vec<u8>) {
    if let Some(at) = find(line, b"SD card at /", 0) {
        let from = at + 12;
        let to = rfind(line, b"-sd", from).unwrap_or(line.len());
        cut(line, from, to, GONE);
    }
    // The request trace (drive_trace): "drive: <time> GET /CODE/MUSIC/… len=…".
    if let Some(at) = find(line, b"drive: Instant", 0) {
        if let Some(path) = find(line, b" /", at) {
            let end = line.len();
            cut(line, path + 2, end, GONE);
        }
    }
    for start in [&b"/cast/"[..], b"serialno=", b"boot_serial="] {
        if let Some(at) = find(line, start, 0) {
            let from = at + start.len();
            let to = line[from..]
                .iter()
                .position(|b| !b.is_ascii_alphanumeric())
                .map_or(line.len(), |n| from + n);
            line.splice(from..to, GONE.iter().copied());
        }
    }
}

/// Cinder's own files and Sony's, by their first name under the drive.
fn ours(rest: &[u8]) -> bool {
    let name = rest
        .split(|&b| matches!(b, b'/' | b' ' | b'"' | b'\'' | b')' | b':' | b','))
        .next()
        .unwrap_or_default();
    // Playlists and their pictures carry the names the listener typed.
    if name == b"cinder_playlists" {
        return false;
    }
    matches!(
        name,
        b"cinder" | b"CFW" | b"NW_WM_FW.UPG" | b".scrobbler.log" | b"exec.txt"
    ) || [&b"cinder_"[..], b"cinder-", b"cinderhome", b".cinder"]
        .iter()
        .any(|p| name.starts_with(p))
}

/// The extension inside a removed stretch: the last known one that ends a word.
fn extension(gone: &[u8]) -> &[u8] {
    for (dot, _) in gone.iter().enumerate().rev().filter(|(_, &b)| b == b'.') {
        let word = &gone[dot + 1..];
        let n = word
            .iter()
            .position(|b| !b.is_ascii_alphanumeric())
            .unwrap_or(word.len());
        if EXTS
            .iter()
            .any(|e| e.as_bytes().eq_ignore_ascii_case(&word[..n]))
        {
            return &gone[dot..dot + 1 + n];
        }
    }
    &[]
}

/// Song, folder and picture paths, on the player and on the card.
fn paths(line: &mut Vec<u8>) {
    for root in [&b"/contents/"[..], b"/contents_ext/"] {
        let mut at = 0;
        while let Some(start) = find(line, root, at) {
            let from = start + root.len();
            at = from;
            if ours(&line[from..]) {
                continue;
            }
            // A quoted path ends at the line's last quote (a name may hold one); a bare one at the
            // arrow to another path, and otherwise nobody can say.
            let quote = start
                .checked_sub(1)
                .map(|i| line[i])
                .filter(|&q| q == b'"' || q == b'\'');
            let to = quote
                .and_then(|q| rfind(line, &[q], from))
                .or_else(|| find(line, b" -> /contents", from))
                .unwrap_or_else(|| os_error(line, from));
            if from >= to {
                continue;
            }
            let mut with = GONE.to_vec();
            with.extend_from_slice(extension(&line[from..to]));
            line.splice(from..to, with);
        }
    }
}

/// A computer's home and mounted-drive paths name its user. The installer's own log has them.
fn users(line: &mut Vec<u8>) {
    for root in [
        &b"/home/"[..],
        b"/Users/",
        b"\\Users\\",
        b"/run/media/",
        b"/media/",
    ] {
        let mut at = 0;
        while let Some(start) = find(line, root, at) {
            let from = start + root.len();
            let to = line[from..]
                .iter()
                .position(|&b| b == b'/' || b == b'\\')
                .map_or(line.len(), |n| from + n);
            cut(line, from, to, b"[user]");
            at = from;
        }
    }
}

/// `AA:BB:CC:DD:EE:FF` at `i`, with `:`, `-` or `_`: its twelve digits.
fn address(line: &[u8], i: usize) -> Option<Vec<u8>> {
    let a = line.get(i..i + 17)?;
    let sep = a[2];
    if !matches!(sep, b':' | b'-' | b'_') {
        return None;
    }
    let ok = a.iter().enumerate().all(|(k, &b)| match k % 3 {
        2 => b == sep,
        _ => b.is_ascii_hexdigit(),
    });
    let edge = |b: Option<&u8>| !b.is_some_and(u8::is_ascii_alphanumeric);
    (ok && edge(i.checked_sub(1).map(|p| &line[p])) && edge(line.get(i + 17))).then(|| {
        a.iter()
            .filter(|b| b.is_ascii_hexdigit())
            .map(u8::to_ascii_uppercase)
            .collect()
    })
}

impl Cleaner {
    pub const fn new() -> Cleaner {
        Cleaner { seen: Vec::new() }
    }

    fn stand_in(&mut self, digits: Vec<u8>) -> Vec<u8> {
        let n = self
            .seen
            .iter()
            .position(|s| *s == digits)
            .unwrap_or_else(|| {
                self.seen.push(digits);
                self.seen.len() - 1
            });
        format!("bluetooth-{}", n + 1).into_bytes()
    }

    fn addresses(&mut self, line: &mut Vec<u8>) {
        let mut i = 0;
        while i + 17 <= line.len() {
            let Some(digits) = address(line, i) else {
                i += 1;
                continue;
            };
            let with = self.stand_in(digits);
            line.splice(i..i + 17, with.iter().copied());
            i += with.len();
            // The device's own name follows its address in quotes.
            if line[i..].starts_with(b" '") {
                let from = i + 2;
                let to = rfind(line, b"'", from).unwrap_or(line.len());
                cut(line, from, to, GONE);
            }
        }
        // Twelve digits with nothing between them, as the shell writes an address
        // (`bt_volw_addr_hex`): only where the line is about Bluetooth, or is just that.
        let lower = line.to_ascii_lowercase();
        let bt = [&b"bt"[..], b"bluetooth", b"addr", b"peer"]
            .iter()
            .any(|w| find(&lower, w, 0).is_some());
        let mut i = 0;
        while i < line.len() {
            let n = line[i..]
                .iter()
                .position(|b| !b.is_ascii_alphanumeric())
                .unwrap_or(line.len() - i);
            let word = &line[i..i + n];
            let hex = n == 12
                && word
                    .iter()
                    .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(b))
                && word.iter().any(u8::is_ascii_alphabetic)
                && (bt || n == line.len());
            if hex {
                let with = self.stand_in(word.to_vec());
                line.splice(i..i + n, with.iter().copied());
                i += with.len() + 1;
            } else {
                i += n + 1;
            }
        }
    }

    pub fn clean(&mut self, text: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len());
        let mut line = Vec::new();
        for raw in text.split_inclusive(|&b| b == b'\n') {
            let end = raw.len()
                - raw
                    .iter()
                    .rev()
                    .take_while(|&&b| b == b'\n' || b == b'\r')
                    .count();
            line.clear();
            line.extend_from_slice(&raw[..end]);
            codes(&mut line);
            names(&mut line);
            paths(&mut line);
            users(&mut line);
            self.addresses(&mut line);
            out.extend_from_slice(&line);
            out.extend_from_slice(&raw[end..]);
        }
        out
    }
}

/// The most of one file a report takes: its end, where the trouble is.
const MOST: usize = 8 << 20;

static REPORT: Mutex<Cleaner> = Mutex::new(Cleaner::new());

/// `src` cleaned into `dst`; false = not written, and the report goes without that file.
/// `kernel_lines` keeps only the timestamped lines: `/proc/last_kmsg` is the kernel's RAM log
/// behind a header and unwritten filler bytes.
pub fn clean_file(src: &str, dst: &str, kernel_lines: bool) -> bool {
    let Ok(mut bytes) = fs::read(src) else {
        return false;
    };
    if bytes.len() > MOST {
        let from = bytes.len() - MOST;
        // From a whole line: half of one could be a path with its start gone.
        let start = find(&bytes, b"\n", from).map_or(bytes.len(), |n| n + 1);
        bytes.drain(..start);
    }
    if kernel_lines {
        bytes = bytes
            .split_inclusive(|&b| b == b'\n')
            .filter(|l| l.len() > 1 && l[0] == b'[' && (l[1] == b' ' || l[1].is_ascii_digit()))
            .flatten()
            .copied()
            .collect();
    }
    let clean = REPORT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clean(&bytes);
    let written = fs::write(dst, clean).is_ok();
    if !written {
        let _ = fs::remove_file(dst);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(s: &str) -> String {
        String::from_utf8(Cleaner::new().clean(s.as_bytes())).unwrap()
    }

    /// Every shape the logs have, with made-up names: what goes in, what comes out.
    const SHAPES: &[(&str, &str)] = &[
        (
            "[cinder-home]  12.3 nfc: tapped AA:BB:CC:DD:EE:FF 'My Headphones' — bonded, connecting",
            "[cinder-home]  12.3 nfc: tapped bluetooth-1 '[removed]' — bonded, connecting",
        ),
        (
            "nfc: AA-BB-CC-DD-EE-FF is on the link — hanging up",
            "nfc: bluetooth-1 is on the link — hanging up",
        ),
        (
            "ldac: socket name '/data/bt/dev_aa_bb_cc_dd_ee_ff'",
            "ldac: socket name '/data/bt/dev_bluetooth-1'",
        ),
        ("bt: absolute volume for AABBCCDDEE0F", "bt: absolute volume for bluetooth-1"),
        ("AABBCCDDEEF0", "bluetooth-1"),
        (
            "bt-scan: SspRequest 'Sam's Ears' x=1 y=2 z=3",
            "bt-scan: SspRequest '[removed]' x=1 y=2 z=3",
        ),
        (
            "bt-scan: Passkey 'Kit' 000123",
            "bt-scan: Passkey '[removed]' 000123",
        ),
        (
            "bt-scan: NumericComparison 'Kit' a=1 b=2",
            "bt-scan: NumericComparison '[removed]' a=1 b=2",
        ),
        (
            "rx: sink 0 -> 1, play 0 -> 1, peer 'Robin's Phone' — StartSound rc=0 (codec 1)",
            "rx: sink 0 -> 1, play 0 -> 1, peer '[removed]' — StartSound rc=0 (codec 1)",
        ),
        (
            "[cinder-ffi] art: obj=12 folder image \"/contents_ext/MUSIC/D’Angelo - Voodoo/Cover.jpg\" decoded",
            "[cinder-ffi] art: obj=12 folder image \"/contents_ext/[removed].jpg\" decoded",
        ),
        (
            "cinder: playlist song renamed: /contents_ext/MUSIC/A - B/1 - C.flac -> /contents_ext/MUSIC/A - B/01-01 C.flac",
            "cinder: playlist song renamed: /contents_ext/[removed].flac -> /contents_ext/[removed].flac",
        ),
        (
            "cinder-ffi: pick up? PlayIndex(3): playing Some(\"/contents/MUSIC/The \\\"Best\\\" of x/1 a -> b.mp3\"), live false",
            "cinder-ffi: pick up? PlayIndex(3): playing Some(\"/contents/[removed].mp3\"), live false",
        ),
        (
            "cinder-ffi: flac: /contents/MUSIC/Ünï's/夜.flac: bad frame (os error 5)",
            "cinder-ffi: flac: /contents/[removed].flac (os error 5)",
        ),
        (
            "cinder-home]     fd -> /contents/MUSIC/a b/c",
            "cinder-home]     fd -> /contents/[removed]",
        ),
        (
            "cinder-ffi: liked: /contents/cinder_playlists/Gym with Jo.m3u8 read",
            "cinder-ffi: liked: /contents/[removed].m3u8",
        ),
        (
            "cinder-app5: lyrics: Some Band - A Song (201 s) -> saved",
            "cinder-app5: lyrics: [removed] -> saved",
        ),
        (
            "cinder-ffi: art: Some Band - A Song -> none found",
            "cinder-ffi: art: [removed] -> none found",
        ),
        (
            "airplay: the sender is playing \"A Song\" by \"Some Band\"",
            "airplay: the sender is playing \"[removed]",
        ),
        (
            "airplay: item core/minm 9 bytes Jo's Song",
            "airplay: item core/minm 9 bytes [removed]",
        ),
        (
            "cinder-app5: radio: \"jazz fm\" -> 12 stations",
            "cinder-app5: radio: \"[removed]\" -> 12 stations",
        ),
        (
            "cinder-ffi: radio find: \"a \\\"b\\\"\" -> 0 stations",
            "cinder-ffi: radio find: \"[removed]\" -> 0 stations",
        ),
        (
            "state=1 pos=2 uri=/contents/MUSIC/x.flac",
            "state=1 pos=2 uri=[removed]",
        ),
        (
            "cinder-ffi: speakers: 2 found · Kitchen (Sonos) · Jo's TV (cast)",
            "cinder-ffi: speakers: 2 found · [removed]",
        ),
        (
            "cinder-ffi: cast: playing 1 of 9 on Jo's TV (Chromecast)",
            "cinder-ffi: cast: playing 1 of 9 on [removed]",
        ),
        ("cinder-ffi: cast: ended on Kitchen — paused", "cinder-ffi: cast: ended on [removed]"),
        (
            "cinder-app5: cast: could not start on Kitchen: refused",
            "cinder-app5: cast: could not start on [removed]",
        ),
        (
            "cinder-ffi: cast: Kitchen refused /contents/MUSIC/a.flac: 714",
            "cinder-ffi: cast: [removed] refused /contents/[removed].flac",
        ),
        ("cinder-ffi: playlist created: \"Gym\"", "cinder-ffi: playlist created: [removed]"),
        (
            "cinder-ffi: playlist create \"Gym\": no space (os error 28)",
            "cinder-ffi: playlist create [removed] (os error 28)",
        ),
        (
            "cinder-ffi: Up Next saved as \"Friday\": 12 of 12 tracks",
            "cinder-ffi: Up Next saved as \"[removed]\": 12 of 12 tracks",
        ),
        (
            "cinder-ffi: PlayBook(My Novel): chapter 2 of 9 at 100 ms",
            "cinder-ffi: PlayBook([removed]): chapter 2 of 9 at 100 ms",
        ),
        (
            "cinder-ffi: ShuffleArtist(Some Band): nothing to play — ignored",
            "cinder-ffi: ShuffleArtist([removed]): nothing to play — ignored",
        ),
        (
            "cinder-ui: delete: not under a music root, kept: /mnt/my song.flac",
            "cinder-ui: delete: not under a music root, kept: [removed]",
        ),
        (
            "cinder-ffi: drive: shared on port 8081 (SD card at /k3y9-sd)",
            "cinder-ffi: drive: shared on port 8081 (SD card at /[removed]-sd)",
        ),
        (
            "cinder-ffi: drive: Instant { tv_sec: 1 } GET /k3y9/MUSIC/a%20b.flac len=-",
            "cinder-ffi: drive: Instant { tv_sec: 1 } GET /[removed]",
        ),
        (
            "cast: http://192.168.1.2:8000/cast/9f8e7d/1.flac gone",
            "cast: http://192.168.1.2:8000/cast/[removed]/1.flac gone",
        ),
        ("<6>[ 1.0] wlan0: join ssid=The Smiths' House", "<6>[ 1.0] wlan0: join ssid=[removed]"),
        ("<4>[ 2.0] [wlan] SSID: Cafe", "<4>[ 2.0] [wlan] SSID:[removed]"),
        (
            "<6>[ 2.0] wlan0: authenticate with 0a:1b:2c:3d:4e:5f",
            "<6>[ 2.0] wlan0: authenticate with bluetooth-1",
        ),
        (
            "Kernel command line: androidboot.serialno=0123ABC vmalloc=496M",
            "Kernel command line: androidboot.serialno=[removed] vmalloc=496M",
        ),
        ("mmc_core.emmc_boot_serial=0x1a2b x", "mmc_core.emmc_boot_serial=[removed] x"),
        ("x password=hunter2 y", "x password=[removed]"),
        ("Player: C:\\Users\\Jo Bloggs\\E", "Player: C:\\Users\\[user]\\E"),
        ("Player: /media/jo/WALKMAN", "Player: /media/[user]/WALKMAN"),
    ];

    #[test]
    fn every_shape_is_cleaned() {
        for (before, after) in SHAPES {
            assert_eq!(&clean(before), after, "from {before}");
        }
    }

    #[test]
    fn the_same_address_keeps_its_stand_in_across_files() {
        let mut c = Cleaner::new();
        let a = c.clean(b"one 11:22:33:44:55:66\ntwo AA:BB:CC:00:11:22\n");
        let b = c.clean(b"bt again 112233445566 and aa-bb-cc-00-11-22\r\n");
        assert_eq!(a, b"one bluetooth-1\ntwo bluetooth-2\n");
        // All digits with no separators is not taken for an address.
        assert_eq!(b, b"bt again 112233445566 and bluetooth-2\r\n");
    }

    #[test]
    fn a_line_with_nothing_private_is_byte_for_byte_unchanged() {
        let keep: &[u8] = b"[cinder-home]    1.000 volume: AVLS cap = 90/120 (limit available)\r\n\
            cinder-ffi: art: album 5 opened without a cover\n\
            storage: SD card mounted at /contents_ext (fuseblk)\n\
            report: saved /contents/cinder_reports/20260101-000000-report\n\
            cinder-home: cinder_scrobble_open(/contents/.scrobbler.log) /data/cinder/x.conf\n\
            /contents/cinderhome.log /contents/CFW/settings.txt\n\
            [ 12:34:56.789] bt-vol: 15 s after connecting AvSrc=5 Avrcp=1 00 11 22 33\n\
            rx: peer '' \xff\xfe broken \x80 utf-8 bffc3000-bffd0000\n\
            cinder-ffi: PlayBook(3): no such book\n";
        assert_eq!(Cleaner::new().clean(keep), keep);
        assert_eq!(Cleaner::new().clean(b""), b"");
    }

    #[test]
    fn broken_utf8_in_a_path_still_goes() {
        let out = Cleaner::new().clean(b"art: /contents/MUSIC/\xff\xfe.flac\n");
        assert_eq!(out, b"art: /contents/[removed].flac\n");
    }

    /// The player is some twenty times slower than a build machine; 2 MB must take it seconds.
    #[test]
    fn two_megabytes_are_quick() {
        let mut log = String::new();
        while log.len() < 2 << 20 {
            for (line, _) in SHAPES {
                log.push_str(line);
                log.push('\n');
            }
        }
        let started = std::time::Instant::now();
        let out = Cleaner::new().clean(log.as_bytes());
        let took = started.elapsed().as_secs_f32();
        println!("2 MB cleaned in {took:.3} s");
        assert!(
            !out.is_empty() && (took < 0.5 || cfg!(debug_assertions)),
            "{took} s"
        );
    }

    #[test]
    fn a_file_is_cleaned_or_left_out() {
        let dir = std::env::temp_dir().join(format!("cinder-clean-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (src, dst) = (dir.join("in"), dir.join("out"));
        fs::write(&src, "junk header\n\u{0}\u{0}\n[ 5.0] uri=/contents/a\n").unwrap();
        let (src, dst) = (src.to_str().unwrap(), dst.to_str().unwrap());
        assert!(clean_file(src, dst, true));
        assert_eq!(fs::read_to_string(dst).unwrap(), "[ 5.0] uri=[removed]\n");
        assert!(!clean_file("/no/such/file", dst, false));
        assert!(!clean_file(src, "/no/such/dir/out", false));
        fs::remove_dir_all(&dir).unwrap();
    }
}
