//! Covers, off the UI thread: the 48 px thumbnails the lists draw (v0.4's cache on disk, built
//! where one is missing) and the big covers of Now Playing and the pages, decoded one at a time
//! (~365 ms each). Both send what they made to the backend.

use crate::backend::Cmd;
use cinder_core::{art_cache, art_load, lower_thread_priority};
use cinder_ui::art::Image;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

/// Who asked for a big cover.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    Now,
    Page,
    /// One of the Shelf's pins.
    Pin(u8),
}

/// How many slots there are, and which one `s` is.
pub const SLOTS: usize = 2 + cinder_ui::shelf5::PINS;

impl Slot {
    pub fn index(self) -> usize {
        match self {
            Slot::Now => 0,
            Slot::Page => 1,
            Slot::Pin(i) => 2 + i as usize,
        }
    }
}

/// A big cover wanted: for this song, `edge` px square.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Want {
    pub slot: Slot,
    pub song: i64,
    pub edge: i32,
}

/// The decoder. A new one per library: the song ids are the store's.
pub fn start(path: String, out: Sender<Cmd>) -> Sender<Want> {
    let (tx, rx) = channel();
    let run = move || {
        lower_thread_priority();
        match cinder_db::Db::open(&path) {
            Ok(db) => decode(&db, &rx, &out),
            Err(e) => eprintln!("cinder-app5: covers: can't open {path}: {e}"),
        }
    };
    let _ = std::thread::Builder::new()
        .name("cinder-cover".into())
        .spawn(run);
    tx
}

