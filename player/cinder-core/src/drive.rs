//! Settings ▸ Wi-Fi ▸ Options ▸ Share the drive: the player's drive as a WebDAV share, so a
//! computer maps it as a drive letter (Windows: Map network drive, `http://<player>:8081/<code>`;
//! the SD card is a second share, `http://<player>:8081/<code>-sd`, mapped as a second letter so
//! each reports its own free space and Flint syncs to the two as to the cable's two drives;
//! macOS: Finder ▸ Connect to Server; Linux: davfs2 or the file manager) and copies music, or syncs
//! with Flint (`flint sync Z:\MUSIC`), over Wi-Fi as it would over the cable.
//!
//! Off on a fresh install, and once on it stays on across restarts, like the phone remote, serving
//! whenever Wi-Fi is connected. Anyone who has the address can write to the drive: the address carries an 8-character code
//! (saved, so a computer's mapping keeps working the next time); ten wrong codes in a minute lock
//! the share for a minute. Plain HTTP: the Wi-Fi password is what keeps strangers off the network.
//!
//! WebDAV class 1 and 2 (RFC 4918) as Windows' WebClient and macOS's Finder use it: OPTIONS,
//! PROPFIND (depth 0 and 1, with the drive's free space, RFC 4331), GET/HEAD with ranges, PUT
//! (into a hidden part file, renamed into place when complete, so a dropped connection never
//! leaves half a song), DELETE, MKCOL, MOVE, COPY of a file, PROPPATCH (Windows' file times; the
//! modified time is applied) and LOCK/UNLOCK (granted, not enforced: one user's computer). Each
//! connection has its own thread, 32 at most, and holds no file between requests, because USB
//! storage mode cannot unmount `/contents` while anything has a file open there; while it is
//! unmounted every request is refused, so nothing lands on the player's own filesystem. The USB
//! storage screen sets the same flag phone uploads obey ([`crate::remote::usb_storage`]): requests
//! are refused from then on, and a PUT still running is cut and its part file deleted.
//!
//! Finished writes count as uploads ([`crate::remote::note_uploaded`]): the library rescans once
//! they have stopped for 20 s, as after the phone remote.

use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::http_head::{read_head, Request};

/// Windows' WebClient keeps a pool of idle connections open; each holds a thread until it goes quiet.
const MAX_CONNECTIONS: usize = 32;
const PART: &str = ".cinder-part";

#[derive(Default)]
struct Shared {
    root: PathBuf,
    /// The SD card, shared as `/<code>-sd/`. Refused like the drive while it is not mounted.
    sd: Option<PathBuf>,
    code: String,
    /// Refuse every request unless `root` is a mount of its own (USB storage mode unmounts it).
    check_mount: bool,
    fails: u32,
    fails_since: Option<Instant>,
    locked_until: Option<Instant>,
    /// Files whose last upload broke off. Windows' WebClient uploads a file when it is closed and
    /// drops that error, so the copier goes on to rename what is there, often the empty file the
    /// upload started with, over a good song (5 songs emptied on 11-17, Flint over Wi-Fi). A move
    /// or copy from one of these is refused until it is uploaded whole or deleted.
    broken: std::collections::HashSet<PathBuf>,
    /// Files being uploaded now. WebClient stops waiting on a slow upload after about two minutes
    /// and sends the rename on another connection while the upload still runs (trace 11-17), so a
    /// move or copy from one of these waits for it to end.
    /// Each with a handle on its connection, so USB storage can cut one that has gone quiet.
    uploading: std::collections::HashMap<PathBuf, Option<TcpStream>>,
}

