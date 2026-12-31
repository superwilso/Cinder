//! "Survey this player": one thing a tester does so a model Cinder does not run on yet can be
//! worked on without the player (discussion #68).
//!
//! TWO RUNS OF `--survey`, because the player has to reboot in between:
//!   1. nothing collected yet: stage the read-only survey package (`cinder-home/deploy/survey.sh`,
//!      sealed with this player's key) as `NW_WM_FW.UPG` and send the upgrade command, exactly as an
//!      install does. The player updates, the script READS `/system` and writes
//!      `cinder-survey.tar` to the drive, and the player starts as it was. Nothing is installed.
//!   2. the archive is on the drive: read it, refuse to hand it over if anything personal got
//!      through, print the fit report and save the archive for an issue.
//!
//! WHAT IT CANNOT SEE. The script runs in Sony's updater, not the running player: `/system` (its
//! firmware, libraries, properties, configs and their hashes) is the player's own, but processes,
//! sockets, ALSA and sysfs are the updater's. Those need `tools/device_map/device_map.py` over adb.
//!
//! The archive is a plain tar because this crate has no dependencies (no gzip reader); the same
//! small reader below feeds the leak check and the fit report.

use crate::{device, stage};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

/// The files the survey script leaves at the top of the drive.
pub const STATUS_NAME: &str = "cinder-survey.txt";
pub const ARCHIVE_NAME: &str = "cinder-survey.tar";
/// Staged by the installer when the person ticked "include Sony's audio libraries": the script
/// copies the named libraries only if this exists.
pub const FULL_NAME: &str = "cinder-survey-full";

/// What saving hands over: one file GitHub accepts on an issue (it refuses `.tar`).
pub const ZIP_NAME: &str = "cinder-survey.zip";
/// The NW-A50's stock key (read off the owner's NW-A55, 12-05).
const A50_KAS: &str = "dd49de9dab2bce5a59090c01049576d537af6a313e5c0a2c24353937a87352d6";

/// The kernel the low-latency USB DAC module (cinder-llusbdac) is built for.
const LLUSBDAC_KERNEL: &str = "3.10.26";
/// What the `kernel` component finds its boot partition by (cinder-kernel.sh).
const BOOT_SECTORS: &str = "32768";

// ── the package ─────────────────────────────────────────────────────────────────────────────

/// The survey package sealed for this player's key.
pub fn package(w1: bool) -> Result<&'static [u8], String> {
    let ch = &crate::payload::CHANNELS[0];
    let (bytes, name) = if w1 {
        (ch.survey_upg_w1, "cinder_survey.nw-wm1a.upg")
    } else {
        (ch.survey_upg, "cinder_survey.upg")
    };
    bytes.ok_or_else(|| {
        format!(
            "this build has no survey package embedded ({name} was missing when it was compiled)"
        )
    })
}

/// Why no embedded package can run on a player with this key, if none can. An unread key ("")
/// is not a refusal: the restart command needs the same rights and says so itself.
pub fn refuse_key(kas: &str) -> Option<String> {
    (!kas.is_empty() && kas != A50_KAS && kas != stage::W1_KAS).then(|| {
        format!(
            "this player's updater uses a key Cinder has no package for yet, so it would ignore \
             the survey. Open an issue with your model name and this key: {kas}"
        )
    })
}

/// Stage the survey: the package as `NW_WM_FW.UPG`, the full marker if asked, and no stale output
/// from an earlier survey. `dry` writes nothing.
pub fn stage_survey(
    target: &Path,
    w1: bool,
    full: bool,
    dry: bool,
    mut progress: impl FnMut(&str, usize),
) -> io::Result<()> {
    let bytes = package(w1).map_err(|e| io::Error::new(io::ErrorKind::NotFound, e))?;
    if !dry {
        if let Some(why) = refuse_key(&stage::read_kas(target).unwrap_or_default()) {
            return Err(io::Error::new(io::ErrorKind::Unsupported, why));
        }
        for stale in [STATUS_NAME, ARCHIVE_NAME, FULL_NAME] {
            let _ = fs::remove_file(target.join(stale));
        }
        stage::write_verified(&target.join(stage::UPG_NAME), bytes)?;
        if full {
            stage::write_verified(&target.join(FULL_NAME), b"1\n")?;
        }
    }
    progress(stage::UPG_NAME, bytes.len());
    if full {
        progress(FULL_NAME, 2);
    }
    Ok(())
}