/// Only the last want of each slot matters: five quick skips cost one decode.
fn decode(db: &cinder_db::Db, rx: &Receiver<Want>, out: &Sender<Cmd>) {
    let mut todo: Vec<Want> = Vec::new();
    let mut tries = 0;
    loop {
        // A file that is not there yet (the SD card, at boot) is tried again for 40 s.
        let got = if todo.is_empty() {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(Duration::from_millis(if tries == 0 { 0 } else { 2_000 }))
        };
        match got {
            Ok(w) => {
                todo.retain(|t| t.slot != w.slot);
                todo.push(w);
                tries = 0;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let Some(w) = todo.pop() else { continue };
        let edge = w.edge.max(1) as usize;
        match art_load::load(db, w.song) {
            Some(img) => {
                tries = 0;
                let img = img.center_square().scaled_to(edge, edge);
                if out.send(Cmd::Cover(w, Arc::new(img))).is_err() {
                    return;
                }
            }
            None => {
                let file = db.track_by_object_id(w.song).ok().flatten();
                let gone = file.is_some_and(|t| std::fs::metadata(&t.filename).is_err());
                if gone && tries < 20 {
                    tries += 1;
                    todo.insert(0, w);
                } else {
                    tries = 0;
                }
            }
        }
    }
}

/// How many times the missing thumbnails are tried, 10, 20, 30 … s apart (v0.4's rule: the music
/// may not be mounted yet).
const ROUNDS: u64 = 6;

/// The thumbnails: what the cache holds at once, then the missing ones, a few a message. `alive`
/// turns false when a newer library starts its own.
pub fn thumbs(path: String, out: Sender<Cmd>, alive: Arc<std::sync::atomic::AtomicBool>) {
    let run = move || {
        lower_thread_priority();
        let Ok(db) = cinder_db::Db::open(&path) else {
            return;
        };
        let Some(plan) = art_cache::plan(&db) else {
            return;
        };
        art_cache::set_live_keys(plan.sources.iter().map(|(_, _, k)| *k));
        let keys = plan.sources.iter().map(|&(a, s, k)| (a, (s, k))).collect();
        if out.send(Cmd::GridKeys(Arc::new(keys))).is_err() {
            return;
        }
        let share = |(id, img): (i64, Image)| (id, Arc::new(img));
        let have = plan.cached.into_iter().map(share).collect();
        if out.send(Cmd::Thumbs(have)).is_err() {
            return;
        }
        let mut missing = plan.missing_48;
        let mut queue = plan.todo;
        let mut batch = Vec::new();
        for round in 0..=ROUNDS {
            if queue.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_secs(10 * round));
            let mut failed = Vec::new();
            for (album, song, key) in std::mem::take(&mut queue) {
                if art_cache::full() || !alive.load(std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
                let had = art_cache::has_thumb(key);
                if had && !art_cache::cover_fits(missing) {
                    continue;
                }
                let others = missing.saturating_sub(usize::from(!had));
                match art_cache::build_for_album(&db, key, album, song, others) {
                    Some(img) => {
                        missing = others;
                        batch.push((album, Arc::new(img)));
                    }
                    None => failed.push((album, song, key)),
                }
                if batch.len() >= 8 && out.send(Cmd::Thumbs(std::mem::take(&mut batch))).is_err() {
                    return;
                }
                // Background work: the one core belongs to the music and the screen.
                std::thread::sleep(Duration::from_millis(120));
            }
            if !batch.is_empty() && out.send(Cmd::Thumbs(std::mem::take(&mut batch))).is_err() {
                return;
            }
            queue = failed;
        }
    };
    let _ = std::thread::Builder::new()
        .name("cinder-thumbs".into())
        .spawn(run);
}

/// Album id → (a song on it, its cover cache key): what the grid loader reads by.
pub type GridKeys = std::collections::HashMap<i64, (i64, u64)>;

/// What the grid shows now (and a page ahead), and the cell's edge.
pub struct GridWant {
    pub albums: Vec<(i64, i64, u64)>,
    pub edge: i32,
}

/// The grid's covers at the cell's size: the cached 96 for every cell first (a file read), then,
/// for cells bigger than that, the song's own picture decoded (~365 ms each). Only the newest want
/// counts, and a newer one (a scroll) stops the decodes; nothing is sent twice at one edge.
pub fn grid(path: String, out: Sender<Cmd>) -> Sender<GridWant> {
    let (tx, rx) = channel::<GridWant>();
    let run = move || {
        lower_thread_priority();
        let db = cinder_db::Db::open(&path).ok();
        // Album → sent sharp (true) or from the 96 (false).
        let mut sent: std::collections::HashMap<i64, bool> = Default::default();
        let mut edge = 0;
        let mut next = None;
        loop {
            let Some(mut w) = next.take().or_else(|| rx.recv().ok()) else {
                return;
            };
            while let Ok(newer) = rx.try_recv() {
                w = newer;
            }
            if w.edge != edge {
                (edge, sent) = (w.edge, Default::default());
            }
            sent.retain(|a, _| w.albums.iter().any(|(b, _, _)| b == a));
            let e = edge.max(1) as usize;
            let mut fast = Vec::new();
            for &(a, _, key) in &w.albums {
                if sent.contains_key(&a) {
                    continue;
                }
                if let Some(img) = art_cache::load_cover(key) {
                    sent.insert(a, false);
                    fast.push((a, Arc::new(img.scaled_to(e, e))));
                }
            }
            if !fast.is_empty() && out.send(Cmd::Grid(edge, fast)).is_err() {
                return;
            }
            let Some(db) = db.as_ref().filter(|_| edge > 96) else {
                continue;
            };
            for &(a, song, _) in &w.albums {
                if sent.get(&a) == Some(&true) {
                    continue;
                }
                if let Ok(newer) = rx.try_recv() {
                    next = Some(newer);
                    break;
                }
                sent.insert(a, true);
                let Some(img) = art_load::load(db, song) else {
                    continue;
                };
                let img = Arc::new(img.center_square().scaled_to(e, e));
                if out.send(Cmd::Grid(edge, vec![(a, img)])).is_err() {
                    return;
                }
            }
        }
    };
    let _ = std::thread::Builder::new()
        .name("cinder-grid".into())
        .spawn(run);
    tx
}
