//! Install an update over Wi-Fi (Settings ▸ Updates).
//!
//! What the PC installer does, done by the player: the release's cinder-payload.tar.gz (both
//! channels, every file) is downloaded, checked, and the installed channel's files are put at the
//! top of the drive under the names the installer gives them. The player's own
//! cinder_components.conf stays as it is, so the update keeps every choice. The caller then has
//! cinder-power set Sony's update flag and restart; Sony's updater runs the .UPG exactly as after a
//! PC install.
//!
//! SIGNED. These files run as root, and everything on the release page, its checksums included, can
//! be replaced by whoever gets into the GitHub account. So the maintainer signs PAYLOAD.sha256 (the
//! release's tag and the hash of every file) on their own computer (tools/sign_release.sh), and
//! nothing is put on the drive unless that signature fits [`KEY`], the list is for the release asked
//! for (an old signed release cannot be passed off as a new one), and every file matches the list.
//! A PC install checks none of this: the person chose that program themselves.

use super::{run_curl, BUSYBOX, WIFI_DIR};
use std::path::Path;
use std::process::Command;

const UPDATE_DIR: &str = "/contents/.cinder-update";
const RELEASES: &str = "https://github.com/superwilso/Cinder/releases/download";
const COMPONENTS: &str = "/contents/cinder_components.conf";
/// The public half of the maintainer's key. Without one, every update is refused.
const KEY: &str = include_str!("release_key.pem");
const LIST: &str = "PAYLOAD.sha256";
const SIGNATURE: &str = "PAYLOAD.sha256.sig";
const ARCHIVE: &str = "cinder-payload.tar.gz";
/// What Sony's updater installs, on the drive.
const PACKAGE: &str = "NW_WM_FW.UPG";

/// Where the archive lands while it downloads: its size is how far the download got.
pub fn archive_path() -> std::path::PathBuf {
    Path::new(UPDATE_DIR).join(ARCHIVE)
}

/// The name a payload file goes to the drive under, as installer/build.rs stages it; None = not
/// staged (the other key's package, the uninstall packages, the PC's own copy of the choices,
/// files from older builds). `w1`: the player runs Walkman One, whose updater takes only the
/// nw-wm1a package.
pub fn stage_name(file: &str, w1: bool) -> Option<String> {
    match file {
        "cinder_home_install.upg" => (!w1).then(|| PACKAGE.into()),
        "cinder_home_install.nw-wm1a.upg" => w1.then(|| PACKAGE.into()),
        "cinder_components.conf" | "cinder-gpunode" => None,
        f if f.starts_with("cinder_home_uninstall") => None,
        f if f.starts_with("wifi-") => Some(format!("cinder-wifi-{}", &f[5..])),
        f => Some(f.to_string()),
    }
}

/// `KEY=value` from the player's cinder_components.conf (the last one wins, as on the device).
pub fn component(conf: &str, key: &str) -> Option<String> {
    conf.lines()
        .filter_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='))
        .map(|v| v.trim().to_string())
        .next_back()
}

/// The hash `list` (sha256sum's own format) gives `name`.
fn sum_for<'a>(list: &'a str, name: &str) -> Option<&'a str> {
    list.lines().find_map(|l| {
        let (hash, n) = l.split_once("  ")?;
        (n == name && hash.len() == 64).then_some(hash)
    })
}

/// A tool of the player's. The tests run the same commands from the computer's PATH.
fn tool(path: &str) -> Command {
    if cfg!(test) {
        Command::new(Path::new(path).file_name().unwrap())
    } else {
        Command::new(path)
    }
}

