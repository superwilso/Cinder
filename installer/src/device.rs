//! Finding the player, and reading back what is already on it.
//!
//! The storage root the Walkman exposes over USB mass storage IS the device's `/contents`. That
//! is what makes state detection possible without any device-side cooperation: the install script
//! logs to `/contents/cinder_home_install.log`, and the answers it read are in
//! `/contents/cinder_components.conf`. Both are plain files on the drive the host just mounted.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Written by `install_cinderhome.sh` and `uninstall_cinderhome.sh` on the device.
pub const LOG_NAME: &str = "cinder_home_install.log";
pub const CONF_NAME: &str = "cinder_components.conf";
/// cinder-home's own log, which the launcher also writes one line to before every hand-over to
/// Sony's player (0.3.10 on).
pub const HOME_LOG: &str = "cinderhome.log";
/// Written by the running app each boot (`write_running_version` in cinder-home): what the player
/// actually runs, as opposed to what an installer last staged.
pub const RUNNING_NAME: &str = "cinder_running.txt";

/// The launcher's switches that live on the drive, so they can be set from a PC (RECOVERY.md).
pub mod flags {
    /// Present: every start goes to Sony's player until it is removed.
    pub const OFF: &str = "cinderhome_off";
    /// Present: the next start goes to Sony's player, once; the launcher deletes it.
    pub const ONCE: &str = "cinderhome_once";
    /// Present: clear the "failed to start" latch at the next start and try Cinder again.
    pub const CLEAR: &str = "cinderhome_clear";
    /// The launcher's mirror of its latch: Cinder failed to start twice and is switched off.
    pub const LATCHED: &str = "cinderhome_DISABLED_badboot";
    /// Its mirror of the failed-start count.
    pub const BOOTCOUNT: &str = "cinderhome_bootcount";
}

/// Walkman One keeps its settings and its per-boot log in `CFW/` at the top of the drive
/// (`settings.txt`, `boot_log.txt` — `analysis/RE_walkmanone_extract.md`). Nothing else writes there.
pub const W1_DIR: &str = "CFW";

/// Shown when the player is running Walkman One.
///
/// A player running Walkman One reports another model's KAS key (an NW-A55 under W1 answers with
/// the NW-WM1A one), and Sony's updater drops a package sealed for a different key WITHOUT A WORD:
/// it boots, fails, and restarts into Walkman One ("it boots into the updater for a second, but
/// reboots back into Mr. Walkman", r/walkman, 2026-09-21). So the installer carries a package sealed
/// for each key and stages the one this player takes.
pub const W1_NOTE: &str = "This player runs Walkman One. Cinder installs with the package made \
for it.";

/// Walkman One's boot script appends a block to this at every boot.
const W1_BOOT_LOG: &str = "boot_log.txt";
/// How recent that block must be to say Walkman One is what starts now. The folder is user data
/// and survives a revert to stock, so its presence alone says only "ran it once".
const W1_FRESH: Duration = Duration::from_secs(7 * 24 * 3600);
/// cinder-home logs one of these at every boot (main.cpp), from the marker the player-side install
/// reads: `/system/etc/.mod`, the tree Walkman One re-applies at every boot.
const HOME_FW_W1: &str = "firmware: Walkman One";
const HOME_FW_STOCK: &str = "firmware: stock";
/// Older builds logged only this, and only on Walkman One 3.02's sound library (it is matched by
/// size), so its absence says nothing: other Walkman One versions read as stock (issue #62).
const HOME_W1_LINE: &str = "sound: Walkman One sound library";

/// Does this player take the package sealed with Walkman One's key? The player's own answer, its
/// KAS read over USB ([`crate::stage::read_kas`]), when this system and these rights can ask for
/// it; otherwise [`w1_from_files`].
pub fn running_walkman_one(root: &Path) -> bool {
    walkman_one_why(root).0
}

