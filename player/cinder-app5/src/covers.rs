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

/// A big cover to make, and the key its small one is cached under (`art_cache`), if known.
pub type Ask = (Want, Option<u64>);

/// The decoder. A new one per library: the song ids are the store's.
pub fn start(path: String, out: Sender<Cmd>) -> Sender<Ask> {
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

/// Only the last want of each slot matters: five quick skips cost one decode. A big picture takes a
/// second or two, so each want is answered at once where it can be: with the cover already made, if
/// this song carries the same picture (the next one on the album), or with the small one, enlarged,
/// until the sharp one is there.
fn decode(db: &cinder_db::Db, rx: &Receiver<Ask>, out: &Sender<Cmd>) {
    let mut todo: Vec<(Want, Option<u64>)> = Vec::new();
    // Each slot's last cover: its picture (`art_load::picture_id`), its edge, and the image, which
    // the screen holds too.
    let mut made: [Option<(u64, i32, Arc<Image>)>; SLOTS] = Default::default();
    let mut tries = 0;
    loop {
        // A file that is not there yet (the SD card, at boot) is tried again for 40 s.
        let got = if todo.is_empty() {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(Duration::from_millis(if tries == 0 { 0 } else { 2_000 }))
        };
        match got {
            Ok((w, small)) => {
                todo.retain(|(t, _)| t.slot != w.slot);
                tries = 0;
                let picture = (w.song >= 0)
                    .then(|| art_load::picture_id(db, w.song))
                    .flatten();
                let same = made
                    .iter()
                    .flatten()
                    .find(|(p, edge, _)| (Some(*p), *edge) == (picture, w.edge))
                    .cloned();
                let now = match same {
                    Some(m) => {
                        let img = m.2.clone();
                        made[w.slot.index()] = Some(m);
                        Some(img)
                    }
                    None => {
                        todo.push((w, picture));
                        let edge = w.edge.max(1) as usize;
                        let small = small.and_then(art_cache::load_cover);
                        small.map(|i| Arc::new(i.scaled_to(edge, edge)))
                    }
                };
                if now.is_some_and(|img| out.send(Cmd::Cover(w, img)).is_err()) {
                    return;
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let Some((w, picture)) = todo.pop() else {
            continue;
        };
        let edge = w.edge.max(1) as usize;
        // A negative id is an artist's own photo (`artist_photo_key`), not a song.
        let img = match w.song < 0 {
            true => match crate::artist_photo::shown_by_key(w.song) {
                Some(p) => cinder_core::artist_photos::decode(&p),
                None => crate::playlist_picture::path_by_key(w.song)
                    .and_then(|p| cinder_core::playlist_pictures::decode(&p)),
            },
            false => art_load::load(db, w.song),
        };
        match img {
            Some(img) => {
                tries = 0;
                let img = Arc::new(img.center_square().scaled_to(edge, edge));
                made[w.slot.index()] = picture.map(|p| (p, w.edge, img.clone()));
                if out.send(Cmd::Cover(w, img)).is_err() {
                    return;
                }
            }
            None => {
                let file = db.track_by_object_id(w.song).ok().flatten();
                let gone = file.is_some_and(|t| std::fs::metadata(&t.filename).is_err());
                if gone && tries < 20 {
                    tries += 1;
                    todo.insert(0, (w, picture));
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

/// The artists' own photos: scanned once per library load (the drive may not be mounted yet, so
/// as the thumbnails: 10, 20, 30 … s apart), then each decoded to its 48 px (cached, so only the
/// first start pays) and sent in one message. `alive` turns false when a newer library starts.
pub fn photos(out: Sender<Cmd>, alive: Arc<std::sync::atomic::AtomicBool>) {
    let run = move || {
        lower_thread_priority();
        let mut round = 0;
        let found = loop {
            if let Some(f) = cinder_core::artist_photos::scan() {
                break f;
            }
            if round == ROUNDS || !alive.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            round += 1;
            std::thread::sleep(Duration::from_secs(10 * round));
        };
        let mut thumbs = Vec::new();
        for (name, path) in &found {
            match cinder_core::artist_photos::load(path) {
                Some(img) => thumbs.push((name.clone(), Arc::new(img))),
                None => eprintln!("cinder-app5: artist photo: {path:?} would not decode"),
            }
            // Background work: the one core belongs to the music and the screen.
            std::thread::sleep(Duration::from_millis(20));
        }
        if alive.load(std::sync::atomic::Ordering::SeqCst) {
            drop(out.send(Cmd::Photos(found, thumbs)));
        }
    };
    let _ = std::thread::Builder::new()
        .name("cinder-photos".into())
        .spawn(run);
}

/// The pictures playlists wear, each decoded to its 48 px (cached, so only the first start pays)
/// and sent as thumbnails under its key. `alive` turns false when a newer library starts.
pub fn pictures(
    worn: Vec<(i64, std::path::PathBuf)>,
    out: Sender<Cmd>,
    alive: Arc<std::sync::atomic::AtomicBool>,
) {
    if worn.is_empty() {
        return;
    }
    let run = move || {
        lower_thread_priority();
        for (key, path) in worn {
            if !alive.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            match cinder_core::playlist_pictures::load(&path) {
                Some(img) => drop(out.send(Cmd::Thumbs(vec![(key, Arc::new(img))]))),
                None => eprintln!("cinder-app5: playlist picture: {path:?} would not decode"),
            }
            // Background work: the one core belongs to the music and the screen.
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let _ = std::thread::Builder::new()
        .name("cinder-pictures".into())
        .spawn(run);
}

/// The grid's key for an artist photo's id: no song, and the photo's cache key (its 96 px is there
/// once the photo has been loaded). `None` for any other id.
pub fn photo_grid_key(id: i64) -> Option<(i64, i64, u64)> {
    let path = crate::artist_photo::shown_by_key(id)?;
    Some((id, 0, cinder_core::artist_photos::cache_key(&path)?))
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
                let sharp = match crate::artist_photo::shown_by_key(a) {
                    Some(photo) => cinder_core::artist_photos::decode(&photo),
                    None => match crate::playlist_picture::path_by_key(a) {
                        Some(pic) => cinder_core::playlist_pictures::decode(&pic),
                        None => art_load::load(db, song),
                    },
                };
                let Some(img) = sharp else {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// One pixel, blue and then green.
    const BLUE: &[u8] = b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x01\x00\x00\x00\x01\x08\x02\x00\x00\x00\x90\x77\x53\xde\x00\x00\x00\x0c\x49\x44\x41\x54\x78\x9c\x63\x60\x60\xf8\x0f\x00\x01\x03\x01\x00\x08\x89\xc2\xec\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";
    const GREEN: &[u8] = b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x01\x00\x00\x00\x01\x08\x02\x00\x00\x00\x90\x77\x53\xde\x00\x00\x00\x0c\x49\x44\x41\x54\x78\x9c\x63\x60\xf8\xcf\x00\x00\x02\x02\x01\x00\x7b\x09\x81\x78\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";

    /// A skip shows the album's small cover until the sharp one is made, and the next song with
    /// the same picture gets the sharp one straight away, not made again.
    #[test]
    fn a_cover_is_there_at_once() {
        let _one = crate::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("app5-covers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("cover.png"), BLUE).unwrap();
        std::fs::write(
            dir.join(format!("{:016x}.t96", 7)),
            [200, 0, 0].repeat(96 * 96),
        )
        .unwrap();
        std::env::set_var("CINDER_ART_CACHE", &dir);
        let store = crate::tests::two_tracks_in("covers", dir.to_str().unwrap());
        let db = cinder_db::Db::open(store.to_str().unwrap()).unwrap();
        let (tx, rx) = channel();
        let (out, got) = channel();
        let worker = std::thread::spawn(move || decode(&db, &rx, &out));
        let ask = |song| {
            let (slot, edge) = (Slot::Now, 120);
            tx.send((Want { slot, song, edge }, Some(7))).unwrap();
        };
        let next = || match got.recv_timeout(Duration::from_secs(10)) {
            Ok(Cmd::Cover(w, img)) => (w.song, img),
            _ => panic!("no cover"),
        };
        ask(1);
        let (small, sharp) = (next(), next());
        assert_eq!((small.0, small.1.w, small.1.rgb[0]), (1, 120, 200));
        assert_eq!(
            (sharp.0, sharp.1.w, &sharp.1.rgb[..3]),
            (1, 120, &[0, 0, 255][..])
        );
        ask(2);
        let same = next();
        assert_eq!(same.0, 2);
        assert!(Arc::ptr_eq(&same.1, &sharp.1), "made once");
        // Another picture in its place is another cover.
        std::fs::write(dir.join("cover.png"), GREEN).unwrap();
        ask(1);
        assert_eq!(next().1.rgb[0], 200);
        assert_eq!(next().1.rgb[..3], [0, 255, 0]);
        drop(tx);
        worker.join().unwrap();
        assert!(got.try_recv().is_err(), "nothing sent twice");
        std::env::remove_var("CINDER_ART_CACHE");
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_file(store.to_str().unwrap()).unwrap();
    }
}
