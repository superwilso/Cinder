//! The survey's second half: a read-only map of the RUNNING player over adb (processes, sockets,
//! ALSA, sysfs), which the updater-side survey cannot see. The installer's own copy of
//! `tools/device_map/device_map.py`: the same collector scripts, scrubbing and leak check, and the
//! same rule: if an identifier survives, nothing is handed over. adb is the person's own.

use crate::survey::{self, Files};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const COLLECT: &str = include_str!("../../tools/device_map/collect.sh");
const READ_VALUES: &str = include_str!("../../tools/device_map/read_values.sh");
const PATHS: &str = include_str!(concat!(env!("OUT_DIR"), "/map_paths.txt"));

/// adb beside the installer, else on PATH.
pub fn find_adb() -> Option<PathBuf> {
    let name = if cfg!(windows) { "adb.exe" } else { "adb" };
    let beside = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.to_path_buf()));
    let path = std::env::var_os("PATH").unwrap_or_default();
    beside
        .into_iter()
        .flat_map(|d| [d.join("platform-tools"), d])
        .chain(std::env::split_paths(&path))
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

fn adb(exe: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let o = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("adb did not start: {e}"))?;
    if !o.status.success() {
        return Err(format!(
            "adb {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&o.stderr).trim()
        ));
    }
    Ok(o.stdout)
}

fn shell(exe: &Path, cmd: &str) -> Result<String, String> {
    // This player's adbd gives a pty: lines end in \r\n.
    Ok(String::from_utf8_lossy(&adb(exe, &["shell", cmd])?).replace('\r', ""))
}

pub fn connected(exe: &Path) -> bool {
    adb(exe, &["get-state"]).is_ok_and(|o| o.starts_with(b"device"))
}

// ── identifiers ─────────────────────────────────────────────────────────────────────────────

/// What must not leave this computer, read into memory only.
#[derive(Default)]
struct Secrets {
    serial: String,
    /// `mmc_core.emmc_boot_serial` from the kernel command line: the eMMC's own serial, which is
    /// not `ro.serialno` and turns up in dmesg and /proc/cmdline (an NW-A36 map, #68).
    emmc: String,
    bt_hex: Vec<String>,
    bt_names: Vec<String>,
}

/// Runs of printable ASCII of at least `min` bytes.
fn printable(data: &[u8], min: usize) -> impl Iterator<Item = &str> {
    data.split(|&b| !(0x20..0x7f).contains(&b))
        .filter(move |w| w.len() >= min)
        .filter_map(|w| std::str::from_utf8(w).ok())
}

fn bt_addresses(data: &[u8]) -> Vec<String> {
    let mut found: Vec<String> = printable(data, 12)
        .flat_map(|w| w.split(|c: char| !c.is_ascii_hexdigit()))
        .filter(|w| w.len() == 12)
        .map(str::to_ascii_lowercase)
        .collect();
    if found.is_empty() && data.len() >= 6 {
        found.push(data[..6].iter().map(|b| format!("{b:02x}")).collect());
    }
    found.retain(|h| h.bytes().any(|c| c != b'0'));
    found
}