/// One of busybox's own programs, by name.
fn busybox(args: &[&str]) -> Result<String, String> {
    let mut cmd = if cfg!(test) {
        tool(args[0])
    } else {
        let mut c = tool(BUSYBOX);
        c.arg(args[0]);
        c
    };
    let out = cmd
        .args(&args[1..])
        .output()
        .map_err(|e| format!("{}: {e}", args[0]))?;
    if !out.status.success() {
        return Err(format!("{} failed", args[0]));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn unsigned() -> String {
    cinder_ui::i18n::text("This update is not signed by Cinder, so it was not installed")
        .to_string()
}

fn damaged<E>(_: E) -> String {
    "The download is damaged; try again".to_string()
}

/// The list in `dir`, if `key` signed it and it is `tag`'s.
fn signed_list(dir: &Path, key: &str, tag: &str) -> Result<String, String> {
    let key_file = dir.join("key.pem");
    std::fs::write(&key_file, key).map_err(|_| "Cannot write to the drive")?;
    let ok = tool(&format!("{WIFI_DIR}/openssl"))
        .args(["pkeyutl", "-verify", "-rawin", "-pubin", "-inkey"])
        .arg(&key_file)
        .arg("-in")
        .arg(dir.join(LIST))
        .arg("-sigfile")
        .arg(dir.join(SIGNATURE))
        .output()
        .map_err(|e| format!("openssl: {e}"))?
        .status
        .success();
    let list = std::fs::read_to_string(dir.join(LIST)).map_err(|_| unsigned())?;
    let is_for = list.lines().find_map(|l| l.strip_prefix("tag "));
    if !ok || is_for != Some(tag) {
        return Err(unsigned());
    }
    Ok(list)
}

/// Download `tag` into `dir` and unpack `channel`. Returns each file to install (what it is called
/// in the archive, and on the drive), every one of them matching the signed list. `get` fetches one
/// of the release's files to a path and gives the HTTP status.
fn fetch(
    dir: &Path,
    key: &str,
    (tag, channel, w1): (&str, &str, bool),
    get: &dyn Fn(&str, &Path) -> Result<u32, String>,
    say: &mut dyn FnMut(&str),
) -> Result<Vec<(String, String)>, String> {
    say(&cinder_ui::ui_format!("Downloading Cinder {}…", tag));
    let get = |name: &str| match get(name, &dir.join(name))? {
        200 => Ok(()),
        404 if name != ARCHIVE => Err(unsigned()),
        code => Err(format!("GitHub answered {code}")),
    };
    // The signature first: 35 MB are not worth fetching from a release that will be refused.
    get(LIST)?;
    get(SIGNATURE)?;
    let list = signed_list(dir, key, tag)?;
    get(ARCHIVE)?;
    say(cinder_ui::i18n::text("Unpacking…"));
    let (archive, into) = (dir.join(ARCHIVE), dir.to_string_lossy());
    busybox(&[
        "tar",
        "-xzf",
        &archive.to_string_lossy(),
        "-C",
        &into,
        channel,
    ])
    .map_err(damaged)?;
    let _ = std::fs::remove_file(&archive);
    say(cinder_ui::i18n::text("Checking the download…"));
    // The list decides what is installed, not the archive: a file it does not name is never moved,
    // and one it names that is missing or different stops the update.
    let folder = format!("cinder-home/dist/{channel}/");
    let mut files = Vec::new();
    for name in list
        .lines()
        .filter_map(|l| l.split_once(&folder).map(|(_, n)| n))
    {
        let Some(dest) = stage_name(name, w1) else {
            continue;
        };
        let path = dir.join(channel).join(name);
        let got = busybox(&["sha256sum", &path.to_string_lossy()]).map_err(damaged)?;
        let want = sum_for(&list, &format!("{folder}{name}"));
        if want.is_none() || got.split_whitespace().next() != want {
            return Err(damaged(()));
        }
        files.push((name.to_string(), dest));
    }
    if !files.iter().any(|(_, dest)| dest == PACKAGE) {
        return Err("This release has no package for this player".into());
    }
    // The package goes last: if a move fails, the drive holds no package beside half its files.
    files.sort_by_key(|(_, dest)| dest == PACKAGE);
    Ok(files)
}

/// Move the checked files (name in `from`, name on `drive`) into place, the package last.
fn place(from: &Path, drive: &Path, files: Vec<(String, String)>) -> Result<(), String> {
    // An older package must not lie there while its files are replaced: it would install a mix.
    match std::fs::remove_file(drive.join(PACKAGE)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err("Cannot remove the old package".into());
        }
        _ => {}
    }
    for (name, dest) in files {
        let to = drive.join(&dest);
        let _ = std::fs::remove_file(&to);
        std::fs::rename(from.join(&name), &to).map_err(|_| format!("Cannot place {dest}"))?;
    }
    Ok(())
}

/// The install's choices. Without them the install script takes its defaults, which takes Wi-Fi
/// (and with it the next update), the languages and the other ticked options off the player.
fn choices(path: &str) -> Result<String, String> {
    let conf = std::fs::read_to_string(path).unwrap_or_default();
    if !conf.lines().any(|l| l.starts_with("CINDER_")) {
        return Err(cinder_ui::i18n::text(
            "cinder_components.conf is missing: update from a computer this time",
        )
        .to_string());
    }
    Ok(conf)
}

/// Download release `tag`, check it, and stage it on the drive. `say` gets each step for the page.
/// On Ok the drive holds NW_WM_FW.UPG and every file it installs; nothing has been flashed yet.
pub fn update_stage(tag: &str, w1: bool, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let conf = choices(COMPONENTS)?;
    let channel = match component(&conf, "CINDER_CHANNEL").as_deref() {
        Some("dev") => "dev",
        _ => "stable",
    };
    // The archive (35 MB), one channel unpacked, and its files moved: 150 MB is plenty.
    let free_mb = {
        let path = std::ffi::CString::new("/contents").unwrap();
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(path.as_ptr(), &mut st) } != 0 {
            return Err("Cannot read the free space".into());
        }
        st.f_bavail as u64 * st.f_frsize as u64 / (1 << 20)
    };
    if free_mb < 150 {
        return Err("Needs 150 MB free on the player".into());
    }
    let _ = std::fs::remove_dir_all(UPDATE_DIR);
    std::fs::create_dir_all(UPDATE_DIR).map_err(|_| "Cannot write to the drive")?;
    let dir = Path::new(UPDATE_DIR);
    let done = fetch(
        dir,
        KEY,
        (tag, channel, w1),
        &|name, to| download(tag, name, to),
        say,
    )
    .and_then(|files| place(&dir.join(channel), Path::new("/contents"), files));
    let _ = std::fs::remove_dir_all(UPDATE_DIR);
    done?;
    // The low-latency USB DAC module comes from its own project's release: the one installed now
    // is that file, and the install script takes it only if its SHA-256 is the pinned one.
    // ponytail: an update that pins a newer module drops it until a PC install fetches that one.
    if component(&conf, "CINDER_LLUSBDAC").as_deref() == Some("1") {
        let _ = std::fs::copy(
            "/system/vendor/cinder/lib/modules/llusbdac.ko",
            "/contents/llusbdac.ko",
        );
    }
    Ok(())
}

fn download(tag: &str, name: &str, to: &Path) -> Result<u32, String> {
    let (to, url) = (to.to_string_lossy(), format!("{RELEASES}/{tag}/{name}"));
    let ua = "User-Agent: Cinder";
    run_curl(&["-L", "-H", ua, "--max-time", "1800", "-o", &to, &url]).map(|(code, _)| code)
}

#[cfg(test)]
mod tests;
