//! Wi-Fi ▸ Options ▸ Fetch missing lyrics / album art, v0.4's switches (same keys). Once a second
//! (`cinder_clock_tick`) the song playing is looked at; when Wi-Fi is up and a switch is on and the
//! song has no lyrics / cover, one thread asks LRCLIB / MusicBrainz and saves the file beside the
//! music. What may be asked, once, and never over the listener's files, is `cinder_core::fetch_missing`
//! (v0.4's own rules); this file is only the trigger and the pick-up.

use crate::backend::Cmd;
use cinder_core::fetch_missing::{ArtJob, LyricsJob};
use cinder_core::net::{self, Http};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const LYRICS_KEY: &str = cinder_ui::opt::Opt::WifiLyrics.key();
pub const ART_KEY: &str = cinder_ui::opt::Opt::WifiArt.key();

/// What arrived for the song playing: the backend loads it into the screen.
pub enum Fetched {
    /// The .lrc of this file.
    Lyrics(String),
    /// A cover for this song (object id): its big covers are decoded again.
    Cover(i64),
}

/// What to ask about the playing song: (lyrics, cover). Nothing without Wi-Fi; no lyrics for a
/// song inside a CUE image (its sheet names the tracks, not the file).
fn due(lyrics_on: bool, art_on: bool, linked: bool, cue: bool) -> (bool, bool) {
    (lyrics_on && linked && !cue, art_on && linked)
}

/// The song last looked at and what was asked of it, so a second of ticks is not a second of reads.
static LOOKED: Mutex<Option<(String, bool, bool)>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

/// Once a second.
pub fn tick() {
    let s = crate::backend().snapshot();
    let Some(id) = s.now_id else { return };
    let (lyrics, art) = due(
        crate::settings::flag(LYRICS_KEY, false),
        crate::settings::flag(ART_KEY, false),
        crate::wifi::connected(),
        s.cue.is_some(),
    );
    // A preview clip is not the listener's music.
    if (!lyrics && !art) || crate::preview::holding() || BUSY.load(Ordering::SeqCst) {
        return;
    }
    {
        let mut at = LOOKED.lock().unwrap();
        // Asked already, unless a switch has come on since: a song is looked at again then.
        if matches!(&*at, Some((u, l, a)) if *u == s.uri && (*l || !lyrics) && (*a || !art)) {
            return;
        }
        *at = Some((s.uri.clone(), lyrics, art));
    }
    let Some(path) = crate::DB_PATH.lock().unwrap().clone() else {
        return;
    };
    BUSY.store(true, Ordering::SeqCst);
    let spawned = std::thread::Builder::new()
        .name("cinder-fetch".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            cinder_core::lower_thread_priority();
            if let Ok(db) = cinder_db::Db::open(&path) {
                if let Ok(Some(t)) = db.track_by_object_id(id) {
                    let send = |f| crate::backend().send(Cmd::Fetched(f));
                    if lyrics {
                        ask_lyrics(&t, &net::run_curl, send);
                    }
                    if art {
                        ask_art(&db, &t, &net::run_curl, send);
                    }
                }
            }
            BUSY.store(false, Ordering::SeqCst);
        });
    if spawned.is_err() {
        BUSY.store(false, Ordering::SeqCst);
    }
}

/// Ask for the lyrics of `t` if it has none. A fetch counts as Wi-Fi use, so the link is not put
/// to sleep under it.
fn ask_lyrics(t: &cinder_db::Track, http: Http, send: impl Fn(Fetched)) {
    if cinder_core::lyrics::load_for(&t.filename).is_some() {
        return;
    }
    let Some(job) = LyricsJob::wanted(t) else {
        return;
    };
    net::used();
    let r = job.run(http, cinder_ui::cinder_version!());
    net::used();
    eprintln!("cinder-app5: {}", job.say(&r));
    if let Ok(true) = r {
        send(Fetched::Lyrics(job.path().to_string()));
    }
}