/// What the script left on the drive.
#[derive(Debug, PartialEq, Eq)]
pub enum State {
    /// No status file: the survey has not run on this drive.
    NotRun,
    /// The script started but did not finish, or said it failed.
    Failed(String),
    /// Finished, with the archive.
    Done(Vec<u8>),
}

pub fn state(root: &Path) -> State {
    let Ok(status) = fs::read_to_string(root.join(STATUS_NAME)) else {
        return State::NotRun;
    };
    let status = status.trim().to_string();
    if status.contains(": done") {
        match fs::read(root.join(ARCHIVE_NAME)) {
            Ok(b) if !b.is_empty() => State::Done(b),
            _ => State::Failed(format!("{status}, but the archive is missing")),
        }
    } else {
        State::Failed(status)
    }
}

// ── reading the archive ─────────────────────────────────────────────────────────────────────

/// The regular files of a plain (ustar) tar: `(path, bytes)`. Stops at the end marker or at the
/// first header it cannot make sense of, which a leak check must treat as "not safe".
pub fn tar_files(data: &[u8]) -> Result<Vec<(String, &[u8])>, String> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + 512 <= data.len() {
        let h = &data[at..at + 512];
        if h.iter().all(|&b| b == 0) {
            return Ok(out);
        }
        let field = |a: usize, b: usize| {
            let f = &h[a..b];
            let end = f.iter().position(|&c| c == 0).unwrap_or(f.len());
            String::from_utf8_lossy(&f[..end]).to_string()
        };
        let size = usize::from_str_radix(field(124, 136).trim(), 8)
            .map_err(|_| format!("unreadable size in a tar header at byte {at}"))?;
        let name = field(0, 100);
        let prefix = field(345, 500);
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let kind = h[156];
        let start = at + 512;
        let end = start + size;
        if end > data.len() {
            return Err(format!("{path} runs past the end of the archive"));
        }
        if kind == b'0' || kind == 0 {
            out.push((path, &data[start..end]));
        }
        at = start + size.div_ceil(512) * 512;
    }
    Err("the archive ends without a tar end marker (cut short?)".into())
}

/// `KEY=VALUE` lines of `facts.txt`.
pub fn parse_facts(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

// ── the leak check ──────────────────────────────────────────────────────────────────────────

/// Are these 17 bytes a MAC address?
pub fn is_mac(w: &[u8]) -> bool {
    let sep = w[2];
    (sep == b':' || sep == b'-')
        && (0..6).all(|k| w[k * 3].is_ascii_hexdigit() && w[k * 3 + 1].is_ascii_hexdigit())
        && (0..5).all(|k| w[k * 3 + 2] == sep)
}

/// A MAC address in any spelling that is not the script's own placeholder.
fn has_mac(line: &str) -> bool {
    line.as_bytes().windows(17).any(is_mac)
}

/// A property or setting that names the owner's device, with a value that was not scrubbed.
fn has_identifier(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    // /proc/cpuinfo's `Serial : …`; all zeros is the kernel saying there is none.
    if let Some((k, v)) = l.split_once(':') {
        let v = v.trim();
        if k.trim() == "serial" && v != "[scrubbed]" && v.chars().any(|c| c != '0') {
            return true;
        }
    }
    [
        "serialno",
        "serial_number",
        "imei",
        "bdaddr",
        "btaddr",
        "bt.addr",
        "ssid",
    ]
    .iter()
    .any(|k| {
        // A whole word only: Sony's ihagomon.sh says `processIds=`, which is not an SSID.
        let word = |i: &usize| !l[..*i].ends_with(|c: char| c.is_ascii_alphabetic());
        l.match_indices(k)
            .map(|(i, _)| i)
            .find(word)
            .is_some_and(|i| {
                let rest = &l[i + k.len()..];
                match rest.find(['=', ':']) {
                    Some(j) => {
                        let v = rest[j + 1..].trim().trim_matches(['[', ']', '"', ' ']);
                        !(v.is_empty() || v.starts_with("scrubbed") || v == "0")
                    }
                    None => false,
                }
            })
    })
}

/// What in the archive looks personal: `(file, why)`. Empty means nothing was found; it does not
/// mean nothing is there (a scrubber only knows what it was told), so the text still says to look.
pub fn leaks(files: &[(String, &[u8])]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (path, bytes) in files {
        if path.contains("/libs/") || bytes.iter().take(512).any(|&b| b == 0) {
            continue; // a binary: libraries are copied on purpose and carry no owner data
        }
        let text = String::from_utf8_lossy(bytes);
        for line in text.lines() {
            if has_mac(line) {
                found.push((path.clone(), "a MAC address".to_string()));
                break;
            }
            if has_identifier(line) {
                found.push((path.clone(), "an unscrubbed identifier".to_string()));
                break;
            }
        }
    }
    found
}

// ── the fit report ──────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Differs,
    Unknown,
}

