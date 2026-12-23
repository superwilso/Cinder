//! Over Wi-Fi: send finished plays to ListenBrainz, and ask GitHub whether a newer Cinder is out.
//! Both opt-in (Settings ▸ Wi-Fi), both off unless switched on.
//!
//! The network is curl, from the Wi-Fi install option (`/system/vendor/cinder/wifi/curl`, with
//! Mozilla's CA list beside it). cinder-home may open sockets itself — the kernel's paranoid
//! networking lets group 3003 (inet) through, and appmgr starts it in that group — so curl runs as
//! cinder-home's own user and the setuid helper is not involved.
//!
//! Everything that decides WHAT is sent is pure and tested here: which log lines count, the UTC
//! time of each, the JSON, and the version comparison. Only [`run_curl`] touches the network, and
//! these run on the shell's Wi-Fi worker thread, never the render thread.

use std::path::Path;
use std::process::Command;

/// Every byte outside the unreserved set and `/` as `%XX`, for hrefs.
pub fn pct_encode(s: &str) -> String {
    let mut o = String::new();
    for &c in s.as_bytes() {
        if c.is_ascii_alphanumeric() || b"-._~/".contains(&c) {
            o.push(c as char);
        } else {
            o.push_str(&format!("%{c:02X}"));
        }
    }
    o
}

pub const WIFI_DIR: &str = "/system/vendor/cinder/wifi";
/// The user's ListenBrainz token (listenbrainz.org/settings), one line, put on the drive by them.
const LB_TOKEN: &str = "/contents/cinder_listenbrainz.txt";
/// The newest `listened_at` (log time, before the zone is taken off) already sent. Beside the log,
/// so a log cleared by an uploader on the computer does not resend what came before it.
pub const LB_STATE: &str = "/contents/.scrobbler.log.listenbrainz";
const LB_URL: &str = "https://api.listenbrainz.org/1/submit-listens";
/// The Last.fm session Flint puts on the drive (`flint scrobble --player-sends`), in Flint's own
/// `lastfm.conf` format, and the newest log time sent, which Flint reads so it never sends a play
/// twice (flint-core `lastfm_sync::PLAYER_MARK`).
const LF_CREDS: &str = "/contents/cinder_lastfm.txt";
pub const LF_STATE: &str = "/contents/.scrobbler.log.lastfm";
const LF_URL: &str = "https://ws.audioscrobbler.com/2.0/";
/// `track.scrobble` takes at most 50 plays.
const LF_BATCH: usize = 50;

/// The two account files. Tests keep them in a folder of their own.
fn account_file(path: &str) -> String {
    match std::env::var("CINDER_ACCOUNT_DIR") {
        Ok(dir) => format!("{dir}/{}", path.rsplit('/').next().unwrap_or(path)),
        Err(_) => path.to_string(),
    }
}
pub fn lb_token_path() -> String {
    account_file(LB_TOKEN)
}
pub fn lf_creds_path() -> String {
    account_file(LF_CREDS)
}
const LATEST_URL: &str = "https://api.github.com/repos/superwilso/Cinder/releases/latest";
/// ListenBrainz takes up to 1000 listens a request; 100 keeps each request small on a weak link.
const BATCH: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listen {
    /// The log's time: local wall time, as the player's clock holds it.
    pub log_ts: u64,
    pub artist: String,
    pub album: String,
    pub title: String,
    pub track_no: u32,
    pub length_s: u32,
}

/// The listened (`L`) lines of an Audioscrobbler/1.1 log newer than `after`, oldest first, at most
/// `max`. Comment lines, skipped (`S`) plays, lines without an artist or title, and a last line
/// still being written (no newline) are left out.
pub fn listens(log: &str, after: u64, max: usize) -> Vec<Listen> {
    let mut out: Vec<Listen> = Vec::new();
    let complete = match log.rfind('\n') {
        Some(i) => &log[..i],
        None => return out,
    };
    for line in complete.lines() {
        if line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 7 || f[5] != "L" {
            continue;
        }
        let Ok(ts) = f[6].trim().parse::<u64>() else {
            continue;
        };
        if ts <= after || f[0].trim().is_empty() || f[2].trim().is_empty() {
            continue;
        }
        out.push(Listen {
            log_ts: ts,
            artist: f[0].trim().to_string(),
            album: f[1].trim().to_string(),
            title: f[2].trim().to_string(),
            track_no: f[3].trim().parse().unwrap_or(0),
            length_s: f[4].trim().parse().unwrap_or(0),
        });
    }
    out.sort_by_key(|l| l.log_ts);
    out.truncate(max);
    out
}

/// A JSON string literal (`cinder_ui::json`: the editor's module writes the same ones).
pub use cinder_ui::json::json_str;

/// The submit-listens body. `offset_s` is the player's clock minus UTC (what `cinder-wifi status`
/// reports as `utc_offset=`), taken off every time so ListenBrainz gets real UTC.
pub fn lb_json(ls: &[Listen], offset_s: i64, version: &str) -> String {
    let mut o = String::from("{\"listen_type\":\"import\",\"payload\":[");
    for (i, l) in ls.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let at = (l.log_ts as i64 - offset_s).max(0);
        o.push_str(&format!(
            "{{\"listened_at\":{at},\"track_metadata\":{{\"artist_name\":{},\"track_name\":{}",
            json_str(&l.artist),
            json_str(&l.title)
        ));
        if !l.album.is_empty() {
            o.push_str(&format!(",\"release_name\":{}", json_str(&l.album)));
        }
        o.push_str(&format!(
            ",\"additional_info\":{{\"media_player\":\"Cinder\",\"submission_client\":\"Cinder\",\"submission_client_version\":{}",
            json_str(version)
        ));
        if l.length_s > 0 {
            o.push_str(&format!(",\"duration\":{}", l.length_s));
        }
        if l.track_no > 0 {
            o.push_str(&format!(",\"tracknumber\":{}", l.track_no));
        }
        o.push_str("}}}");
    }
    o.push_str("]}");
    o
}

/// A ListenBrainz user token as the user pasted it: one line, letters, digits and dashes.
pub fn clean_token(raw: &str) -> Option<String> {
    let t = raw.lines().next().unwrap_or("").trim();
    (t.len() >= 8 && t.len() <= 64 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then(|| t.to_string())
}

/// `v0.3.23` / `0.3.23-rc1` → (0, 3, 23). Anything that is not three numbers is None.
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let core = s.trim().trim_start_matches('v');
    let core = core.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u32>().ok());
    let v = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(v)
}

/// The `tag_name` of GitHub's latest-release answer.
pub fn tag_name(body: &str) -> Option<String> {
    let i = body.find("\"tag_name\"")?;
    let rest = &body[i + 10..];
    let rest = &rest[rest.find('"')? + 1..];
    Some(rest[..rest.find('"')?].to_string())
}

/// Where a version sits among its own pre-releases: `-rcN` is N, a final release outranks every
/// candidate, and any other suffix (an edge build) ranks below them all.
fn pre_rank(s: &str) -> u32 {
    let core = s.trim().split('+').next().unwrap_or("");
    match core.split_once('-') {
        None => u32::MAX,
        Some((_, pre)) => pre
            .strip_prefix("rc")
            .and_then(|n| n.parse().ok())
            .unwrap_or(0),
    }
}

/// Newer than this build? `None` when the answer cannot be read. 0.4.1 is newer than 0.4.1-rc2:
/// without that, everyone who tested a candidate was told the final was the version they had.
pub fn newer(latest_tag: &str, running: &str) -> Option<bool> {
    let (l, r) = (parse_version(latest_tag)?, parse_version(running)?);
    Some((l, pre_rank(latest_tag)) > (r, pre_rank(running)))
}

/// What a curl exit code means to the person holding the player.
pub fn curl_error(code: i32) -> &'static str {
    match code {
        6 => "No internet: the name did not resolve",
        7 => "No internet: could not connect",
        28 => "No answer in 30 seconds",
        35 => "The server hung up; try again",
        60 => "The secure connection failed (is the clock right?)",
        _ => "No answer from the server",
    }
}

/// What a fetch asks the network with: curl's arguments in, (HTTP status, body) out. [`run_curl`] on
/// the player; a stand-in in tests, which must never reach the real network.
pub type Http<'a> = &'a dyn Fn(&[&str]) -> Result<(u32, String), String>;

