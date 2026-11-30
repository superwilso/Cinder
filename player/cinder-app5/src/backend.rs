//! The backend thread: it owns the state and applies commands, and after each change it publishes
//! an immutable snapshot. Nothing here draws, and the UI never waits for it. A shell call only
//! sends a command (`send`), and reading state (`snapshot`) is a pointer clone.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Where a slow resource is. The UI draws a placeholder (or the busy ring) while `Loading`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoadState {
    /// Never asked for (host tests, the harness before its first open).
    #[default]
    None,
    Loading,
    Ready,
    /// The open failed with this `cinder_db_open` code.
    Failed(i32),
}

/// What the backend is asked to do. Each shell entry point that changes state becomes one of these.
pub enum Cmd {
    NowPlaying {
        uri: String,
        progress: f32,
        playing: bool,
        battery: u8,
    },
    /// Once a second from the shell while the player service has a song (`cinder_set_play_position`).
    Position {
        cur_ms: i32,
        total_ms: i32,
        playing: bool,
    },
    Clock(String),
    Battery(u8),
    /// A library open has started (on the shell's worker thread, see `cinder_db_open`).
    LibLoading,
    /// It finished: the new library and its files, or the code it failed with.
    Library(Result<(Arc<cinder_ui::Library>, Arc<Files>), i32>),
    /// Tests only: a slow command, standing in for a library reload or a file write.
    #[cfg(test)]
    Sleep(u64),
}

/// Where each song is on the drive, built with the library: what a tap hands the shell to play,
/// and how the playing file is found in the library.
#[derive(Default)]
pub struct Files {
    /// object id -> file path.
    pub path: HashMap<i64, String>,
    /// file path -> object id.
    pub id: HashMap<String, i64>,
    /// Files PlayerService cannot decode (FLAC wider than 24 bits); the shell leaves them out.
    pub undecodable: HashSet<String>,
}

impl Files {
    pub fn read(db: &cinder_db::Db) -> Files {
        let tracks = db.tracks(cinder_db::Sort::Artist).unwrap_or_default();
        Files {
            id: tracks
                .iter()
                .map(|t| (t.filename.clone(), t.object_id))
                .collect(),
            path: tracks
                .into_iter()
                .map(|t| (t.object_id, t.filename))
                .collect(),
            undecodable: db.undecodable_paths().into_iter().collect(),
        }
    }
}

/// Everything the UI may read, as of one moment. Cheap to share: the UI holds an `Arc`.
#[derive(Clone, Default)]
pub struct Snapshot {
    /// Bumped on every publish, so the UI repaints only when something changed.
    pub version: u64,
    pub title: String,
    pub artist: String,
    /// The playing song's cover key, as its library row draws it.
    pub art: String,
    /// The playing file, and its object id when the library has it.
    pub uri: String,
    pub now_id: Option<i64>,
    pub progress: f32,
    pub playing: bool,
    /// "1:47" and "-2:45", from the last position report; empty until there is one.
    pub elapsed: String,
    pub remaining: String,
    /// "14:32".
    pub clock: String,
    pub battery: u8,
    pub library: Arc<cinder_ui::Library>,
    pub files: Arc<Files>,
    pub lib: LoadState,
}

/// The playing file's title and artist from the library, or its file name when it has none.
fn name_playing(s: &mut Snapshot) {
    s.now_id = s.files.id.get(&s.uri).copied();
    match s
        .library
        .songs
        .iter()
        .find(|r| s.now_id == Some(r.object_id))
    {
        Some(r) => (s.title, s.artist, s.art) = (r.title.clone(), r.artist.clone(), r.art.clone()),
        None => {
            let name = s.uri.rsplit('/').next().unwrap_or(&s.uri);
            s.title = name
                .rsplit_once('.')
                .map_or(name, |(stem, _)| stem)
                .to_string();
            s.artist.clear();
        }
    }
}

pub struct Backend {
    tx: Mutex<Sender<Cmd>>,
    snap: Arc<Mutex<Arc<Snapshot>>>,
}

impl Backend {
    pub fn start() -> Backend {
        let (tx, rx) = channel();
        let snap = Arc::new(Mutex::new(Arc::new(Snapshot::default())));
        let out = snap.clone();
        std::thread::Builder::new()
            .name("cinder-backend".into())
            .spawn(move || run(rx, out))
            .expect("backend thread");
        Backend {
            tx: Mutex::new(tx),
            snap,
        }
    }

    /// Queue a command. Never blocks on the backend's work.
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.lock().unwrap().send(c);
    }

    /// The latest published state. The lock is held only to clone a pointer.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snap.lock().unwrap().clone()
    }
}

fn run(rx: Receiver<Cmd>, out: Arc<Mutex<Arc<Snapshot>>>) {
    let mut s = Snapshot::default();
    while let Ok(c) = rx.recv() {
        let mut changed = apply(&mut s, c);
        // Drain whatever else is queued before publishing, so a burst costs one snapshot.
        while let Ok(c) = rx.try_recv() {
            changed |= apply(&mut s, c);
        }
        // A paused player reports the same position every second: nothing to draw.
        if !changed {
            continue;
        }
        s.version += 1;
        *out.lock().unwrap() = Arc::new(s.clone());
    }
}

/// Returns whether anything the UI shows changed.
fn apply(s: &mut Snapshot, c: Cmd) -> bool {
    match c {
        Cmd::Position {
            cur_ms,
            total_ms,
            playing,
        } => {
            use cinder_core::library::fmt_time;
            let was = (s.playing, s.progress, s.elapsed.clone());
            s.playing = playing;
            if total_ms > 0 {
                let cur = cur_ms.clamp(0, total_ms);
                s.progress = cur as f32 / total_ms as f32;
                s.elapsed = fmt_time(cur as i64);
                s.remaining = format!("-{}", fmt_time((total_ms - cur) as i64));
            }
            return was != (s.playing, s.progress, s.elapsed.clone());
        }
        Cmd::Clock(t) => {
            let changed = t != s.clock;
            s.clock = t;
            return changed;
        }
        Cmd::Battery(p) => {
            let changed = p != s.battery;
            s.battery = p;
            return changed;
        }
        Cmd::NowPlaying {
            uri,
            progress,
            playing,
            battery,
        } => {
            if uri != s.uri {
                s.uri = uri;
                // The old song's times until the first report of the new one would be a lie.
                s.elapsed.clear();
                s.remaining.clear();
                name_playing(s);
            }
            s.progress = progress;
            s.playing = playing;
            s.battery = battery;
        }
        Cmd::LibLoading => s.lib = LoadState::Loading,
        // A failed reopen keeps the library already shown; v0.4 blanked it only on the first open.
        Cmd::Library(Ok((lib, files))) => {
            s.library = lib;
            s.files = files;
            s.lib = LoadState::Ready;
            name_playing(s);
        }
        Cmd::Library(Err(rc)) => s.lib = LoadState::Failed(rc),
        #[cfg(test)]
        Cmd::Sleep(ms) => std::thread::sleep(std::time::Duration::from_millis(ms)),
    }
    true
}