impl Verdict {
    fn label(self) -> &'static str {
        match self {
            Verdict::Pass => "PASS   ",
            Verdict::Differs => "DIFFERS",
            Verdict::Unknown => "UNKNOWN",
        }
    }
}

pub struct Row {
    pub what: &'static str,
    pub verdict: Verdict,
    pub why: String,
}

fn row(what: &'static str, verdict: Verdict, why: impl Into<String>) -> Row {
    Row {
        what,
        verdict,
        why: why.into(),
    }
}

/// Does Cinder's part fit this player? Each row names a component of `components.conf` or a thing
/// the install depends on. PASS means the survey saw what the part needs; it does not mean the
/// part was run there. DIFFERS is a measured mismatch; UNKNOWN is something an updater-side survey
/// cannot see (it says what would).
pub fn fit(f: &BTreeMap<String, String>) -> Vec<Row> {
    let get = |k: &str| f.get(k).map(String::as_str).unwrap_or("");
    let present = |k: &str| get(k) == "present";
    let mut rows = Vec::new();

    // `ro.model.number`, which Walkman One leaves as the player's own (an A36 reads NW-A30Series).
    // install_cinderhome.sh reads the same property through cinder-model.sh.
    let model = get("model_number");
    let a30 = model == "NW-A30Series";
    // The kernel and the USB DAC module are built for the A50 family only. As in
    // install_cinderhome.sh, that takes the model number and the board (BBDMP2 is Walkman One's).
    let board = get("product_board");
    // The board's own number (0 on an A50), which firmware cannot change; not read = the names decide.
    let id = get("board_id");
    let not_a50 = !(model == "NW-A50Series"
        && matches!(board, "BBDMP5_linux" | "BBDMP2_linux")
        && matches!(id, "" | "0" | "-1"));
    let who = format!(
        "a player read as model {}, board {}, number {}",
        if model.is_empty() { "not read" } else { model },
        if board.is_empty() { "not read" } else { board },
        if id.is_empty() { "not read" } else { id },
    );
    rows.push(match model {
        "NW-A50Series" if !not_a50 => row("Model", Verdict::Pass, "an NW-A50 series player, what Cinder is built for"),
        "NW-A50Series" => row("Model", Verdict::Differs, format!("{who}: not an A50's board, the installer refuses it")),
        "NW-A30Series" => row(
            "Model",
            Verdict::Differs,
            "NW-A30 series: installs for testing; the kernel and low-latency USB DAC options are skipped",
        ),
        // Read off a 64 GB ZX300 on Walkman One, 2026-12-28. The installer also wants its board.
        "NW-ZX300Series" => row(
            "Model",
            Verdict::Differs,
            "NW-ZX300: installs for testing; what is made for the A50's board or goes into Sony's services is skipped",
        ),
        "" => row("Model", Verdict::Unknown, "the survey did not read one, and the installer refuses an unread model"),
        other => row("Model", Verdict::Differs, format!("{other}: the installer refuses this model for now")),
    });

    let soc = format!("{} {}", get("cpu_hardware"), get("board_platform")).to_lowercase();
    rows.push(if soc.contains("8590") {
        row("SoC", Verdict::Pass, "MT8590, the A50/A55 chip")
    } else if soc.trim().is_empty() {
        row("SoC", Verdict::Unknown, "the survey did not read one")
    } else {
        row(
            "SoC",
            Verdict::Differs,
            format!(
                "{}: Cinder's kernel modules and audio paths are built for MT8590",
                soc.trim()
            ),
        )
    });

    let kas = get("kas");
    rows.push(match (get("firmware"), kas) {
        ("walkmanone", k) if k == stage::W1_KAS => row(
            "Package key",
            Verdict::Pass,
            "Walkman One, answering with the nw-wm1a key Cinder already packages",
        ),
        ("walkmanone", "") => row(
            "Package key",
            Verdict::Unknown,
            "Walkman One, but the key was not read; Cinder packages nw-wm1a",
        ),
        ("walkmanone", _) => row(
            "Package key",
            Verdict::Differs,
            "Walkman One with a key Cinder has no package for",
        ),
        ("stock", "") => row(
            "Package key",
            Verdict::Unknown,
            "stock firmware, key not read",
        ),
        ("stock", _) => row(
            "Package key",
            Verdict::Unknown,
            "stock firmware: only the NW-A50's stock key is packaged, compare this one with it",
        ),
        _ => row("Package key", Verdict::Unknown, "firmware not recognised"),
    });

    let icu = get("libicudata");
    rows.push(if icu.is_empty() {
        row(
            "Firmware is new enough",
            Verdict::Differs,
            "no libicudata found (Wampy's check wants .61)",
        )
    } else {
        row("Firmware is new enough", Verdict::Pass, icu.to_string())
    });

    let core = ["libSoundServiceFw", "libAudioAnalyzerService"];
    let missing: Vec<&str> = core
        .iter()
        .copied()
        .filter(|l| !present(&format!("lib_{l}")))
        .collect();
    rows.push(if missing.is_empty() {
        row(
            "Sound service (every audio option)",
            Verdict::Pass,
            "libSoundServiceFw and the analyser are there",
        )
    } else {
        row(
            "Sound service (every audio option)",
            Verdict::Differs,
            format!("missing: {}", missing.join(", ")),
        )
    });

    rows.push(if present("lib_libBtTransmitterService") {
        row(
            "Bluetooth AAC, SBC XQ, LDAC",
            Verdict::Pass,
            "libBtTransmitterService is there; behaviour is not tested by a survey",
        )
    } else {
        row(
            "Bluetooth AAC, SBC XQ, LDAC",
            Verdict::Differs,
            "no libBtTransmitterService",
        )
    });

    let dac = [
        "libUsbDeviceAudioPlayerService",
        "libaudiohal-uacalsasingletrack",
    ];
    let dac_missing: Vec<&str> = dac
        .iter()
        .copied()
        .filter(|l| !present(&format!("lib_{l}")))
        .collect();
    rows.push(if !dac_missing.is_empty() {
        row(
            "USB DAC",
            Verdict::Differs,
            format!("missing: {}", dac_missing.join(", ")),
        )
    } else if not_a50 {
        row(
            "USB DAC, low latency",
            Verdict::Differs,
            format!("cinder-llusbdac is built for the NW-A50's USB setup, not {who}: not installed here"),
        )
    } else if get("kernel").contains(LLUSBDAC_KERNEL) {
        row(
            "USB DAC, low latency",
            Verdict::Pass,
            format!("kernel {LLUSBDAC_KERNEL} matches cinder-llusbdac"),
        )
    } else {
        row(
            "USB DAC, low latency",
            Verdict::Differs,
            "the kernel is not the one cinder-llusbdac is built for",
        )
    });

    rows.push(match get("boot_p8_sectors") {
        _ if not_a50 => row(
            "Kernel (boot partition)",
            Verdict::Differs,
            format!("the kernel option is built for the NW-A50's board, not {who}: not installed here"),
        ),
        "" => row("Kernel (boot partition)", Verdict::Unknown, "partition 8 was not read"),
        BOOT_SECTORS => row("Kernel (boot partition)", Verdict::Pass, "mmcblk0p8 is 32768 sectors, how Cinder finds it"),
        other => row(
            "Kernel (boot partition)",
            Verdict::Differs,
            format!("mmcblk0p8 is {other} sectors, not 32768: the kernel option would not find the boot partition"),
        ),
    });

    let free: u64 = get("contents_free_kb").parse().unwrap_or(0);
    rows.push(if free == 0 {
        row("Room on the drive", Verdict::Unknown, "not read")
    } else if free >= 30_000 {
        row(
            "Room on the drive",
            Verdict::Pass,
            format!("{} MB free", free / 1024),
        )
    } else {
        row(
            "Room on the drive",
            Verdict::Differs,
            format!("{} MB free; an install needs about 30", free / 1024),
        )
    });

    rows.push(row(
        "FM radio, Wi-Fi, charger details, sound output",
        Verdict::Unknown,
        if a30 {
            "need the running player. FM: the A30 kernel gives the tuner's address to another part; \
             Cinder's FM option moves it back (not yet proven on an A30)"
        } else if model == "NW-ZX300Series" {
            "need the running player: the live map over adb (not part of this report). \
             The ZX300 has no FM tuner, and the installer skips Wi-Fi here"
        } else {
            "need the running player: the live map over adb (not part of this report)"
        },
    ));
    rows
}