/// Ask for the cover of `t`'s album if the song shows none.
fn ask_art(db: &cinder_db::Db, t: &cinder_db::Track, http: Http, send: impl Fn(Fetched)) {
    if cinder_core::art_load::load(db, t.object_id).is_some() {
        return;
    }
    let Some(job) = ArtJob::wanted(db, t) else {
        return;
    };
    net::used();
    let r = job.run(http, cinder_ui::cinder_version!());
    net::used();
    eprintln!("cinder-app5: {}", job.say(&r));
    if let Ok(true) = r {
        send(Fetched::Cover(t.object_id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    // LyricsJob allows only one request in this process, even for different files.
    static LYRICS_TEST: Mutex<()> = Mutex::new(());

    fn track(file: &str) -> cinder_db::Track {
        cinder_db::Track {
            object_id: 7,
            title: "Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            filename: file.into(),
            album_artist: String::new(),
            disc_no: 1,
            track_no: 1,
            duration_raw: Some(90_000),
            is_hires: false,
            othumb_id: None,
            album_id: None,
            added: 0,
            releaseyear_id: None,
            genre_id: None,
        }
    }

    fn dir(name: &str) -> String {
        let d =
            std::env::temp_dir().join(format!("cinder-app5-fetch-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.to_str().unwrap().to_string()
    }

    #[test]
    fn the_switches_and_the_link_decide_what_is_asked() {
        assert_eq!(
            due(false, false, true, false),
            (false, false),
            "switches off: no request"
        );
        assert_eq!(
            due(true, true, false, false),
            (false, false),
            "no Wi-Fi: no request"
        );
        assert_eq!(due(true, true, true, false), (true, true));
        assert_eq!(
            due(true, true, true, true),
            (false, true),
            "a CUE image has no lyrics of its own"
        );
    }

    #[test]
    fn lyrics_arrive_once_and_the_screen_is_told() {
        let _one = LYRICS_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let d = dir("lyr");
        let t = track(&format!("{d}/a.flac"));
        let asked = Cell::new(0);
        let net = |_: &[&str]| {
            asked.set(asked.get() + 1);
            Ok((200, r#"{"syncedLyrics":"[00:01.00] la"}"#.to_string()))
        };
        let got = RefCell::new(Vec::new());
        ask_lyrics(&t, &net, |f| {
            got.borrow_mut()
                .push(matches!(f, Fetched::Lyrics(p) if p == t.filename))
        });
        assert_eq!((asked.get(), &*got.borrow()), (1, &vec![true]));
        assert!(std::fs::read_to_string(format!("{d}/a.lrc"))
            .unwrap()
            .contains("la"));
    }

    #[test]
    fn a_song_that_has_lyrics_is_not_asked() {
        let _one = LYRICS_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let d = dir("have");
        std::fs::write(format!("{d}/a.lrc"), "[00:01.00] mine").unwrap();
        let t = track(&format!("{d}/a.flac"));
        let net = |_: &[&str]| -> Result<(u32, String), String> { panic!("no request expected") };
        ask_lyrics(&t, &net, |_| panic!("nothing arrived"));
        assert_eq!(
            std::fs::read_to_string(format!("{d}/a.lrc")).unwrap(),
            "[00:01.00] mine"
        );
    }

    #[test]
    fn a_failed_request_sends_nothing_and_is_not_repeated() {
        let _one = LYRICS_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let d = dir("fail");
        let t = track(&format!("{d}/b.flac"));
        let asked = Cell::new(0);
        let net = |_: &[&str]| {
            asked.set(asked.get() + 1);
            Err("could not connect".to_string())
        };
        ask_lyrics(&t, &net, |_| panic!("nothing arrived"));
        ask_lyrics(&t, &net, |_| panic!("nothing arrived"));
        assert_eq!(asked.get(), 1, "backed off until the next boot");
    }
}
