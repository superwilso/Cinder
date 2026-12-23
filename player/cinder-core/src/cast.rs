//! Settings ▸ Wi-Fi ▸ Speakers: the queue played on a speaker on the home network — any UPnP AV
//! (DLNA) media renderer: network speakers (Sonos among them), most network AV receivers and smart
//! TVs, Kodi, BubbleUPnP and the like.
//!
//! The player stays in charge. It serves each song's own file over HTTP, untouched, and tells the
//! speaker to fetch it (AVTransport `SetAVTransportURI` + `Play`); then it watches the speaker's
//! transport state and sends the next song when one ends. Play/pause, skip and the volume keys go
//! to the speaker while a cast is on. Nothing here runs until the Speakers page asks: discovery is
//! one SSDP search (UDP multicast to 239.255.255.250:1900), control is SOAP over plain HTTP to the
//! speaker, and the file server listens only during a cast, on the player's Wi-Fi address and a
//! random port, for paths that carry a random token.

use std::collections::HashSet;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub struct Speaker {
    pub name: String,
    pub model: String,
    /// The AVTransport and RenderingControl control URLs.
    pub av: String,
    pub rc: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub object_id: i64,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub dur_ms: i64,
    /// The cover, served beside the song for the speaker's screen or app.
    pub cover: Option<crate::art_load::CoverRef>,
    /// Where the song and its cover are in the served list (`register` sets them).
    pub slot: usize,
    pub art_slot: usize,
}

// ── XML, just enough for device descriptions and SOAP answers ────────────────────────────────────

pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.bytes().take(11).position(|b| b == b';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' => {}
            c => out.push(c),
        }
    }
    out
}

/// The raw contents of every element whose local name is `name` (any namespace prefix), in order.
/// Elements of that name must not nest (true of everything read here: `service`, `controlURL`…).
pub fn elements<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    elements_full(xml, name)
        .into_iter()
        .map(|(_, b)| b)
        .collect()
}

/// [`elements`], each with its opening tag's inside (`res protocolInfo="…"`), for [`attr`].
pub fn elements_full<'a>(xml: &'a str, name: &str) -> Vec<(&'a str, &'a str)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = xml[at..].find('<') {
        let start = at + i + 1;
        at = start;
        let Some(end) = xml[start..].find('>') else {
            break;
        };
        let open = &xml[start..start + end];
        if open.starts_with(['/', '?', '!']) {
            continue;
        }
        let qname = open
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        if qname.rsplit(':').next() != Some(name) {
            continue;
        }
        let body = start + end + 1;
        if open.ends_with('/') {
            out.push((open, ""));
            continue;
        }
        let close = format!("</{qname}>");
        if let Some(j) = xml[body..].find(&close) {
            out.push((open, &xml[body..body + j]));
            at = body + j + close.len();
        }
    }
    out
}

/// An attribute of an opening tag from [`elements_full`], unescaped.
pub fn attr(open: &str, name: &str) -> Option<String> {
    let mut rest = open;
    while let Some(i) = rest.find(name) {
        let before = rest[..i].chars().last();
        let after = rest[i + name.len()..].trim_start();
        rest = &rest[i + name.len()..];
        if !before.is_some_and(char::is_whitespace) {
            continue;
        }
        let Some(v) = after.strip_prefix('=') else {
            continue;
        };
        let v = v.trim_start();
        let q = v.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let end = v[1..].find(q)?;
        return Some(unescape(&v[1..1 + end]));
    }
    None
}

/// The first `name` element's text, unescaped and trimmed.
pub fn tag(xml: &str, name: &str) -> Option<String> {
    elements(xml, name)
        .first()
        .map(|s| unescape(s.trim()))
        .filter(|s| !s.is_empty())
}

/// `rel` from the description at `base`: a full URL, a host-absolute path, or relative.
pub fn join(base: &str, rel: &str) -> String {
    if rel.starts_with("http://") || rel.starts_with("https://") {
        return rel.to_string();
    }
    let origin_end = base
        .find("://")
        .map(|s| base[s + 3..].find('/').map_or(base.len(), |p| s + 3 + p))
        .unwrap_or(base.len());
    if rel.starts_with('/') {
        return format!("{}{rel}", &base[..origin_end]);
    }
    let dir_end = base
        .rfind('/')
        .filter(|&i| i >= origin_end)
        .unwrap_or(origin_end);
    format!("{}/{rel}", &base[..dir_end])
}

/// A media renderer's description (fetched from its SSDP LOCATION). None when it has no
/// AVTransport. Sonos puts the renderer in an embedded device and names the room in `roomName`.
pub fn parse_description(xml: &str, location: &str) -> Option<Speaker> {
    let base = tag(xml, "URLBase").unwrap_or_else(|| location.to_string());
    let control = |kind: &str| {
        elements(xml, "service").into_iter().find_map(|s| {
            let ty = tag(s, "serviceType")?;
            ty.contains(&format!(":service:{kind}:"))
                .then(|| tag(s, "controlURL"))
                .flatten()
                .map(|u| join(&base, &u))
        })
    };
    let av = control("AVTransport")?;
    let name = tag(xml, "roomName")
        .or_else(|| tag(xml, "friendlyName"))
        .unwrap_or_else(|| "Speaker".into());
    Some(Speaker {
        name: name.chars().take(60).collect(),
        model: tag(xml, "modelName")
            .unwrap_or_default()
            .chars()
            .take(60)
            .collect(),
        av,
        rc: control("RenderingControl"),
    })
}

// ── HTTP client (plain HTTP on the home network) ─────────────────────────────────────────────────

fn dechunk(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < b.len() {
        let Some(nl) = b[at..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size = std::str::from_utf8(&b[at..at + nl])
            .ok()
            .and_then(|s| usize::from_str_radix(s.split(';').next()?.trim(), 16).ok())
            .unwrap_or(0);
        at += nl + 2;
        if size == 0 || size > b.len().saturating_sub(at) {
            break;
        }
        out.extend_from_slice(&b[at..at + size]);
        at += size + 2;
    }
    out
}

/// One request; the status and the body (at most 1 MB).
/// `host` or `host:port` (port 80 when none is given), resolved.
pub fn resolve(host: &str) -> Result<std::net::SocketAddr, String> {
    let target = if host.contains(':') {
        host.to_string()
    } else {
        format!("{host}:80")
    };
    target
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or_else(|| "no address".into())
}

pub fn http(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Result<(u32, String), String> {
    http_bytes(method, url, headers, body)
        .map(|(c, b)| (c, String::from_utf8_lossy(&b).into_owned()))
}

/// [`http`], the body as bytes (a picture).
pub fn http_bytes(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Result<(u32, Vec<u8>), String> {
    let rest = url.strip_prefix("http://").ok_or("not an http address")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let addr = resolve(host)?;
    let mut s =
        TcpStream::connect_timeout(&addr, Duration::from_secs(4)).map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(8)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(8)));
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Cinder/{} UPnP/1.0\r\nConnection: close\r\nContent-Length: {}\r\n",
        cinder_ui::cinder_version!(),
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.take(1 << 20)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("no answer")?;
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let code: u32 = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or("not HTTP")?;
    let mut payload = raw[split + 4..].to_vec();
    if head.lines().any(|l| {
        l.to_ascii_lowercase().starts_with("transfer-encoding:")
            && l.to_ascii_lowercase().contains("chunked")
    }) {
        payload = dechunk(&payload);
    }
    Ok((code, payload))
}

/// A UPnP action. Err carries the speaker's own error (`errorCode`/`errorDescription`).
pub fn soap(
    url: &str,
    service: &str,
    action: &str,
    args: &[(&str, &str)],
) -> Result<String, String> {
    let mut a = String::new();
    for (k, v) in args {
        a.push_str(&format!("<{k}>{}</{k}>", escape(v)));
    }
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} \
         xmlns:u=\"urn:schemas-upnp-org:service:{service}:1\">{a}</u:{action}></s:Body></s:Envelope>"
    );
    let sa = format!("\"urn:schemas-upnp-org:service:{service}:1#{action}\"");
    let (code, resp) = http(
        "POST",
        url,
        &[
            ("Content-Type", "text/xml; charset=\"utf-8\""),
            ("SOAPACTION", &sa),
        ],
        &body,
    )?;
    if code == 200 {
        return Ok(resp);
    }
    Err(
        match (tag(&resp, "errorCode"), tag(&resp, "errorDescription")) {
            (Some(c), Some(d)) => format!("{action}: {c} {d}"),
            (Some(c), None) => format!("{action}: error {c}"),
            _ => format!("{action}: HTTP {code}"),
        },
    )
}

