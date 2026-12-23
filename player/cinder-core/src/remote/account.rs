//! Last.fm and ListenBrainz from the phone page: link, unlink, and who is linked. v0.4 and v0.5
//! both come through [`post`]. The two files are on the drive, so nothing is written or removed
//! while a computer has it, and no answer carries a key, token or secret.

use super::upload::{locked, on_drive, usb_held};
use super::{body_text, done, json, json_str, refuse, send_plays, state, Request};
use crate::{net, write_atomic};
use std::io::{ErrorKind, Read};
use std::net::TcpStream;

pub(super) const PATHS: [&str; 5] = [
    "/api/lb",
    "/api/lb/unlink",
    "/api/lastfm/start",
    "/api/lastfm/finish",
    "/api/lastfm/unlink",
];
const NO_WRITE: &str = "Could not write to the player (is it in USB storage?)";

type Refusal = (&'static str, String);

fn bad(why: impl Into<String>) -> Refusal {
    ("400 Bad Request", why.into())
}

pub fn accounts_json(send: bool) -> String {
    let pending = state().lock().unwrap().lastfm.is_some();
    let lf = net::lf_user().map_or("null".into(), |u| json_str(&u));
    let lb = std::path::Path::new(&net::lb_token_path()).exists();
    format!("{{\"lastfm\":{lf},\"lb\":{lb},\"send\":{send},\"pending\":{pending}}}")
}

pub(super) fn post(
    c: &mut TcpStream,
    r: &mut impl Read,
    req: &Request,
    path: &str,
    say: fn(&str) -> String,
) {
    match run(path, &body_text(r, req, 512)) {
        Ok(Some(j)) => json(c, &j),
        Ok(None) => done(c),
        Err((status, why)) => refuse(c, status, &say(&why)),
    }
}

fn save(path: String, text: &str) -> Result<(), Refusal> {
    on_drive(|| write_atomic(path, text))?.map_err(|_| bad(NO_WRITE))
}

fn remove(path: String) -> Result<(), Refusal> {
    match on_drive(|| std::fs::remove_file(path))? {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(bad(NO_WRITE)),
        _ => Ok(()),
    }
}

/// Ok(Some(json)) for an answer, Ok(None) for done.
fn run(path: &str, body: &str) -> Result<Option<String>, Refusal> {
    // Before anything, the network included: a sign-in whose file cannot be saved is wasted.
    if PATHS.contains(&path) && usb_held() {
        return Err(locked());
    }
    match path {
        "/api/lb" => {
            let t =
                net::clean_token(body).ok_or_else(|| bad("That is not a ListenBrainz token"))?;
            save(net::lb_token_path(), &format!("{t}\n"))?;
            send_plays();
            Ok(None)
        }
        "/api/lb/unlink" => {
            remove(net::lb_token_path())?;
            Ok(None)
        }
        "/api/lastfm/start" => {
            let mut it = body.lines().map(str::trim);
            let (key, secret) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
            if !net::lf_key_ok(key) || !net::lf_key_ok(secret) {
                return Err(bad(
                    "The API key and the secret are 32 letters and digits each",
                ));
            }
            let (token, url) = net::lf_token(key, secret).map_err(bad)?;
            state().lock().unwrap().lastfm = Some((key.into(), secret.into(), token));
            Ok(Some(format!("{{\"url\":{}}}", json_str(&url))))
        }
        "/api/lastfm/finish" => {
            let (key, secret, token) = state()
                .lock()
                .unwrap()
                .lastfm
                .clone()
                .ok_or_else(|| bad("Start again: no sign-in is waiting"))?;
            let (sk, user) = net::lf_session(&key, &secret, &token).map_err(bad)?;
            // `save` looks again: the computer may have taken the drive while last.fm answered.
            save(
                net::lf_creds_path(),
                &net::lf_conf(&key, &secret, &sk, &user),
            )?;
            state().lock().unwrap().lastfm = None;
            send_plays();
            Ok(Some(format!("{{\"user\":{}}}", json_str(&user))))
        }
        "/api/lastfm/unlink" => {
            remove(net::lf_creds_path())?;
            state().lock().unwrap().lastfm = None;
            Ok(None)
        }
        _ => Err(bad("Not found")),
    }
}