/// Marks `path` as being uploaded until dropped.
struct Uploading(PathBuf);
impl Uploading {
    /// None while a computer has the drives: checked under the lock [`abort_uploads`] takes, so
    /// an upload cannot slip in after the others were cut.
    fn new(path: &Path, conn: &TcpStream) -> Option<Self> {
        // A client that gave up on a stalled upload sends the file again. Two would share one part
        // file, so the old one is cut and has ended first.
        let until = Instant::now() + Duration::from_secs(120);
        loop {
            let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
            if crate::remote::usb_held() {
                return None;
            }
            match s.uploading.get(path) {
                None => {
                    s.uploading
                        .insert(path.to_path_buf(), conn.try_clone().ok());
                    return Some(Uploading(path.to_path_buf()));
                }
                Some(_) if Instant::now() >= until => return None,
                Some(old) => {
                    if let Some(old) = old {
                        let _ = old.shutdown(std::net::Shutdown::Both);
                    }
                }
            }
            drop(s);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
impl Drop for Uploading {
    fn drop(&mut self) {
        let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
        s.uploading.remove(&self.0);
    }
}

/// A computer is taking the drives: cut every upload in flight. Each one's read fails, its part
/// file is deleted and the path is marked broken, exactly as when the Wi-Fi drops; a blocked read
/// on a silent link would otherwise hold the file open for two minutes and stop the unmount.
pub fn abort_uploads() {
    let s = state().lock().unwrap_or_else(|e| e.into_inner());
    for conn in s.uploading.values().flatten() {
        let _ = conn.shutdown(std::net::Shutdown::Both);
    }
}

/// Is a share upload writing a file now? (USB storage waits for this to be false.)
pub fn uploading() -> bool {
    !state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .uploading
        .is_empty()
}

/// Wait while `path` is being uploaded, up to `limit`. ponytail: a 200 ms poll; a Condvar if it
/// ever matters.
fn wait_upload(path: &Path, limit: Duration) {
    let until = Instant::now() + limit;
    while Instant::now() < until
        && state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .uploading
            .contains_key(path)
    {
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn broken(path: &Path, is: bool) {
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    if is {
        s.broken.insert(path.to_path_buf());
    } else {
        s.broken.remove(path);
    }
}

static RUN: AtomicBool = AtomicBool::new(false);
/// Every request and its answer to the log, while `/data/cinder/drive_trace` exists at start (what
/// a client really sends is the only evidence of how it writes a file).
static TRACE: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static STATE: OnceLock<Mutex<Shared>> = OnceLock::new();
fn state() -> &'static Mutex<Shared> {
    STATE.get_or_init(|| Mutex::new(Shared::default()))
}

/// A connection is open: a sync is talking to the player.
pub fn busy() -> bool {
    ACTIVE.load(Ordering::SeqCst) > 0
}

pub fn running() -> bool {
    RUN.load(Ordering::SeqCst)
}

/// A new code: 8 characters from an alphabet with no look-alikes (no 0/o, 1/l/i).
pub fn new_code() -> Option<String> {
    const A: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let b = crate::http_head::random(8)?;
    Some(b.iter().map(|x| A[*x as usize % A.len()] as char).collect())
}

/// Share `root` under `/<code>/`, and `sd` under `/<code>-sd/`. Returns the port.
pub fn start(root: &Path, sd: Option<&Path>, code: &str, check_mount: bool) -> Result<u16, String> {
    if running() {
        stop();
        std::thread::sleep(Duration::from_millis(600));
    }
    let mut bound = None;
    for port in 8081..8090u16 {
        if let Ok(l) = TcpListener::bind(("0.0.0.0", port)) {
            bound = Some((l, port));
            break;
        }
    }
    let (l, port) = bound.ok_or("no free port")?;
    TRACE.store(
        Path::new("/data/cinder/drive_trace").exists(),
        Ordering::Relaxed,
    );
    l.set_nonblocking(true).map_err(|e| e.to_string())?;
    *state().lock().unwrap() = Shared {
        root: root.to_path_buf(),
        sd: sd.map(Path::to_path_buf),
        code: code.to_string(),
        check_mount,
        ..Shared::default()
    };
    RUN.store(true, Ordering::SeqCst);
    crate::net::used();
    std::thread::Builder::new()
        .name("cinder-drive".into())
        .stack_size(128 * 1024)
        .spawn(move || {
            while running() {
                match l.accept() {
                    Ok((mut c, _)) => {
                        if ACTIVE.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                            reply(&mut c, "503 Service Unavailable", &[], b"");
                            continue;
                        }
                        ACTIVE.fetch_add(1, Ordering::SeqCst);
                        let spawned = std::thread::Builder::new()
                            .name("cinder-drive-c".into())
                            .stack_size(256 * 1024)
                            .spawn(move || {
                                connection(c);
                                crate::net::used();
                                ACTIVE.fetch_sub(1, Ordering::SeqCst);
                            });
                        if spawned.is_err() {
                            ACTIVE.fetch_sub(1, Ordering::SeqCst);
                        }
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(100)),
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(port)
}

pub fn stop() {
    RUN.store(false, Ordering::SeqCst);
}

// ── Paths ─────────────────────────────────────────────────────────────────────────────────────────

/// `%XX` decoding of a URL path (no `+` for space, unlike a form). None when it is not UTF-8.
pub fn pct_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = std::str::from_utf8(&b[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

pub use crate::net::pct_encode;

/// The share-relative path a request names: `/<code>/a/b` → `a/b` (segments checked: no `..`, no
/// backslash, no NUL). Err(true) = the code is wrong; Err(false) = a bad path.
pub fn relative(url_path: &str, code: &str) -> Result<String, bool> {
    // A Destination header is a full URL.
    let p = match url_path.find("://") {
        Some(i) => url_path[i + 3..]
            .find('/')
            .map(|j| &url_path[i + 3 + j..])
            .unwrap_or("/"),
        None => url_path,
    };
    let p = p.split(['?', '#']).next().unwrap_or("");
    let rest = p.strip_prefix('/').unwrap_or(p);
    let (first, rest) = rest.split_once('/').unwrap_or((rest, ""));
    if first != code {
        return Err(true);
    }
    let rest = pct_decode(rest).ok_or(false)?;
    let mut segs = Vec::new();
    for s in rest.split('/') {
        match s {
            "" | "." => {}
            ".." => return Err(false),
            s if s.contains(['\\', '\0']) || s.ends_with(PART) => return Err(false),
            s => segs.push(s),
        }
    }
    Ok(segs.join("/"))
}

// ── Dates ─────────────────────────────────────────────────────────────────────────────────────────

fn secs(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// RFC 1123, as `getlastmodified` and HTTP's Last-Modified want it.
pub fn http_date(s: i64) -> String {
    let days = s.div_euclid(86400);
    let t = s.rem_euclid(86400);
    let (y, m, d) = cinder_ui::clockset::civil_from_days(days);
    const DAY: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MON: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{}, {d:02} {} {y} {:02}:{:02}:{:02} GMT",
        DAY[days.rem_euclid(7) as usize],
        MON[(m - 1) as usize],
        t / 3600,
        t / 60 % 60,
        t % 60
    )
}

fn iso_date(s: i64) -> String {
    let (y, m, d) = cinder_ui::clockset::civil_from_days(s.div_euclid(86400));
    let t = s.rem_euclid(86400);
    format!(
        "{y}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        t / 3600,
        t / 60 % 60,
        t % 60
    )
}

/// The inverse of [`http_date`] (Windows sends Win32LastModifiedTime that way).
pub fn parse_http_date(v: &str) -> Option<i64> {
    let mut it = v.split_whitespace().skip(1);
    let d: i32 = it.next()?.parse().ok()?;
    const MON: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mon = it.next()?;
    let m = MON.iter().position(|x| *x == mon)? as i32 + 1;
    let y = it.next()?.parse::<u16>().ok()?.into();
    let mut hms = it
        .next()?
        .split(':')
        .map(|x| x.parse::<u8>().ok().map(i64::from));
    let (h, mi, s) = (hms.next()??, hms.next()??, hms.next()??);
    Some(cinder_ui::clockset::days_from_civil(y, m, d) * 86400 + h * 3600 + mi * 60 + s)
}

// ── HTTP ──────────────────────────────────────────────────────────────────────────────────────────

fn reply(c: &mut TcpStream, status: &str, headers: &[(&str, String)], body: &[u8]) {
    if TRACE.load(Ordering::Relaxed) {
        eprintln!("cinder-ffi: drive: -> {status}");
    }
    let mut h = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        h.push_str(&format!("{k}: {v}\r\n"));
    }
    h.push_str("\r\n");
    let _ = c.write_all(h.as_bytes());
    let _ = c.write_all(body);
}

/// The request's body: Content-Length bytes, or chunked (macOS sends PUTs that way), into `sink`.
/// Returns the bytes taken, or None when the connection broke or the body is malformed.
fn body(req: &Request, r: &mut impl BufRead, sink: &mut impl Write) -> Option<u64> {
    if req
        .header("transfer-encoding")
        .is_some_and(|v| v.eq_ignore_ascii_case("chunked"))
    {
        let mut total = 0;
        loop {
            let mut line = String::new();
            r.by_ref().take(256).read_line(&mut line).ok()?;
            let n = u64::from_str_radix(line.trim().split(';').next()?.trim(), 16).ok()?;
            if n == 0 {
                // Trailers, to the blank line.
                loop {
                    line.clear();
                    r.by_ref().take(4096).read_line(&mut line).ok()?;
                    if line.trim().is_empty() {
                        return Some(total);
                    }
                }
            }
            if std::io::copy(&mut r.by_ref().take(n), sink).ok()? != n {
                return None;
            }
            total += n;
            line.clear();
            r.by_ref().take(4).read_line(&mut line).ok()?;
        }
    }
    let n: u64 = req
        .header("content-length")
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    (std::io::copy(&mut r.by_ref().take(n), sink).ok()? == n).then_some(n)
}

fn body_text(req: &Request, r: &mut impl BufRead) -> String {
    let mut v = Vec::new();
    let _ = body(req, r, &mut Limit(&mut v, 256 * 1024));
    String::from_utf8_lossy(&v).into_owned()
}

/// A Write that stops taking bytes past a limit (a PROPFIND body has no business being large).
struct Limit<'a>(&'a mut Vec<u8>, usize);
impl Write for Limit<'_> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let room = self.1.saturating_sub(self.0.len());
        self.0.extend_from_slice(&b[..b.len().min(room)]);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn connection(c: TcpStream) {
    let _ = c.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = c.set_write_timeout(Some(Duration::from_secs(60)));
    let Ok(rc) = c.try_clone() else {
        return;
    };
    let mut r = BufReader::with_capacity(64 * 1024, rc);
    let mut c = c;
    // One request per connection, every answer saying `Connection: close`: Windows' WebClient
    // opens a new connection for most requests anyway and leaves the old ones idle, so kept-alive
    // connections only pile up until the cap refuses it (seen 11-05, Flint over a mapped share).
    if let Some(req) = read_head(&mut r) {
        if TRACE.load(Ordering::Relaxed) {
            let h = |k| req.header(k).unwrap_or("-");
            eprintln!(
                "cinder-ffi: drive: {:?} {} {} len={} dest={} te={}",
                Instant::now(),
                req.method,
                req.path,
                h("content-length"),
                h("destination"),
                h("transfer-encoding")
            );
        }
        handle(&req, &mut r, &mut c);
    }
}

/// One request. False when the connection must close (its body was not read to the end).
fn handle(req: &Request, r: &mut impl BufRead, c: &mut TcpStream) -> bool {
    const DAV: [(&str, &str); 2] = [("DAV", "1, 2"), ("MS-Author-Via", "DAV")];
    let dav: Vec<(&str, String)> = DAV.iter().map(|(k, v)| (*k, v.to_string())).collect();
    if req.method == "OPTIONS" {
        let mut h = dav.clone();
        h.push((
            "Allow",
            "OPTIONS, GET, HEAD, PUT, DELETE, PROPFIND, PROPPATCH, MKCOL, COPY, MOVE, LOCK, UNLOCK"
                .into(),
        ));
        reply(c, "200 OK", &h, b"");
        return discard(req, r);
    }
    let (root, code, check_mount, locked) = {
        let s = state().lock().unwrap();
        // Which share: the card's when the address starts `/<code>-sd/`. Everything below, the
        // hrefs and a MOVE's destination included, then stays inside that one.
        let sd_code = format!("{}-sd", s.code);
        let (root, code) = match &s.sd {
            Some(sd) if relative(&req.path, &sd_code).is_ok() => (sd.clone(), sd_code),
            _ => (s.root.clone(), s.code.clone()),
        };
        (
            root,
            code,
            s.check_mount,
            s.locked_until.is_some_and(|t| Instant::now() < t),
        )
    };
    if locked {
        reply(
            c,
            "429 Too Many Requests",
            &[("Retry-After", "60".into())],
            b"",
        );
        return discard(req, r);
    }
    // Unmounted /contents is the shell's doing; the flag is the screen's, set before it starts.
    if crate::remote::usb_held() || (check_mount && !mounted(&root)) {
        reply(
            c,
            "503 Service Unavailable",
            &[("Retry-After", "30".into())],
            b"The drive is on USB storage",
        );
        return discard(req, r);
    }
    let rel = match relative(&req.path, &code) {
        Ok(rel) => rel,
        Err(wrong_code) => {
            // "/" itself (a client looking for the share) is not a wrong guess.
            if wrong_code && !req.path.trim_end_matches('/').is_empty() {
                wrong(&code);
            }
            reply(
                c,
                if wrong_code {
                    "404 Not Found"
                } else {
                    "400 Bad Request"
                },
                &[],
                b"",
            );
            return discard(req, r);
        }
    };
    let path = if rel.is_empty() {
        root.clone()
    } else {
        root.join(&rel)
    };
    let href = |rel: &str, dir: bool| {
        let mut h = format!("/{code}/{}", pct_encode(rel));
        if dir && !h.ends_with('/') {
            h.push('/');
        }
        h
    };
    match req.method.as_str() {
        "GET" | "HEAD" => {
            if !discard(req, r) {
                return false;
            }
            get(req, c, &path);
            true
        }
        "PROPFIND" => {
            let _ = body_text(req, r);
            let depth1 = req.header("depth").map(|d| d.trim() != "0").unwrap_or(true);
            match propfind(&root, &rel, &path, depth1, &href) {
                Some(xml) => reply(c, "207 Multi-Status", &xml_type(&dav), xml.as_bytes()),
                None => reply(c, "404 Not Found", &[], b""),
            }
            true
        }
        "PROPPATCH" => {
            let text = body_text(req, r);
            if !path.exists() {
                reply(c, "404 Not Found", &[], b"");
                return true;
            }
            if let Some(t) = win32_mtime(&text) {
                if let Ok(f) = fs::OpenOptions::new().write(true).open(&path) {
                    let _ = f.set_modified(UNIX_EPOCH + Duration::from_secs(t.max(0) as u64));
                }
            }
            let xml = proppatch_answer(&text, &href(&rel, path.is_dir()));
            reply(c, "207 Multi-Status", &xml_type(&dav), xml.as_bytes());
            true
        }
        "PUT" => put(req, r, c, &root, &path),
        "DELETE" => {
            if !discard(req, r) {
                return false;
            }
            let res = if rel.is_empty() {
                reply(c, "403 Forbidden", &[], b"");
                return true;
            } else if path.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            match res {
                Ok(()) => {
                    broken(&path, false);
                    crate::remote::note_uploaded(1);
                    reply(c, "204 No Content", &[], b"")
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    reply(c, "404 Not Found", &[], b"")
                }
                Err(_) => reply(c, "403 Forbidden", &[], b""),
            }
            true
        }
        "MKCOL" => {
            let n = body(req, r, &mut std::io::sink());
            if n.is_none() {
                return false;
            }
            let st = if n != Some(0) {
                "415 Unsupported Media Type"
            } else if path.exists() {
                "405 Method Not Allowed"
            } else if !path.parent().is_some_and(Path::is_dir) {
                "409 Conflict"
            } else if fs::create_dir(&path).is_ok() {
                crate::remote::note_uploaded(1);
                "201 Created"
            } else {
                "403 Forbidden"
            };
            reply(c, st, &[], b"");
            true
        }
        "MOVE" | "COPY" => {
            if !discard(req, r) {
                return false;
            }
            let dest = req.header("destination").map(|d| relative(d, &code));
            let Some(Ok(drel)) = dest else {
                reply(c, "400 Bad Request", &[], b"");
                return true;
            };
            let dpath = if drel.is_empty() {
                root.clone()
            } else {
                root.join(&drel)
            };
            let overwrite = !req
                .header("overwrite")
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("F"));
            reply(
                c,
                move_or_copy(
                    req.method == "MOVE",
                    &path,
                    &dpath,
                    overwrite,
                    rel.is_empty(),
                ),
                &[],
                b"",
            );
            true
        }
        "LOCK" => {
            let _ = body_text(req, r);
            let mut st = "200 OK";
            if !path.exists() {
                // A lock on a name that is not there yet makes it, empty (RFC 4918 §9.10.4).
                if !path.parent().is_some_and(Path::is_dir) || fs::File::create(&path).is_err() {
                    reply(c, "409 Conflict", &[], b"");
                    return true;
                }
                st = "201 Created";
            }
            let (Some(a), Some(b)) = (new_code(), new_code()) else {
                reply(c, "503 Service Unavailable", &[], b"");
                return true;
            };
            let token = format!("opaquelocktoken:{a}-{b}");
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:prop xmlns:D=\"DAV:\"><D:lockdiscovery><D:activelock>\
                 <D:locktype><D:write/></D:locktype><D:lockscope><D:exclusive/></D:lockscope><D:depth>0</D:depth>\
                 <D:timeout>Second-3600</D:timeout><D:locktoken><D:href>{token}</D:href></D:locktoken>\
                 <D:lockroot><D:href>{}</D:href></D:lockroot></D:activelock></D:lockdiscovery></D:prop>",
                href(&rel, path.is_dir())
            );
            let mut h = xml_type(&dav);
            h.push(("Lock-Token", format!("<{token}>")));
            reply(c, st, &h, xml.as_bytes());
            true
        }
        "UNLOCK" => {
            reply(c, "204 No Content", &[], b"");
            discard(req, r)
        }
        _ => {
            reply(c, "405 Method Not Allowed", &[], b"");
            discard(req, r)
        }
    }
}

fn xml_type(dav: &[(&'static str, String)]) -> Vec<(&'static str, String)> {
    let mut h = dav.to_vec();
    h.push(("Content-Type", "application/xml; charset=\"utf-8\"".into()));
    h
}

/// Read and drop a body the method does not use. False when that failed.
fn discard(req: &Request, r: &mut impl BufRead) -> bool {
    body(req, r, &mut std::io::sink()).is_some()
}

fn wrong(code: &str) {
    let mut s = state().lock().unwrap();
    if s.code != code {
        return;
    }
    if !s
        .fails_since
        .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
    {
        s.fails = 0;
        s.fails_since = Some(Instant::now());
    }
    s.fails += 1;
    if s.fails >= 10 {
        s.locked_until = Some(Instant::now() + Duration::from_secs(60));
        s.fails = 0;
        s.fails_since = None;
    }
}

#[cfg(unix)]
fn mounted(root: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (fs::metadata(root), root.parent().map(fs::metadata)) {
        (Ok(a), Some(Ok(b))) => a.dev() != b.dev(),
        _ => false,
    }
}
#[cfg(not(unix))]
fn mounted(_: &Path) -> bool {
    true
}

/// Free and used bytes of the filesystem `root` is on.
#[cfg(unix)]
fn space(root: &Path) -> Option<(u64, u64)> {
    let p = std::ffi::CString::new(root.as_os_str().to_string_lossy().as_bytes()).ok()?;
    let mut v: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(p.as_ptr(), &mut v) } != 0 {
        return None;
    }
    let f = v.f_frsize as u64;
    Some((
        v.f_bavail as u64 * f,
        (v.f_blocks as u64 - v.f_bfree as u64) * f,
    ))
}
#[cfg(not(unix))]
fn space(_: &Path) -> Option<(u64, u64)> {
    None
}

fn get(req: &Request, c: &mut TcpStream, path: &Path) {
    let Ok(mut f) = fs::File::open(path) else {
        reply(c, "404 Not Found", &[], b"");
        return;
    };
    let Ok(md) = f.metadata() else {
        reply(c, "404 Not Found", &[], b"");
        return;
    };
    if md.is_dir() {
        reply(c, "403 Forbidden", &[], b"");
        return;
    }
    let len = md.len();
    let ctype = crate::cast::mime(&path.to_string_lossy()).unwrap_or("application/octet-stream");
    let modified = md.modified().map(secs).unwrap_or(0);
    let (status, start, end) = match crate::cast::range(req.header("range"), len) {
        Ok(None) => ("200 OK", 0, len.saturating_sub(1)),
        Ok(Some((a, b))) => ("206 Partial Content", a, b),
        Err(()) => {
            reply(
                c,
                "416 Range Not Satisfiable",
                &[("Content-Range", format!("bytes */{len}"))],
                b"",
            );
            return;
        }
    };
    let n = if len == 0 { 0 } else { end - start + 1 };
    let mut h = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {n}\r\nAccept-Ranges: bytes\r\n\
         Last-Modified: {}\r\nETag: \"{len:x}-{modified:x}\"\r\nConnection: close\r\n",
        http_date(modified)
    );
    if status.starts_with("206") {
        h.push_str(&format!("Content-Range: bytes {start}-{end}/{len}\r\n"));
    }
    h.push_str("\r\n");
    if c.write_all(h.as_bytes()).is_err() || req.method == "HEAD" {
        return;
    }
    if f.seek(SeekFrom::Start(start)).is_ok() {
        let _ = std::io::copy(&mut f.take(n), c);
    }
}

fn put(req: &Request, r: &mut impl BufRead, c: &mut TcpStream, root: &Path, path: &Path) -> bool {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        reply(c, "409 Conflict", &[], b"");
        return discard(req, r);
    };
    if path.is_dir() || !dir.is_dir() {
        reply(
            c,
            if path.is_dir() {
                "405 Method Not Allowed"
            } else {
                "409 Conflict"
            },
            &[],
            b"",
        );
        return discard(req, r);
    }
    let want: u64 = req
        .header("content-length")
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    if want > 0 && space(root).is_some_and(|(free, _)| want > free) {
        reply(c, "507 Insufficient Storage", &[], b"");
        return discard(req, r);
    }
    let part = dir.join(format!(".{}{PART}", name.to_string_lossy()));
    let existed = path.exists();
    // Mid-file the Wi-Fi can go quiet for most of a minute and come back (11-17); the 20 s that
    // frees an idle connection would end the upload.
    let _ = c.set_read_timeout(Some(Duration::from_secs(120)));
    let Some(_busy) = Uploading::new(path, c) else {
        reply(
            c,
            "503 Service Unavailable",
            &[],
            b"The drive is on USB storage",
        );
        return false;
    };
    let got = match fs::File::create(&part) {
        // Synced before it takes the old song's place: a power cut must not leave neither.
        Ok(mut f) => body(req, r, &mut f).filter(|_| f.sync_all().is_ok()),
        Err(_) => {
            reply(c, "403 Forbidden", &[], b"");
            return discard(req, r);
        }
    };
    if got.is_none() {
        let _ = fs::remove_file(&part);
        eprintln!(
            "cinder-ffi: drive: the upload of {} broke off ({want} bytes due)",
            path.display()
        );
        broken(path, true);
        return false; // the connection broke mid-file: nothing to answer
    }
    if fs::rename(&part, path).is_err() {
        let _ = fs::remove_file(&part);
        reply(c, "500 Internal Server Error", &[], b"");
        return true;
    }
    // An empty upload is how WebClient starts a file, and it sends one again after a failed
    // upload (11-17): only bytes clear the mark.
    if got != Some(0) {
        broken(path, false);
    }
    crate::remote::note_uploaded(1);
    reply(
        c,
        if existed {
            "204 No Content"
        } else {
            "201 Created"
        },
        &[],
        b"",
    );
    true
}

/// One file or folder, whatever its name's case: FAT finds `A.flac` as `a.flac`.
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let at = |p: &Path| fs::metadata(p).ok().map(|m| (m.dev(), m.ino()));
    at(a).is_some_and(|x| at(b) == Some(x))
}

fn move_or_copy(
    is_move: bool,
    from: &Path,
    to: &Path,
    overwrite: bool,
    from_root: bool,
) -> &'static str {
    wait_upload(from, Duration::from_secs(600));
    let size = |p: &Path| {
        fs::metadata(p)
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len())
    };
    let was_broken = state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .broken
        .contains(from);
    // Never an empty file over one with something in it: that is a failed upload being put in
    // place (Windows does not say the upload failed), and the song it replaces is lost.
    if was_broken || (size(from) == Some(0) && size(to).is_some_and(|n| n > 0)) {
        eprintln!(
            "cinder-ffi: drive: refused to put {} in place of {}: {}",
            from.display(),
            to.display(),
            if was_broken {
                "its upload broke off"
            } else {
                "it is empty"
            }
        );
        return "409 Conflict";
    }
    if from_root || !from.exists() {
        return if from_root {
            "403 Forbidden"
        } else {
            "404 Not Found"
        };
    }
    // Onto itself, or a folder and something in it (the drive's own top included): what is in the
    // way is deleted below, and here that holds the thing being moved.
    let holds = |a: &Path, b: &Path| b.ancestors().skip(1).any(|up| same_file(up, a));
    if from == to || holds(to, from) || holds(from, to) {
        return "403 Forbidden";
    }
    // Only the name's case changes: nothing is in the way.
    let same = same_file(from, to);
    if !is_move && (same || from.is_dir()) {
        return if same {
            "403 Forbidden"
        } else {
            "501 Not Implemented" // ponytail: folder COPY; Explorer and Flint copy files
        };
    }
    if !to.parent().is_some_and(Path::is_dir) {
        return "409 Conflict";
    }
    let existed = !same && to.exists();
    if existed {
        if !overwrite {
            return "412 Precondition Failed";
        }
        // A file over a file is not removed first: the rename below replaces it in one step, so a
        // copy that runs out of room leaves the old one.
        let gone = if to.is_dir() {
            fs::remove_dir_all(to)
        } else if from.is_dir() {
            fs::remove_file(to)
        } else {
            Ok(())
        };
        if gone.is_err() {
            return "403 Forbidden";
        }
    }
    let done = if is_move {
        fs::rename(from, to).is_ok()
    } else {
        let part = to.with_file_name(format!(
            ".{}{PART}",
            to.file_name().unwrap_or_default().to_string_lossy()
        ));
        let ok = fs::copy(from, &part).is_ok() && fs::rename(&part, to).is_ok();
        if !ok {
            let _ = fs::remove_file(&part);
        }
        ok
    };
    if !done {
        return "403 Forbidden";
    }
    crate::remote::note_uploaded(1);
    if existed {
        "204 No Content"
    } else {
        "201 Created"
    }
}

use crate::cast::escape;

/// The 207 for a PROPFIND: `rel` itself and, at depth 1, what a folder holds (part files left out).
fn propfind(
    root: &Path,
    rel: &str,
    path: &Path,
    depth1: bool,
    href: &dyn Fn(&str, bool) -> String,
) -> Option<String> {
    let md = fs::metadata(path).ok()?;
    let quota = space(root);
    let entry = |rel: &str, md: &fs::Metadata| {
        let dir = md.is_dir();
        let name = rel.rsplit('/').next().unwrap_or("");
        let modified = md.modified().map(secs).unwrap_or(0);
        let mut p = format!(
            "<D:response><D:href>{}</D:href><D:propstat><D:prop><D:displayname>{}</D:displayname>\
             <D:getlastmodified>{}</D:getlastmodified><D:creationdate>{}</D:creationdate>",
            escape(&href(rel, dir)),
            escape(name),
            http_date(modified),
            iso_date(modified)
        );
        if dir {
            p.push_str("<D:resourcetype><D:collection/></D:resourcetype>");
            if let Some((free, used)) = quota {
                p.push_str(&format!(
                    "<D:quota-available-bytes>{free}</D:quota-available-bytes><D:quota-used-bytes>{used}</D:quota-used-bytes>"
                ));
            }
        } else {
            let ctype = crate::cast::mime(name).unwrap_or("application/octet-stream");
            p.push_str(&format!(
                "<D:resourcetype/><D:getcontentlength>{}</D:getcontentlength><D:getcontenttype>{ctype}</D:getcontenttype>\
                 <D:getetag>\"{:x}-{modified:x}\"</D:getetag>",
                md.len(),
                md.len()
            ));
        }
        p.push_str(
            "<D:supportedlock><D:lockentry><D:lockscope><D:exclusive/></D:lockscope><D:locktype><D:write/></D:locktype>\
             </D:lockentry></D:supportedlock><D:lockdiscovery/></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>",
        );
        p
    };
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:multistatus xmlns:D=\"DAV:\">",
    );
    out.push_str(&entry(rel, &md));
    if depth1 && md.is_dir() {
        let mut kids: Vec<_> = fs::read_dir(path).ok()?.flatten().collect();
        kids.sort_by_key(|e| e.file_name());
        for e in kids {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(PART) {
                continue;
            }
            if let Ok(m) = e.metadata() {
                let r = if rel.is_empty() {
                    name
                } else {
                    format!("{rel}/{name}")
                };
                out.push_str(&entry(&r, &m));
            }
        }
    }
    out.push_str("</D:multistatus>");
    Some(out)
}

