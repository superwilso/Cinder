//! CUE tracks in v0.5: a one-file album whose `.cue` sheet names its tracks. v0.4's behaviour
//! (`cinder-ffi`'s `cue_title` and `cinder_cue_skip`), on the backend's snapshot: the album page
//! lists the sheet's tracks, Now Playing and the scrobble name the track under the playhead, and
//! ◁/▷ seek inside the file. The sheet is parsed once, by `cinder_core::cue`; the library's
//! `AlbumRow::cue` already holds its rows.

use crate::backend::Snapshot;
use cinder_core::cue::Sheet;
use cinder_core::scrobble::{self, Scrobbler};
use cinder_ui::model::AlbumRow;
use cinder_ui::page5::Item;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Bumped when the track under the playhead (or the file with a sheet) changes, so an album page
/// lit by it is built again: the page's cache key sees only the library, not the position.
static REV: AtomicU64 = AtomicU64::new(0);

pub fn rev() -> u64 {
    REV.load(Ordering::Relaxed)
}

/// The sheet beside the file that just became the playing one, or None.
pub fn load(uri: &str) -> Option<Arc<Sheet>> {
    REV.fetch_add(1, Ordering::Relaxed);
    cinder_core::cue::load_for(uri).map(Arc::new)
}

/// Put the CUE track under the playhead on Now Playing and start its scrobble. True when the
/// title changed. Nothing for a file without a sheet.
pub fn follow(s: &mut Snapshot, scrob: Option<&mut Scrobbler>, now: u64) -> bool {
    let Some(sheet) = s.cue.clone() else {
        return false;
    };
    let i = sheet.index_at(s.pos_ms as i64);
    let e = &sheet.entries[i];
    // By its place, not its title: the file or the next track can have the same one.
    if s.cue_at.replace(i) == Some(i) {
        return false;
    }
    s.title = e.title.clone();
    if !e.performer.is_empty() {
        s.artist = e.performer.clone();
    }
    REV.fetch_add(1, Ordering::Relaxed);
    let Some(sc) = scrob else {
        return true;
    };
    // The track runs to the next one's start, or to the end of the file.
    let end = sheet
        .entries
        .get(i + 1)
        .map_or(s.total_ms as i64, |n| n.start_ms);
    // A CUE track has no tags of its own, so only the credit's own "feat." splits.
    let (artist, guests) = scrobble::main_artist(&[], &s.artist, "");
    let album = s
        .now_id
        .and_then(|id| s.song(id))
        .and_then(|r| crate::pages::find_album(s, r.album_id, &r.art))
        .map_or(String::new(), |a| a.name.clone());
    sc.set_track(
        scrobble::Track {
            artist,
            album,
            title: scrobble::with_guests(&e.title, &guests),
            track_no: i as u32 + 1,
            length_s: ((end - e.start_ms).max(0) / 1000) as u32,
        },
        now,
    );
    true
}

/// ◁ (`dir` < 0) or ▷ inside a file with a sheet: the ms to seek to, or -1 for the shell's usual
/// skip (no sheet, the first track for ◁, the last for ▷).
fn skip(s: &Snapshot, dir: i32) -> i32 {
    let ms = s.cue.as_ref().and_then(|c| c.skip(s.now_ms() as i64, dir));
    ms.map_or(-1, |ms| ms.clamp(0, i32::MAX as i64) as i32)
}

/// The shell's ◁/▷ (`cinder.h`): the ms to seek to inside the playing file, or -1.
#[no_mangle]
pub extern "C" fn cinder_cue_skip(dir: libc::c_int) -> libc::c_int {
    skip(&crate::backend().snapshot(), dir)
}

/// The album page's lines for a CUE album: one per sheet track, the one under the playhead lit.
/// A file of the album with no sheet has a single line, as the library built it.
pub fn rows(s: &Snapshot, a: &AlbumRow) -> Vec<Item> {
    let playing = s.now_id.and_then(|id| {
        let file = a.track_list.iter().position(|t| t.object_id == id)?;
        // Which of the file's own lines: its place under the playhead, or its only one.
        let at = s.cue.as_ref().map_or(0, |c| c.index_at(s.pos_ms as i64));
        Some((file, at))
    });
    let mut seen = vec![0; a.track_list.len()];
    a.cue
        .iter()
        .enumerate()
        .map(|(n, c)| {
            let f = c.file.min(seen.len() - 1);
            let k = seen[f];
            seen[f] += 1;
            Item::Row {
                num: n as u32 + 1,
                title: c.title.clone(),
                end: c.dur.clone(),
                on: playing == Some((f, k)),
                del: false,
            }
        })
        .collect()
}