/// Run curl with the CA list, a 30 s cap, and `args`. Returns (HTTP status, body).
pub fn run_curl(args: &[&str]) -> Result<(u32, String), String> {
    let curl = std::env::var("CINDER_CURL").unwrap_or_else(|_| format!("{WIFI_DIR}/curl"));
    if !Path::new(&curl).exists() {
        return Err("Wi-Fi is not installed".into());
    }
    // Exit 35 is a handshake that never finished, so nothing was sent and asking again is safe
    // (POSTs included). radio-browser.info resets about one handshake in three (11-08, on device).
    let mut tries = 0;
    let out = loop {
        let out = Command::new(&curl)
            // https only, redirects included: a redirect must not be able to drop the encryption.
            .args([
                "-sS",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--max-time",
                "30",
                "--cacert",
            ])
            .arg(format!("{WIFI_DIR}/cacert.pem"))
            .args(["-w", "\n%{http_code}"])
            .args(args)
            .output()
            .map_err(|e| format!("curl: {e}"))?;
        tries += 1;
        if out.status.code() != Some(35) || tries == 3 {
            break out;
        }
    };
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", text.as_str()));
    let code: u32 = code.trim().parse().unwrap_or(0);
    if code == 0 {
        return Err(curl_error(out.status.code().unwrap_or(-1)).into());
    }
    Ok((code, body.to_string()))
}

/// Send every listen not yet sent. Ok(n) = n sent (0 = nothing new); Err = why not, for the page.
pub fn lb_submit(log_path: &str, offset_s: i64, version: &str) -> Result<usize, String> {
    let token = std::fs::read_to_string(lb_token_path())
        .ok()
        .and_then(|t| clean_token(&t))
        .ok_or_else(|| "No token in cinder_listenbrainz.txt".to_string())?;
    let log = std::fs::read_to_string(log_path).unwrap_or_default();
    let mut after: u64 = std::fs::read_to_string(LB_STATE)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let tmp = private_tmp();
    let (hdr, body) = (format!("{tmp}/h"), format!("{tmp}/b"));
    let mut sent = 0;
    for _ in 0..20 {
        let batch = listens(&log, after, BATCH);
        let Some(last) = batch.last().map(|l| l.log_ts) else {
            break;
        };
        // The token goes in a file curl reads, not in argv, where any process could read it.
        std::fs::write(
            &hdr,
            format!("Authorization: Token {token}\nContent-Type: application/json\n"),
        )
        .map_err(|e| e.to_string())?;
        std::fs::write(&body, lb_json(&batch, offset_s, version)).map_err(|e| e.to_string())?;
        let r = run_curl(&[
            "-H",
            &format!("@{hdr}"),
            "--data-binary",
            &format!("@{body}"),
            LB_URL,
        ]);
        let _ = std::fs::remove_file(&hdr);
        if !matches!(r, Ok((200 | 400, _))) {
            let _ = std::fs::remove_file(&body);
        }
        match r? {
            (200, _) => {}
            (401, _) => return Err("ListenBrainz refused the token".into()),
            // A batch ListenBrainz will never take must not block every play after it.
            (400, _) => {}
            (code, _) => return Err(format!("ListenBrainz answered {code}")),
        }
        after = last;
        let _ = crate::write_atomic(LB_STATE, format!("{after}\n"));
        sent += batch.len();
    }
    let _ = std::fs::remove_file(&body);
    Ok(sent)
}

/// Where a secret goes for curl to read: a directory only cinder-home can open, never argv.
fn private_tmp() -> &'static str {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let tmp = "/tmp/cinder-lb";
    let _ = std::fs::DirBuilder::new().mode(0o700).create(tmp);
    let _ = std::fs::set_permissions(tmp, std::fs::Permissions::from_mode(0o700));
    tmp
}

// ── Last.fm, with the session Flint hands the player ─────────────────────────────────────────────

/// `api_key`, `api_secret` and `session_key` from Flint's file; None until all three are there.
pub fn lf_creds(body: &str) -> Option<(String, String, String)> {
    let get = |key: &str| {
        body.lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .find_map(|l| {
                let (k, v) = l.split_once('=')?;
                (k.trim() == key).then(|| v.trim().to_string())
            })
            .filter(|v| !v.is_empty())
    };
    Some((get("api_key")?, get("api_secret")?, get("session_key")?))
}

/// One `track.scrobble` call's parameters, unsigned. Times go out as UTC, as for ListenBrainz.
pub fn lf_params(ls: &[Listen], offset_s: i64, key: &str, sk: &str) -> Vec<(String, String)> {
    let mut p = vec![
        ("method".to_string(), "track.scrobble".to_string()),
        ("api_key".to_string(), key.to_string()),
        ("sk".to_string(), sk.to_string()),
    ];
    for (i, l) in ls.iter().enumerate() {
        p.push((format!("artist[{i}]"), l.artist.clone()));
        p.push((format!("track[{i}]"), l.title.clone()));
        let at = (l.log_ts as i64 - offset_s).max(0);
        p.push((format!("timestamp[{i}]"), at.to_string()));
        if !l.album.is_empty() {
            p.push((format!("album[{i}]"), l.album.clone()));
        }
        if l.track_no > 0 {
            p.push((format!("trackNumber[{i}]"), l.track_no.to_string()));
        }
        if l.length_s > 0 {
            p.push((format!("duration[{i}]"), l.length_s.to_string()));
        }
    }
    p
}

/// What Last.fm signs: every `name value`, sorted by name, then the secret (MD5'd by the caller).
pub fn lf_sign_base(params: &[(String, String)], secret: &str) -> String {
    let mut sorted: Vec<&(String, String)> = params.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut base: String = sorted.iter().map(|(k, v)| format!("{k}{v}")).collect();
    base.push_str(secret);
    base
}

/// MD5 by `cmd` (busybox md5sum on the player), fed on stdin so the secret is in no argv.
fn md5_hex(cmd: &[&str], data: &str) -> Result<String, String> {
    use std::io::Write;
    let mut child = Command::new(cmd[0])
        .args(&cmd[1..])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("md5sum: {e}"))?;
    child
        .stdin
        .take()
        .ok_or("md5sum: no stdin")?
        .write_all(data.as_bytes())
        .map_err(|e| format!("md5sum: {e}"))?;
    let out = child
        .wait_with_output()
        .map_err(|e| format!("md5sum: {e}"))?;
    let hex = String::from_utf8_lossy(&out.stdout);
    let hex = hex.split_whitespace().next().unwrap_or("");
    (hex.len() == 32)
        .then(|| hex.to_string())
        .ok_or_else(|| "md5sum failed".into())
}

/// The player's `md5sum`; tests name the computer's.
fn md5sum(data: &str) -> Result<String, String> {
    match std::env::var("CINDER_MD5SUM") {
        Ok(cmd) => md5_hex(&[&cmd], data),
        Err(_) => md5_hex(&[BUSYBOX, "md5sum"], data),
    }
}