// ── Discovery ─────────────────────────────────────────────────────────────────────────────────────

const SEARCH: &str =
    "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\n\
                      ST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n";

/// The LOCATION of an SSDP answer (http only).
pub fn location(answer: &str) -> Option<String> {
    answer.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        let v = v.trim();
        (k.trim().eq_ignore_ascii_case("location") && v.starts_with("http://"))
            .then(|| v.to_string())
    })
}

/// Every speaker that answers within `wait`, by name: UPnP/DLNA renderers (SSDP) and Google Cast
/// devices (mDNS, `chromecast.rs`), searched for side by side.
pub fn discover(wait: Duration) -> Result<Vec<Speaker>, String> {
    let cast = std::thread::Builder::new()
        .stack_size(96 * 1024)
        .spawn(move || crate::chromecast::discover(wait))
        .ok();
    let mut v = discover_upnp(wait)?;
    if let Some(found) = cast.and_then(|t| t.join().ok()) {
        v.extend(found);
    }
    v.sort_by_key(|a| a.name.to_lowercase());
    Ok(v)
}

/// The UPnP media renderers that answer within `wait`. Their descriptions are fetched in
/// parallel; one that does not answer in time is left out.
fn discover_upnp(wait: Duration) -> Result<Vec<Speaker>, String> {
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    let _ = sock.set_multicast_ttl_v4(2);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));
    let to = ("239.255.255.250", 1900);
    sock.send_to(SEARCH.as_bytes(), to)
        .map_err(|e| e.to_string())?;
    let t0 = Instant::now();
    let mut resent = false;
    let mut seen = HashSet::new();
    let mut buf = [0u8; 2048];
    while t0.elapsed() < wait {
        if !resent && t0.elapsed() > Duration::from_millis(800) {
            let _ = sock.send_to(SEARCH.as_bytes(), to); // UDP: once more, in case the first was lost
            resent = true;
        }
        if let Ok((n, _)) = sock.recv_from(&mut buf) {
            if let Some(l) = location(&String::from_utf8_lossy(&buf[..n])) {
                seen.insert(l);
            }
        }
    }
    let found = Arc::new(Mutex::new(Vec::new()));
    let threads: Vec<_> = seen
        .into_iter()
        .take(32)
        .map(|loc| {
            let found = found.clone();
            std::thread::Builder::new()
                .stack_size(128 * 1024)
                .spawn(move || {
                    if let Ok((200, xml)) = http("GET", &loc, &[], "") {
                        if let Some(sp) = parse_description(&xml, &loc) {
                            found.lock().unwrap().push(sp);
                        }
                    }
                })
        })
        .collect();
    for t in threads.into_iter().flatten() {
        let _ = t.join();
    }
    let mut v = std::mem::take(&mut *found.lock().unwrap());
    v.sort_by_key(|a| a.name.to_lowercase());
    v.dedup_by(|a, b| a.av == b.av);
    Ok(v)
}

// ── Serving the songs ─────────────────────────────────────────────────────────────────────────────

/// The type a speaker is told, by extension. None: not sent (DSD, which renderers do not play, and
/// anything unknown).
pub fn mime(path: &str) -> Option<&'static str> {
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "flac" => "audio/flac",
        "mp3" => "audio/mpeg",
        "m4a" | "mp4" | "alac" => "audio/mp4",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "aif" | "aiff" => "audio/aiff",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/opus",
        "wma" => "audio/x-ms-wma",
        _ => return None,
    })
}

/// A Range header against a file of `len` bytes: the first and last byte to send. None = the whole
/// file; Err = not satisfiable.
#[allow(clippy::result_unit_err)] // one way to fail: 416
pub fn range(h: Option<&str>, len: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(spec) = h.and_then(|h| h.trim().strip_prefix("bytes=")) else {
        return Ok(None);
    };
    let spec = spec.split(',').next().unwrap_or("").trim();
    let (a, b) = spec.split_once('-').ok_or(())?;
    let r = if a.is_empty() {
        let n: u64 = b.parse().map_err(|_| ())?;
        if n == 0 {
            return Err(());
        }
        (len.saturating_sub(n), len.saturating_sub(1))
    } else {
        let a: u64 = a.parse().map_err(|_| ())?;
        let b = if b.is_empty() {
            len.saturating_sub(1)
        } else {
            b.parse::<u64>().map_err(|_| ())?.min(len.saturating_sub(1))
        };
        (a, b)
    };
    if len == 0 || r.0 > r.1 || r.0 >= len {
        return Err(());
    }
    Ok(Some(r))
}