/// The report the person reads and attaches: facts first, then the rows.
pub fn report_text(facts: &BTreeMap<String, String>, found: &[(String, String)]) -> String {
    let get = |k: &str| facts.get(k).map(String::as_str).unwrap_or("?");
    let mut r = format!(
        "Cinder survey (installer {})\n\n  model: {} ({})\n  firmware: {}   Wampy: {}   Cinder: {}\n  SoC: {}   kernel (updater mode): {}\n  key: {}\n\n",
        crate::VERSION,
        get("product_model"),
        get("model_number"),
        get("firmware"),
        get("wampy"),
        get("cinder"),
        get("cpu_hardware"),
        get("kernel"),
        get("kas"),
    );
    r.push_str("Does Cinder fit this player?\n");
    for x in fit(facts) {
        r.push_str(&format!("  {}  {}: {}\n", x.verdict.label(), x.what, x.why));
    }
    if !found.is_empty() {
        r.push_str("\nNOT SAFE TO ATTACH: something personal got through.\n");
        for (f, why) in found {
            r.push_str(&format!("  {f}: {why}\n"));
        }
    }
    r
}

// ── the two runs ────────────────────────────────────────────────────────────────────────────

pub type Files = Vec<(String, Vec<u8>)>;

/// A zip with every file stored as it is (no dependencies, so no compression).
pub fn zip(files: &Files) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        !data.iter().fold(!0u32, |mut c, &b| {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
            }
            c
        })
    }
    let (mut out, mut dir) = (Vec::new(), Vec::new());
    let le16 = |v: &mut Vec<u8>, n: u16| v.extend_from_slice(&n.to_le_bytes());
    let le32 = |v: &mut Vec<u8>, n: u32| v.extend_from_slice(&n.to_le_bytes());
    for (name, data) in files {
        let offset = out.len() as u32;
        // version, flags (UTF-8 names), method, time, date (1980-01-01), crc, sizes, name length
        let mut common = Vec::new();
        for v in [20, 0x800, 0, 0, 0x21] {
            le16(&mut common, v);
        }
        le32(&mut common, crc32(data));
        le32(&mut common, data.len() as u32);
        le32(&mut common, data.len() as u32);
        le16(&mut common, name.len() as u16);
        le16(&mut common, 0);
        le32(&mut out, 0x0403_4b50);
        out.extend_from_slice(&common);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        le32(&mut dir, 0x0201_4b50);
        le16(&mut dir, 20);
        dir.extend_from_slice(&common);
        dir.extend_from_slice(&[0; 10]); // comment, disk, attributes
        le32(&mut dir, offset);
        dir.extend_from_slice(name.as_bytes());
    }
    let (at, len) = (out.len() as u32, dir.len() as u32);
    out.extend_from_slice(&dir);
    le32(&mut out, 0x0605_4b50);
    for v in [0, 0, files.len() as u16, files.len() as u16] {
        le16(&mut out, v);
    }
    le32(&mut out, len);
    le32(&mut out, at);
    le16(&mut out, 0);
    out
}