/// [`running_walkman_one`], with the reason in words for the install log. A report of an install
/// the updater dropped (issue #41) is only answerable if it says which package went on the player.
pub fn walkman_one_why(root: &Path) -> (bool, String) {
    let asked = match crate::stage::read_kas(root) {
        Ok(kas) if !kas.is_empty() => {
            let w1 = kas == crate::stage::W1_KAS;
            let whose = if w1 {
                "Walkman One's"
            } else {
                "its own model's"
            };
            return (w1, format!("the player reports {whose} key"));
        }
        Ok(_) => "the player gave an empty key".to_string(),
        Err(e) => format!("could not ask the player for its key: {e}"),
    };
    let w1 = w1_from_files(root);
    let files = if w1 {
        "Walkman One logged a boot this week"
    } else {
        "no recent Walkman One boot log"
    };
    (w1, format!("{asked}; {files}"))
}

/// The install log's line for that decision.
pub fn package_line(root: &Path) -> String {
    let (w1, why) = walkman_one_why(root);
    format!(
        "Package: {} ({why})",
        if w1 {
            "Walkman One's (nw-wm1a key)"
        } else {
            "stock firmware's"
        }
    )
}

/// Walkman One read from the drive alone: it wrote its boot log within [`W1_FRESH`], and the
/// player's own last word on its firmware, if there is one, is not "stock": Cinder's last boot,
/// else the last player-side install. A boot log dated in the future (a clock set ahead) counts as
/// recent.
pub fn w1_from_files(root: &Path) -> bool {
    let fresh = fs::metadata(root.join(W1_DIR).join(W1_BOOT_LOG))
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().map_or(true, |age| age < W1_FRESH));
    let read =
        |name| String::from_utf8_lossy(&fs::read(root.join(name)).unwrap_or_default()).into_owned();
    fresh
        && last_boot_on_w1(&read(HOME_LOG))
            .or_else(|| last_install_on_w1(&read(LOG_NAME)))
            .unwrap_or(true)
}

/// What Cinder's last boot found: `Some(true)` Walkman One, `Some(false)` stock, `None` when no
/// boot logged an answer.
fn last_boot_on_w1(text: &str) -> Option<bool> {
    let last = text
        .rsplit("main: start")
        .next()
        .filter(|_| text.contains("main: start"))?;
    if last.contains(HOME_FW_W1) || last.contains(HOME_W1_LINE) {
        Some(true)
    } else if last.contains(HOME_FW_STOCK) {
        Some(false)
    } else {
        None
    }
}

/// The last player-side install's `firmware: stock|walkmanone` line (install_cinderhome.sh).
fn last_install_on_w1(text: &str) -> Option<bool> {
    text.lines().rev().find_map(|l| match l.trim() {
        "firmware: walkmanone" => Some(true),
        "firmware: stock" => Some(false),
        _ => None,
    })
}

/// Why the LAST boot handed over to Sony's player, if it did.
///
/// The launcher writes `cinderhome-launch: <reason> -> stock` before every escape, and cinder-home
/// writes `main: start` when it comes up. A breadcrumb AFTER the last start is the most recent
/// boot's story; one before it was followed by a boot that did start Cinder, so it is history.
///
/// This is the answer issue #16 had no way to give: an install log full of successes, a player on
/// Sony's UI, and nothing to say which rung sent it there.
pub fn last_boot_to_stock(text: &str) -> Option<String> {
    let mut reason = None;
    for line in text.lines() {
        let line = line.trim();
        if line.contains("main: start") {
            reason = None;
        } else if let Some(rest) = line.strip_prefix("cinderhome-launch: ") {
            if let Some(r) = rest.strip_suffix(" -> stock") {
                reason = Some(r.trim().to_string());
            }
        }
    }
    reason
}

/// A Walkman's storage root has these at the top level. `DevIcon.fil` alone is a strong enough
/// signal; the MUSIC+PC_Application pair covers units where the icon file was deleted.
pub fn looks_like_walkman(root: &Path) -> bool {
    let has = |n: &str| root.join(n).exists();
    has("DevIcon.fil") || (has("MUSIC") && has("PC_Application"))
}