/// application/x-www-form-urlencoded, byte by byte.
fn form(params: &[(String, String)]) -> String {
    let enc = |s: &str| pct_encode(s).replace('/', "%2F");
    params
        .iter()
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Last.fm's `"error": N`, if the answer is one.
fn lf_error(body: &str) -> Option<u32> {
    let rest = &body[body.find("\"error\"")? + 7..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    rest[..rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len())]
        .parse()
        .ok()
}

/// Send every play not yet sent to Last.fm, as [`lb_submit`] does for ListenBrainz.
pub fn lf_submit(log_path: &str, offset_s: i64) -> Result<usize, String> {
    let (key, secret, sk) = std::fs::read_to_string(lf_creds_path())
        .ok()
        .and_then(|b| lf_creds(&b))
        .ok_or("Last.fm: no session in cinder_lastfm.txt")?;
    let log = std::fs::read_to_string(log_path).unwrap_or_default();
    let mut after: u64 = std::fs::read_to_string(LF_STATE)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let body = format!("{}/lf", private_tmp());
    let mut sent = 0;
    for _ in 0..20 {
        let batch = listens(&log, after, LF_BATCH);
        let Some(last) = batch.last().map(|l| l.log_ts) else {
            break;
        };
        let mut p = lf_params(&batch, offset_s, &key, &sk);
        let sig = md5sum(&lf_sign_base(&p, &secret))?;
        p.push(("api_sig".into(), sig));
        p.push(("format".into(), "json".into()));
        std::fs::write(&body, form(&p)).map_err(|e| e.to_string())?;
        let r = run_curl(&["--data-binary", &format!("@{body}"), LF_URL]);
        let _ = std::fs::remove_file(&body);
        let (code, answer) = r?;
        match (code, lf_error(&answer)) {
            (200, None) => {}
            // Signed in no longer (revoked, or a new key): Flint has to hand it over again.
            (_, Some(4 | 9 | 10 | 14 | 26)) => return Err("Last.fm refused the sign-in".into()),
            (_, Some(11 | 16 | 29)) | (500.., _) => return Err("Last.fm is busy; later".into()),
            // A batch Last.fm will never take must not block every play after it.
            (_, Some(_)) => {}
            (code, None) => return Err(format!("Last.fm answered {code}")),
        }
        after = last;
        let _ = crate::write_atomic(LF_STATE, format!("{after}\n"));
        sent += batch.len();
    }
    Ok(sent)
}

// ── Last.fm sign-in from the phone remote ────────────────────────────────────────────────────────
//
// Flint's way, done by the player: the person's own API key and secret (last.fm/api/account/create),
// a token, "Yes, allow access" on last.fm in the phone's browser, then the session. The password is
// never typed anywhere but last.fm. The result is the file Flint would have written.

/// An API key or secret as Last.fm issues them: 32 hex digits.
pub fn lf_key_ok(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// One signed Last.fm call, answered in JSON.
fn lf_call(
    key: &str,
    secret: &str,
    method: &str,
    extra: &[(&str, &str)],
) -> Result<String, String> {
    let mut p = vec![
        ("api_key".to_string(), key.to_string()),
        ("method".to_string(), method.to_string()),
    ];
    p.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    let sig = md5sum(&lf_sign_base(&p, secret))?;
    p.push(("api_sig".into(), sig));
    p.push(("format".into(), "json".into()));
    let (_, body) = run_curl(&[&format!("{LF_URL}?{}", form(&p))])?;
    match lf_error(&body) {
        None => Ok(body),
        Some(14) => {
            Err("Not allowed yet: press \"Yes, allow access\" on last.fm, then try again".into())
        }
        Some(10 | 26) => Err("Last.fm does not know that API key".into()),
        Some(4 | 13) => Err("The API key and secret do not match".into()),
        Some(n) => Err(format!("Last.fm said no (error {n})")),
    }
}

/// A token to approve, and the page on last.fm that approves it.
pub fn lf_token(key: &str, secret: &str) -> Result<(String, String), String> {
    let body = lf_call(key, secret, "auth.getToken", &[])?;
    let token = json_field(&body, "token").ok_or("Last.fm sent no token")?;
    let url = format!("https://www.last.fm/api/auth/?api_key={key}&token={token}");
    Ok((token, url))
}

/// The approved token's session: (session key, user name).
pub fn lf_session(key: &str, secret: &str, token: &str) -> Result<(String, String), String> {
    let body = lf_call(key, secret, "auth.getSession", &[("token", token)])?;
    let sk = json_field(&body, "key").ok_or("Last.fm sent no session")?;
    Ok((sk, json_field(&body, "name").unwrap_or_default()))
}

/// The file Flint writes (flint-core `Credentials::render`), so either can read the other's.
pub fn lf_conf(key: &str, secret: &str, sk: &str, user: &str) -> String {
    format!(
        "# Flint's Last.fm credentials.\napi_key={key}\napi_secret={secret}\nsession_key={sk}\nusername={user}\n"
    )
}

/// Who `cinder_lastfm.txt` signs in as, or None.
pub fn lf_user() -> Option<String> {
    let body = std::fs::read_to_string(lf_creds_path()).ok()?;
    lf_creds(&body)?;
    let user = body
        .lines()
        .find_map(|l| l.trim().strip_prefix("username="))
        .unwrap_or("")
        .trim();
    Some(if user.is_empty() {
        "Last.fm".into()
    } else {
        user.to_string()
    })
}

/// Ask GitHub for the latest release. Ok(Some(tag)) when it is newer than `version`.
pub fn update_check(version: &str) -> Result<Option<String>, String> {
    Ok(latest_release(version)?.map(|(tag, _)| tag))
}

/// The size in bytes the release JSON gives asset `name` (0 when it is not there). The asset's
/// `"size"` follows its `"name"` inside the same object; the nested uploader has none.
pub fn asset_size(body: &str, name: &str) -> u64 {
    let Some(i) = body.find(&format!("\"name\":\"{name}\"")) else {
        return 0;
    };
    let rest = &body[i..];
    let end = rest.find("\"browser_download_url\"").unwrap_or(rest.len());
    let Some(j) = rest[..end].find("\"size\":") else {
        return 0;
    };
    let digits: String = rest[j + 7..]
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap_or(0)
}

/// [`update_check`] with the size of the release's payload in bytes (0 = not given).
pub fn latest_release(version: &str) -> Result<Option<(String, u64)>, String> {
    let ua = format!("User-Agent: Cinder/{version}");
    let (code, body) = run_curl(&[
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        &ua,
        LATEST_URL,
    ])?;
    if code != 200 {
        return Err(format!("GitHub answered {code}"));
    }
    let tag = tag_name(&body).ok_or("no release found")?;
    match newer(&tag, version) {
        Some(true) => {
            let size = asset_size(&body, "cinder-payload.tar.gz");
            Ok(Some((tag, size)))
        }
        Some(false) => Ok(None),
        None => Err(format!("cannot read the release name {tag}")),
    }
}

// ── Install an update over Wi-Fi (Settings ▸ Wi-Fi ▸ Install update) ─────────────────────────────
//
// What the PC installer does, done by the player: the release's cinder-payload.tar.gz (both
// channels, every file) is downloaded, checked against the release's SHA256SUMS, and the installed
// channel's files are put at the top of the drive under the names the installer gives them. The
// player's own cinder_components.conf stays as it is, so the update keeps every choice. The
// caller then has cinder-power set Sony's update flag and restart; Sony's updater runs the .UPG
// exactly as after a PC install.

const UPDATE_DIR: &str = "/contents/.cinder-update";
const RELEASES: &str = "https://github.com/superwilso/Cinder/releases/download";
const BUSYBOX: &str = "/system/xbin/busybox";
const COMPONENTS: &str = "/contents/cinder_components.conf";

/// The name a payload file goes to the drive under, as installer/build.rs stages it; None = not
/// staged (the other key's package, the uninstall packages, the PC's own copy of the choices,
/// files from older builds). `w1`: the player runs Walkman One, whose updater takes only the
/// nw-wm1a package.
pub fn stage_name(file: &str, w1: bool) -> Option<String> {
    match file {
        "cinder_home_install.upg" => (!w1).then(|| "NW_WM_FW.UPG".into()),
        "cinder_home_install.nw-wm1a.upg" => w1.then(|| "NW_WM_FW.UPG".into()),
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

/// The hash SHA256SUMS gives `name`.
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (h, n) = l.split_once(char::is_whitespace)?;
        (n.trim().trim_start_matches('*') == name && h.len() == 64).then(|| h.to_lowercase())
    })
}

fn busybox(args: &[&str]) -> Result<String, String> {
    let out = Command::new(BUSYBOX)
        .args(args)
        .output()
        .map_err(|e| format!("{}: {e}", args[0]))?;
    if !out.status.success() {
        return Err(format!("{} failed", args[0]));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Download release `tag`, check it, and stage it on the drive. `say` gets each step for the page.
/// On Ok the drive holds NW_WM_FW.UPG and every file it installs; nothing has been flashed yet.
pub fn update_stage(tag: &str, w1: bool, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let conf = std::fs::read_to_string(COMPONENTS).unwrap_or_default();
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
    let ua = "User-Agent: Cinder";
    say(&cinder_ui::ui_format!("Downloading Cinder {}…", tag));
    let (code, sums) = run_curl(&["-L", "-H", ua, &format!("{RELEASES}/{tag}/SHA256SUMS")])?;
    let want = (code == 200)
        .then(|| sum_for(&sums, "cinder-payload.tar.gz"))
        .flatten()
        .ok_or_else(|| format!("No checksums in release {tag}"))?;
    let archive = format!("{UPDATE_DIR}/payload.tar.gz");
    let (code, _) = run_curl(&[
        "-L",
        "-H",
        ua,
        "--max-time",
        "1800",
        "-o",
        &archive,
        &format!("{RELEASES}/{tag}/cinder-payload.tar.gz"),
    ])?;
    if code != 200 {
        return Err(format!("GitHub answered {code}"));
    }
    say(cinder_ui::i18n::text("Checking the download…"));
    let got = busybox(&["sha256sum", &archive])?;
    if got.split_whitespace().next() != Some(want.as_str()) {
        return Err("The download is damaged; try again".into());
    }
    say(cinder_ui::i18n::text("Unpacking…"));
    busybox(&["tar", "-xzf", &archive, "-C", UPDATE_DIR, channel])?;
    let _ = std::fs::remove_file(&archive);
    let from = format!("{UPDATE_DIR}/{channel}");
    let files = std::fs::read_dir(&from).map_err(|_| "The download has no files")?;
    let mut upg = false;
    for f in files.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        let Some(dest) = stage_name(&name, w1) else {
            continue;
        };
        let to = format!("/contents/{dest}");
        let _ = std::fs::remove_file(&to);
        std::fs::rename(f.path(), &to).map_err(|_| format!("Cannot place {dest}"))?;
        upg |= dest == "NW_WM_FW.UPG";
    }
    // The low-latency USB DAC module comes from its own project's release: the one installed now
    // is that file, and the install script takes it only if its SHA-256 is the pinned one.
    // ponytail: an update that pins a newer module drops it until a PC install fetches that one.
    if component(&conf, "CINDER_LLUSBDAC").as_deref() == Some("1") {
        let _ = std::fs::copy(
            "/system/vendor/cinder/lib/modules/llusbdac.ko",
            "/contents/llusbdac.ko",
        );
    }
    let _ = std::fs::remove_dir_all(UPDATE_DIR);
    if !upg {
        return Err("This release has no package for this player".into());
    }
    Ok(())
}

// ── Lyrics from LRCLIB (lrclib.net: free, no account, synced lyrics) ─────────────────────────────

/// A JSON string field's value (`null` and absent are None), unescaped. Enough JSON for LRCLIB's
/// flat answer; nested answers go through [`Json`].
pub fn json_field(body: &str, key: &str) -> Option<String> {
    let k = format!("\"{key}\"");
    let mut rest = &body[body.find(&k)? + k.len()..];
    rest = rest.trim_start().strip_prefix(':')?.trim_start();
    read_str(&mut rest.strip_prefix('"')?.chars())
}

/// The rest of a JSON string, after its opening quote, unescaped (\uXXXX and surrogate pairs too).
/// Leaves `it` just past the closing quote; None when the string never closes.
pub(crate) fn read_str<I: Iterator<Item = char>>(it: &mut I) -> Option<String> {
    let mut out = String::new();
    while let Some(c) = it.next() {
        match c {
            '"' => return Some(out),
            '\\' => match it.next()? {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'u' => {
                    let hex: String = it.by_ref().take(4).collect();
                    let mut cp = u32::from_str_radix(&hex, 16).ok()?;
                    if (0xD800..0xDC00).contains(&cp) {
                        // A surrogate pair: the low half follows as \uXXXX.
                        let lo: String = it.by_ref().skip(2).take(4).collect();
                        let lo = u32::from_str_radix(&lo, 16).ok()?;
                        cp = 0x10000 + ((cp - 0xD800) << 10) + (lo.wrapping_sub(0xDC00) & 0x3FF);
                    }
                    out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
    None
}

/// A JSON value: enough of a reader for MusicBrainz's nested answers, with no dependency.
#[derive(Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    /// None for anything that is not one whole JSON value (or nests deeper than 64).
    pub fn parse(text: &str) -> Option<Json> {
        let mut it = text.chars().peekable();
        let v = Self::value(&mut it, 0)?;
        Self::ws(&mut it);
        it.next().is_none().then_some(v)
    }
    fn ws(it: &mut std::iter::Peekable<std::str::Chars>) {
        while it.peek().is_some_and(|c| c.is_whitespace()) {
            it.next();
        }
    }
    fn value(it: &mut std::iter::Peekable<std::str::Chars>, depth: u32) -> Option<Json> {
        if depth > 64 {
            return None;
        }
        Self::ws(it);
        match *it.peek()? {
            '"' => {
                it.next();
                read_str(it).map(Json::Str)
            }
            open @ ('{' | '[') => {
                it.next();
                let close = if open == '{' { '}' } else { ']' };
                let (mut obj, mut arr) = (Vec::new(), Vec::new());
                Self::ws(it);
                if it.peek() == Some(&close) {
                    it.next();
                } else {
                    loop {
                        Self::ws(it);
                        if open == '{' {
                            if it.next()? != '"' {
                                return None;
                            }
                            let k = read_str(it)?;
                            Self::ws(it);
                            if it.next()? != ':' {
                                return None;
                            }
                            obj.push((k, Self::value(it, depth + 1)?));
                        } else {
                            arr.push(Self::value(it, depth + 1)?);
                        }
                        Self::ws(it);
                        match it.next()? {
                            ',' => continue,
                            c if c == close => break,
                            _ => return None,
                        }
                    }
                }
                Some(if open == '{' {
                    Json::Obj(obj)
                } else {
                    Json::Arr(arr)
                })
            }
            _ => {
                let mut w = String::new();
                while let Some(&c) = it.peek() {
                    if !(c.is_ascii_alphanumeric() || "+-.".contains(c)) {
                        break;
                    }
                    w.push(c);
                    it.next();
                }
                match w.as_str() {
                    "null" => Some(Json::Null),
                    "true" => Some(Json::Bool(true)),
                    "false" => Some(Json::Bool(false)),
                    _ => w.parse().ok().map(Json::Num),
                }
            }
        }
    }
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(o) => o.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn num(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }
    /// The items of an array; none for anything else.
    pub fn items(&self) -> &[Json] {
        match self {
            Json::Arr(a) => a,
            _ => &[],
        }
    }
}

/// `/a/b/Song.flac` -> `/a/b/Song.lrc`, the sidecar lyrics.rs reads first.
pub fn lrc_path(track: &str) -> String {
    let dot = track
        .rfind('.')
        .filter(|&d| d > track.rfind('/').map_or(0, |s| s + 1));
    format!("{}.lrc", &track[..dot.unwrap_or(track.len())])
}

/// The .lrc to write from LRCLIB's answer: the synced lyrics when it has them, else the plain
/// ones; None for an instrumental or an answer without words.
pub fn lrc_from_answer(body: &str) -> Option<String> {
    if body.contains("\"instrumental\":true") {
        return None;
    }
    let text = json_field(body, "syncedLyrics")
        .filter(|t| !t.trim().is_empty())
        .or_else(|| json_field(body, "plainLyrics"))
        .filter(|t| !t.trim().is_empty())?;
    // The .lrc keeps Unix line ends, whatever the uploader's were.
    let text = text.replace('\r', "");
    Some(format!("[re:LRCLIB via Cinder]\n{}\n", text.trim_end()))
}

/// Write `body` to `dest` through a `.part` file, and only if nobody has made `dest` meanwhile: a
/// file the listener put beside the music is never replaced. Ok(false) = `dest` already exists.
// ponytail: exists-then-rename is not atomic against a writer in the same instant (FAT has no
// no-clobber link); the window is a few microseconds on a file only this thread makes.
fn write_new(dest: &str, part: &str, body: &[u8]) -> Result<bool, String> {
    if Path::new(dest).exists() {
        return Ok(false);
    }
    let put = std::fs::File::create(part)
        .and_then(|mut f| std::io::Write::write_all(&mut f, body).and_then(|_| f.sync_all()))
        .and_then(|_| std::fs::rename(part, dest));
    if put.is_err() {
        let _ = std::fs::remove_file(part);
    }
    put.map(|_| true)
        .map_err(|e| format!("cannot write {dest}: {e}"))
}

/// Look the song up on LRCLIB and write its .lrc beside it. Ok(true) = written, Ok(false) = LRCLIB
/// has none, or the song already has an .lrc (no request is made then); remember either.
pub fn fetch_lyrics_with(
    http: Http,
    track: &str,
    artist: &str,
    title: &str,
    album: &str,
    length_s: u32,
    version: &str,
) -> Result<bool, String> {
    let dest = lrc_path(track);
    if Path::new(&dest).exists() {
        return Ok(false);
    }
    let part = format!("{}/.cinder-lyrics.part", parent_dir(track));
    let save = |lrc: String| write_new(&dest, &part, lrc.as_bytes());
    let ua = format!("User-Agent: Cinder/{version} (https://github.com/superwilso/Cinder)");
    let mut args: Vec<String> = vec!["-H".into(), ua.clone(), "--get".into()];
    for (k, v) in [
        ("artist_name", artist),
        ("track_name", title),
        ("album_name", album),
    ] {
        if !v.is_empty() {
            args.push("--data-urlencode".into());
            args.push(format!("{k}={v}"));
        }
    }
    if length_s > 0 {
        args.push("--data-urlencode".into());
        args.push(format!("duration={length_s}"));
    }
    args.push("https://lrclib.net/api/get".into());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, body) = http(&refs)?;
    match code {
        200 => match lrc_from_answer(&body) {
            Some(lrc) => save(lrc),
            None => Ok(false),
        },
        // The exact lookup wants the album and the length to match; the search does not. Its first
        // hit is the best match LRCLIB has for the artist and title.
        404 => {
            let a = format!("artist_name={artist}");
            let t = format!("track_name={title}");
            let (code, body) = http(&[
                "-H",
                &ua,
                "--get",
                "--data-urlencode",
                &a,
                "--data-urlencode",
                &t,
                "https://lrclib.net/api/search",
            ])?;
            match (code, lrc_from_answer(&body)) {
                (200, Some(lrc)) => save(lrc),
                (200, None) => Ok(false),
                (c, _) => Err(format!("LRCLIB answered {c}")),
            }
        }
        c => Err(format!("LRCLIB answered {c}")),
    }
}

/// The folder a file is in ("." for a bare name).
fn parent_dir(path: &str) -> &str {
    path.rsplit_once('/').map_or(".", |(d, _)| d)
}

// ── Album art from the Cover Art Archive (MusicBrainz finds the album; both free, no account) ──

/// "The Dark Side of the Moon (2011 Remaster)" -> "The Dark Side of the Moon": a trailing (…) or
/// […] edition note off, as often as there is one.
pub fn bare_title(s: &str) -> &str {
    let mut t = s.trim();
    while t.ends_with(')') || t.ends_with(']') {
        match t.rfind(['(', '[']) {
            Some(i) if i > 0 => t = t[..i].trim_end(),
            _ => break,
        }
    }
    t
}

/// Two titles are the same album when their letters and digits are, ignoring case, edition notes
/// and a leading "The".
fn title_key(s: &str) -> String {
    let low = bare_title(s).to_lowercase();
    let low = low.strip_prefix("the ").unwrap_or(&low);
    low.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The MusicBrainz search for an album: both names as phrases (Lucene: `\` and `"` escaped).
pub fn mb_query(artist: &str, album: &str) -> String {
    let q = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "releasegroup:\"{}\" AND artist:\"{}\"",
        q(bare_title(album)),
        q(artist)
    )
}

/// From a MusicBrainz release-group search, the album's id: its title must be the album's and its
/// score 90 or more, and a plain album (no secondary type) wins over a compilation, live record or
/// a fan release with the same name — MusicBrainz scored "Dark Side of the Moon [RESTORED]", a
/// compilation, as high as the album itself (2026-11-05).
pub fn mb_pick(body: &str, album: &str) -> Option<String> {
    let want = title_key(album);
    if want.is_empty() {
        return None;
    }
    let v = Json::parse(body)?;
    let mut best: Option<(bool, &str)> = None;
    for g in v.get("release-groups")?.items() {
        let (Some(id), Some(title)) = (
            g.get("id").and_then(Json::str),
            g.get("title").and_then(Json::str),
        ) else {
            continue;
        };
        let uuid = id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        if !uuid
            || g.get("score").and_then(Json::num).unwrap_or(0.0) < 90.0
            || title_key(title) != want
        {
            continue;
        }
        let plain = g
            .get("secondary-types")
            .is_none_or(|t| t.items().is_empty());
        if best.is_none_or(|(was_plain, _)| plain && !was_plain) {
            best = Some((plain, id));
        }
    }
    best.map(|(_, id)| id.to_string())
}

/// "jpg" or "png" from a file's first bytes; None for anything else (an error page).
pub fn image_ext(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if head.starts_with(b"\x89PNG") {
        Some("png")
    } else {
        None
    }
}

/// Find the album on MusicBrainz and write its front cover (500 px) from the Cover Art Archive as
/// `cover.jpg` (or .png) in `dir`. Ok(true) = written, Ok(false) = none to be had (remember the miss).
/// A folder that already has a front cover (any name
/// `art_load::pick_folder_image` accepts) is left alone, with no request.
pub fn fetch_cover_with(
    http: Http,
    dir: &str,
    artist: &str,
    album: &str,
    version: &str,
) -> Result<bool, String> {
    let names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok()?.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    if crate::art_load::pick_folder_image(&names).is_some() {
        return Ok(false);
    }
    let ua = format!("User-Agent: Cinder/{version} ( https://github.com/superwilso/Cinder )");
    let query = format!("query={}", mb_query(artist, album));
    // MusicBrainz sheds load with 503: half of the player's searches on 11-08, even 3 s apart.
    // This runs on its own thread, once per album, so waiting and asking again costs nothing.
    let mut tries = 0;
    let (code, body) = loop {
        let got = http(&[
            "-H",
            &ua,
            "--get",
            "--data-urlencode",
            &query,
            "--data-urlencode",
            "fmt=json",
            "--data-urlencode",
            "limit=10",
            "https://musicbrainz.org/ws/2/release-group/",
        ])?;
        tries += 1;
        if got.0 != 503 || tries == 5 {
            break got;
        }
        std::thread::sleep(std::time::Duration::from_secs(2 * tries));
    };
    if code != 200 {
        return Err(format!("MusicBrainz answered {code}"));
    }
    let Some(id) = mb_pick(&body, album) else {
        return Ok(false);
    };
    let part = format!("{dir}/.cinder-cover.part");
    let url = format!("https://coverartarchive.org/release-group/{id}/front-500");
    let got = http(&[
        "-H",
        &ua,
        "-L",
        "--max-filesize",
        "4000000",
        "-o",
        &part,
        &url,
    ]);
    let out = got.and_then(|(code, _)| match code {
        404 => Ok(false),
        200 => {
            let head: Vec<u8> = std::fs::read(&part)
                .unwrap_or_default()
                .into_iter()
                .take(8)
                .collect();
            let ext = image_ext(&head).ok_or("the cover is not an image")?;
            // Moved, not copied over: a cover.* that appeared meanwhile is the listener's.
            let dest = format!("{dir}/cover.{ext}");
            if Path::new(&dest).exists() {
                return Ok(false);
            }
            std::fs::rename(&part, dest).map_err(|_| "cannot write the cover")?;
            Ok(true)
        }
        c => Err(format!("the Cover Art Archive answered {c}")),
    });
    let _ = std::fs::remove_file(&part);
    out
}

// ── Internet radio ▸ FIND: radio-browser.info (free, no account, community-kept) ─────────────────

const RADIO_BROWSER: &str = "https://all.api.radio-browser.info/json/stations/search";

/// The stations in a radio-browser.info answer that this player can play: MP3, AAC and AAC+
/// streams, and HLS (which it lists as "UNKNOWN" more often than not, and is AAC on the stations
/// that use it); Ogg, FLAC and Opus are left out. Most-listened first, as asked; one per stream.
pub fn parse_radio_browser(body: &str) -> Vec<cinder_ui::netradio::Found> {
    let Some(v) = Json::parse(body) else {
        return Vec::new();
    };
    let mut out: Vec<cinder_ui::netradio::Found> = Vec::new();
    for st in v.items() {
        let text = |k: &str| {
            st.get(k)
                .and_then(Json::str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let url = Some(text("url_resolved"))
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| text("url"));
        let codec = text("codec").to_ascii_uppercase();
        let hls = st.get("hls").and_then(Json::num) == Some(1.0) || url.contains(".m3u8");
        let playable = hls || codec == "MP3" || codec == "AAC" || codec == "AAC+";
        let ok_url = (url.starts_with("http://") || url.starts_with("https://"))
            && url.len() <= 512
            && url.chars().all(|c| c.is_ascii_graphic());
        let name: String = text("name")
            .chars()
            .filter(|c| !c.is_control() && *c != '|')
            .take(60)
            .collect();
        if !playable || !ok_url || name.trim().is_empty() || out.iter().any(|f| f.url == url) {
            continue;
        }
        let kind = if hls {
            "HLS".to_string()
        } else {
            codec.clone()
        };
        let rate = st
            .get("bitrate")
            .and_then(Json::num)
            .filter(|b| *b > 0.0)
            .map(|b| format!(" {b}"))
            .unwrap_or_default();
        let mut sub = format!("{kind}{rate}");
        let cc = text("countrycode");
        if !cc.is_empty() {
            sub.push_str(&format!(" · {cc}"));
        }
        let tags = text("tags");
        if let Some(tag) = tags.split(',').map(str::trim).find(|t| {
            !t.is_empty() && !t.eq_ignore_ascii_case(&codec) && !t.eq_ignore_ascii_case("m3u8")
        }) {
            sub.push_str(&format!(" · {}", tag.chars().take(24).collect::<String>()));
        }
        out.push(cinder_ui::netradio::Found {
            name: name.trim().to_string(),
            url,
            sub,
        });
        if out.len() == 30 {
            break;
        }
    }
    out
}

/// Keep a station at the end of the file `path` (`cinder_radio.txt`), unless its link is there; the
/// file's text as it is then. A file that cannot be read is an error, never an empty one: writing
/// would wipe the user's list.
pub fn keep_station(path: &Path, name: &str, url: &str) -> std::io::Result<String> {
    let text = match std::fs::read(path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let Some(more) = cinder_ui::netradio::with_station(&text, name, url) else {
        return Ok(text);
    };
    crate::write_atomic(path, &more)?;
    Ok(more)
}

/// Search radio-browser.info by station name, and by genre too when the names find few.
pub fn radio_search(query: &str, version: &str) -> Result<Vec<cinder_ui::netradio::Found>, String> {
    let ua = format!("User-Agent: Cinder/{version}");
    let ask = |field: &str| -> Result<Vec<cinder_ui::netradio::Found>, String> {
        let q = format!("{field}={query}");
        let (code, body) = run_curl(&[
            "-H",
            &ua,
            "--get",
            "--data-urlencode",
            &q,
            "--data-urlencode",
            "limit=60",
            "--data-urlencode",
            "hidebroken=true",
            "--data-urlencode",
            "order=clickcount",
            "--data-urlencode",
            "reverse=true",
            RADIO_BROWSER,
        ])?;
        if code != 200 {
            return Err(format!("radio-browser.info answered {code}"));
        }
        Ok(parse_radio_browser(&body))
    };
    let mut found = ask("name")?;
    if found.len() < 10 {
        for f in ask("tag").unwrap_or_default() {
            if found.len() < 30 && !found.iter().any(|g| g.url == f.url) {
                found.push(f);
            }
        }
    }
    Ok(found)
}

/// When a Wi-Fi server last started or finished with a connection.
static USED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// A Wi-Fi server started, or finished with a connection: it was used just now.
pub fn used() {
    *USED.lock().unwrap() = Some(std::time::Instant::now());
}

/// Seconds since a Wi-Fi server was last used (`i32::MAX` = not this run).
pub fn quiet_s() -> i32 {
    USED.lock().unwrap().map_or(i32::MAX, |t| {
        t.elapsed().as_secs().min(i32::MAX as u64) as i32
    })
}

/// Is this player running Walkman One? It has `/system/etc/.mod`, the tree its boot script
/// re-applies on every boot (`analysis/RE_walkmanone_extract.md`); `install_cinderhome.sh` uses the
/// same marker, so the install log and the screen never disagree. Until 2026-11-02 this asked for
/// `/sbin/boot_complete.sh` and `/opt2`, and every stock player showed WALKMAN ONE: Sony's own 1.02
/// ramdisk ships a 111-byte boot_complete.sh, and /opt2 is a stock partition.
pub fn is_walkman_one(root: &std::path::Path) -> bool {
    root.join("system/etc/.mod").is_dir()
}

/// "WALKMAN ONE" or "SONY STOCK", for Device ▸ Base. Read once: it cannot change without a
/// reinstall.
pub fn base_firmware() -> &'static str {
    static BASE: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    BASE.get_or_init(|| {
        if is_walkman_one(std::path::Path::new("/")) {
            "WALKMAN ONE"
        } else {
            "SONY STOCK"
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeping_a_station_never_drops_the_others() {
        let p = std::env::temp_dir().join(format!("cinder-keep-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&p);
        keep_station(&p, "A", "http://a/1").unwrap();
        // A file saved by a PC in another encoding still keeps its stations.
        std::fs::write(&p, b"Caf\xe9 | http://a/1\n").unwrap();
        let t = keep_station(&p, "B", "http://b/2").unwrap();
        assert_eq!(cinder_ui::netradio::parse_stations(&t).len(), 2);
        assert_eq!(keep_station(&p, "B", "http://b/2").unwrap(), t);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), t);
        std::fs::remove_file(&p).unwrap();
    }

    /// Four stations as radio-browser.info sent them (2026-11-05, searches "jazz" and "fip"; the
    /// fields read, as they came).
    const RB: &str = r#"[{"name": "Jazz Radio Blues", "url": "http://jazzblues.ice.infomaniak.ch/jazzblues-high.mp3", "url_resolved": "http://jazzblues.ice.infomaniak.ch/jazzblues-high.mp3", "codec": "MP3", "bitrate": 128, "countrycode": "FR", "tags": "blues,jazz", "hls": 0, "lastcheckok": 1}, {"name": "Adroit Jazz Underground HD Opus", "url": "https://icecast.walmradio.com:8443/jazz_opus", "url_resolved": "https://icecast.walmradio.com:8443/jazz_opus", "codec": "OGG", "bitrate": 192, "countrycode": "US", "tags": "avant-garde,bebop,big band", "hls": 0, "lastcheckok": 1}, {"name": "FIP", "url": "http://icecast.radiofrance.fr/fip-hifi.aac", "url_resolved": "http://icecast.radiofrance.fr/fip-hifi.aac", "codec": "AAC", "bitrate": 192, "countrycode": "FR", "tags": "aac,music,public radio,radio france", "hls": 0, "lastcheckok": 1}, {"name": "FIP (no pub)", "url": "https://stream.radiofrance.fr/fip/fip_hifi.m3u8", "url_resolved": "https://stream.radiofrance.fr/fip/fip_hifi.m3u8", "codec": "UNKNOWN", "bitrate": 0, "countrycode": "FR", "tags": "eclectic,m3u8,public radio,radio france", "hls": 1, "lastcheckok": 1}]"#;

    #[test]
    fn radio_browser_answers_become_stations_this_player_plays() {
        let f = parse_radio_browser(RB);
        let names: Vec<&str> = f.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["Jazz Radio Blues", "FIP", "FIP (no pub)"],
            "the Ogg/Opus one is left out"
        );
        assert_eq!(f[0].sub, "MP3 128 · FR · blues");
        assert_eq!(
            f[1].sub, "AAC 192 · FR · music",
            "the codec is not repeated as a tag"
        );
        assert_eq!(
            f[2].sub, "HLS · FR · eclectic",
            "HLS though it says UNKNOWN"
        );
        assert_eq!(f[2].url, "https://stream.radiofrance.fr/fip/fip_hifi.m3u8");
        let dup = format!("[{0},{0}]", &RB[1..RB.find("}, ").unwrap() + 1]);
        assert_eq!(parse_radio_browser(&dup).len(), 1, "one per stream");
        let piped = RB.replace("Jazz Radio Blues", "Jazz | Blues");
        assert_eq!(
            parse_radio_browser(&piped)[0].name,
            "Jazz  Blues",
            "a | would split the station file's line"
        );
        assert!(parse_radio_browser("not json").is_empty());
    }

    #[test]
    fn json_reads_nested_answers() {
        let v =
            Json::parse(r#" {"a": [1, -2.5e1, true, null, {"b": "x\"yé"}], "c": {}, "d": []} "#)
                .unwrap();
        let a = v.get("a").unwrap().items();
        assert_eq!(a[0].num(), Some(1.0));
        assert_eq!(a[1].num(), Some(-25.0));
        assert_eq!(a[2], Json::Bool(true));
        assert_eq!(a[3], Json::Null);
        assert_eq!(a[4].get("b").and_then(Json::str), Some("x\"y\u{e9}"));
        assert_eq!(v.get("c"), Some(&Json::Obj(vec![])));
        assert!(v.get("d").unwrap().items().is_empty());
        for bad in ["", "{", "[1,]", r#"{"a" 1}"#, "[1] 2", "nul", r#""open"#] {
            assert_eq!(Json::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Json::parse(&"[".repeat(100)), None, "deep nesting refused");
    }

    /// The top of MusicBrainz's real answer for Pink Floyd's album (2026-11-05, trimmed to the
    /// fields read, the nesting kept): a fan compilation scores as high as the album.
    const MB_DSOTM: &str = r#"{"created":"2026-11-05T10:32:03.239Z","count":8,"offset":0,"release-groups":[
        {"id":"5dbefdbd-8bdc-4611-91e5-f0c0a2695612","score":100,"title":"Dark Side of the Moon [RESTORED]","primary-type":"Album","secondary-types":["Compilation"],"artist-credit":[{"name":"Pink Floyd","artist":{"id":"83d91898-7763-47d7-b03b-b92132375c47","name":"Pink Floyd","aliases":[{"name":"Pink Floid","locale":null,"primary":null}]}}]},
        {"id":"f5093c06-23e3-404f-aeaa-40f72885ee3a","score":100,"title":"The Dark Side of the Moon","primary-type":"Album","artist-credit":[{"name":"Pink Floyd","artist":{"id":"83d91898-7763-47d7-b03b-b92132375c47","name":"Pink Floyd"}}]},
        {"id":"ddb7c3c7-09b1-4bb3-bbcb-7c207cb2af06","score":95,"title":"The Dark Side of the Moon (demos)","primary-type":"Album","secondary-types":["Compilation","Demo"]},
        {"id":"2e4fb3a5-3e47-3e2a-bdd4-888944793e7c","score":92,"title":"The Dark Side of the Moon Live 1974","primary-type":"Album","secondary-types":["Live"]},
        {"id":"6cadcf33-98b6-3da1-b274-e3655bfb4361","score":88,"title":"Dark Side of the Moon: Limited Edition Trance Remix","primary-type":"Album","secondary-types":["Remix"]}]}"#;

    #[test]
    fn the_album_itself_not_a_compilation_of_the_same_name() {
        let album = "f5093c06-23e3-404f-aeaa-40f72885ee3a";
        for tag in [
            "Dark Side of the Moon",
            "The Dark Side of the Moon",
            "the dark side of the moon (2011 Remaster)",
            "The Dark Side Of The Moon [Remastered] (Deluxe)",
        ] {
            assert_eq!(mb_pick(MB_DSOTM, tag).as_deref(), Some(album), "{tag}");
        }
        assert_eq!(
            mb_pick(MB_DSOTM, "Wish You Were Here"),
            None,
            "no title match, no cover"
        );
        assert_eq!(
            mb_pick(MB_DSOTM, "(Live)"),
            None,
            "nothing left to match on"
        );
        let only_fan = MB_DSOTM.replace(
            "f5093c06-23e3-404f-aeaa-40f72885ee3a\",\"score\":100",
            "f5093c06-23e3-404f-aeaa-40f72885ee3a\",\"score\":80",
        );
        assert_eq!(
            mb_pick(&only_fan, "Dark Side of the Moon").as_deref(),
            Some("5dbefdbd-8bdc-4611-91e5-f0c0a2695612"),
            "with the album scored low, the same-titled compilation is the best there is"
        );
        let bad_id = MB_DSOTM.replace("f5093c06-23e3-404f-aeaa-40f72885ee3a", "../../x");
        assert_ne!(
            mb_pick(&bad_id, "The Dark Side of the Moon").as_deref(),
            Some("../../x"),
            "only a UUID reaches the URL"
        );
    }

    #[test]
    fn the_search_and_the_file_it_saves() {
        assert_eq!(
            mb_query(
                "Simon & Garfunkel",
                "Bridge Over \"Troubled\" Water (Remastered)"
            ),
            r#"releasegroup:"Bridge Over \"Troubled\" Water" AND artist:"Simon & Garfunkel""#
        );
        assert_eq!(
            bare_title("[Untitled]"),
            "[Untitled]",
            "a title that is all brackets stays"
        );
        assert_eq!(image_ext(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(image_ext(b"\x89PNG\r\n\x1a\n"), Some("png"));
        assert_eq!(image_ext(b"<html>"), None);
    }

    /// The scrobbler's own lines (scrobble::format_line) plus the shapes an uploader leaves.
    const LOG: &str = "#AUDIOSCROBBLER/1.1\n#TZ/UNKNOWN\n#CLIENT/Cinder\n\
        Massive Attack\tMezzanine\tTeardrop\t3\t330\tL\t1762300000\t\n\
        Burial\tUntrue\tArchangel\t2\t238\tS\t1762300400\t\n\
        Björk\t\tJóga \"live\"\t\t305\tL\t1762300800\t\n\
        \t\tNo artist\t1\t200\tL\t1762301000\t\n\
        Portishead\tDummy\tRoads\t10\t305\tL\t1762301200\t";

    #[test]
    fn only_finished_listens_newer_than_the_last_sent() {
        let l = listens(LOG, 0, 100);
        assert_eq!(
            l.len(),
            2,
            "skips, the artistless line and the unfinished last line are out"
        );
        assert_eq!(l[0].title, "Teardrop");
        assert_eq!((l[0].track_no, l[0].length_s), (3, 330));
        assert_eq!(l[1].artist, "Björk");
        assert_eq!(
            listens(LOG, 1762300000, 100).len(),
            1,
            "already sent is not sent again"
        );
        assert_eq!(listens(LOG, 0, 1).len(), 1, "batches are capped");
        assert!(listens("", 0, 10).is_empty());
    }

    #[test]
    fn the_json_is_utc_and_escaped() {
        let l = listens(LOG, 0, 100);
        let j = lb_json(&l, 3600, "0.3.22");
        assert!(
            j.starts_with("{\"listen_type\":\"import\",\"payload\":[{\"listened_at\":1762296400,")
        );
        assert!(j.contains("\"track_name\":\"Jóga \\\"live\\\"\""));
        assert!(j.contains("\"release_name\":\"Mezzanine\""));
        assert!(!j.contains("\"release_name\":\"\""), "no empty album");
        assert!(j.contains("\"tracknumber\":3") && j.contains("\"duration\":330"));
        assert_eq!(j.matches("listened_at").count(), 2);
        assert!(j.ends_with("}}}]}"));
        assert_eq!(json_str("a\tb"), "\"a\\u0009b\"");
    }

    #[test]
    fn tokens_and_versions() {
        assert_eq!(
            clean_token("  6a1c5e0e-7f1b-4c1d-9e4a-0a1b2c3d4e5f \r\nsecond line"),
            Some("6a1c5e0e-7f1b-4c1d-9e4a-0a1b2c3d4e5f".into())
        );
        assert_eq!(clean_token("short"), None);
        assert_eq!(clean_token("has space in it ok"), None);
        assert_eq!(parse_version("v0.3.23"), Some((0, 3, 23)));
        assert_eq!(parse_version("0.3.23-rc1"), Some((0, 3, 23)));
        assert_eq!(parse_version("edge"), None);
        assert_eq!(newer("v0.3.23", "0.3.22"), Some(true));
        assert_eq!(newer("v0.3.22", "0.3.22"), Some(false));
        assert_eq!(newer("v0.4.0", "0.3.22"), Some(true));
        assert_eq!(newer("v0.3.9", "0.3.22"), Some(false), "numbers, not text");
        assert_eq!(
            newer("v0.4.1", "0.4.1-rc2"),
            Some(true),
            "the final beats its candidates"
        );
        assert_eq!(newer("v0.4.1-rc2", "0.4.1-rc1"), Some(true));
        assert_eq!(
            newer("v0.4.1-rc2", "0.4.1"),
            Some(false),
            "a candidate never replaces its final"
        );
        assert_eq!(
            newer("v0.4.1-rc10", "0.4.1-rc9"),
            Some(true),
            "numbers, not text"
        );
        assert_eq!(newer("v0.4.0", "0.4.1-rc2"), Some(false));
        assert_eq!(newer("v0.4.1-rc1", "0.4.1-edge.3377295"), Some(true));
        let body =
            "{\n  \"url\": \"x\",\n  \"tag_name\": \"v0.3.23\",\n  \"name\": \"Cinder 0.3.23\"\n}";
        assert_eq!(tag_name(body).as_deref(), Some("v0.3.23"));
        assert_eq!(tag_name("{}"), None);
        assert!(
            curl_error(60).contains("clock"),
            "a certificate failure points at the clock"
        );
        assert!(curl_error(6).starts_with("No internet"));
        assert!(
            !curl_error(35).contains("clock"),
            "a reset handshake is the server's doing, not the clock's"
        );
    }

    /// The Last.fm call, against what Flint sends (flint-core lastfm.rs): signed over the sorted
    /// raw values plus the secret, MD5'd; the body form-encoded.
    #[test]
    fn a_last_fm_scrobble_is_signed_like_flints() {
        let conf = "# Flint's Last.fm credentials.\napi_key=KEY\napi_secret=SECRET\nsession_key=SK\nusername=you\n";
        assert_eq!(
            lf_conf("KEY", "SECRET", "SK", "you"),
            conf,
            "the file Flint writes"
        );
        assert!(lf_key_ok(&"a1".repeat(16)) && !lf_key_ok("a1") && !lf_key_ok(&"zz".repeat(16)));
        assert_eq!(
            json_field(
                r#"{"session":{"name":"you","key":"d58","subscriber":0}}"#,
                "key"
            )
            .as_deref(),
            Some("d58")
        );
        assert_eq!(
            json_field(r#"{"token": "abc"}"#, "token").as_deref(),
            Some("abc")
        );
        assert_eq!(json_field("{}", "token"), None);
        let (k, secret, sk) = lf_creds(conf).unwrap();
        assert_eq!(
            (k.as_str(), secret.as_str(), sk.as_str()),
            ("KEY", "SECRET", "SK")
        );
        assert_eq!(
            lf_creds("api_key=KEY\napi_secret=S\nsession_key=\n"),
            None,
            "not signed in"
        );
        let l = Listen {
            log_ts: 1_700_003_600,
            artist: "Sigur Rós".into(),
            album: String::new(),
            title: "Hoppípolla & co".into(),
            track_no: 3,
            length_s: 268,
        };
        let p = lf_params(std::slice::from_ref(&l), 3600, &k, &sk);
        assert_eq!(
            lf_sign_base(&p, &secret),
            "api_keyKEYartist[0]Sigur Rósduration[0]268methodtrack.scrobbleskSKtimestamp[0]1700000000trackNumber[0]3track[0]Hoppípolla & coSECRET",
            "byte order, as Flint sorts: 'N' before '['"
        );
        assert_eq!(
            form(&p[3..5]),
            "artist%5B0%5D=Sigur%20R%C3%B3s&track%5B0%5D=Hopp%C3%ADpolla%20%26%20co"
        );
        if let Ok(h) = md5_hex(&["md5sum"], "abc") {
            assert_eq!(h, "900150983cd24fb0d6963f7d28e17f72");
        }
        assert_eq!(
            lf_error(r#"{"error":9,"message":"Invalid session key"}"#),
            Some(9)
        );
        assert_eq!(
            lf_error(r#"{"scrobbles":{"@attr":{"accepted":1,"ignored":0}}}"#),
            None
        );
    }

    /// Every file installer/build.rs stages from dist/ goes to the drive under the same name here,
    /// so the player's update and the PC's install put down the same files.
    #[test]
    fn the_payload_size_comes_from_its_own_asset() {
        // The shape GitHub's releases/latest gives (trimmed): the uploader object sits between.
        let body = r#"{"tag_name":"v0.5.1","assets":[{"name":"SHA256SUMS","uploader":{"login":"x"},"size":512,"browser_download_url":"a"},{"name":"cinder-payload.tar.gz","label":null,"uploader":{"login":"x","id":1},"content_type":"application/gzip","size": 34567890,"browser_download_url":"b"}]}"#;
        assert_eq!(asset_size(body, "cinder-payload.tar.gz"), 34_567_890);
        assert_eq!(asset_size(body, "SHA256SUMS"), 512);
        assert_eq!(asset_size(body, "missing.tar.gz"), 0);
    }

    #[test]
    fn the_player_stages_what_the_installer_stages() {
        let build = include_str!("../../../installer/build.rs");
        let table = &build[build.find("const FILES").unwrap()..];
        let table = &table[..table.find("];").unwrap()];
        let text: String = table
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with("//"))
            .collect::<Vec<_>>()
            .join(" ")
            .replace("( \"", "(\""); // rustfmt splits long tuples over lines
        let mut seen = 0;
        for entry in text.split("(\"").skip(1) {
            // "dist/{ch}/FILE", "DEST", "OWNER", bool)
            let q: Vec<&str> = entry.split('"').collect();
            let Some(file) = q[0].strip_prefix("dist/{ch}/") else {
                continue; // deploy/ text, not a build output
            };
            let (dest, owner) = (q[2], q[4]);
            let w1 = owner == "fw:nw-wm1a";
            assert_eq!(stage_name(file, w1).as_deref(), Some(dest), "{file}");
            seen += 1;
        }
        assert!(seen >= 30, "read {seen} entries from build.rs");
        assert_eq!(stage_name("cinder_home_install.upg", true), None);
        assert_eq!(stage_name("cinder_home_install.nw-wm1a.upg", false), None);
        assert_eq!(stage_name("cinder_home_uninstall.upg", false), None);
        assert_eq!(
            stage_name("cinder_components.conf", false),
            None,
            "the player keeps its own"
        );
        assert_eq!(
            sum_for("abc  x\n99e3b092a3f5d76405b483ba10ae651f7c0a8f06b3aa3f6264c2cf673894b5b9  cinder-payload.tar.gz\n", "cinder-payload.tar.gz").as_deref(),
            Some("99e3b092a3f5d76405b483ba10ae651f7c0a8f06b3aa3f6264c2cf673894b5b9")
        );
        let conf =
            "CINDER_CHANNEL=stable\n# CINDER_LLUSBDAC=0\nCINDER_LLUSBDAC=1\nCINDER_CHANNEL=dev\n";
        assert_eq!(component(conf, "CINDER_CHANNEL").as_deref(), Some("dev"));
        assert_eq!(component(conf, "CINDER_LLUSBDAC").as_deref(), Some("1"));
        assert_eq!(component(conf, "CINDER_WIFI"), None);
    }

    /// An answer shaped like lrclib.net/api/get's (copied 2026-11-05, words shortened).
    #[test]
    fn lyrics_from_an_lrclib_answer() {
        let body = r#"{"id":3396226,"trackName":"Teardrop","artistName":"Massive Attack","albumName":"Mezzanine","duration":330.0,"instrumental":false,"plainLyrics":"Love, love is a verb\nLove is a doing word","syncedLyrics":"[00:59.89] Love, love is a verb\n[01:03.04] Love is a doing word é🎵"}"#;
        let lrc = lrc_from_answer(body).unwrap();
        assert!(lrc.starts_with("[re:LRCLIB via Cinder]\n[00:59.89] Love, love is a verb\n"));
        assert!(
            lrc.contains("word é🎵"),
            "\\u escapes and a surrogate pair: {lrc}"
        );
        let plain = r#"{"instrumental":false,"plainLyrics":"Just words","syncedLyrics":null}"#;
        assert_eq!(
            lrc_from_answer(plain).unwrap(),
            "[re:LRCLIB via Cinder]\nJust words\n"
        );
        assert_eq!(
            lrc_from_answer(r#"{"instrumental":true,"plainLyrics":null}"#),
            None
        );
        assert_eq!(
            lrc_from_answer(r#"{"plainLyrics":"","syncedLyrics":""}"#),
            None
        );
        assert_eq!(
            lrc_path("/contents/MUSIC/A/01 Song.flac"),
            "/contents/MUSIC/A/01 Song.lrc"
        );
        assert_eq!(
            lrc_path("/contents/MUSIC/A.b/Song"),
            "/contents/MUSIC/A.b/Song.lrc"
        );
        assert_eq!(
            json_field(r#"{"a" : "x\"y"}"#, "a").as_deref(),
            Some("x\"y")
        );
        assert_eq!(json_field(r#"{"a":null}"#, "a"), None);
    }
}
