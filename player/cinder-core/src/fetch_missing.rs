//! Wi-Fi ▸ Options ▸ Fetch missing album art / lyrics: which song may be asked about, once, and the
//! job that asks. Shared by v0.4 (`cinder-ffi`) and v0.5 (`cinder-app5`); each keeps its own
//! trigger (when the switch is on and the link is up) and its own pick-up of the result.
//!
//! Rules, as v0.4 had them: one request at a time; a song's lyrics, and a folder's cover, are
//! asked once a boot whatever the answer (a miss or a failure is not retried until the next boot);
//! a cover is saved only where the folder holds this album alone; nothing the listener put in the
//! folder is replaced ([`net::fetch_cover_with`], [`net::fetch_lyrics_with`]).

use crate::net::{self, Http};
use cinder_db::{Db, Track};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// One request at a time, and each key once a boot.
pub struct Gate {
    busy: AtomicBool,
    asked: Mutex<Vec<String>>,
}

impl Gate {
    pub const fn new() -> Gate {
        Gate {
            busy: AtomicBool::new(false),
            asked: Mutex::new(Vec::new()),
        }
    }

    /// May `key` be asked now? Marks it asked and the gate busy until the guard drops.
    fn enter(&'static self, key: &str) -> Option<Busy> {
        if self.busy.load(Ordering::SeqCst) {
            return None;
        }
        {
            let mut asked = self.asked.lock().unwrap();
            if asked.iter().any(|k| k == key) {
                return None;
            }
            asked.push(key.to_string());
        }
        (!self.busy.swap(true, Ordering::SeqCst)).then_some(Busy(self))
    }
}

impl Default for Gate {
    fn default() -> Gate {
        Gate::new()
    }
}

/// Holds the gate busy; dropping it (also when a thread failed to start) opens it again.
struct Busy(&'static Gate);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::SeqCst);
    }
}

pub static ART: Gate = Gate::new();
pub static LYRICS: Gate = Gate::new();

/// True when every audio file in `dir` is one of `album` (full paths, as the database has them).
pub fn folder_is_only(dir: &str, album: &HashSet<String>) -> bool {
    const AUDIO: [&str; 12] = [
        "flac", "mp3", "m4a", "aac", "wav", "aif", "aiff", "dsf", "dff", "ogg", "opus", "wma",
    ];
    let Ok(rd) = std::fs::read_dir(dir) else {
        return false;
    };
    rd.filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, e)| AUDIO.contains(&e.to_ascii_lowercase().as_str()))
        })
        .all(|n| album.contains(&format!("{dir}/{n}")))
}

/// A cover to ask for. Hand it to a thread: it holds the gate until it is dropped.
pub struct ArtJob {
    dir: String,
    artist: String,
    title: String,
    album: HashSet<String>,
    _busy: Busy,
}

impl ArtJob {
    /// The song's folder and album, if they may be asked about now (not asked this boot, nothing
    /// else under way, an album with a name and songs).
    pub fn wanted(db: &Db, t: &Track) -> Option<ArtJob> {
        let dir = std::path::Path::new(&t.filename)
            .parent()?
            .to_str()?
            .to_string();
        if t.album.trim().is_empty() {
            return None;
        }
        let busy = ART.enter(&dir)?;
        let album: HashSet<String> = t
            .album_id
            .and_then(|id| db.album_tracks(id).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|x| x.filename)
            .collect();
        if album.is_empty() {
            return None;
        }
        let artist = match t.album_artist.trim() {
            "" => t.artist.clone(),
            a => a.to_string(),
        };
        Some(ArtJob {
            dir,
            artist,
            title: t.album.clone(),
            album,
            _busy: busy,
        })
    }

    /// Ask, and save `cover.jpg`/`.png`. Ok(true) = saved.
    pub fn run(&self, http: Http, version: &str) -> Result<bool, String> {
        if !folder_is_only(&self.dir, &self.album) {
            return Err("its folder holds other songs too; not guessing".into());
        }
        net::fetch_cover_with(http, &self.dir, &self.artist, &self.title, version)
    }

    /// The log line: what was asked and what came of it.
    pub fn say(&self, r: &Result<bool, String>) -> String {
        format!(
            "art: {} - {} -> {}",
            self.artist,
            self.title,
            outcome(r, "saved cover", "none found")
        )
    }
}

/// Lyrics to ask for; see [`ArtJob`].
pub struct LyricsJob {
    path: String,
    artist: String,
    title: String,
    album: String,
    length_s: u32,
    _busy: Busy,
}

impl LyricsJob {
    /// This song, if it may be asked about now (a title, not asked this boot, nothing else under way).
    pub fn wanted(t: &Track) -> Option<LyricsJob> {
        if t.title.is_empty() {
            return None;
        }
        let busy = LYRICS.enter(&t.filename)?;
        Some(LyricsJob {
            path: t.filename.clone(),
            artist: t.artist.clone(),
            title: t.title.clone(),
            album: t.album.clone(),
            length_s: (t.duration_raw.unwrap_or(0).max(0) / 1000) as u32,
            _busy: busy,
        })
    }