fn candidate_roots() -> Vec<PathBuf> {
    // For trying the page against made-up players (tools/render_installer_screenshots.sh): a
    // list of folders to treat as the only places a player could be.
    if let Some(list) = std::env::var_os("CINDER_PLAYER_ROOTS") {
        return std::env::split_paths(&list).collect();
    }
    let mut v = Vec::new();
    if cfg!(windows) {
        for c in b'A'..=b'Z' {
            v.push(PathBuf::from(format!("{}:\\", c as char)));
        }
    } else {
        // Linux/macOS: wherever removable media gets mounted.
        for base in ["/media", "/run/media", "/mnt", "/Volumes"] {
            if let Ok(rd) = fs::read_dir(base) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        v.push(p.clone());
                        if let Ok(inner) = fs::read_dir(&p) {
                            for e2 in inner.flatten() {
                                if e2.path().is_dir() {
                                    v.push(e2.path());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    v
}

pub fn find_players() -> Vec<PathBuf> {
    internal_first(
        candidate_roots()
            .into_iter()
            .filter(|p| p.is_dir() && looks_like_walkman(p))
            .collect(),
    )
}

/// Is this the player's own storage rather than its microSD card? The player writes `DevIcon.fil`
/// to a card too (seen on the owner's, 11-30), so a player with a card mounts two drives that both
/// look like a Walkman. Only internal storage carries `PC_Application`, and only it is where the
/// install log and the update package go.
fn is_internal(root: &Path) -> bool {
    let has = |n: &str| root.join(n).exists();
    has("PC_Application") || has(LOG_NAME) || has("NW_WM_FW.UPG")
}

/// With several Walkman-looking drives, keep the internal ones when there are any: an update
/// copied to the card is never seen, because the updater reads internal storage, so the player
/// reinstalled the OLD package still sitting there (#62: "the update didn't take"). A real second
/// player still shows up, as long as it is not only a card.
fn internal_first(found: Vec<PathBuf>) -> Vec<PathBuf> {
    if found.len() < 2 {
        return found;
    }
    let internal: Vec<PathBuf> = found.iter().filter(|p| is_internal(p)).cloned().collect();
    if internal.is_empty() {
        found
    } else {
        internal
    }
}

// ── what the player is currently running ───────────────────────────────────────────────────

/// The outcome of the last install/uninstall the device ran, as recorded in its own log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LastRun {
    /// The device applied an install and its final sanity gate passed.
    Installed,
    /// The device applied the uninstall package; it is back on the stock Qt UI.
    Uninstalled,
    /// The install script's sanity gate failed and reverted the `.appcfg` to stock. The device
    /// boots — this is the safe failure, not a brick — but Cinder is NOT running.
    Aborted,
    /// A banner with no terminator after it. The package was interrupted, or is mid-flight.
    Unfinished,
}

impl LastRun {
    pub fn describe(self) -> &'static str {
        match self {
            LastRun::Installed => "Cinder is installed",
            LastRun::Uninstalled => "Cinder was removed — the player is on the stock UI",
            LastRun::Aborted => "the last install aborted safely and reverted to stock",
            LastRun::Unfinished => "the last package did not finish",
        }
    }
}

#[derive(Clone, Default)]
pub struct Installed {
    /// What the device's own log says happened last. `None` = no log, so Cinder has never been
    /// installed from this drive.
    pub last: Option<LastRun>,
    /// The banner line of that last run, which carries the device's date.
    pub when: Option<String>,
    /// From the `# channel:` / `# installer:` stamps in `cinder_components.conf`.
    pub channel: Option<String>,
    pub installer_version: Option<String>,
    /// The saved conf itself, for re-applying the user's choices on an update.
    pub conf: Option<String>,
    /// Payload files still sitting in the storage root from a previous staging. The device install
    /// script says these are "safe to delete once cinder-home is confirmed" and nothing ever does,
    /// so they accumulate.
    pub leftovers: Vec<String>,
    /// The player runs Walkman One: [`running_walkman_one`].
    pub walkman_one: bool,
    /// The reason the launcher gave for the last boot landing on Sony's player, if it did.
    pub last_boot_stock: Option<String>,
    /// What the player last STARTED, from [`RUNNING_NAME`]: (version, channel). `None` on a build
    /// older than the file, or one that has never started.
    pub running: Option<(String, String)>,
    /// Which of the drive-side launcher switches are set ([`flags`]).
    pub off: bool,
    pub once: bool,
    pub clear_pending: bool,
    pub latched: bool,
    /// Walkman One's settings file, if the drive still has one: a first install starts from the
    /// sound choices in it (`catalogue::apply_walkman_one`).
    pub w1_settings: Option<String>,
}

impl Installed {
    /// Is there a reason to offer Update and Uninstall rather than just Install?
    pub fn present(&self) -> bool {
        match self.last {
            Some(LastRun::Installed) | Some(LastRun::Unfinished) => true,
            // The install log was tidied off the drive, but Cinder has written its version since.
            None => self.running.is_some(),
            _ => false,
        }
    }

    /// The one line worth saying under the status: why the last boot went to Sony's player, or
    /// else that this is a Walkman One player.
    pub fn advisory(&self) -> Option<String> {
        if self.last_boot_stock.is_none() && self.walkman_one {
            return Some(W1_NOTE.to_string());
        }
        self.last_boot_stock
            .as_ref()
            .map(|r| format!("The last start went to Sony's player because: {r}."))
    }

    /// One line for the top of the window.
    pub fn summary(&self) -> String {
        match self.last {
            None => "No Cinder install found on this player.".into(),
            Some(k) => {
                let mut s = k.describe().to_string();
                if let Some(v) = &self.installer_version {
                    s.push_str(&format!(" (installer {v}"));
                    if let Some(c) = &self.channel {
                        s.push_str(&format!(", {c} channel"));
                    }
                    s.push(')');
                } else if let Some(c) = &self.channel {
                    s.push_str(&format!(" ({c} channel)"));
                }
                if let Some(w) = &self.when {
                    s.push_str(&format!(" — {w}"));
                }
                s
            }
        }
    }
}

/// Read the device's own log and conf off the mounted drive.
pub fn read_installed(root: &Path, payload_names: &[&str]) -> Installed {
    let mut st = Installed::default();

    let mut mono_live = false;
    if let Ok(text) = fs::read_to_string(root.join(LOG_NAME)) {
        let (last, when) = parse_log(&text);
        st.last = last;
        st.when = when;
        mono_live = mono_was_live(&text);
    }
    if let Ok(mut text) = fs::read_to_string(root.join(CONF_NAME)) {
        let (ch, ver) = crate::catalogue::saved_stamp(&text);
        st.channel = ch;
        st.installer_version = ver;
        // As the player's own update reads it (update.rs): a file with no answers is none.
        let answered = text.lines().any(|l| l.starts_with("CINDER_"));
        // `mono` is retired (0.3.22) and `preload` carries mono on every player now. Where mono
        // was working, an Update keeps it working; a later line wins in `apply_saved`.
        if mono_live {
            text.push_str("\nCINDER_PRELOAD=1\n");
        }
        st.conf = answered.then_some(text);
    }
    for name in payload_names {
        if root.join(name).is_file() {
            st.leftovers.push((*name).to_string());
        }
    }
    st.walkman_one = running_walkman_one(root);
    // Lossy: the log carries the odd non-UTF-8 byte (a tag string, a raw register dump), and one
    // of those must not cost the whole reading.
    if let Ok(bytes) = fs::read(root.join(HOME_LOG)) {
        st.last_boot_stock = last_boot_to_stock(&String::from_utf8_lossy(&bytes));
    }
    st.running = fs::read_to_string(root.join(RUNNING_NAME))
        .ok()
        .and_then(|t| parse_running(&t))
        // An uninstaller before v0.5 left the file behind: nothing runs on a player it was taken off.
        .filter(|_| st.last != Some(LastRun::Uninstalled));
    st.off = root.join(flags::OFF).exists();
    st.once = root.join(flags::ONCE).exists();
    st.clear_pending = root.join(flags::CLEAR).exists();
    st.latched = root.join(flags::LATCHED).exists();
    // Small by nature (about 9 KB); anything far bigger is not that file.
    let w1 = root.join(W1_DIR).join("settings.txt");
    if fs::metadata(&w1).is_ok_and(|m| m.len() < 256 * 1024) {
        st.w1_settings = fs::read(&w1)
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into_owned());
    }
    st
}

/// The sound choices a first install takes from Walkman One's settings file, applied to `comps`,
/// as lines to show. Empty when Cinder's own choices are saved on the player (they win), or there
/// is no such file.
pub fn walkman_one_picks(st: &Installed, comps: &mut [crate::catalogue::Comp]) -> Vec<String> {
    match (&st.conf, &st.w1_settings) {
        (None, Some(text)) => crate::catalogue::apply_walkman_one(comps, text),
        _ => Vec::new(),
    }
}

/// The note above those lines.
pub const W1_PICKS_NOTE: &str = "Set from the Walkman One settings on this player:";

/// `version=…` and `channel=…` lines; a missing version is no answer at all.
pub fn parse_running(text: &str) -> Option<(String, String)> {
    let get = |k: &str| {
        text.lines()
            .filter_map(|l| l.trim().split_once('='))
            .find(|(key, _)| key.trim() == k)
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    Some((get("version")?, get("channel").unwrap_or_default()))
}

/// Did the last install session put the retired `mono` shim in Wampy's slot? Its success line,
/// `installed: …libsound_service_fw.so (mono shim, N bytes; …)`, is the only proof it was working:
/// the saved `CINDER_MONO=1` was the default, so it is on players where it never installed.
fn mono_was_live(log: &str) -> bool {
    log.rsplit("== cinder-home ")
        .next()
        .is_some_and(|last| last.contains("(mono shim, "))
}

/// Reduce the log to the outcome of its LAST session.
///
/// The log is append-only across every install and uninstall the device has ever run, so reading
/// it top-down and taking the first answer reports the state from months ago. Each session starts
/// with a `== cinder-home installer`/`UNINSTALL` banner and ends with a `== done.` or
/// `== install ABORTED` line; anything after the final banner belongs to that session.
pub fn parse_log(text: &str) -> (Option<LastRun>, Option<String>) {
    let mut banner: Option<(&str, bool)> = None; // (line, is_uninstall)
    let mut outcome: Option<LastRun> = None;

    for raw in text.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("== cinder-home ") {
            // A new session resets the outcome — a `done` from the previous one is not this one's.
            let is_uninstall = rest.starts_with("UNINSTALL");
            banner = Some((line, is_uninstall));
            outcome = Some(LastRun::Unfinished);
        } else if line.starts_with("== install ABORTED") {
            outcome = Some(LastRun::Aborted);
        } else if line.starts_with("== done.") {
            outcome = Some(match banner {
                Some((_, true)) => LastRun::Uninstalled,
                _ => LastRun::Installed,
            });
        }
    }

    let when = banner.map(|(l, _)| {
        // "== cinder-home installer  Wed Sep 10 12:00:00 2026" -> the date half.
        l.trim_start_matches("== cinder-home ")
            .trim_start_matches("installer")
            .trim_start_matches("UNINSTALL")
            .trim()
            .to_string()
    });
    (outcome, when.filter(|w| !w.is_empty()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_running_file_names_the_version_and_channel() {
        assert_eq!(
            super::parse_running("version=0.4.1-rc3\nchannel=dev\n"),
            Some(("0.4.1-rc3".into(), "dev".into()))
        );
        assert_eq!(super::parse_running("channel=dev\n"), None);
        assert_eq!(super::parse_running(""), None);
    }

    use super::*;

    #[test]
    fn only_a_working_mono_ticks_preload_on_update() {
        let live = "== cinder-home installer  Mon\ninstalled: /system/vendor/unknown321/lib/libsound_service_fw.so (mono shim, 57636 bytes; chains x)\n== done.\n";
        assert!(mono_was_live(live));
        // A later session without it (an uninstall, or a player with no Wampy) is what counts.
        assert!(!mono_was_live(&format!(
            "{live}== cinder-home UNINSTALL  Tue\n== done.\n"
        )));
        assert!(!mono_was_live(
            "== cinder-home installer  Mon\nmono: Wampy is not installed\n"
        ));
    }

    /// Walkman One's settings shape a FIRST install only: once Cinder's own choices are saved on
    /// the player, they are what an install starts from.
    #[test]
    fn walkman_one_settings_only_shape_a_first_install() {
        let tmp = std::env::temp_dir().join(format!("cinder-inst-w1picks-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let _ = fs::create_dir_all(tmp.join(W1_DIR));
        fs::write(tmp.join(W1_DIR).join("settings.txt"), "GMD=1\nPMD=0\n").unwrap();
        let mut comps =
            crate::catalogue::parse_catalogue(crate::CATALOGUE.expect("embedded")).unwrap();
        let st = read_installed(&tmp, &[]);
        assert_eq!(walkman_one_picks(&st, &mut comps).len(), 2);
        fs::write(tmp.join(CONF_NAME), "CINDER_VOLTABLE=stock\n").unwrap();
        let st = read_installed(&tmp, &[]);
        assert!(walkman_one_picks(&st, &mut comps).is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }

    /// #62: a player with a microSD card mounts two Walkman-looking drives; only the internal one
    /// is offered, because the updater never reads the card. Laid out as on the owner's player.
    #[test]
    fn a_players_sd_card_is_not_offered_as_the_player() {
        let base = std::env::temp_dir().join(format!("cinder-inst-sd-{}", std::process::id()));
        let (int, sd) = (base.join("WALKMAN"), base.join("NO NAME"));
        for d in [&int, &sd] {
            fs::create_dir_all(d.join("MUSIC")).unwrap();
            fs::write(d.join("DevIcon.fil"), "").unwrap();
        }
        fs::create_dir_all(int.join("PC_Application")).unwrap();
        assert!(looks_like_walkman(&sd), "the card does look like a Walkman");
        assert_eq!(
            internal_first(vec![sd.clone(), int.clone()]),
            vec![int.clone()]
        );
        // Only a card, or two that cannot be told apart: still offered, the person chooses.
        assert_eq!(internal_first(vec![sd.clone()]), vec![sd.clone()]);
        fs::remove_dir_all(int.join("PC_Application")).unwrap();
        assert_eq!(internal_first(vec![sd.clone(), int.clone()]).len(), 2);
        // A Cinder player whose PC_Application was deleted: its install log marks it.
        fs::write(int.join(LOG_NAME), "").unwrap();
        assert_eq!(internal_first(vec![sd.clone(), int.clone()]), vec![int]);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn walkman_detection_needs_the_markers() {
        let tmp = std::env::temp_dir().join(format!("cinder-inst-test-{}", std::process::id()));
        let _ = fs::create_dir_all(tmp.join("MUSIC"));
        assert!(!looks_like_walkman(&tmp), "MUSIC alone is not enough");
        let _ = fs::create_dir_all(tmp.join("PC_Application"));
        assert!(looks_like_walkman(&tmp));
        let _ = fs::remove_dir_all(&tmp);
    }

    /// The two lines copied from a real device log (NW-A55, 2026-09-23) — not written by hand, per
    /// the rule that a parser fixture must come from a real boot.
    const START: &str = "[cinder-home]    0.000 main: start";
    const CABLE: &str = "cinderhome-launch: a USB cable was connected at boot (rung 0; /data/cinder/cable_escape_off opts out) -> stock";

    #[test]
    fn a_breadcrumb_after_the_last_start_is_the_last_boot() {
        let log = format!("cinderhome-launch: volume curve: stock — keeping the table the boot script loaded\n{START}\nlater lines\n{CABLE}\n");
        assert_eq!(
            last_boot_to_stock(&log).as_deref(),
            Some("a USB cable was connected at boot (rung 0; /data/cinder/cable_escape_off opts out)")
        );
        // A launcher line that is NOT an escape is not a reason.
        assert_eq!(last_boot_to_stock("cinderhome-launch: volume curve: stock — keeping the table the boot script loaded\n"), None);
    }

    #[test]
    fn a_breadcrumb_followed_by_a_start_is_history() {
        let log = format!("{CABLE}\n{START}\n");
        assert_eq!(last_boot_to_stock(&log), None);
        assert_eq!(last_boot_to_stock(""), None);
    }

    #[test]
    fn walkman_one_is_its_fresh_boot_log_unless_cinder_last_saw_stock() {
        let tmp = std::env::temp_dir().join(format!("cinder-inst-w1-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let _ = fs::create_dir_all(tmp.join(W1_DIR));
        assert!(
            !w1_from_files(&tmp),
            "an empty CFW folder is not Walkman One"
        );
        // Settings alone: the folder survives a revert to stock.
        fs::write(tmp.join(W1_DIR).join("settings.txt"), "ADB=1\n").unwrap();
        assert!(!w1_from_files(&tmp));
        let boot_log = tmp.join(W1_DIR).join(W1_BOOT_LOG);
        fs::write(&boot_log, "# This is the complete boot #208\n").unwrap();
        assert!(w1_from_files(&tmp), "W1 wrote its boot log just now");
        // (read_installed asks the drive for its key first; a temp folder has none to give.)
        let st = read_installed(&tmp, &[]);
        assert_eq!(st.advisory().as_deref(), Some(W1_NOTE));

        // Cinder's last boot: Walkman One, stock, and one that never got that far.
        let w1 = format!("{START}\n{HOME_FW_W1} (/system/etc/.mod)\nsound: Clear Bass available\n");
        let stock = format!("{START}\n{HOME_FW_STOCK}\nsound: Clear Bass not available\n");
        let old_302 = format!("{START}\n{HOME_W1_LINE} (no VPT)\nsound: Clear Bass available\n");
        for (log, want) in [
            (w1.clone(), true),
            (format!("{w1}{stock}"), false),
            (format!("{stock}{w1}"), true),
            (format!("{stock}{old_302}"), true),
            (format!("{w1}{START}\n"), true),
        ] {
            fs::write(tmp.join(HOME_LOG), log).unwrap();
            assert_eq!(w1_from_files(&tmp), want);
        }
        // Issue #62: an older build on Walkman One other than 3.02 logs neither line, so the
        // player-side install's answer decides.
        fs::write(
            tmp.join(HOME_LOG),
            format!("{START}\nsound: Clear Bass available\n"),
        )
        .unwrap();
        assert!(
            w1_from_files(&tmp),
            "no answer anywhere: the fresh boot log stands"
        );
        let install = |fw: &str| {
            format!("== cinder-home installer\nfirmware: {fw}\nfirmware: Walkman One detected (/system/etc/.mod)\n")
        };
        fs::write(tmp.join(LOG_NAME), install("walkmanone")).unwrap();
        assert!(w1_from_files(&tmp));
        fs::write(
            tmp.join(LOG_NAME),
            format!(
                "{}{}",
                install("walkmanone"),
                "== cinder-home installer\nfirmware: stock\n"
            ),
        )
        .unwrap();
        assert!(!w1_from_files(&tmp), "the last install found stock");
        fs::remove_file(tmp.join(LOG_NAME)).unwrap();
        // The reason the last boot went to stock still comes first.
        fs::write(tmp.join(HOME_LOG), format!("{w1}{CABLE}\n")).unwrap();
        assert!(read_installed(&tmp, &[])
            .advisory()
            .unwrap()
            .contains("USB cable"));

        // A boot log a week old: Walkman One has not started this player since.
        let old = std::time::SystemTime::now() - W1_FRESH - Duration::from_secs(60);
        fs::File::options()
            .write(true)
            .open(&boot_log)
            .unwrap()
            .set_modified(old)
            .unwrap();
        fs::remove_file(tmp.join(HOME_LOG)).unwrap();
        assert!(!w1_from_files(&tmp));
        let _ = fs::remove_dir_all(&tmp);
    }

    const INSTALL: &str = "\
================================================================
== cinder-home installer  Wed Sep 10 12:00:00 2026
busybox: /xbin/busybox
cleared prior disable flags (fresh install = enabled)
== done. reboot to normal; appmgr launches cinder-home as the Home app. ==
";

    #[test]
    fn a_successful_install_reads_as_installed() {
        let (k, when) = parse_log(INSTALL);
        assert_eq!(k, Some(LastRun::Installed));
        assert_eq!(when.as_deref(), Some("Wed Sep 10 12:00:00 2026"));
    }

    /// The log is append-only. Installing, then uninstalling, must report UNINSTALLED — reading
    /// top-down and stopping at the first `== done.` reports a state two sessions stale, which is
    /// exactly the wrong thing to show above an "Update" button.
    #[test]
    fn the_last_session_wins_over_every_earlier_one() {
        let text = format!(
            "{INSTALL}\
================================================================
== cinder-home UNINSTALL  Thu Sep 11 09:30:00 2026
== done. reboot to normal -> stock Qt UI. ==
"
        );
        let (k, when) = parse_log(&text);
        assert_eq!(k, Some(LastRun::Uninstalled));
        assert_eq!(when.as_deref(), Some("Thu Sep 11 09:30:00 2026"));
    }

    /// The device's sanity gate reverting to stock is a SAFE failure, but it is still a failure:
    /// the player boots the Qt UI and the user is owed that fact, not a green tick.
    #[test]
    fn a_reverted_install_is_not_reported_as_installed() {
        let text = "\
== cinder-home installer  Wed Sep 10 12:00:00 2026
sanity: cinder-home not executable
!! SANITY FAILED — reverting .appcfg to stock so the device boots normally.
== install ABORTED safely; device will boot the stock UI. ==
";
        assert_eq!(parse_log(text).0, Some(LastRun::Aborted));
    }

    #[test]
    fn a_banner_with_no_terminator_is_unfinished() {
        let text = "== cinder-home installer  Wed Sep 10 12:00:00 2026\nbusybox: /xbin/busybox\n";
        assert_eq!(parse_log(text).0, Some(LastRun::Unfinished));
    }

    #[test]
    fn no_log_at_all_means_never_installed() {
        assert_eq!(parse_log("").0, None);
        assert!(!Installed::default().present());
    }

    #[test]
    fn a_removed_cinder_is_not_reported_as_running() {
        let tmp = std::env::temp_dir().join(format!("cinder_gone_{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join(RUNNING_NAME), "version=0.5.0\nchannel=stable\n").unwrap();
        fs::write(tmp.join(LOG_NAME), "== cinder-home UNINSTALL\n== done.\n").unwrap();
        let st = read_installed(&tmp, &[]);
        let _ = fs::remove_dir_all(&tmp);
        assert_eq!(st.last, Some(LastRun::Uninstalled));
        assert_eq!(st.running, None);
    }

    /// The text menus and the page both go by `conf`, so the rule has to be in the reading.
    #[test]
    fn a_choices_file_with_no_choices_is_not_one() {
        let tmp = std::env::temp_dir().join(format!("cinder_cutconf_{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join(CONF_NAME), "# cut off\n").unwrap();
        // The retired mono shim's line is added by us: it does not count as the person's answer.
        fs::write(
            tmp.join(LOG_NAME),
            "== cinder-home installer\n(mono shim, 1 bytes)\n",
        )
        .unwrap();
        let cut = read_installed(&tmp, &[]).conf;
        fs::write(tmp.join(CONF_NAME), "# channel: dev\nCINDER_WIFI=1\n").unwrap();
        let whole = read_installed(&tmp, &[]).conf;
        let _ = fs::remove_dir_all(&tmp);
        assert_eq!(cut, None);
        assert!(whole.unwrap().contains("CINDER_WIFI=1\n"));
    }

    #[test]
    fn a_tidied_away_log_does_not_make_an_update_a_fresh_install() {
        let mut st = Installed {
            running: parse_running("version=0.5.0\nchannel=stable\n"),
            ..Default::default()
        };
        assert!(st.running.is_some() && st.present());
        st.last = Some(LastRun::Uninstalled);
        assert!(!st.present(), "the log still wins where there is one");
    }

    /// An aborted or uninstalled player must not be offered "Update" — there is nothing there to
    /// update, and the only correct action is a fresh install.
    #[test]
    fn update_is_only_offered_when_something_is_actually_there() {
        let mk = |k| Installed {
            last: Some(k),
            ..Default::default()
        };
        assert!(mk(LastRun::Installed).present());
        assert!(mk(LastRun::Unfinished).present());
        assert!(!mk(LastRun::Uninstalled).present());
        assert!(!mk(LastRun::Aborted).present());
    }

    #[test]
    fn the_summary_names_the_version_and_channel_when_known() {
        let st = Installed {
            last: Some(LastRun::Installed),
            when: Some("Wed Sep 10".into()),
            channel: Some("stable".into()),
            installer_version: Some("0.2.0".into()),
            ..Default::default()
        };
        let s = st.summary();
        assert!(s.contains("0.2.0"), "{s}");
        assert!(s.contains("stable"), "{s}");
        assert!(s.contains("Wed Sep 10"), "{s}");
    }
}
