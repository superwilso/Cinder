//! Linking Last.fm and ListenBrainz from the phone, over a real socket. The account files are in a
//! folder of their own and curl is a script here: no network, nothing on /contents.
use super::*;
use std::net::Ipv4Addr;
use std::path::PathBuf;

const KEY32: &str = "0123456789abcdef0123456789abcdef";
const SECRET: &str = "fedcba9876543210fedcba9876543210";
const TOKEN: &str = "11111111-2222-3333-4444-555555555555";
const LB: &str = "cinder_listenbrainz.txt";
const LF: &str = "cinder_lastfm.txt";

/// last.fm, as far as a sign-in goes: `allowed` there = "Yes, allow access" was pressed; `wait`
/// there = the answer is slow.
const CURL: &str = r#"#!/bin/sh
d=${0%/*}
for url; do :; done
echo "$*" >>"$d/calls"
case $url in
*auth.getToken*) printf '{"token":"tokenFromLastfm"}\n200';;
*auth.getSession*)
  while [ -e "$d/wait" ]; do sleep 0.01; done
  if [ -e "$d/allowed" ]; then printf '{"session":{"name":"alice","key":"sessionFromLastfm"}}\n200'
  else printf '{"message":"Unauthorized Token","error":14}\n403'; fi;;
esac
"#;

struct Player {
    dir: PathBuf,
    at: SocketAddrV4,
    cookie: String,
    _turn: std::sync::MutexGuard<'static, ()>,
}

impl Drop for Player {
    fn drop(&mut self) {
        remote::stop();
        while remote::take_cmd().is_some() {}
        crate::usb::hold(false);
        wifi::reset();
        for var in [
            "CINDER_REMOTE_PHONES",
            "CINDER_ACCOUNT_DIR",
            "CINDER_CURL",
            "CINDER_MD5SUM",
        ] {
            std::env::remove_var(var);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn send_on(at: SocketAddrV4, request: &str) -> String {
    let mut stream = TcpStream::connect(at).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    // Whatever was asked, a secret never comes back; the key and token only in the link to open.
    let url = answer.contains("{\"url\":");
    for secret in [SECRET, TOKEN, "sessionFromLastfm"] {
        assert!(!answer.contains(secret), "{answer}");
    }
    assert!(
        url || !answer.contains(KEY32) && !answer.contains("tokenFromLastfm"),
        "{answer}"
    );
    answer
}

fn request(method: &str, path: &str, headers: &str, body: &str) -> String {
    format!(
        "{method} {path} HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

impl Player {
    /// Joined to a network, the remote serving `api`, one phone paired.
    fn new(api: remote::Api) -> Player {
        use std::os::unix::fs::PermissionsExt;
        let turn = settings::fresh();
        crate::usb::hold(false);
        while remote::take_cmd().is_some() {}
        let dir = std::env::temp_dir().join(format!("cinder-app5-accounts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let curl = dir.join("curl");
        std::fs::write(&curl, CURL).unwrap();
        std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::env::set_var("CINDER_REMOTE_PHONES", dir.join("phones"));
        std::env::set_var("CINDER_ACCOUNT_DIR", &dir);
        std::env::set_var("CINDER_CURL", curl);
        std::env::set_var("CINDER_MD5SUM", "md5sum");
        std::fs::write(dir.join("settings"), "").unwrap();
        let file = std::ffi::CString::new(dir.join("settings").to_str().unwrap()).unwrap();
        unsafe { settings::cinder_settings_load(file.as_ptr()) };
        wifi::cinder_set_wifi_installed(1);
        let status = c"state=connected\nssid=6162\nip=127.0.0.1\n";
        unsafe { wifi::cinder_set_wifi_status(status.as_ptr(), c"".as_ptr()) }
        let port = remote::start_with("123456", page, api).unwrap();
        let at = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let login = send_on(at, &request("POST", "/login", "", "code=123456"));
        let cookie = login
            .lines()
            .find_map(|s| s.strip_prefix("Set-Cookie: "))
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();
        Player {
            dir,
            at,
            cookie,
            _turn: turn,
        }
    }

    fn v5() -> Player {
        Player::new(remote::Api::Library(Ipv4Addr::LOCALHOST, library::API))
    }

    fn headers(&self) -> String {
        format!("Cookie: {}\r\nX-Cinder: 1\r\n", self.cookie)
    }
    fn get(&self) -> String {
        let answer = send_on(
            self.at,
            &request("GET", "/api/accounts", &self.headers(), ""),
        );
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        answer.split_once("\r\n\r\n").unwrap().1.to_string()
    }
    fn post(&self, path: &str, body: &str) -> String {
        send_on(self.at, &request("POST", path, &self.headers(), body))
    }
    fn file(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.dir.join(name)).ok()
    }
    fn there(&self, name: &str) -> PathBuf {
        let path = self.dir.join(name);
        std::fs::write(&path, "").unwrap();
        path
    }
}

fn status(answer: &str, code: &str) {
    assert!(
        answer.starts_with(&format!("HTTP/1.1 {code}")),
        "want {code}: {answer}"
    );
}

const POSTS: [(&str, &str); 5] = [
    ("/api/lb", TOKEN),
    ("/api/lb/unlink", ""),
    ("/api/lastfm/start", ""),
    ("/api/lastfm/finish", ""),
    ("/api/lastfm/unlink", ""),
];

#[test]
fn only_a_paired_phone_on_this_page() {
    let p = Player::v5();
    let cookie = format!("Cookie: {}\r\n", p.cookie);
    status(
        &send_on(p.at, &request("GET", "/api/accounts", "", "")),
        "403",
    );
    for (path, body) in POSTS {
        for headers in ["X-Cinder: 1\r\n", cookie.as_str()] {
            status(&send_on(p.at, &request("POST", path, headers, body)), "403");
        }
    }
    assert_eq!(p.file(LB), None);
    // Every other path stays unknown.
    status(&p.post("/api/playlist/1", ""), "404");
    status(&p.post("/api/lb/", TOKEN), "404");
}

#[test]
fn listenbrainz_links_and_unlinks_and_send_plays_comes_on() {
    let p = Player::v5();
    assert_eq!(
        p.get(),
        r#"{"lastfm":null,"lb":false,"send":false,"pending":false}"#
    );
    status(&p.post("/api/lb", "no"), "400");
    assert_eq!(p.file(LB), None);
    assert_eq!(cinder_remote_take_action(), 0);
    status(&p.post("/api/lb", &format!("{TOKEN}\n")), "204");
    assert_eq!(p.file(LB), Some(format!("{TOKEN}\n")));
    // Connected, so the shell is asked to send at once; the switch is saved.
    assert_eq!(cinder_remote_take_action(), 68);
    assert_eq!(wifi::cinder_wifi_lb(), 1);
    until(|| p.file("settings").is_some_and(|s| s.contains("wifi_lb=1")));
    assert_eq!(
        p.get(),
        r#"{"lastfm":null,"lb":true,"send":true,"pending":false}"#
    );
    // Linked again with it on already: on, not toggled off. The old file is replaced, never
    // rewritten where it lies: a cut leaves a whole file.
    std::fs::hard_link(p.dir.join(LB), p.dir.join("old")).unwrap();
    status(&p.post("/api/lb", "aaaaaaaa"), "204");
    assert_eq!(p.file("old"), Some(format!("{TOKEN}\n")));
    assert_eq!(cinder_remote_take_action(), 68);
    assert_eq!(wifi::cinder_wifi_lb(), 1);
    status(&p.post("/api/lb/unlink", ""), "204");
    status(&p.post("/api/lb/unlink", ""), "204"); // not there is done
    assert_eq!(p.file(LB), None);
    assert_eq!(cinder_remote_take_action(), 0);
    assert_eq!(
        p.get(),
        r#"{"lastfm":null,"lb":false,"send":true,"pending":false}"#
    );
    // A folder where the file would be cannot be removed: said, not passed over.
    std::fs::create_dir(p.dir.join(LB)).unwrap();
    status(&p.post("/api/lb/unlink", ""), "400");
    std::fs::create_dir(p.dir.join(LF)).unwrap();
    status(&p.post("/api/lastfm/unlink", ""), "400");
}

#[test]
fn a_full_queue_and_a_dropped_network_still_switch_send_plays_on() {
    let p = Player::new(remote::Api::Full(|_, _| None));
    for _ in 0..16 {
        status(&p.post("/api/like", ""), "204");
    }
    status(&p.post("/api/lb", TOKEN), "204");
    status(&p.post("/api/lb", TOKEN), "204");
    let queued: Vec<_> = std::iter::from_fn(remote::take_cmd).collect();
    assert_eq!(queued.len(), 17, "one SendPlays past the limit, no more");
    assert_eq!(queued[16], remote::Cmd::SendPlays);
    drop(p);

    let p = Player::v5();
    status(&p.post("/api/lb", TOKEN), "204");
    wifi::reset(); // the network went before the shell's next frame
    assert_eq!(cinder_remote_take_action(), 0, "nothing to send over");
    assert_eq!(wifi::cinder_wifi_lb(), 1);
}

#[test]
fn lastfm_signs_in_once_allowed() {
    let p = Player::v5();
    let pair = format!("{KEY32}\n{SECRET}");
    status(&p.post("/api/lastfm/start", "short\nshort"), "400");
    let early = p.post("/api/lastfm/finish", "");
    status(&early, "400");
    assert!(early.ends_with("Start again: no sign-in is waiting"));
    let start = p.post("/api/lastfm/start", &pair);
    status(&start, "200");
    assert!(start.ends_with(&format!(
        r#"{{"url":"https://www.last.fm/api/auth/?api_key={KEY32}&token=tokenFromLastfm"}}"#
    )));
    assert!(p.get().contains(r#""pending":true"#));
    let early = p.post("/api/lastfm/finish", "");
    status(&early, "400");
    assert!(early.contains("Not allowed yet"), "{early}");
    assert_eq!(p.file(LF), None);
    assert!(p.get().contains(r#""pending":true"#), "still waiting");
    assert_eq!(cinder_remote_take_action(), 0);
    p.there("allowed");
    let done = p.post("/api/lastfm/finish", "");
    status(&done, "200");
    assert!(done.ends_with(r#"{"user":"alice"}"#), "{done}");
    assert_eq!(
        p.file(LF),
        Some(cinder_core::net::lf_conf(
            KEY32,
            SECRET,
            "sessionFromLastfm",
            "alice"
        ))
    );
    assert_eq!(cinder_remote_take_action(), 68);
    assert_eq!(
        p.get(),
        r#"{"lastfm":"alice","lb":false,"send":true,"pending":false}"#
    );
    let calls = p.file("calls").unwrap();
    assert!(calls.contains("--proto =https --proto-redir =https"));
    assert!(calls.contains(" https://ws.audioscrobbler.com/2.0/?") && !calls.contains(SECRET));
    status(&p.post("/api/lastfm/unlink", ""), "204");
    assert_eq!(p.file(LF), None);
    assert!(p.get().contains(r#""lastfm":null"#));
    // Unlinking also drops a sign-in that was waiting.
    status(&p.post("/api/lastfm/start", &pair), "200");
    status(&p.post("/api/lastfm/unlink", ""), "204");
    assert!(p.get().contains(r#""pending":false"#));
    status(&p.post("/api/lastfm/finish", ""), "400");
    assert_eq!(p.file(LF), None);
}

fn locked_out(p: &Player) {
    std::fs::write(p.dir.join(LB), "kept lb").unwrap();
    std::fs::write(p.dir.join(LF), "kept lf").unwrap();
    crate::usb::hold(true);
    for (path, body) in POSTS {
        status(&p.post(path, body), "423");
    }
    status(
        &p.post("/api/lastfm/start", &format!("{KEY32}\n{SECRET}")),
        "423",
    );
    assert_eq!(p.file(LB).unwrap(), "kept lb");
    assert_eq!(p.file(LF).unwrap(), "kept lf");
    assert_eq!(p.file("calls"), None, "last.fm not asked either");
    // Not "nothing is linked": the files cannot be seen.
    let ask = request("GET", "/api/accounts", &p.headers(), "");
    status(&send_on(p.at, &ask), "423");
    crate::usb::hold(false);
}

#[test]
fn nothing_is_written_while_a_computer_has_the_drive() {
    let p = Player::new(remote::Api::Full(|_, _| None));
    locked_out(&p); // v0.4
    status(&p.post("/api/nothing", ""), "400");
    drop(p);

    let p = Player::v5();
    locked_out(&p);
    // The computer takes the drive while last.fm is answering.
    status(
        &p.post("/api/lastfm/start", &format!("{KEY32}\n{SECRET}")),
        "200",
    );
    p.there("allowed");
    let wait = p.there("wait");
    let (at, headers) = (p.at, p.headers());
    let finish = std::thread::spawn(move || {
        send_on(at, &request("POST", "/api/lastfm/finish", &headers, ""))
    });
    until(|| p.file("calls").is_some_and(|c| c.contains("getSession")));
    crate::usb::hold(true);
    std::fs::remove_file(wait).unwrap();
    status(&finish.join().unwrap(), "423");
    assert_eq!(p.file(LF).unwrap(), "kept lf");
}

#[test]
fn a_refusal_is_said_in_the_players_language() {
    let marked = remote::LibraryApi {
        say: |why| format!("[{why}]"),
        ..library::API
    };
    let p = Player::new(remote::Api::Library(Ipv4Addr::LOCALHOST, marked));
    let answer = p.post("/api/lb", "no");
    assert!(
        answer.ends_with("\r\n\r\n[That is not a ListenBrainz token]"),
        "{answer}"
    );
    drop(p);

    // The player's own: a word the catalog has, asked for on a thread with no language of its
    // own, as the server's are. (A computer has only English installed, so it is named here.)
    let zh = cinder_ui::i18n::Language::from_token("zh-CN");
    let said = std::thread::spawn(move || library::say_in(zh, "Phone remote"));
    assert_eq!(said.join().unwrap(), "手机控制");
    assert_eq!(
        (library::API.say)("not in the catalog"),
        "not in the catalog"
    );
}