    /// The song's file, to load its .lrc from once this has saved one.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Ask, and write the .lrc beside the song. Ok(true) = saved.
    pub fn run(&self, http: Http, version: &str) -> Result<bool, String> {
        let (p, a, t) = (&self.path, &self.artist, &self.title);
        net::fetch_lyrics_with(http, p, a, t, &self.album, self.length_s, version)
    }

    pub fn say(&self, r: &Result<bool, String>) -> String {
        let (a, t, n) = (&self.artist, &self.title, self.length_s);
        format!(
            "lyrics: {a} - {t} ({n} s) -> {}",
            outcome(r, "saved", "LRCLIB has none")
        )
    }
}

fn outcome(r: &Result<bool, String>, saved: &str, none: &str) -> String {
    match r {
        Ok(true) => saved.into(),
        Ok(false) => none.into(),
        Err(e) => e.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    /// A folder of its own, emptied first.
    fn dir(name: &str) -> String {
        let d = std::env::temp_dir().join(format!("cinder-fetch-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.to_str().unwrap().to_string()
    }

    const LRCLIB: &str =
        r#"{"instrumental":false,"plainLyrics":"la la","syncedLyrics":"[00:01.00] la la"}"#;

    type Stub = Box<dyn Fn(&[&str]) -> Result<(u32, String), String>>;

    /// A stand-in network: counts requests, answers each with `(code, body)`.
    fn net_says(code: u32, body: &'static str) -> (Rc<Cell<u32>>, Stub) {
        let n = Rc::new(Cell::new(0));
        let seen = n.clone();
        (
            n,
            Box::new(move |_: &[&str]| {
                seen.set(seen.get() + 1);
                Ok((code, body.to_string()))
            }),
        )
    }

    #[test]
    fn lyrics_are_written_whole_and_once() {
        let d = dir("lyr");
        let song = format!("{d}/a.flac");
        let (n, http) = net_says(200, LRCLIB);
        assert_eq!(
            net::fetch_lyrics_with(&http, &song, "A", "T", "", 60, "t"),
            Ok(true)
        );
        let lrc = std::fs::read_to_string(format!("{d}/a.lrc")).unwrap();
        assert!(lrc.contains("[00:01.00] la la"));
        assert!(!std::path::Path::new(&format!("{d}/.cinder-lyrics.part")).exists());
        // Now it has them: no second request.
        assert_eq!(
            net::fetch_lyrics_with(&http, &song, "A", "T", "", 60, "t"),
            Ok(false)
        );
        assert_eq!(n.get(), 1);
    }

    #[test]
    fn a_lyrics_file_the_listener_made_is_never_asked_for_or_replaced() {
        let d = dir("mine");
        let song = format!("{d}/a.flac");
        std::fs::write(format!("{d}/a.lrc"), "mine").unwrap();
        let (n, http) = net_says(200, LRCLIB);
        assert_eq!(
            net::fetch_lyrics_with(&http, &song, "A", "T", "", 60, "t"),
            Ok(false)
        );
        assert_eq!(n.get(), 0);
        assert_eq!(
            std::fs::read_to_string(format!("{d}/a.lrc")).unwrap(),
            "mine"
        );
    }

    #[test]
    fn a_folder_with_a_cover_is_not_asked() {
        let d = dir("cov");
        std::fs::write(format!("{d}/folder.jpg"), b"\xFF\xD8\xFF").unwrap();
        let (n, http) = net_says(200, "{}");
        assert_eq!(net::fetch_cover_with(&http, &d, "A", "B", "t"), Ok(false));
        assert_eq!(n.get(), 0);
    }

    #[test]
    fn a_failed_request_is_an_error_and_writes_nothing() {
        let d = dir("fail");
        let song = format!("{d}/a.flac");
        let (_, http) = net_says(500, "");
        assert!(net::fetch_lyrics_with(&http, &song, "A", "T", "", 0, "t").is_err());
        assert!(!std::path::Path::new(&format!("{d}/a.lrc")).exists());
    }

    fn track(file: &str, title: &str) -> Track {
        Track {
            object_id: 1,
            title: title.into(),
            artist: "A".into(),
            album: "B".into(),
            filename: file.into(),
            album_artist: String::new(),
            disc_no: 1,
            track_no: 1,
            duration_raw: Some(61_000),
            is_hires: false,
            othumb_id: None,
            album_id: None,
            added: 0,
            releaseyear_id: None,
            genre_id: None,
        }
    }

    #[test]
    fn a_song_is_asked_once_a_boot_and_one_at_a_time() {
        // The statics are shared by the whole test process: keys no other test uses.
        let a = track("/nowhere/once-a.flac", "T");
        let b = track("/nowhere/once-b.flac", "T");
        let first = LyricsJob::wanted(&a).expect("first ask");
        assert_eq!(first.length_s, 61);
        assert!(LyricsJob::wanted(&b).is_none(), "one at a time");
        drop(first);
        assert!(
            LyricsJob::wanted(&a).is_none(),
            "a song is asked once, whatever the answer"
        );
        assert!(LyricsJob::wanted(&b).is_some(), "the gate opened again");
        assert!(
            LyricsJob::wanted(&track("/nowhere/c.flac", "")).is_none(),
            "no title, no ask"
        );
    }
}