/// Save everything gathered so far as one zip.
pub fn save(files: &Files) -> Result<std::path::PathBuf, String> {
    crate::report::save_file(ZIP_NAME, &zip(files))
        .map_err(|e| format!("could not save the survey: {e}"))
}

/// Read what the script left, check it, and save it. Returns the report and what went in the zip.
/// The drive's survey files are cleared once the zip is saved, so the survey can be run again.
pub fn collect(root: &Path, archive: &[u8]) -> Result<(String, Files, std::path::PathBuf), String> {
    let files = tar_files(archive).map_err(|e| {
        let _ = fs::remove_file(root.join(STATUS_NAME));
        format!("the survey archive is damaged ({e}). Run the survey again; nothing on the player was changed.")
    })?;
    let facts_text = files
        .iter()
        .find(|(p, _)| p.ends_with("/facts.txt") || p == "facts.txt")
        .map(|(_, b)| String::from_utf8_lossy(b).to_string())
        .unwrap_or_default();
    let mut facts = parse_facts(&facts_text);
    // The updater may not have `nvpstr`; the host can ask the player the same thing over SCSI.
    if !facts.get("kas").is_some_and(|k| !k.is_empty()) {
        if let Ok(k) = stage::read_kas(root) {
            facts.insert("kas".into(), k);
        }
    }
    let found = leaks(&files);
    let text = report_text(&facts, &found);
    if !found.is_empty() {
        return Err(format!(
            "{text}\nNothing was saved. Tell the maintainer what the lines above say."
        ));
    }
    let mut all: Files = vec![(
        "cinder-survey-summary.txt".into(),
        text.clone().into_bytes(),
    )];
    all.extend(files.into_iter().map(|(p, b)| (p, b.to_vec())));
    let path = save(&all)?;
    for name in [STATUS_NAME, ARCHIVE_NAME, FULL_NAME] {
        let _ = fs::remove_file(root.join(name));
    }
    Ok((text, all, path))
}