/// A file the cast serves: its path, type, and the byte window of it that is the content (a cover
/// embedded in a track), or None for the whole file.
type Served = (String, &'static str, Option<(u64, u64)>);

/// The address a speaker fetches song `i`'s cover from, when it has one.
pub fn art_url(base: &str, songs: &[Song], i: usize) -> Option<String> {
    let s = songs.get(i)?;
    let c = s.cover.as_ref()?;
    let ext = if c.mime == "image/png" { "png" } else { "jpg" };
    Some(format!("{base}/{}.{ext}", s.art_slot))
}

/// The address a speaker fetches song `i` from.
pub fn song_url(base: &str, songs: &[Song], i: usize) -> String {
    let s = &songs[i];
    let ext = s.path.rsplit_once('.').map_or("bin", |(_, e)| e);
    format!("{base}/{}.{}", s.slot, ext.to_ascii_lowercase())
}

/// Add `songs` and their covers to the served list and give each its slots. Only ever appended
/// to: a speaker re-reads the song it is playing by its address, so a slot never changes.
// ponytail: grows with every Up Next edit during one cast (about 100 B a song); fine for an evening.
fn register(files: &mut Vec<Served>, songs: &mut [Song]) {
    let (base, n) = (files.len(), songs.len());
    for (k, s) in songs.iter_mut().enumerate() {
        (s.slot, s.art_slot) = (base + k, base + n + k);
        let m = mime(&s.path).unwrap_or("application/octet-stream");
        files.push((s.path.clone(), m, None));
    }
    files.extend(songs.iter().map(|s| match &s.cover {
        Some(c) => (c.path.clone(), c.mime, Some((c.off, c.len))),
        None => (String::new(), "image/jpeg", None),
    }));
}

fn serve_file(mut c: TcpStream, token: &str, files: &RwLock<Vec<Served>>) {
    let Ok(read_half) = c.try_clone() else {
        return;
    };
    let mut r = BufReader::new(read_half);
    let Some(req) = crate::http_head::read_head(&mut r) else {
        return;
    };
    let head_only = req.method == "HEAD";
    let file = req
        .path
        .strip_prefix("/cast/")
        .and_then(|p| p.strip_prefix(token))
        .and_then(|p| p.strip_prefix('/'))
        .and_then(|p| p.split('.').next())
        .and_then(|i| i.parse::<usize>().ok())
        .and_then(|i| files.read().ok()?.get(i).cloned());
    let bad = |c: &mut TcpStream, status: &str| {
        let _ = c.write_all(
            format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        );
    };
    let (Some((path, ctype, window)), true) = (file, req.method == "GET" || head_only) else {
        return bad(&mut c, "404 Not Found");
    };
    let Ok(mut f) = std::fs::File::open(path) else {
        return bad(&mut c, "404 Not Found");
    };
    let (base, len) = match window {
        Some(w) => w,
        None => (0, f.metadata().map(|m| m.len()).unwrap_or(0)),
    };
    let (status, from, to) = match range(req.header("range"), len) {
        Ok(None) => ("200 OK", 0, len.saturating_sub(1)),
        Ok(Some((a, b))) => ("206 Partial Content", a, b),
        Err(()) => {
            let _ = c.write_all(
                format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            );
            return;
        }
    };
    let count = if len == 0 { 0 } else { to - from + 1 };
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {count}\r\nAccept-Ranges: bytes\r\n\
         transferMode.dlna.org: Streaming\r\ncontentFeatures.dlna.org: DLNA.ORG_OP=01;DLNA.ORG_FLAGS=01700000000000000000000000000000\r\n\
         Connection: close\r\n"
    );
    if status.starts_with("206") {
        head.push_str(&format!("Content-Range: bytes {from}-{to}/{len}\r\n"));
    }
    head.push_str("\r\n");
    if c.write_all(head.as_bytes()).is_err()
        || head_only
        || f.seek(SeekFrom::Start(base + from)).is_err()
    {
        return;
    }
    let mut left = count;
    let mut buf = vec![0u8; 64 * 1024];
    while left > 0 {
        let want = (left as usize).min(buf.len());
        let Ok(n) = f.read(&mut buf[..want]) else {
            return;
        };
        if n == 0 || c.write_all(&buf[..n]).is_err() {
            return;
        }
        left -= n as u64;
    }
}

/// The player's own address on the way to `url`'s host (no packet is sent: a UDP connect only
/// picks the route).
pub fn own_ip_towards(url: &str) -> Result<IpAddr, String> {
    let host = url
        .split_once("://")
        .and_then(|(_, r)| r.split('/').next())
        .ok_or("bad address")?;
    let addr = resolve(host)?;
    let s = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    s.connect(addr).map_err(|e| e.to_string())?;
    Ok(s.local_addr().map_err(|e| e.to_string())?.ip())
}

// ── The cast ──────────────────────────────────────────────────────────────────────────────────────

pub enum Cmd {
    Toggle,
    Next,
    Prev,
    Vol(i32),
    /// To this many ms into the song (a drag on Now Playing's bar).
    Seek(i64),
    Stop,
    /// Up Next changed: the songs from here on, and where the song playing is in them.
    Songs(Vec<Song>, usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// A cast is running.
    pub on: bool,
    pub speaker: String,
    /// The song playing, as an index into the songs `start` was given.
    pub index: usize,
    pub playing: bool,
    pub pos_ms: i64,
    pub dur_ms: i64,
    pub volume: Option<u32>,
    /// Why the last cast ended or what went wrong, for the page.
    pub note: String,
    /// Which cast this is (each `start` is a new one), and its speaker's control URL: a session
    /// that has been replaced must not write over its successor or stop its music.
    pub gen: u64,
    pub av: String,
}

static CMD: Mutex<Option<mpsc::Sender<Cmd>>> = Mutex::new(None);
static STATUS: Mutex<Option<Status>> = Mutex::new(None);
static GEN: AtomicU64 = AtomicU64::new(0);
/// What the cast's web server hands out (see `register`).
static SERVED: Mutex<Option<Arc<RwLock<Vec<Served>>>>> = Mutex::new(None);

/// Up Next changed during a cast: the speaker goes on with `songs` after the song playing, which
/// is `songs[index]`. False when no cast is on.
pub fn replace(mut songs: Vec<Song>, index: usize) -> bool {
    let Some(files) = SERVED.lock().unwrap().clone() else {
        return false;
    };
    if songs.is_empty() || !active() {
        return false;
    }
    register(&mut files.write().unwrap(), &mut songs);
    let index = index.min(songs.len() - 1);
    // Now, not when the session reads it: the screen must not look the old index up in the new list.
    set_status(status().gen, |s| s.index = index);
    send(Cmd::Songs(songs, index))
}

pub fn status() -> Status {
    STATUS.lock().unwrap().clone().unwrap_or_default()
}

/// Change the status, if cast `gen` is still the current one.
pub fn set_status(gen: u64, f: impl FnOnce(&mut Status)) {
    if let Some(s) = STATUS.lock().unwrap().as_mut().filter(|s| s.gen == gen) {
        f(s);
    }
}

/// Cast `gen` has been replaced by one on the same speaker (which needs no Stop from it).
fn replaced_on(gen: u64, av: &str) -> bool {
    STATUS
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|s| s.gen != gen && s.on && s.av == av)
}

pub fn active() -> bool {
    status().on
}

/// Why a session ends when the queue runs out (UPnP and Google Cast alike).
pub const PLAYED_TO_THE_END: &str = "Played to the end";

/// How long a speaker that played to the end keeps the next songs picked (#67).
pub const LINGER: Duration = Duration::from_secs(10 * 60);

/// The speaker (its control URL) a cast last played to the end on, and when.
static ENDED: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// The speaker that played to the end less than `LINGER` ago: songs picked now go back to it, and
/// Wi-Fi stays on for it. A queue that ran out used to hand the next one to the player (#67).
pub fn linger() -> Option<String> {
    ENDED
        .lock()
        .unwrap()
        .as_ref()
        .filter(|(_, at)| at.elapsed() < LINGER)
        .map(|(av, _)| av.clone())
}

/// A speaker fetches from the player, or may soon: Wi-Fi stays out of power save.
pub fn serving() -> bool {
    active() || linger().is_some()
}

/// Hand a command to the running cast. False when there is none.
pub fn send(cmd: Cmd) -> bool {
    CMD.lock()
        .unwrap()
        .as_ref()
        .is_some_and(|tx| tx.send(cmd).is_ok())
}

/// "0:03:21", "00:03:21.500" -> ms. None for "NOT_IMPLEMENTED" and the like.
pub fn hms_ms(s: &str) -> Option<i64> {
    let mut parts = s.trim().split(':');
    let h: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let sec: f64 = parts.next()?.parse().ok()?;
    parts
        .next()
        .is_none()
        .then_some(h * 3_600_000 + m * 60_000 + (sec * 1000.0) as i64)
}