fn secrets(exe: &Path, scratch: &Path) -> Result<Secrets, String> {
    let pull = |remote: &str| {
        let local = scratch.join("secret");
        let got = adb(exe, &["pull", remote, &local.to_string_lossy()])
            .ok()
            .and_then(|_| std::fs::read(&local).ok());
        let _ = std::fs::remove_file(&local);
        got.unwrap_or_default()
    };
    let serial = shell(exe, "getprop ro.serialno")?.trim().to_string();
    let emmc = shell(exe, "cat /proc/cmdline")?
        .split_whitespace()
        .find_map(|w| w.strip_prefix("mmc_core.emmc_boot_serial="))
        .unwrap_or_default()
        .to_string();
    let bt_hex = bt_addresses(&pull("/data/BT_Addr"));
    let devdb = shell(exe, "ls /data/Bluetooth/devdb 2>/dev/null")?;
    let own: Vec<String> = shell(exe, "getprop")?
        .lines()
        .filter_map(|l| l.split_once("]: [")?.1.strip_suffix(']'))
        .map(str::to_ascii_lowercase)
        .collect();
    let mut bt_names = Vec::new();
    for f in devdb.split_whitespace() {
        let data = pull(&format!("/data/Bluetooth/devdb/{f}"));
        bt_names.extend(
            printable(&data, 5)
                .map(str::trim)
                .filter(|w| w.len() >= 6 && w.chars().any(|c| c.is_ascii_alphabetic()))
                .filter(|w| !own.contains(&w.to_ascii_lowercase()))
                .map(str::to_string),
        );
    }
    Ok(Secrets {
        serial,
        emmc,
        bt_hex,
        bt_names,
    })
}

/// Replace every spelling of `find`, ignoring ASCII case.
fn replace_ci(text: &str, find: &str, with: &str) -> String {
    if find.is_empty() {
        return text.to_string();
    }
    // ASCII lowering keeps every byte offset.
    let (low, find) = (text.to_ascii_lowercase(), find.to_ascii_lowercase());
    let (mut out, mut at) = (String::with_capacity(text.len()), 0);
    for (i, m) in low.match_indices(&find) {
        out.push_str(&text[at..i]);
        out.push_str(with);
        at = i + m.len();
    }
    out.push_str(&text[at..]);
    out
}

fn mask_macs(line: &str) -> String {
    let mut b = line.as_bytes().to_vec();
    let mut i = 0;
    while i + 17 <= b.len() {
        if survey::is_mac(&b[i..i + 17]) {
            b[i..i + 17].copy_from_slice(b"xx:xx:xx:xx:xx:xx");
            i += 17;
        } else {
            i += 1;
        }
    }
    String::from_utf8_lossy(&b).into_owned()
}

/// Paths of the owner's own files (open descriptors point at their music).
fn mask_user_paths(line: &str) -> String {
    let mut out = line.to_string();
    for root in ["/contents/", "/contents_ext/", "/data/mnt/"] {
        let mut from = 0;
        while let Some(i) = out[from..].find(root) {
            let mut start = from + i + root.len();
            if root == "/data/mnt/" {
                start += out[start..].find('/').map_or(0, |j| j + 1);
            }
            let end = out[start..]
                .find(|c: char| c.is_whitespace() || "'\"<>".contains(c))
                .map_or(out.len(), |j| start + j);
            if end > start && !out[start..].starts_with("cinder") {
                out.replace_range(start..end, "<user file>");
            }
            from = start;
        }
    }
    out
}

const SENSITIVE_PROP: [&str; 22] = [
    "serial",
    "imei",
    "meid",
    "mac",
    "bdaddr",
    "btaddr",
    "bt.addr",
    "address",
    "uuid",
    "cid",
    "nvp",
    "ssid",
    "deviceid",
    "device_id",
    "hwid",
    "cpuid",
    "token",
    "account",
    "password",
    "secret",
    "key",
    "serialno",
];

