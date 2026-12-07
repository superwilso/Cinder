//! The dev command channel (`tools/devctl.sh cmd state | find TEXT | album ID|TEXT [SONG]`), with
//! v0.4's answers line for line, drawn from v0.5's snapshot and Up Next.

use crate::backend::Snapshot;
use crate::queue::Queue;
use crate::shelf::Place;
use crate::ui::{ACT_NONE, ACT_PLAY_INDEX, ACT_REPEAT};
use std::ffi::c_char;

/// One line of what is playing.
fn state_line(s: &Snapshot, q: &Queue) -> String {
    format!(
        "song={:?} artist={:?} pos={}ms dur={}ms playing={} repeat={} shuffle={} live=0",
        s.title, s.artist, s.pos_ms, s.total_ms, s.playing as u8, q.repeat, q.shuffle as u8
    )
}

/// Albums whose name contains `what` (up to 12): `id name — artist (n songs)` a line.
fn find_lines(lib: &cinder_ui::Library, what: &str) -> String {
    let needle = what.trim().to_lowercase();
    lib.albums_flat()
        .into_iter()
        .filter(|a| a.name.to_lowercase().contains(&needle))
        .take(12)
        .map(|a| {
            format!(
                "{} {} — {} ({} songs)",
                a.album_id,
                a.name,
                a.artist,
                a.track_list.len()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Play an album (an id, or text in its name: the first match) from song `track` (1-based, 0 = the
/// first), replacing Up Next. The action for the shell, or none when nothing matched.
fn play_album(s: &Snapshot, q: &mut Queue, what: &str, track: i32) -> i32 {
    let (id, needle) = (what.trim().parse::<i64>().ok(), what.trim().to_lowercase());
    let Some(a) = s.library.albums_flat().into_iter().find(|a| {
        id.map_or_else(
            || a.name.to_lowercase().contains(&needle),
            |i| a.album_id == i,
        )
    }) else {
        return ACT_NONE;
    };
    let ids: Vec<i64> = a.track_list.iter().map(|r| r.object_id).collect();
    if ids.is_empty() {
        return ACT_NONE;
    }
    let at = (track.max(1) as usize - 1).min(ids.len() - 1);
    let place = Place::Album(a.album_id, a.name.clone());
    if q.play_from(Some(place), &ids, at, &s.files).0 && !q.take_kept() {
        ACT_PLAY_INDEX
    } else {
        ACT_NONE
    }
}

/// `cmd repeat N`: press the repeat button until the mode is `mode` (0 off, 1 one, 2 all, 3 album).
/// The shell's action when it changed, else none.
fn set_repeat(q: &mut Queue, mode: i32) -> i32 {
    let want = mode.clamp(0, crate::queue::REPEAT_ALBUM as i32) as u8;
    if q.repeat == want {
        return ACT_NONE;
    }
    while q.repeat != want {
        q.cycle_repeat();
    }
    ACT_REPEAT
}

/// `cmd shuffle 0|1`: press the Shuffle button unless it is already `on`. -1 when it was.
fn shuffle(q: &mut Queue, on: bool) -> i32 {
    if q.shuffle == on {
        return -1;
    }
    q.toggle_shuffle();
    ACT_NONE
}

/// Copy `text` into the shell's buffer, cut to fit; its length, -1 for no buffer.
unsafe fn put(text: &str, buf: *mut c_char, cap: libc::c_int) -> libc::c_int {
    if buf.is_null() || cap <= 0 {
        return -1;
    }
    let n = text.len().min(cap as usize - 1);
    std::ptr::copy_nonoverlapping(text.as_ptr(), buf.cast(), n);
    *buf.add(n) = 0;
    n as libc::c_int
}

/// One line of state for `cmd state`.
///
/// # Safety
/// `buf` is NULL or valid for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cinder_dev_state(buf: *mut c_char, cap: libc::c_int) -> libc::c_int {
    put(
        &state_line(&crate::backend().snapshot(), &crate::queue()),
        buf,
        cap,
    )
}

/// `cmd find TEXT`.
///
/// # Safety
/// `what` is NULL or a C string; `buf` is NULL or valid for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cinder_dev_find(
    what: *const c_char,
    buf: *mut c_char,
    cap: libc::c_int,
) -> libc::c_int {
    put(
        &find_lines(&crate::backend().snapshot().library, &crate::cstr(what)),
        buf,
        cap,
    )
}

/// `cmd album ID|TEXT [SONG]`.
///
/// # Safety
/// `what` is NULL or a C string.
#[no_mangle]
pub unsafe extern "C" fn cinder_dev_play_album(
    what: *const c_char,
    track: libc::c_int,
) -> libc::c_int {
    play_album(
        &crate::backend().snapshot(),
        &mut crate::queue(),
        &crate::cstr(what),
        track,
    )
}

#[no_mangle]
pub extern "C" fn cinder_dev_set_repeat(mode: libc::c_int) -> libc::c_int {
    set_repeat(&mut crate::queue(), mode)
}

#[no_mangle]
pub extern "C" fn cinder_dev_shuffle(on: libc::c_int) -> libc::c_int {
    shuffle(&mut crate::queue(), on != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn snap() -> Snapshot {
        let mut lib = cinder_ui::Library::sample();
        lib.prepare_order();
        let path = lib
            .songs
            .iter()
            .map(|r| (r.object_id, format!("/m/{}.flac", r.object_id)))
            .collect();
        let files = crate::backend::Files {
            path,
            ..Default::default()
        };
        Snapshot {
            library: Arc::new(lib),
            files: Arc::new(files),
            ..Default::default()
        }
    }

    #[test]
    fn state_is_v04s_line() {
        let s = Snapshot {
            title: "Hi".into(),
            artist: "Me".into(),
            pos_ms: 5,
            total_ms: 9,
            playing: true,
            ..snap()
        };
        let mut q = Queue::default();
        q.repeat = 2;
        assert_eq!(
            state_line(&s, &q),
            r#"song="Hi" artist="Me" pos=5ms dur=9ms playing=1 repeat=2 shuffle=0 live=0"#
        );
    }

    #[test]
    fn find_lists_id_name_artist_and_count() {
        let s = snap();
        let a = s.library.albums_flat()[0];
        let line = find_lines(&s.library, &a.name.to_uppercase());
        let want = format!(
            "{} {} — {} ({} songs)",
            a.album_id,
            a.name,
            a.artist,
            a.track_list.len()
        );
        assert!(line.lines().any(|l| l == want), "{line}");
        assert_eq!(find_lines(&s.library, "no such album \u{1}"), "");
    }

    #[test]
    fn album_replaces_up_next_from_the_song() {
        let s = snap();
        let a = s
            .library
            .albums_flat()
            .into_iter()
            .find(|a| a.track_list.len() > 1)
            .unwrap();
        let mut q = Queue::default();
        assert_eq!(
            play_album(&s, &mut q, &a.album_id.to_string(), 2),
            ACT_PLAY_INDEX
        );
        assert_eq!(q.now(), Some(a.track_list[1].object_id));
        assert_eq!(play_album(&s, &mut q, "no such album \u{1}", 0), ACT_NONE);
    }

    #[test]
    fn repeat_steps_to_the_mode_and_says_when_it_moved() {
        let mut q = Queue::default();
        assert_eq!(set_repeat(&mut q, 0), ACT_NONE);
        assert_eq!(set_repeat(&mut q, 1), ACT_REPEAT);
        assert_eq!(q.repeat, 1);
        assert_eq!(set_repeat(&mut q, 1), ACT_NONE);
        assert_eq!(set_repeat(&mut q, 3), ACT_REPEAT);
        assert_eq!(q.repeat, crate::queue::REPEAT_ALBUM);
        assert_eq!(set_repeat(&mut q, 99), ACT_NONE, "clamped to album");
    }

    #[test]
    fn shuffle_presses_the_button_only_when_it_must() {
        let mut q = Queue::default();
        assert_eq!(shuffle(&mut q, false), -1);
        assert_eq!(shuffle(&mut q, true), ACT_NONE);
        assert!(q.shuffle);
        assert_eq!(shuffle(&mut q, true), -1);
        assert_eq!(shuffle(&mut q, false), ACT_NONE);
        assert!(!q.shuffle);
    }
}