/// Windows' Win32LastModifiedTime in a PROPPATCH, as Unix seconds.
fn win32_mtime(body: &str) -> Option<i64> {
    crate::cast::tag(body, "Win32LastModifiedTime")
        .or_else(|| crate::cast::tag(body, "getlastmodified"))
        .and_then(|v| parse_http_date(&v))
}

/// A 207 that says yes to every property the PROPPATCH set or removed, with the request's own
/// namespace prefixes (Windows checks that each of its properties is answered).
fn proppatch_answer(body: &str, href: &str) -> String {
    let mut decls = String::new();
    for part in body.split("xmlns:").skip(1) {
        if let Some((prefix, rest)) = part.split_once('=') {
            let q = rest.chars().next().unwrap_or('"');
            if let Some(ns) = rest.get(1..).and_then(|r| r.split(q).next()) {
                if prefix != "D" && !decls.contains(&format!("xmlns:{prefix}=")) {
                    decls.push_str(&format!(" xmlns:{prefix}=\"{}\"", escape(ns)));
                }
            }
        }
    }
    let mut props = String::new();
    for inner in crate::cast::elements(body, "prop") {
        let mut at = 0;
        while let Some(i) = inner[at..].find('<') {
            let s = at + i + 1;
            let Some(e) = inner[s..].find(['>', ' ', '/']) else {
                break;
            };
            let q = &inner[s..s + e];
            at = s + e;
            if q.is_empty() || q.starts_with(['/', '!', '?']) {
                continue;
            }
            // Only the prop's direct children: skip to this element's end.
            let close = format!("</{q}>");
            props.push_str(&format!("<{q}/>"));
            match inner[at..].find(&close) {
                Some(j) => at += j + close.len(),
                None => {
                    at = inner[at..]
                        .find('>')
                        .map(|j| at + j + 1)
                        .unwrap_or(inner.len())
                }
            }
        }
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:multistatus xmlns:D=\"DAV:\"{decls}><D:response>\
         <D:href>{}</D:href><D:propstat><D:prop>{props}</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat>\
         </D:response></D:multistatus>",
        escape(href)
    )
}