fn scrub(text: &str, sec: &Secrets) -> String {
    let mut text = replace_ci(text, &sec.serial, "<serial>");
    text = replace_ci(&text, &sec.emmc, "<serial>");
    for h in sec.bt_hex.iter().filter(|h| h.len() == 12) {
        let pairs: Vec<&str> = (0..6).map(|i| &h[i * 2..i * 2 + 2]).collect();
        let back: Vec<&str> = pairs.iter().rev().copied().collect();
        for spelling in [h.clone(), pairs.join(":"), back.concat(), back.join(":")] {
            text = replace_ci(&text, &spelling, "<bt-address>");
        }
    }
    let lines: Vec<String> = text
        .split('\n')
        .map(|l| {
            let l = mask_user_paths(&mask_macs(l));
            // getprop: `[name]: [value]`
            if let Some((k, _)) = l.split_once("]: [") {
                let low = k.to_ascii_lowercase();
                if k.starts_with('[') && SENSITIVE_PROP.iter().any(|s| low.contains(s)) {
                    return format!("{k}]: [<redacted>]");
                }
            }
            // sysctl: `kernel.random.boot_id = <id>`. Per boot, but still nothing to send.
            if let Some((k, _)) = l.split_once(" = ") {
                if k.ends_with(".boot_id") || k.ends_with(".uuid") {
                    return format!("{k} = <redacted>");
                }
            }
            let l = match l.split_once(':') {
                Some((k, _)) if k.trim() == "Serial" => return format!("{k}: <redacted>"),
                _ => l,
            };
            // Kernel command line, in /proc/cmdline and dmesg: `mmc_core.emmc_boot_serial=<id>`.
            l.split(' ')
                .map(|w| match w.split_once('=') {
                    Some((k, _)) if k.to_ascii_lowercase().contains("serial") => {
                        format!("{k}=<redacted>")
                    }
                    _ => w.to_string(),
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    lines.join("\n")
}

fn leaks(files: &Files, sec: &Secrets) -> Vec<String> {
    let terms: Vec<String> = [&sec.serial, &sec.emmc]
        .into_iter()
        .chain(&sec.bt_hex)
        .chain(&sec.bt_names)
        .filter(|t| !t.is_empty())
        .map(|t| t.to_ascii_lowercase())
        .collect();
    files
        .iter()
        .filter(|(_, b)| {
            let low = String::from_utf8_lossy(b).to_ascii_lowercase();
            terms.iter().any(|t| low.contains(t.as_str()))
        })
        .map(|(p, _)| p.clone())
        .collect()
}

// ── the run ─────────────────────────────────────────────────────────────────────────────────

fn base64(text: &str) -> Vec<u8> {
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

/// Take the map. Everything returned is scrubbed, text, and has passed the leak check.
pub fn run(exe: &Path, say: impl FnMut(&str)) -> Result<Files, String> {
    let scratch = std::env::temp_dir().join(format!("cinder-map-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    let r = run_in(exe, &scratch, say);
    // The scratch folder held unscrubbed data.
    let _ = std::fs::remove_dir_all(&scratch);
    let _ = shell(
        exe,
        "/xbin/busybox rm -f /tmp/cinder_map.tar /tmp/cinder_map_collect.sh /tmp/cinder_map.sh /tmp/cinder_map.paths",
    );
    r
}

fn run_in(exe: &Path, scratch: &Path, mut say: impl FnMut(&str)) -> Result<Files, String> {
    let push = |name: &str, text: &str| -> Result<(), String> {
        let local = scratch.join(name);
        std::fs::write(&local, text.replace('\r', "")).map_err(|e| e.to_string())?;
        adb(
            exe,
            &["push", &local.to_string_lossy(), &format!("/tmp/{name}")],
        )
        .map(drop)
    };
    say("Reading which identifiers to remove…");
    let sec = secrets(exe, scratch)?;
    say("Collecting processes, sockets, sound devices and sysfs (a few minutes)…");
    push("cinder_map_collect.sh", COLLECT)?;
    shell(exe, "sh /tmp/cinder_map_collect.sh")?;
    let local = scratch.join("map.tar");
    adb(
        exe,
        &["pull", "/tmp/cinder_map.tar", &local.to_string_lossy()],
    )?;
    let tar = std::fs::read(&local).map_err(|e| e.to_string())?;
    let mut files: Files = survey::tar_files(&tar)?
        .into_iter()
        .map(|(p, b)| (p.replacen("cinder_map/", "live/", 1), b.to_vec()))
        .collect();

    say("Reading the values Cinder uses (about ten minutes, leave the cable in)…");
    push("cinder_map.sh", READ_VALUES)?;
    push("cinder_map.paths", PATHS)?;
    for line in shell(exe, "sh /tmp/cinder_map.sh")?.lines() {
        let Some((path, value)) = line.split_once('\t') else {
            continue;
        };
        if path.starts_with('/') && !path.contains("..") {
            files.push((format!("live/player-map/fs{path}"), base64(value)));
        }
    }

    say("Removing identifiers and checking nothing is left…");
    // Nothing binary is meant to be in a map.
    files.retain(|(_, b)| !b.iter().take(4096).any(|&c| c == 0));
    for (_, b) in &mut files {
        *b = scrub(&String::from_utf8_lossy(b), &sec).into_bytes();
    }
    let bad = leaks(&files, &sec);
    if !bad.is_empty() {
        return Err(format!(
            "something personal survived in {}, so the live map was left out",
            bad.join(", ")
        ));
    }
    say(&format!(
        "Live map: {} files, leak check clean.",
        files.len()
    ));
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_scrubbed_and_a_survivor_is_caught() {
        let sec = Secrets {
            serial: "ABC123SER".into(),
            emmc: "0x1b2c3d4e".into(),
            bt_hex: bt_addresses(b"112233445566"),
            bt_names: vec!["Kim's buds".into()],
        };
        let out = scrub(
            "id abc123ser 66:55:44:33:22:11 aa:bb:cc:dd:ee:ff\n[ro.serialno]: [zz]\nSerial\t: 12\n\
             fd -> /contents/MUSIC/song.flac /contents/cinder-home\n",
            &sec,
        );
        assert_eq!(
            out,
            "id <serial> <bt-address> xx:xx:xx:xx:xx:xx\n[ro.serialno]: [<redacted>]\nSerial\t: <redacted>\n\
             fd -> /contents/<user file> /contents/cinder-home\n"
        );
        let files = vec![("a".into(), b"paired: KIM'S BUDS".to_vec())];
        assert_eq!(leaks(&files, &sec), ["a"]);

        // Lines from the NW-A36 map (#68), the value put back where its owner had hidden it.
        let a36 = "[    0.000000]-(0)[0:swapper]Kernel command line: console=/dev/null root=/dev/ram \
                   icx_pm_helper.icx_modelid=0x21000008 mmc_core.emmc_boot_serial=0x1b2c3d4e icx_pm_helper.ic\n\
                   kernel.random.boot_id = 3f1c2a9e-7b4d-4e2a-9c1f-5d6e7f809a1b\n\
                   kernel.random.uuid = 8a7b6c5d-4e3f-4a2b-8c1d-0e9f8a7b6c5d\n\
                   kernel.random.entropy_avail = 128";
        let out = scrub(a36, &Secrets::default());
        assert!(
            out.contains("mmc_core.emmc_boot_serial=<redacted> icx_pm_helper.ic"),
            "{out}"
        );
        assert!(out.contains("icx_modelid=0x21000008"), "{out}");
        assert!(
            out.contains("kernel.random.boot_id = <redacted>\nkernel.random.uuid = <redacted>\n")
        );
        assert!(out.ends_with("entropy_avail = 128"));
        let files = vec![("dmesg".into(), a36.as_bytes().to_vec())];
        assert_eq!(leaks(&files, &sec), ["dmesg"]);
    }

    /// `CINDER_MAP_ZIP=<file> cargo test live_map_device -- --ignored --nocapture`, player on adb.
    #[test]
    #[ignore]
    fn live_map_device() {
        let out = std::env::var("CINDER_MAP_ZIP").expect("set CINDER_MAP_ZIP");
        let files = run(&find_adb().expect("adb"), |m| println!("{m}")).unwrap();
        std::fs::write(out, survey::zip(&files)).unwrap();
    }

    #[test]
    fn base64_and_the_path_list() {
        assert_eq!(base64("aGVsbG8gd29ybGQ="), b"hello world");
        assert!(PATHS.lines().any(|p| p == "/proc/cpuinfo"));
        assert!(PATHS.lines().count() > 30);
    }
}