/// "N songs · M min" of a CUE album: its sheet's tracks, not its files.
pub fn counts(a: &AlbumRow) -> String {
    let n = cinder_ui::lib5::n_songs(a.cue.len());
    match cinder_ui::song_lists::total_secs(a.cue.iter().map(|c| c.dur.as_str())) {
        Some(secs) => format!("{n} · {}", cinder_ui::song_lists::fmt_total(secs)),
        None => n,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cinder_core::cue::Entry;
    use cinder_ui::model::{CueRow, SongRow};

    fn entry(title: &str, start_ms: i64) -> Entry {
        Entry {
            title: title.into(),
            performer: String::new(),
            start_ms,
        }
    }

    fn sheet() -> Arc<Sheet> {
        Arc::new(Sheet {
            entries: vec![
                entry("One", 0),
                entry("Two", 60_000),
                entry("Three", 150_000),
            ],
        })
    }

    fn at(pos_ms: i32) -> Snapshot {
        Snapshot {
            cue: Some(sheet()),
            pos_ms,
            total_ms: 240_000,
            ..Default::default()
        }
    }

    #[test]
    fn next_and_prev_move_inside_the_file() {
        assert_eq!(skip(&at(10_000), 1), 60_000);
        assert_eq!(skip(&at(70_000), 1), 150_000);
        // ◁ well into a track restarts it; near its start it goes to the one before.
        assert_eq!(skip(&at(70_000), -1), 60_000);
        assert_eq!(skip(&at(61_000), -1), 0);
    }

    #[test]
    fn the_ends_are_the_shells_to_skip() {
        assert_eq!(skip(&at(200_000), 1), -1, "no track after the last");
        assert_eq!(skip(&at(1_000), -1), -1, "no track before the first");
        // Well into the first track, ◁ still restarts it inside the file.
        assert_eq!(skip(&at(20_000), -1), 0);
    }

    #[test]
    fn a_file_without_a_sheet_is_skipped_as_usual() {
        let s = Snapshot::default();
        assert_eq!((skip(&s, 1), skip(&s, -1)), (-1, -1));
    }

    #[test]
    fn now_playing_names_the_track_under_the_playhead() {
        let mut s = at(0);
        s.title = "Album file".into();
        assert!(follow(&mut s, None, 0));
        assert_eq!(s.title, "One");
        assert!(!follow(&mut s, None, 0), "same track: nothing changed");
        s.pos_ms = 160_000;
        assert!(follow(&mut s, None, 0));
        assert_eq!(s.title, "Three");
        // No sheet: the file's own title stays.
        let mut plain = Snapshot {
            title: "Song".into(),
            ..Default::default()
        };
        assert!(!follow(&mut plain, None, 0));
        assert_eq!(plain.title, "Song");
    }

    /// A title track is often named like its file, and a sheet can hold "Interlude" twice: each
    /// track is still a new one, for Now Playing and for the scrobble.
    #[test]
    fn a_track_with_the_same_title_is_still_the_next_track() {
        let mut s = at(0);
        s.title = "One".into();
        assert!(follow(&mut s, None, 0), "named like the file");
        let mut twice = (*sheet()).clone();
        twice.entries[1].title = "One".into();
        twice.entries[1].performer = "Guest".into();
        s.cue = Some(Arc::new(twice));
        s.pos_ms = 70_000;
        assert!(follow(&mut s, None, 0));
        assert_eq!(s.artist, "Guest");
    }

    /// One file with a sheet, then a file without: three lines and the single one.
    fn album() -> AlbumRow {
        let file = |id| SongRow {
            object_id: id,
            ..Default::default()
        };
        let line = |file, title: &str, start_ms| CueRow {
            file,
            title: title.into(),
            start_ms,
            dur: "1:00".into(),
        };
        AlbumRow {
            track_list: vec![file(1), file(2)],
            cue: vec![
                line(0, "One", 0),
                line(0, "Two", 60_000),
                line(0, "Three", 150_000),
                line(1, "Bonus", 0),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn the_album_lists_the_sheets_tracks_and_lights_the_playing_one() {
        let a = album();
        let mut s = at(70_000);
        s.now_id = Some(1);
        let lit = |items: &[Item]| {
            items
                .iter()
                .map(|i| matches!(i, Item::Row { on: true, .. }))
                .collect::<Vec<_>>()
        };
        let items = rows(&s, &a);
        assert_eq!(items.len(), 4);
        assert_eq!(lit(&items), [false, true, false, false]);
        // The file with no sheet: its one line is the playing one.
        let plain = Snapshot {
            now_id: Some(2),
            ..Default::default()
        };
        assert_eq!(lit(&rows(&plain, &a)), [false, false, false, true]);
        assert_eq!(counts(&a), "4 songs · 4 min");
    }
}