/// The tests that start a share take turns with each other and with the upload tests: the
/// listener, the USB flag and the uploaded count are each one per process.
#[cfg(test)]
pub(crate) fn serial() -> (
    std::sync::MutexGuard<'static, ()>,
    std::sync::MutexGuard<'static, ()>,
) {
    let casts = crate::cast::test_support::E2E
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let uploads = crate::remote::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    crate::remote::usb_storage(false);
    (casts, uploads)
}

#[cfg(test)]
mod usb_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_that_fails_leaves_the_song_it_was_to_replace() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("cinder-drive-copy-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("new.flac"), dir.join("old.flac"));
        fs::write(&to, b"old song").unwrap();
        // A copy that cannot finish (a full drive on the player; here a source that cannot be read).
        fs::write(&from, b"new").unwrap();
        fs::set_permissions(&from, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(&from).is_err() {
            assert_eq!(
                move_or_copy(false, &from, &to, true, false),
                "403 Forbidden"
            );
            assert_eq!(fs::read(&to).unwrap(), b"old song");
        }
        // And one that can still replaces it.
        fs::set_permissions(&from, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(
            move_or_copy(false, &from, &to, true, false),
            "204 No Content"
        );
        assert_eq!(fs::read(&to).unwrap(), b"new");
        let _ = fs::remove_dir_all(&dir);
    }

    /// On the player's FAT drives `a.flac` and `A.flac` are one file, so a rename that only changes
    /// case finds its target "there": deleting that first deleted the song. Two names of one file
    /// (a hard link) stand in for it here.
    #[test]
    fn a_move_never_deletes_what_it_moves() {
        let d = std::env::temp_dir().join(format!("cinder-drive-move-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("MUSIC/Album")).unwrap();
        fs::create_dir_all(d.join("MUSIC/Other")).unwrap();
        let (a, b) = (d.join("MUSIC/a.flac"), d.join("MUSIC/A.flac"));
        fs::write(&a, "song").unwrap();
        fs::hard_link(&a, &b).unwrap();
        for overwrite in [true, false] {
            assert_eq!(move_or_copy(true, &a, &b, overwrite, false), "201 Created");
            assert_eq!(fs::read(&b).unwrap(), b"song");
            assert_eq!(
                fs::read(&a).unwrap(),
                b"song",
                "the one file has both names"
            );
        }
        // Onto the drive itself, or a folder the song is in: nothing is removed.
        let song = d.join("MUSIC/Album/x.flac");
        fs::write(&song, "x").unwrap();
        for to in [d.clone(), d.join("MUSIC"), d.join("MUSIC/Album")] {
            assert_eq!(move_or_copy(true, &song, &to, true, false), "403 Forbidden");
            assert_eq!(fs::read(&song).unwrap(), b"x");
        }
        let album = d.join("MUSIC/Album");
        assert_eq!(
            move_or_copy(true, &album, &album.join("in"), true, false),
            "403 Forbidden"
        );
        // A folder copy is refused before the folder in its place is touched.
        fs::write(d.join("MUSIC/Other/y.flac"), "y").unwrap();
        assert_eq!(
            move_or_copy(false, &album, &d.join("MUSIC/Other"), true, false),
            "501 Not Implemented"
        );
        assert!(d.join("MUSIC/Other/y.flac").exists());
        // A real move over another song still replaces it.
        let old = d.join("MUSIC/old.flac");
        fs::write(&old, "old").unwrap();
        assert_eq!(
            move_or_copy(true, &song, &old, false, false),
            "412 Precondition Failed"
        );
        assert_eq!(
            move_or_copy(true, &song, &old, true, false),
            "204 No Content"
        );
        assert_eq!(
            (fs::read(&old).unwrap(), song.exists()),
            (b"x".to_vec(), false)
        );
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn paths_codes_and_dates() {
        assert_eq!(
            relative("/k7m2qx9p/MUSIC/A%20B/x.flac", "k7m2qx9p"),
            Ok("MUSIC/A B/x.flac".into())
        );
        assert_eq!(relative("/k7m2qx9p", "k7m2qx9p"), Ok(String::new()));
        assert_eq!(relative("/k7m2qx9p/", "k7m2qx9p"), Ok(String::new()));
        assert_eq!(
            relative("http://10.0.0.5:8081/k7m2qx9p/a+b.mp3", "k7m2qx9p"),
            Ok("a+b.mp3".into()),
            "+ is a plus"
        );
        assert_eq!(relative("/wrong/MUSIC", "k7m2qx9p"), Err(true));
        assert_eq!(relative("/k7m2qx9p/../etc", "k7m2qx9p"), Err(false));
        assert_eq!(
            relative("/k7m2qx9p/a/%2e%2e/b", "k7m2qx9p"),
            Err(false),
            "an encoded .. too"
        );
        assert_eq!(relative("/k7m2qx9p/a%5Cb", "k7m2qx9p"), Err(false));
        assert_eq!(relative("/k7m2qx9p/.x.cinder-part", "k7m2qx9p"), Err(false));
        assert_eq!(
            pct_encode("MUSIC/Björk/a b.flac"),
            "MUSIC/Bj%C3%B6rk/a%20b.flac"
        );
        assert_eq!(pct_decode("%E2%99%AA%20x").as_deref(), Some("♪ x"));
        assert_eq!(pct_decode("%ff"), None);
        assert_eq!(http_date(0), "Thu, 01 Jan 1970 00:00:00 GMT");
        assert_eq!(http_date(1_793_893_760), "Thu, 05 Nov 2026 15:49:20 GMT");
        assert_eq!(
            parse_http_date("Thu, 05 Nov 2026 15:49:20 GMT"),
            Some(1_793_893_760)
        );
        assert_eq!(iso_date(1_793_893_760), "2026-11-05T15:49:20Z");
        let c = new_code().unwrap();
        assert!(
            c.len() == 8
                && c.chars()
                    .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit())
        );
    }

    /// One request on a new connection; the whole answer.
    fn ask(port: u16, req: &[u8]) -> String {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(req).unwrap();
        let mut out = Vec::new();
        let _ = c.read_to_end(&mut out);
        String::from_utf8_lossy(&out).into_owned()
    }
    fn req(m: &str, path: &str, extra: &str, body: &[u8]) -> Vec<u8> {
        let mut v = format!(
            "{m} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n{extra}Content-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        v.extend_from_slice(body);
        v
    }

    #[test]
    fn a_computer_maps_the_drive_and_syncs() {
        let _g = serial();
        let root = std::env::temp_dir().join(format!("cinder-drive-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("MUSIC")).unwrap();
        fs::write(root.join("MUSIC/old.mp3"), b"0123456789").unwrap();
        crate::remote::take_uploaded();
        let port = start(&root, None, "k7m2qx9p", false).unwrap();
        let p = |s: &str| format!("/k7m2qx9p{s}");

        let o = ask(port, &req("OPTIONS", "/", "", b""));
        assert!(
            o.starts_with("HTTP/1.1 200") && o.contains("DAV: 1, 2"),
            "{o}"
        );
        let root_list = ask(port, &req("PROPFIND", &p("/"), "Depth: 1\r\n", b""));
        assert!(root_list.starts_with("HTTP/1.1 207"), "{root_list}");
        assert!(root_list.contains("<D:href>/k7m2qx9p/MUSIC/</D:href>"));
        assert!(
            root_list.contains("<D:quota-available-bytes>"),
            "free space for the drive letter"
        );
        let one = ask(
            port,
            &req("PROPFIND", &p("/MUSIC/old.mp3"), "Depth: 0\r\n", b""),
        );
        assert!(
            one.contains("<D:getcontentlength>10</D:getcontentlength>"),
            "{one}"
        );

        // Flint's way: a part file of its own, then a rename.
        assert!(ask(port, &req("MKCOL", &p("/MUSIC/Björk"), "", b"")).starts_with("HTTP/1.1 201"));
        assert!(ask(port, &req("MKCOL", &p("/MUSIC/Björk"), "", b"")).starts_with("HTTP/1.1 405"));
        assert!(ask(port, &req("MKCOL", &p("/MUSIC/no/such"), "", b"")).starts_with("HTTP/1.1 409"));
        let put = ask(
            port,
            &req(
                "PUT",
                &p("/MUSIC/Bj%C3%B6rk/.t.flac.tmp"),
                "",
                b"fLaC-song-bytes",
            ),
        );
        assert!(put.starts_with("HTTP/1.1 201"), "{put}");
        let mv = ask(
            port,
            &req(
                "MOVE",
                &p("/MUSIC/Bj%C3%B6rk/.t.flac.tmp"),
                &format!("Destination: http://x:{port}/k7m2qx9p/MUSIC/Bj%C3%B6rk/t.flac\r\n"),
                b"",
            ),
        );
        assert!(mv.starts_with("HTTP/1.1 201"), "{mv}");
        assert_eq!(
            fs::read(root.join("MUSIC/Björk/t.flac")).unwrap(),
            b"fLaC-song-bytes"
        );
        assert!(
            fs::read_dir(root.join("MUSIC/Björk")).unwrap().count() == 1,
            "no part file left"
        );
        // An upload that broke off is never renamed over a song: Windows hides the failure and
        // renames what is there, the empty file it started with.
        let part = p("/MUSIC/Bj%C3%B6rk/.t.flac.flint-partial");
        let part_c = || "/k7m2qx9p/MUSIC/Bj%C3%B6rk/.t.flac.flint-partial".to_string();
        assert!(ask(port, &req("PUT", &part, "", b"")).starts_with("HTTP/1.1 201"));
        let mut cut = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut head = req("PUT", &part, "", &[7; 100]);
        head.truncate(head.len() - 97);
        cut.write_all(&head).unwrap();
        cut.shutdown(std::net::Shutdown::Write).unwrap();
        let _ = cut.read_to_end(&mut Vec::new());
        let dest = "Destination: /k7m2qx9p/MUSIC/Bj%C3%B6rk/t.flac\r\n";
        // WebClient sends an empty upload after the broken one; that does not clear the mark.
        assert!(ask(port, &req("PUT", &part, "", b"")).starts_with("HTTP/1.1 204"));
        let mv = ask(port, &req("MOVE", &part, dest, b""));
        assert!(mv.starts_with("HTTP/1.1 409"), "{mv}");
        assert_eq!(
            fs::read(root.join("MUSIC/Björk/t.flac")).unwrap(),
            b"fLaC-song-bytes",
            "the song is kept"
        );
        assert!(ask(port, &req("DELETE", &part, "", b"")).starts_with("HTTP/1.1 204"));
        // An empty file is never put over a song, whatever came before.
        assert!(ask(port, &req("PUT", &part, "", b"")).starts_with("HTTP/1.1 201"));
        assert!(ask(port, &req("MOVE", &part, dest, b"")).starts_with("HTTP/1.1 409"));
        assert!(ask(port, &req("PUT", &part, "", b"fLaC-new")).starts_with("HTTP/1.1 204"));
        assert!(ask(port, &req("MOVE", &part, dest, b"")).starts_with("HTTP/1.1 204"));
        assert_eq!(
            fs::read(root.join("MUSIC/Björk/t.flac")).unwrap(),
            b"fLaC-new"
        );
        fs::write(root.join("MUSIC/Björk/t.flac"), b"fLaC-song-bytes").unwrap();

        // The 11-17 trace: WebClient sends the rename while its upload is still arriving. The
        // rename waits, and puts the whole song in place; or is refused if the upload breaks.
        let slow = |finish: bool| {
            assert!(ask(port, &req("PUT", &part, "", b"")).starts_with("HTTP/1.1 2"));
            let mut up = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let mut whole = req("PUT", &part, "", b"fLaC-slow-upload");
            let rest = whole.split_off(whole.len() - 6);
            up.write_all(&whole).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            let mv = std::thread::spawn(move || ask(port, &req("MOVE", &part_c(), dest, b"")));
            std::thread::sleep(Duration::from_millis(600));
            assert!(!mv.is_finished(), "the rename waits for the upload");
            if finish {
                up.write_all(&rest).unwrap();
            } else {
                up.shutdown(std::net::Shutdown::Write).unwrap();
            }
            let _ = up.read_to_end(&mut Vec::new());
            mv.join().unwrap()
        };
        let mv = slow(true);
        assert!(mv.starts_with("HTTP/1.1 204"), "{mv}");
        assert_eq!(
            fs::read(root.join("MUSIC/Björk/t.flac")).unwrap(),
            b"fLaC-slow-upload"
        );
        let mv = slow(false);
        assert!(mv.starts_with("HTTP/1.1 409"), "{mv}");
        assert_eq!(
            fs::read(root.join("MUSIC/Björk/t.flac")).unwrap(),
            b"fLaC-slow-upload"
        );
        assert!(ask(port, &req("DELETE", &part, "", b"")).starts_with("HTTP/1.1 204"));
        fs::write(root.join("MUSIC/Björk/t.flac"), b"fLaC-song-bytes").unwrap();

        // Overwrite: F refuses an existing name.
        let mv2 = ask(
            port,
            &req(
                "COPY",
                &p("/MUSIC/old.mp3"),
                "Destination: /k7m2qx9p/MUSIC/Bj%C3%B6rk/t.flac\r\nOverwrite: F\r\n",
                b"",
            ),
        );
        assert!(mv2.starts_with("HTTP/1.1 412"), "{mv2}");
        let cp = ask(
            port,
            &req(
                "COPY",
                &p("/MUSIC/old.mp3"),
                "Destination: /k7m2qx9p/MUSIC/copy.mp3\r\n",
                b"",
            ),
        );
        assert!(
            cp.starts_with("HTTP/1.1 201")
                && fs::read(root.join("MUSIC/copy.mp3")).unwrap() == b"0123456789"
        );

        // macOS sends chunked PUTs.
        let chunked = b"PUT /k7m2qx9p/MUSIC/c.mp3 HTTP/1.1\r\nHost: x\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        assert!(ask(port, chunked).starts_with("HTTP/1.1 201"));
        assert_eq!(fs::read(root.join("MUSIC/c.mp3")).unwrap(), b"hello world");

        // Ranges, for a player reading a song from the share.
        let g = ask(
            port,
            &req("GET", &p("/MUSIC/old.mp3"), "Range: bytes=2-5\r\n", b""),
        );
        assert!(
            g.starts_with("HTTP/1.1 206")
                && g.ends_with("2345")
                && g.contains("Content-Range: bytes 2-5/10"),
            "{g}"
        );

        // Windows: LOCK makes the empty file, PROPPATCH sets its times, UNLOCK.
        let lk = ask(
            port,
            &req(
                "LOCK",
                &p("/MUSIC/new.mp3"),
                "",
                b"<?xml version=\"1.0\"?><D:lockinfo xmlns:D=\"DAV:\"/>",
            ),
        );
        assert!(
            lk.starts_with("HTTP/1.1 201") && lk.contains("Lock-Token: <opaquelocktoken:"),
            "{lk}"
        );
        let pp = b"<?xml version=\"1.0\" encoding=\"utf-8\" ?><D:propertyupdate xmlns:D=\"DAV:\" xmlns:Z=\"urn:schemas-microsoft-com:\"><D:set><D:prop><Z:Win32CreationTime>Thu, 05 Nov 2026 15:49:20 GMT</Z:Win32CreationTime><Z:Win32LastModifiedTime>Thu, 05 Nov 2026 15:49:20 GMT</Z:Win32LastModifiedTime><Z:Win32FileAttributes>00000020</Z:Win32FileAttributes></D:prop></D:set></D:propertyupdate>";
        let ans = ask(port, &req("PROPPATCH", &p("/MUSIC/new.mp3"), "", pp));
        assert!(ans.starts_with("HTTP/1.1 207"), "{ans}");
        assert!(ans.contains("xmlns:Z=\"urn:schemas-microsoft-com:\""));
        assert!(
            ans.contains(
                "<Z:Win32CreationTime/><Z:Win32LastModifiedTime/><Z:Win32FileAttributes/>"
            ),
            "{ans}"
        );
        let mt = fs::metadata(root.join("MUSIC/new.mp3"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(secs(mt), 1_793_893_760, "the computer's file time is kept");

        // Every answer closes its connection (WebClient would otherwise leave them idle).
        let h = ask(port, &req("HEAD", &p("/MUSIC/old.mp3"), "", b""));
        assert!(
            h.contains("Connection: close") && h.contains("Content-Type: audio/mpeg"),
            "{h}"
        );
        assert!(
            ask(port, &req("PROPFIND", &p("/MUSIC"), "Depth: 0\r\n", b""))
                .contains("Connection: close")
        );

        assert!(
            ask(port, &req("DELETE", &p("/MUSIC/old.mp3"), "", b"")).starts_with("HTTP/1.1 204")
        );
        assert!(!root.join("MUSIC/old.mp3").exists());
        assert!(
            ask(port, &req("DELETE", &p("/"), "", b"")).starts_with("HTTP/1.1 403"),
            "the drive itself stays"
        );
        assert!(ask(port, &req("GET", &p("/../x"), "", b"")).starts_with("HTTP/1.1 400"));
        assert!(
            crate::remote::take_uploaded() >= 6,
            "writes count toward the rescan"
        );

        // Ten wrong codes lock the share for a minute.
        for _ in 0..10 {
            assert!(ask(port, &req("PROPFIND", "/guess/", "", b"")).starts_with("HTTP/1.1 404"));
        }
        assert!(ask(port, &req("PROPFIND", &p("/"), "", b"")).starts_with("HTTP/1.1 429"));
        stop();
        std::thread::sleep(Duration::from_millis(300));
        let _ = fs::remove_dir_all(&root);
    }

    /// The SD card is a share of its own beside the drive: its own listing and free space, writes
    /// land on the card, and nothing moves between the two.
    #[test]
    fn the_sd_card_is_a_second_share() {
        let _g = serial();
        let base = std::env::temp_dir().join(format!("cinder-drive-sd-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (int, sd) = (base.join("int"), base.join("sd"));
        fs::create_dir_all(int.join("MUSIC")).unwrap();
        fs::create_dir_all(sd.join("MUSIC")).unwrap();
        fs::write(sd.join("MUSIC/card.flac"), b"card").unwrap();
        let port = start(&int, Some(&sd), "k7m2qx9p", false).unwrap();

        let list = ask(
            port,
            &req("PROPFIND", "/k7m2qx9p-sd/MUSIC/", "Depth: 1\r\n", b""),
        );
        assert!(list.starts_with("HTTP/1.1 207"), "{list}");
        assert!(
            list.contains("<D:href>/k7m2qx9p-sd/MUSIC/card.flac</D:href>"),
            "{list}"
        );
        let int_list = ask(
            port,
            &req("PROPFIND", "/k7m2qx9p/MUSIC/", "Depth: 1\r\n", b""),
        );
        assert!(
            !int_list.contains("card.flac"),
            "the drive does not show the card's files"
        );

        let put = ask(port, &req("PUT", "/k7m2qx9p-sd/MUSIC/new.flac", "", b"abc"));
        assert!(put.starts_with("HTTP/1.1 201"), "{put}");
        assert_eq!(fs::read(sd.join("MUSIC/new.flac")).unwrap(), b"abc");
        assert!(!int.join("MUSIC/new.flac").exists());

        let mv = ask(
            port,
            &req(
                "MOVE",
                "/k7m2qx9p-sd/MUSIC/new.flac",
                "Destination: http://x/k7m2qx9p/MUSIC/new.flac\r\n",
                b"",
            ),
        );
        assert!(
            mv.starts_with("HTTP/1.1 400"),
            "no move between the two: {mv}"
        );
        assert!(sd.join("MUSIC/new.flac").exists());
        stop();
        std::thread::sleep(Duration::from_millis(300));

        // Without a card, the `-sd` address is a wrong code like any other.
        let port = start(&int, None, "k7m2qx9p", false).unwrap();
        let none = ask(port, &req("PROPFIND", "/k7m2qx9p-sd/", "Depth: 0\r\n", b""));
        assert!(none.starts_with("HTTP/1.1 404"), "{none}");
        stop();
        std::thread::sleep(Duration::from_millis(300));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn no_share_while_the_drive_is_not_mounted() {
        // A plain folder is not a mount of its own: exactly the state USB storage mode leaves.
        let root = std::env::temp_dir().join(format!("cinder-drive-um-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        assert!(!mounted(&root));
        let _ = fs::remove_dir_all(&root);
    }
}
