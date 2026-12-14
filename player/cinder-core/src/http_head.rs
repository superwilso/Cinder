//! The small HTTP server side the player's network services share (the phone remote, the drive
//! share, the speakers' file server, Play to this player): a request's head, and random bytes for
//! codes and tokens.

use std::io::{BufRead, Read};

/// `n` bytes from the kernel's random pool (no crate for it; the player's 3.10 kernel has no
/// `getrandom`). None when it cannot be read: a code or a token is never made of zeros.
pub fn random(n: usize) -> Option<Vec<u8>> {
    random_from("/dev/urandom", n)
}

fn random_from(path: &str, n: usize) -> Option<Vec<u8>> {
    let mut b = vec![0u8; n];
    let mut f = std::fs::File::open(path).ok()?;
    f.read_exact(&mut b).ok()?;
    Some(b)
}

#[derive(Debug, Default, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn cookie(&self, name: &str) -> Option<&str> {
        self.header("cookie")?.split(';').find_map(|c| {
            let (k, v) = c.trim().split_once('=')?;
            (k == name).then_some(v)
        })
    }
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> u64 {
        self.header("content-length")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0)
    }
}

/// The request line and headers (at most 64 lines of 4 KB). None = not HTTP.
pub fn read_head(r: &mut impl BufRead) -> Option<Request> {
    let mut line = String::new();
    r.by_ref().take(4096).read_line(&mut line).ok()?;
    let mut it = line.split_whitespace();
    let (method, path) = (it.next()?.to_string(), it.next()?.to_string());
    let mut req = Request {
        method,
        path,
        headers: Vec::new(),
    };
    for _ in 0..64 {
        line.clear();
        r.by_ref().take(4096).read_line(&mut line).ok()?;
        let l = line.trim_end();
        if l.is_empty() {
            return Some(req);
        }
        if let Some((k, v)) = l.split_once(':') {
            req.headers
                .push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_random_source_means_no_code() {
        assert!(random_from("/no/such/pool", 4).is_none(), "never zeros");
        assert!(random_from("/dev/null", 4).is_none());
    }
}