pub fn ms_hms(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// The songs `ids` for a speaker, and where song `cur` of them is. Rows whose file is gone are left
/// out (and counted, so the start still points at the right song).
pub fn songs_of(db: &cinder_db::Db, ids: &[i64], cur: usize) -> (Vec<Song>, usize) {
    let tracks = db.tracks_by_object_ids(ids).unwrap_or_default();
    let (mut songs, mut start) = (Vec::new(), 0);
    // One cover lookup per album, not per song: Up Next can be the whole library.
    let mut covers: std::collections::HashMap<i64, Option<crate::art_load::CoverRef>> =
        std::collections::HashMap::new();
    for (row, id) in ids.iter().enumerate() {
        let Some(t) = tracks.get(id) else { continue };
        if row == cur {
            start = songs.len();
        }
        let cover = covers
            .entry(t.album_id.unwrap_or(-t.object_id))
            .or_insert_with(|| crate::art_load::cover_ref(db, t.object_id))
            .clone();
        songs.push(Song {
            object_id: t.object_id,
            path: t.filename.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            dur_ms: t.duration_raw.unwrap_or(0),
            cover,
            ..Song::default()
        });
    }
    (songs, start)
}

/// The DIDL-Lite a speaker shows for the song (title, artist, album) and plays from (`res`).
pub fn didl(s: &Song, url: &str, mime: &str, art: Option<&str>) -> String {
    let dur = if s.dur_ms > 0 {
        format!(" duration=\"{}.000\"", ms_hms(s.dur_ms))
    } else {
        String::new()
    };
    let art = art
        .map(|a| format!("<upnp:albumArtURI>{}</upnp:albumArtURI>", escape(a)))
        .unwrap_or_default();
    format!(
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\"><item id=\"cinder{}\" parentID=\"0\" restricted=\"1\">\
         <dc:title>{}</dc:title><dc:creator>{}</dc:creator><upnp:artist>{}</upnp:artist><upnp:album>{}</upnp:album>{art}\
         <upnp:class>object.item.audioItem.musicTrack</upnp:class><res protocolInfo=\"http-get:*:{mime}:*\"{dur}>{}</res>\
         </item></DIDL-Lite>",
        s.object_id,
        escape(&s.title),
        escape(&s.artist),
        escape(&s.artist),
        escape(&s.album),
        escape(url)
    )
}

/// Start playing `songs` from `start` (at `start_ms` into it) on `sp`, replacing any cast running.
pub fn start(sp: Speaker, mut songs: Vec<Song>, start: usize, start_ms: i64) -> Result<(), String> {
    if songs.is_empty() {
        return Err("Nothing to play".into());
    }
    stop();
    let ip = own_ip_towards(&sp.av)?;
    let listener = TcpListener::bind((ip, 0)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token: String = (crate::http_head::random(12)
        .ok_or("no random numbers")?
        .iter())
    .map(|x| format!("{x:02x}"))
    .collect();
    let mut served = Vec::new();
    register(&mut served, &mut songs);
    let files = Arc::new(RwLock::new(served));
    *SERVED.lock().unwrap() = Some(files.clone());
    let run = Arc::new(AtomicBool::new(true));
    {
        let (run, token, files) = (run.clone(), token.clone(), files.clone());
        let _ = listener.set_nonblocking(true);
        let busy = Arc::new(AtomicUsize::new(0));
        std::thread::Builder::new()
            .name("cinder-cast-http".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                while run.load(Ordering::SeqCst) {
                    let Ok((c, _)) = listener.accept() else {
                        std::thread::sleep(Duration::from_millis(100));
                        continue;
                    };
                    // A speaker opens a few connections at once (probe, range reads); more than
                    // eight at a time is not a speaker.
                    if busy.load(Ordering::SeqCst) >= 8 {
                        continue;
                    }
                    let _ = c.set_nonblocking(false);
                    let _ = c.set_read_timeout(Some(Duration::from_secs(20)));
                    let _ = c.set_write_timeout(Some(Duration::from_secs(60)));
                    let (token, files, done) = (token.clone(), files.clone(), busy.clone());
                    busy.fetch_add(1, Ordering::SeqCst);
                    let ok = std::thread::Builder::new()
                        .stack_size(160 * 1024)
                        .spawn(move || {
                            serve_file(c, &token, &files);
                            done.fetch_sub(1, Ordering::SeqCst);
                        });
                    if ok.is_err() {
                        busy.fetch_sub(1, Ordering::SeqCst);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
    }
    let base = format!("http://{ip}:{port}/cast/{token}");
    let (tx, rx) = mpsc::channel();
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    *CMD.lock().unwrap() = Some(tx);
    *STATUS.lock().unwrap() = Some(Status {
        on: true,
        speaker: sp.name.clone(),
        index: start.min(songs.len() - 1),
        gen,
        av: sp.av.clone(),
        ..Status::default()
    });
    let spawned = std::thread::Builder::new()
        .name("cinder-cast".into())
        .stack_size(192 * 1024)
        .spawn(move || {
            let first = start.min(songs.len() - 1);
            let note = if sp.av.starts_with(crate::chromecast::SCHEME) {
                crate::chromecast::session(&sp, songs, first, start_ms, &base, &rx, gen)
            } else {
                session(&sp, songs, first, start_ms, &base, &rx, gen)
            };
            run.store(false, Ordering::SeqCst);
            if note == PLAYED_TO_THE_END {
                *ENDED.lock().unwrap() = Some((sp.av.clone(), Instant::now()));
                crate::net::used();
            }
            eprintln!(
                "cinder-ffi: cast: ended on {}{}",
                sp.name,
                if note.is_empty() {
                    String::new()
                } else {
                    format!(" — {note}")
                }
            );
            set_status(gen, |s| {
                s.on = false;
                s.playing = false;
                s.note = note;
            });
        });
    if let Err(e) = spawned {
        set_status(gen, |s| s.on = false);
        return Err(e.to_string());
    }
    Ok(())
}

/// Ask the cast to end (the speaker is told to stop) and go on: a speaker that doesn't answer
/// must not hold the screen. [`status`] says `on` until it has gone.
pub fn ask_stop() {
    *ENDED.lock().unwrap() = None;
    let tx = CMD.lock().unwrap().take();
    if let Some(tx) = tx {
        let _ = tx.send(Cmd::Stop);
    }
}

/// [`ask_stop`], then waits at most a second for the cast to go: v0.4 calls this on the screen's
/// thread.
pub fn stop() {
    stop_within(Duration::from_secs(1));
}

/// [`ask_stop`], then waits at most `most` for the cast to go. Also when it was asked before: the
/// next cast's `start` waits here, or the old one's late Stop could silence it on the same speaker.
pub fn stop_within(most: Duration) {
    ask_stop();
    let t0 = Instant::now();
    while active() && t0.elapsed() < most {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The cast itself; returns why it ended ("" = asked to stop).
fn session(
    sp: &Speaker,
    mut songs: Vec<Song>,
    first: usize,
    start_ms: i64,
    base: &str,
    rx: &mpsc::Receiver<Cmd>,
    gen: u64,
) -> String {
    const AV: &str = "AVTransport";
    // `base` is http://<player>:<port>/cast/<token>; the token tells our songs from anyone else's.
    let token = base.rsplit('/').next().unwrap_or(base);
    let av = |action: &str, args: &[(&str, &str)]| {
        let mut a = vec![("InstanceID", "0")];
        a.extend_from_slice(args);
        soap(&sp.av, AV, action, &a)
    };
    let mut volume: Option<u32> = sp.rc.as_ref().and_then(|rc| {
        soap(
            rc,
            "RenderingControl",
            "GetVolume",
            &[("InstanceID", "0"), ("Channel", "Master")],
        )
        .ok()
        .and_then(|r| tag(&r, "CurrentVolume")?.parse().ok())
    });
    set_status(gen, |s| s.volume = volume);
    // Load song `i` (the next playable one from it, going `dir`), and play it.
    let load = |songs: &[Song], from: usize, dir: i64| -> Result<usize, String> {
        let mut i = from as i64;
        let mut last_err = String::from("Nothing here this speaker can play");
        let mut tries = 0;
        while i >= 0 && (i as usize) < songs.len() && tries < 4 {
            let s = &songs[i as usize];
            if let Some(m) = mime(&s.path) {
                let ext = s.path.rsplit_once('.').map_or("bin", |(_, e)| e);
                let url = song_url(base, songs, i as usize);
                let r = av(
                    "SetAVTransportURI",
                    &[
                        ("CurrentURI", &url),
                        (
                            "CurrentURIMetaData",
                            &didl(s, &url, m, art_url(base, songs, i as usize).as_deref()),
                        ),
                    ],
                )
                .and_then(|_| av("Play", &[("Speed", "1")]));
                match r {
                    Ok(_) => return Ok(i as usize),
                    Err(e) => {
                        eprintln!("cinder-ffi: cast: {} refused {}: {e}", sp.name, s.path);
                        last_err =
                            format!("{} would not play {}", sp.name, ext.to_ascii_uppercase());
                        tries += 1;
                    }
                }
            }
            i += dir;
        }
        Err(last_err)
    };
    let mut index = match load(&songs, first, 1) {
        Ok(i) => i,
        Err(e) => return e,
    };
    let mut seek_to = (start_ms > 5000).then_some(start_ms);
    let mut playing_seen = false; // this song has been seen PLAYING
    let mut paused = false; // we paused it
    let mut last_pos = 0i64;
    let mut dur = songs[index].dur_ms;
    let mut fails = 0;
    let mut loaded_at = Instant::now();
    let mut last_poll = Instant::now()
        .checked_sub(Duration::from_secs(5))
        .unwrap_or_else(Instant::now);
    set_status(gen, |s| {
        s.index = index;
        s.playing = true;
        s.pos_ms = 0;
        s.dur_ms = dur;
    });
    eprintln!(
        "cinder-ffi: cast: playing {} of {} on {} ({})",
        index + 1,
        songs.len(),
        sp.name,
        sp.model
    );
    loop {
        let mut go_to: Option<(usize, i64)> = None;
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Cmd::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                if !replaced_on(gen, &sp.av) {
                    let _ = av("Stop", &[]);
                }
                return String::new();
            }
            Ok(Cmd::Toggle) => {
                let r = if paused {
                    av("Play", &[("Speed", "1")])
                } else {
                    av("Pause", &[])
                };
                if r.is_ok() {
                    paused = !paused;
                    set_status(gen, |s| s.playing = !paused);
                }
            }
            Ok(Cmd::Next) => go_to = Some((index + 1, 1)),
            Ok(Cmd::Songs(new, i)) => {
                (songs, index) = (new, i);
                set_status(gen, |s| s.index = index);
            }
            Ok(Cmd::Prev) => {
                if last_pos > 3000 || index == 0 {
                    let _ = av("Seek", &[("Unit", "REL_TIME"), ("Target", "0:00:00")]);
                    last_pos = 0;
                } else {
                    go_to = Some((index - 1, -1));
                }
            }
            Ok(Cmd::Seek(ms)) => {
                if av("Seek", &[("Unit", "REL_TIME"), ("Target", &ms_hms(ms))]).is_ok() {
                    last_pos = ms;
                    set_status(gen, |s| s.pos_ms = ms);
                }
            }
            Ok(Cmd::Vol(d)) => {
                if let (Some(rc), Some(v)) = (sp.rc.as_ref(), volume) {
                    let nv = (v as i32 + d).clamp(0, 100) as u32;
                    let n = nv.to_string();
                    if soap(
                        rc,
                        "RenderingControl",
                        "SetVolume",
                        &[
                            ("InstanceID", "0"),
                            ("Channel", "Master"),
                            ("DesiredVolume", &n),
                        ],
                    )
                    .is_ok()
                    {
                        volume = Some(nv);
                        set_status(gen, |s| s.volume = volume);
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if go_to.is_none() && last_poll.elapsed() >= Duration::from_secs(2) {
            last_poll = Instant::now();
            let state = av("GetTransportInfo", &[])
                .ok()
                .and_then(|r| tag(&r, "CurrentTransportState"));
            let pos = av("GetPositionInfo", &[]).ok();
            match (&state, &pos) {
                (Some(st), Some(p)) => {
                    fails = 0;
                    let uri = tag(p, "TrackURI").unwrap_or_default();
                    if let Some(d) = tag(p, "TrackDuration")
                        .and_then(|d| hms_ms(&d))
                        .filter(|&d| d > 0)
                    {
                        dur = d;
                    }
                    let rel = tag(p, "RelTime").and_then(|t| hms_ms(&t));
                    if st == "PLAYING" && !uri.is_empty() && !uri.contains(token) {
                        return format!("Another app is using {}", sp.name);
                    }
                    if st == "PLAYING" {
                        playing_seen = true;
                        paused = false;
                        if let Some(ms) = seek_to.take() {
                            let _ = av("Seek", &[("Unit", "REL_TIME"), ("Target", &ms_hms(ms))]);
                        }
                    } else if st == "PAUSED_PLAYBACK" {
                        paused = true;
                    }
                    let stopped = st == "STOPPED" || st == "NO_MEDIA_PRESENT";
                    // A stopped speaker's position says nothing: a Sonos puts it back to 0:00:00
                    // at a song's end, which read as "stopped near the start" and ended the cast
                    // after every song (owner 12-07). Keep the last one heard while it played.
                    if let Some(r) = rel.filter(|_| !stopped) {
                        last_pos = r;
                    }
                    if stopped {
                        // No position ever heard: go by the time since the song was loaded.
                        let heard = if last_pos > 1000 {
                            last_pos
                        } else {
                            loaded_at.elapsed().as_millis() as i64
                        };
                        let near_end = dur > 0 && heard >= dur - 5000;
                        if playing_seen && (near_end || dur <= 0) {
                            go_to = Some((index + 1, 1));
                        } else if playing_seen {
                            return format!("{} stopped", sp.name);
                        } else if loaded_at.elapsed() > Duration::from_secs(20) {
                            // Loaded but never played: the speaker could not use the file.
                            go_to = Some((index + 1, 1));
                        }
                    }
                    let playing = st == "PLAYING" || st == "TRANSITIONING";
                    set_status(gen, |s| {
                        s.playing = playing && !paused;
                        s.pos_ms = last_pos;
                        s.dur_ms = dur;
                    });
                }
                _ => {
                    fails += 1;
                    if fails >= 5 {
                        return format!("Lost {}", sp.name);
                    }
                }
            }
        }
        if let Some((to, dir)) = go_to {
            if to >= songs.len() {
                let _ = av("Stop", &[]);
                return PLAYED_TO_THE_END.into();
            }
            index = match load(&songs, to, dir) {
                Ok(i) => i,
                Err(e) => return e,
            };
            playing_seen = false;
            paused = false;
            last_pos = 0;
            dur = songs[index].dur_ms;
            loaded_at = Instant::now();
            last_poll = Instant::now();
            set_status(gen, |s| {
                s.index = index;
                s.playing = true;
                s.pos_ms = 0;
                s.dur_ms = dur;
            });
        }
    }
}

/// For the tests of both apps, which cannot reach a `cfg(test)` item in this crate.
#[doc(hidden)]
pub mod test_support {
    use super::*;

    /// The casts share one status and one command channel, so the tests that start one take turns.
    pub static E2E: Mutex<()> = Mutex::new(());

    /// A cast's status without a speaker, for tests of what the screen shows. Take `E2E` first.
    pub fn set_status_for_test(st: Option<Status>) {
        *STATUS.lock().unwrap() = st;
    }

    /// A fake Sonos: each song gets one poll PLAYING near its end, then STOPPED with its position
    /// back at 0:00:00, as a Sonos reports it. Counts the songs it is given; answers at the URL
    /// returned.
    pub fn fake_sonos(loads: Arc<AtomicUsize>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let mut playing = false;
            for c in l.incoming() {
                let Ok(mut c) = c else { break };
                let mut r = BufReader::new(c.try_clone().unwrap());
                let Some(req) = crate::http_head::read_head(&mut r) else {
                    continue;
                };
                let n: usize = req
                    .header("content-length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; n];
                let _ = r.read_exact(&mut body);
                let action = req.header("soapaction").unwrap_or("").to_string();
                let reply = if action.contains("SetAVTransportURI") {
                    loads.fetch_add(1, Ordering::SeqCst);
                    String::new()
                } else if action.contains("GetTransportInfo") {
                    playing = !playing;
                    let st = if playing { "PLAYING" } else { "STOPPED" };
                    format!("<CurrentTransportState>{st}</CurrentTransportState>")
                } else if action.contains("GetPositionInfo") {
                    let at = if playing { "0:00:58" } else { "0:00:00" };
                    format!("<RelTime>{at}</RelTime><TrackDuration>0:01:00</TrackDuration>")
                } else {
                    String::new()
                };
                let xml = format!("<s:Envelope><s:Body><u:R>{reply}</u:R></s:Body></s:Envelope>");
                let _ = c.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{xml}",
                        xml.len()
                    )
                    .as_bytes(),
                );
            }
        });
        format!("http://127.0.0.1:{port}/av")
    }

    /// A speaker that takes `slow` ms over a Stop; `log` is what it has done, in order.
    pub fn slow_speaker(log: Arc<Mutex<Vec<String>>>, slow: Arc<AtomicU64>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let av = format!("http://{}/av", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for c in l.incoming() {
                let Ok(mut c) = c else { break };
                let (log, slow) = (log.clone(), slow.clone());
                std::thread::spawn(move || {
                    let mut r = BufReader::new(c.try_clone().unwrap());
                    let Some(req) = crate::http_head::read_head(&mut r) else {
                        return;
                    };
                    let n = req.header("content-length").and_then(|v| v.parse().ok());
                    let _ = r.read_exact(&mut vec![0u8; n.unwrap_or(0)]);
                    let action = req.header("soapaction").unwrap_or("");
                    let action = action.rsplit('#').next().unwrap_or("").replace('"', "");
                    if action == "Stop" {
                        std::thread::sleep(Duration::from_millis(slow.load(Ordering::SeqCst)));
                    }
                    log.lock().unwrap().push(action);
                    let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                });
            }
        });
        av
    }

    pub fn fake_song(dir: &std::path::Path, id: i64) -> Song {
        let p = dir.join(format!("{id}.mp3"));
        std::fs::write(&p, b"mp3").unwrap();
        Song {
            object_id: id,
            path: p.to_string_lossy().into(),
            dur_ms: 60_000,
            ..Song::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{fake_song, fake_sonos, slow_speaker, E2E};
    use super::*;

    /// The shape of a Sonos ZonePlayer description: the renderer is an embedded device, the room
    /// has its own element, and the control URLs are host-absolute.
    const SONOS: &str = r#"<?xml version="1.0" encoding="utf-8" ?>
<root xmlns="urn:schemas-upnp-org:device-1-0"><specVersion><major>1</major><minor>0</minor></specVersion>
<device><deviceType>urn:schemas-upnp-org:device:ZonePlayer:1</deviceType>
<friendlyName>192.168.1.20 - Sonos One - RINCON_000E58A1B2C301400</friendlyName>
<manufacturer>Sonos, Inc.</manufacturer><modelName>Sonos One</modelName><roomName>Living Room &amp; Kitchen</roomName>
<serviceList><service><serviceType>urn:schemas-upnp-org:service:AlarmClock:1</serviceType>
<controlURL>/AlarmClock/Control</controlURL></service></serviceList>
<deviceList>
<device><deviceType>urn:schemas-upnp-org:device:MediaServer:1</deviceType><serviceList>
<service><serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType><controlURL>/MediaServer/ContentDirectory/Control</controlURL></service>
</serviceList></device>
<device><deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType><serviceList>
<service><serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType><serviceId>urn:upnp-org:serviceId:RenderingControl</serviceId>
<controlURL>/MediaRenderer/RenderingControl/Control</controlURL><eventSubURL>/MediaRenderer/RenderingControl/Event</eventSubURL></service>
<service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><serviceId>urn:upnp-org:serviceId:AVTransport</serviceId>
<controlURL>/MediaRenderer/AVTransport/Control</controlURL></service>
</serviceList></device></deviceList></device></root>"#;

    /// A plain renderer: services on the root device, relative control URLs, a URLBase, prefixed tags.
    const PLAIN: &str = r#"<?xml version="1.0"?><root xmlns="urn:schemas-upnp-org:device-1-0">
<URLBase>http://192.168.1.30:49152/</URLBase><device><deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>
<friendlyName>Kitchen Radio</friendlyName><modelName>gmediarender</modelName><serviceList>
<service><serviceType>urn:schemas-upnp-org:service:ConnectionManager:1</serviceType><controlURL>upnp/control/cm</controlURL></service>
<service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><controlURL>upnp/control/rendertransport1</controlURL></service>
</serviceList></device></root>"#;

    #[test]
    fn descriptions_name_the_speaker_and_its_controls() {
        let s = parse_description(SONOS, "http://192.168.1.20:1400/xml/device_description.xml")
            .unwrap();
        assert_eq!(s.name, "Living Room & Kitchen");
        assert_eq!(s.model, "Sonos One");
        assert_eq!(
            s.av,
            "http://192.168.1.20:1400/MediaRenderer/AVTransport/Control"
        );
        assert_eq!(
            s.rc.as_deref(),
            Some("http://192.168.1.20:1400/MediaRenderer/RenderingControl/Control")
        );
        let p = parse_description(PLAIN, "http://192.168.1.30:49152/description.xml").unwrap();
        assert_eq!(
            (p.name.as_str(), p.model.as_str()),
            ("Kitchen Radio", "gmediarender")
        );
        assert_eq!(
            p.av,
            "http://192.168.1.30:49152/upnp/control/rendertransport1"
        );
        assert_eq!(
            p.rc, None,
            "no RenderingControl: no volume, still a speaker"
        );
        let server_only = SONOS.replace("service:AVTransport:1", "service:Other:1");
        assert_eq!(
            parse_description(&server_only, "http://x/"),
            None,
            "no AVTransport, not a speaker"
        );
    }

    #[test]
    fn xml_and_addresses() {
        assert_eq!(tag("<u:GetVolumeResponse xmlns:u=\"x\"><CurrentVolume>23</CurrentVolume></u:GetVolumeResponse>", "CurrentVolume").as_deref(), Some("23"));
        assert_eq!(elements("<a/><a>x</a>", "a"), vec!["", "x"]);
        assert_eq!(
            unescape("&lt;b&gt; &amp;amp; &#233;&#x41; &bogus; &"),
            "<b> &amp; \u{e9}A &bogus; &"
        );
        assert_eq!(
            escape("<\"Tom & Jerry's\">\u{1}"),
            "&lt;&quot;Tom &amp; Jerry&apos;s&quot;&gt;"
        );
        assert_eq!(join("http://h:1/a/desc.xml", "ctl"), "http://h:1/a/ctl");
        assert_eq!(join("http://h:1/a/desc.xml", "/ctl"), "http://h:1/ctl");
        assert_eq!(join("http://h:1", "ctl"), "http://h:1/ctl");
        assert_eq!(join("http://h:1/", "http://o/x"), "http://o/x");
        let answer = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age = 1800\r\nLocation: http://192.168.1.20:1400/xml/device_description.xml\r\nST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n";
        assert_eq!(
            location(answer).as_deref(),
            Some("http://192.168.1.20:1400/xml/device_description.xml")
        );
        assert_eq!(
            location("HTTP/1.1 200 OK\r\nLOCATION: https://x/\r\n"),
            None,
            "http only"
        );
    }

    #[test]
    fn files_ranges_and_times() {
        assert_eq!(mime("/a/B.FLAC"), Some("audio/flac"));
        assert_eq!(mime("/a/b.m4a"), Some("audio/mp4"));
        assert_eq!(mime("/a/b.dsf"), None, "DSD is not sent");
        assert_eq!(range(None, 100), Ok(None));
        assert_eq!(range(Some("bytes=0-"), 100), Ok(Some((0, 99))));
        assert_eq!(range(Some("bytes=10-19"), 100), Ok(Some((10, 19))));
        assert_eq!(range(Some("bytes=90-500"), 100), Ok(Some((90, 99))));
        assert_eq!(range(Some("bytes=-10"), 100), Ok(Some((90, 99))));
        assert_eq!(range(Some("bytes=100-"), 100), Err(()));
        assert_eq!(range(Some("bytes=5-2"), 100), Err(()));
        assert_eq!(hms_ms("0:03:21"), Some(201_000));
        assert_eq!(hms_ms("01:00:00.500"), Some(3_600_500));
        assert_eq!(hms_ms("NOT_IMPLEMENTED"), None);
        assert_eq!(ms_hms(3_725_000), "1:02:05");
        let d = didl(
            &Song {
                object_id: 7,
                title: "A & B".into(),
                artist: "<C>".into(),
                dur_ms: 61_000,
                ..Song::default()
            },
            "http://p/x?a=1&b=2",
            "audio/flac",
            None,
        );
        assert!(d.contains("<dc:title>A &amp; B</dc:title>") && d.contains("&lt;C&gt;"));
        assert!(!d.contains("albumArtURI"));
        let with_art = didl(
            &Song::default(),
            "http://p/0.flac",
            "audio/flac",
            Some("http://p/2.jpg"),
        );
        assert!(with_art.contains("<upnp:albumArtURI>http://p/2.jpg</upnp:albumArtURI>"));
        assert!(d.contains("protocolInfo=\"http-get:*:audio/flac:*\" duration=\"0:01:01.000\">http://p/x?a=1&amp;b=2</res>"));
        assert_eq!(
            dechunk(b"4\r\nWiki\r\n6\r\npedia \r\n0\r\n\r\n"),
            b"Wikipedia "
        );
        // A size as large as a number goes adds up to less than nothing.
        let max = format!("4\r\nWiki\r\n{:X}\r\npedia\r\n", usize::MAX);
        assert_eq!(dechunk(max.as_bytes()), b"Wiki");
    }

    /// #67: a queue played to its end keeps its speaker for the next songs picked, and Wi-Fi up
    /// for it, until `LINGER` passes or the cast is stopped.
    #[test]
    fn a_speaker_that_played_to_the_end_lingers() {
        let _one = E2E.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("cinder-linger-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.mp3");
        std::fs::write(&a, b"mp3").unwrap();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        // Plays the one song, then reports it stopped at its end.
        std::thread::spawn(move || {
            let mut polls = 0;
            for c in l.incoming() {
                let Ok(mut c) = c else { break };
                let mut r = BufReader::new(c.try_clone().unwrap());
                let Some(req) = crate::http_head::read_head(&mut r) else {
                    continue;
                };
                let n: usize = req
                    .header("content-length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; n];
                let _ = r.read_exact(&mut body);
                let action = req.header("soapaction").unwrap_or("").to_string();
                let reply = if action.contains("GetTransportInfo") {
                    polls += 1;
                    let st = if polls >= 2 { "STOPPED" } else { "PLAYING" };
                    format!("<CurrentTransportState>{st}</CurrentTransportState>")
                } else if action.contains("GetPositionInfo") {
                    "<RelTime>0:00:59</RelTime><TrackDuration>0:01:00</TrackDuration>".into()
                } else {
                    String::new()
                };
                let xml = format!("<s:Envelope><s:Body><u:R>{reply}</u:R></s:Body></s:Envelope>");
                let _ = c.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{xml}",
                        xml.len()
                    )
                    .as_bytes(),
                );
            }
        });
        let av = format!("http://127.0.0.1:{port}/av");
        let sp = Speaker {
            name: "Test".into(),
            model: "fake".into(),
            av: av.clone(),
            rc: None,
        };
        let song = Song {
            object_id: 1,
            path: a.to_string_lossy().into(),
            dur_ms: 60_000,
            ..Song::default()
        };
        start(sp, vec![song], 0, 0).unwrap();
        let t0 = Instant::now();
        while active() && t0.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(status().note, PLAYED_TO_THE_END);
        assert_eq!(linger(), Some(av), "the speaker keeps the next songs");
        assert!(serving(), "and Wi-Fi stays up for it");
        stop();
        assert_eq!(linger(), None, "stopping the cast lets it go");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A pretend speaker on 127.0.0.1: answers SOAP, plays the first song to its end, then stops
    /// it, and fetches part of each file it is given the way a real one does (a Range request).
    #[test]
    fn a_cast_plays_on_through_the_queue_and_stops() {
        let _one = E2E.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("cinder-cast-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.flac");
        let b = dir.join("b.mp3");
        std::fs::write(&a, b"0123456789abcdef").unwrap();
        std::fs::write(&b, b"mp3 bytes").unwrap();
        // Song one's cover is embedded in the middle of a file, as in a FLAC's picture block.
        let c = dir.join("c.flac");
        std::fs::write(&c, b"xxJPEGDATAyy").unwrap();
        let songs = vec![
            Song {
                object_id: 1,
                path: a.to_string_lossy().into(),
                title: "One".into(),
                dur_ms: 60_000,
                cover: Some(crate::art_load::CoverRef {
                    path: c.to_string_lossy().into(),
                    off: 2,
                    len: 8,
                    mime: "image/jpeg",
                }),
                ..Song::default()
            },
            Song {
                object_id: 2,
                path: b.to_string_lossy().into(),
                title: "Two".into(),
                dur_ms: 60_000,
                ..Song::default()
            },
        ];
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let got: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        {
            let (log, got) = (log.clone(), got.clone());
            std::thread::spawn(move || {
                let mut uri = String::new();
                let mut polls = 0;
                for c in l.incoming() {
                    let Ok(mut c) = c else { break };
                    let mut r = BufReader::new(c.try_clone().unwrap());
                    let Some(req) = crate::http_head::read_head(&mut r) else {
                        continue;
                    };
                    let n: usize = req
                        .header("content-length")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    let mut body = vec![0u8; n];
                    r.read_exact(&mut body).unwrap();
                    let body = String::from_utf8_lossy(&body).into_owned();
                    let action = req
                        .header("soapaction")
                        .unwrap_or("")
                        .rsplit('#')
                        .next()
                        .unwrap_or("")
                        .trim_matches('"')
                        .to_string();
                    log.lock().unwrap().push(action.clone());
                    let reply = match action.as_str() {
                        "SetAVTransportURI" => {
                            uri = tag(&body, "CurrentURI").unwrap();
                            assert!(tag(&body, "CurrentURIMetaData").unwrap().contains("<dc:title>"), "metadata arrives as DIDL");
                            // Fetch the first ten bytes, as a speaker probing the file would.
                            let (code, text) = http("GET", &uri, &[("Range", "bytes=0-9")], "").unwrap();
                            got.lock().unwrap().push(format!("{code} {text}"));
                            // And the cover, when the DIDL names one.
                            let meta = tag(&body, "CurrentURIMetaData").unwrap();
                            if let Some(art) = tag(&meta, "albumArtURI") {
                                let (code, text) = http("GET", &art, &[], "").unwrap();
                                got.lock().unwrap().push(format!("art {code} {text}"));
                            }
                            polls = 0;
                            String::new()
                        }
                        "GetVolume" => "<CurrentVolume>20</CurrentVolume>".into(),
                        "GetTransportInfo" => {
                            polls += 1;
                            let first = uri.contains("/0.");
                            let st = if first && polls >= 2 { "STOPPED" } else { "PLAYING" };
                            format!("<CurrentTransportState>{st}</CurrentTransportState>")
                        }
                        "GetPositionInfo" => format!("<TrackURI>{}</TrackURI><RelTime>0:00:58</RelTime><TrackDuration>0:01:00</TrackDuration>", escape(&uri)),
                        _ => String::new(),
                    };
                    let xml =
                        format!("<s:Envelope><s:Body><u:R>{reply}</u:R></s:Body></s:Envelope>");
                    let _ = c.write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{xml}",
                            xml.len()
                        )
                        .as_bytes(),
                    );
                }
            });
        }
        let sp = Speaker {
            name: "Test".into(),
            model: "fake".into(),
            av: format!("http://127.0.0.1:{port}/av"),
            rc: Some(format!("http://127.0.0.1:{port}/rc")),
        };
        start(sp, songs, 0, 0).unwrap();
        let t0 = Instant::now();
        while status().index != 1 && t0.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(
            status().index,
            1,
            "the second song followed the first by itself"
        );
        assert_eq!(status().volume, Some(20));
        assert!(send(Cmd::Vol(3)));
        assert!(
            send(Cmd::Seek(30_000)),
            "a drag on the bar reaches the speaker"
        );
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(status().volume, Some(23));
        stop();
        assert!(!active());
        let log = log.lock().unwrap().clone();
        let count = |a: &str| log.iter().filter(|x| *x == a).count();
        assert_eq!(count("SetAVTransportURI"), 2, "{log:?}");
        assert_eq!(count("Play"), 2, "{log:?}");
        assert_eq!(log.last().map(String::as_str), Some("Stop"), "{log:?}");
        assert!(log.contains(&"SetVolume".to_string()));
        assert_eq!(count("Seek"), 1, "{log:?}");
        let got = got.lock().unwrap().clone();
        assert_eq!(
            got,
            vec![
                "206 0123456789".to_string(),
                "art 200 JPEGDATA".to_string(),
                "206 mp3 bytes".to_string()
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn wait_for_the_end() {
        let t0 = Instant::now();
        while active() && t0.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// A Sonos at a song's end: STOPPED, its position back at 0:00:00. The cast plays on to the
    /// next song instead of reading it as stopped near the start (owner 12-07).
    #[test]
    fn a_speaker_that_resets_its_position_at_the_end_plays_on() {
        let _one = E2E.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("cinder-sonos-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let loads = Arc::new(AtomicUsize::new(0));
        let av = fake_sonos(loads.clone());
        let sp = Speaker {
            name: "Sonos".into(),
            model: "fake".into(),
            av,
            rc: None,
        };
        start(sp, vec![fake_song(&dir, 1), fake_song(&dir, 2)], 0, 0).unwrap();
        wait_for_the_end();
        assert_eq!(loads.load(Ordering::SeqCst), 2, "both songs were loaded");
        assert_eq!(status().note, PLAYED_TO_THE_END);
        stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A song queued during a cast reaches the speaker after the one playing; the song playing
    /// keeps its address (owner 12-07).
    #[test]
    fn a_song_queued_during_a_cast_plays_on_the_speaker() {
        let _one = E2E.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("cinder-queued-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let loads = Arc::new(AtomicUsize::new(0));
        let av = fake_sonos(loads.clone());
        let sp = Speaker {
            name: "Sonos".into(),
            model: "fake".into(),
            av,
            rc: None,
        };
        let (a, b, c) = (fake_song(&dir, 1), fake_song(&dir, 2), fake_song(&dir, 3));
        start(sp, vec![a.clone(), b.clone()], 0, 0).unwrap();
        assert!(replace(vec![a.clone(), c, b], 0));
        let files = SERVED.lock().unwrap().clone().unwrap();
        assert_eq!(
            files.read().unwrap()[0].0,
            a.path,
            "the song playing keeps slot 0"
        );
        assert_eq!(files.read().unwrap().len(), 4 + 6, "appended, never moved");
        wait_for_the_end();
        assert_eq!(
            loads.load(Ordering::SeqCst),
            3,
            "the queued song played too"
        );
        assert_eq!(status().note, PLAYED_TO_THE_END);
        stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A new cast on the same speaker, started straight after [`ask_stop`].
    #[test]
    fn a_cast_started_after_asking_is_not_silenced_by_the_old_one() {
        let _one = E2E.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("cinder-cast-ask-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let slow = Arc::new(AtomicU64::new(300));
        let av = slow_speaker(log.clone(), slow.clone());
        let cast = || {
            let sp = Speaker {
                name: "Living Room".into(),
                model: "Sonos One".into(),
                av: av.clone(),
                rc: None,
            };
            start(sp, vec![fake_song(&dir, 1)], 0, 0).unwrap();
        };
        let plays = |n: usize| {
            let t0 = Instant::now();
            while log.lock().unwrap().iter().filter(|a| *a == "Play").count() < n {
                assert!(t0.elapsed() < Duration::from_secs(5), "no Play");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        cast();
        plays(1);
        ask_stop();
        cast();
        plays(2);
        std::thread::sleep(Duration::from_millis(400));
        let did: Vec<String> = log.lock().unwrap().clone();
        let of = |w: &str| did.iter().rposition(|a| a == w).unwrap();
        assert!(of("Stop") < of("Play"), "{did:?}");
        // Slower than the wait: the old one ends under the new one, and leaves its status alone.
        slow.store(1500, Ordering::SeqCst);
        ask_stop();
        cast();
        let new = status().gen;
        std::thread::sleep(Duration::from_millis(900));
        assert_eq!(
            (status().gen, active(), status().note),
            (new, true, "".into())
        );
        slow.store(0, Ordering::SeqCst);
        stop();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