/// The CLI's second run: collect, then add the live map if adb can see the player.
fn finish_cli(root: &Path, archive: &[u8]) -> i32 {
    let (text, mut files, mut path) = match collect(root, archive) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("\nERROR: {e}");
            return 1;
        }
    };
    println!("\n{text}");
    match crate::livemap::find_adb() {
        Some(adb) if crate::livemap::connected(&adb) => {
            match crate::livemap::run(&adb, |m| println!("  {m}")) {
                Ok(map) => {
                    files.extend(map);
                    match save(&files) {
                        Ok(p) => path = p,
                        Err(e) => eprintln!("  {e}"),
                    }
                }
                Err(e) => eprintln!("  The live map was not added: {e}"),
            }
        }
        _ => println!("  No player on adb, so no live map (docs/MAP_YOUR_PLAYER.md)."),
    }
    println!("\n  Saved: {}", path.display());
    println!(
        "  Look at cinder-survey-summary.txt inside it, then attach the zip to a GitHub issue."
    );
    0
}

/// `--survey`: collect when the player has already run it, otherwise stage and trigger it.
pub fn cli(root: &Path, full: bool, dry: bool) -> i32 {
    match state(root) {
        State::Done(archive) if !dry => return finish_cli(root, &archive),
        State::Failed(s) if !dry => {
            eprintln!("\n  The survey ran but did not finish: {s}");
            eprintln!("  Staging it again.");
        }
        _ => {}
    }
    let (w1, why) = device::walkman_one_why(root);
    println!("\n  Survey: a read-only package, sealed for this player's key ({why}).");
    println!("  It changes nothing on the player: it reads its firmware files and writes one");
    println!("  file, {ARCHIVE_NAME}, to the drive.");
    if full {
        println!(
            "  FULL: it also copies Sony's audio, Bluetooth and USB libraries. Those are Sony's"
        );
        println!("  files and would go into a public issue: only do this if the maintainer asked.");
    }
    if dry {
        println!("\n  DRY RUN — nothing will be written and the player will not be told to flash.");
    }
    if let Err(e) = stage_survey(root, w1, full, dry, |n, b| {
        println!("    {n:<22} {b:>9} bytes")
    }) {
        eprintln!("\nERROR: {e}");
        return 1;
    }
    if dry {
        println!("\n  DRY RUN complete.");
        return 0;
    }
    println!("\n  Files staged.");
    match stage::trigger_fw_upgrade(root, |m| println!("  {m}")) {
        Ok(()) => {
            println!(
                "\n  The player is rebooting into its updater and back. It drops off USB while it"
            );
            println!("  works: leave the cable in. When it is back, plug it in as a drive and run");
            println!("  `cinder-installer --survey` again to collect the result.");
            0
        }
        Err(e) => {
            eprintln!("\n  The package is staged, but the player was not told to run it: {e}");
            eprintln!("  Fix that (see the install notes) and run --survey again.");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal ustar archive.
    fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, data) in files {
            let mut h = [0u8; 512];
            h[..name.len()].copy_from_slice(name.as_bytes());
            h[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
            h[156] = b'0';
            out.extend_from_slice(&h);
            out.extend_from_slice(data);
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
        out.extend_from_slice(&[0u8; 1024]);
        out
    }

    #[test]
    fn the_tar_reader_returns_the_files_and_rejects_a_cut_archive() {
        let t = tar(&[("survey/facts.txt", b"a=1\n"), ("survey/x.txt", b"hello")]);
        let f = tar_files(&t).unwrap();
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].0, "survey/facts.txt");
        assert_eq!(f[1].1, b"hello");
        assert!(
            tar_files(&t[..700]).is_err(),
            "cut short is an error, not an empty list"
        );
    }

    #[test]
    fn leaks_are_found_and_placeholders_are_not() {
        let clean = tar(&[
            (
                "survey/a.txt",
                b"mac xx:xx:xx:xx:xx:xx\nro.serialno= [scrubbed]\nbt.addr: [scrubbed]\n",
            ),
            ("survey/libs/libX.so", b"\0\x7fELF aa:bb:cc:dd:ee:ff"),
        ]);
        assert!(leaks(&tar_files(&clean).unwrap()).is_empty());
        let dirty = tar(&[
            ("survey/a.txt", b"nothing\nwifi=AA:BB:CC:DD:EE:FF\n"),
            ("survey/b.txt", b"ro.serialno=0123456789\n"),
        ]);
        let found = leaks(&tar_files(&dirty).unwrap());
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(!has_identifier(
            "    echo $processIds > /$PROCESSIDS_FILE processids=1"
        ));
        assert!(has_identifier("WIFI_SSID=home"));
        assert!(has_identifier("Serial\t\t: 0123abcd"));
        assert!(!has_identifier("Serial\t\t: 0000000000000000"));
    }

    #[test]
    fn a_walkman_one_a36_fits_on_the_key_and_differs_on_the_chip_if_it_is_not_mt8590() {
        let mut f = parse_facts(&format!(
            "firmware=walkmanone\nkas={}\ncpu_hardware=MT8590\nlibicudata=libicudata.so.61\n\
             lib_libSoundServiceFw=present\nlib_libAudioAnalyzerService=present\n\
             lib_libBtTransmitterService=present\nlib_libUsbDeviceAudioPlayerService=present\n\
             lib_libaudiohal-uacalsasingletrack=present\nkernel=Linux version 3.10.26\n\
             boot_p8_sectors=32768\ncontents_free_kb=900000\nmodel_number=NW-A50Series\n\
             product_board=BBDMP2_linux\n",
            stage::W1_KAS
        ));
        let rows = fit(&f);
        assert!(
            rows.iter()
                .filter(|r| r.what != "FM radio, Wi-Fi, charger details, sound output")
                .all(|r| r.verdict == Verdict::Pass),
            "{:?}",
            rows.iter().map(|r| (r.what, r.verdict)).collect::<Vec<_>>()
        );
        // The A36's own line (#68): it installs for testing, without the two A50-only parts.
        f.insert("model_number".into(), "NW-A30Series".into());
        let differs: Vec<&str> = fit(&f)
            .into_iter()
            .filter(|r| r.verdict == Verdict::Differs)
            .map(|r| r.what)
            .collect();
        assert_eq!(
            differs,
            ["Model", "USB DAC, low latency", "Kernel (boot partition)"]
        );
        f.insert("model_number".into(), "NW-ZX300Series".into());
        assert!(fit(&f)[0].why.contains("installs for testing"));
        f.insert("model_number".into(), "NW-A40Series".into());
        assert!(fit(&f)[0].why.contains("refuses"));
        f.insert("cpu_hardware".into(), "MT8127".into());
        assert_eq!(fit(&f)[1].verdict, Verdict::Differs);
    }

    #[test]
    fn the_a50_only_options_differ_on_every_other_model() {
        let mut f = parse_facts(
            "model_number=NW-A40Series\nkernel=Linux version 3.10.26\nboot_p8_sectors=32768\n\
             lib_libUsbDeviceAudioPlayerService=present\n\
             lib_libaudiohal-uacalsasingletrack=present\n",
        );
        let of = |f: &BTreeMap<String, String>, what: &str| {
            fit(f)
                .into_iter()
                .find(|r| r.what == what)
                .map(|r| (r.verdict, r.why))
                .unwrap()
        };
        for what in ["USB DAC, low latency", "Kernel (boot partition)"] {
            let (verdict, why) = of(&f, what);
            assert_eq!(verdict, Verdict::Differs, "{what}: {why}");
            assert!(why.contains("NW-A40Series"), "{what}: {why}");
        }
        // As install_cinderhome.sh reads them: the model number and the board have to agree.
        let both = ["USB DAC, low latency", "Kernel (boot partition)"];
        for (model, board, id, fits) in [
            ("NW-A50Series", "BBDMP5_linux", "", true),
            ("NW-A50Series", "BBDMP2_linux", "0", true),
            ("NW-A50Series", "BBDMP5_linux", "2", false), // A50 firmware on an A40
            ("NW-A50Series", "", "0", false),
            ("NW-A50Series", "BBDMP3_linux", "", false),
            ("", "BBDMP5_linux", "0", false),
            ("", "", "", false),
        ] {
            f.insert("model_number".into(), model.into());
            f.insert("product_board".into(), board.into());
            f.insert("board_id".into(), id.into());
            let want = if fits {
                Verdict::Pass
            } else {
                Verdict::Differs
            };
            for what in both {
                assert_eq!(of(&f, what).0, want, "{what}: {model:?} {board:?} {id:?}");
            }
            assert_eq!(
                of(&f, "Model").0 == Verdict::Pass,
                fits,
                "{model:?} {board:?}"
            );
        }
    }

    #[test]
    fn the_zip_opens_and_only_known_keys_are_accepted() {
        assert!(refuse_key(A50_KAS).is_none());
        assert!(refuse_key(stage::W1_KAS).is_none());
        assert!(refuse_key("").is_none());
        assert!(refuse_key("abc123").unwrap().contains("abc123"));
        let z = zip(&vec![("a/b.txt".into(), b"123456789".to_vec())]);
        // The CRC-32 check value for "123456789".
        assert_eq!(&z[14..18], &0xCBF4_3926u32.to_le_bytes());
        let path = std::env::temp_dir().join(format!("cinder-zip-{}.zip", std::process::id()));
        fs::write(&path, &z).unwrap();
        if let Ok(o) = std::process::Command::new("unzip")
            .arg("-t")
            .arg(&path)
            .output()
        {
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn state_follows_what_the_script_left() {
        let dir = std::env::temp_dir().join(format!("cinder-survey-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(state(&dir), State::NotRun);
        fs::write(dir.join(STATUS_NAME), "survey 1: started\n").unwrap();
        assert!(matches!(state(&dir), State::Failed(_)));
        fs::write(dir.join(STATUS_NAME), "survey 1: done 12 bytes\n").unwrap();
        assert!(matches!(state(&dir), State::Failed(s) if s.contains("missing")));
        fs::write(dir.join(ARCHIVE_NAME), b"xx").unwrap();
        assert_eq!(state(&dir), State::Done(b"xx".to_vec()));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Feeds a real survey.sh output through the reader, leak check and fit report:
    /// `CINDER_SURVEY_TAR=<file> cargo test real_script -- --ignored` (cinder-home/tools/test_survey.sh
    /// builds one in a sandbox; a tester's archive works too).
    #[test]
    #[ignore]
    fn real_script_output_parses() {
        let path = std::env::var("CINDER_SURVEY_TAR").expect("set CINDER_SURVEY_TAR");
        let data = fs::read(path).unwrap();
        let files = tar_files(&data).unwrap();
        let facts = files
            .iter()
            .find(|(p, _)| p.ends_with("/facts.txt"))
            .expect("facts.txt");
        let f = parse_facts(&String::from_utf8_lossy(facts.1));
        assert_eq!(f.get("done").map(String::as_str), Some("yes"));
        assert!(leaks(&files).is_empty(), "{:?}", leaks(&files));
        println!("{}", report_text(&f, &[]));
    }
}
