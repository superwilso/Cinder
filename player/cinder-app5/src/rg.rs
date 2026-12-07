//! ReplayGain: the playing song's gain, and the next one's, in the two files libcinder_mono.so and
//! the shell share (v0.4's, `cinder-ffi` `replaygain_flag`). `/tmp/cinder_rg` is the song playing;
//! `/tmp/cinder_rg_next` is the one after it, which Sony's sequence callback renames over the first
//! the moment the player moves on. A Q24 multiplier per file; no file = unchanged.

use crate::settings;
use std::sync::Mutex;

const FILES: [&str; 2] = ["/tmp/cinder_rg", "/tmp/cinder_rg_next"];

/// 0 off, 1 track gain, 2 album gain: `replaygain` and `replaygain_album`, v0.4's keys.
pub fn mode() -> usize {
    match (
        settings::flag("replaygain", false),
        settings::flag("replaygain_album", false),
    ) {
        (false, _) => 0,
        (true, false) => 1,
        (true, true) => 2,
    }
}

struct State {
    /// The song playing, as the shell last said.
    cur: String,
    /// What each file was written for: the song and the mode.
    done: [Option<(String, usize)>; 2],
    /// A file may exist: with the mode off and none written, there is nothing to do.
    live: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    cur: String::new(),
    done: [None, None],
    live: false,
});

/// The song after `cur` in the sequence the shell handed Sony's player.
fn after<'a>(cur: &str, seq: &'a [String]) -> &'a str {
    seq.iter()
        .position(|u| u == cur)
        .and_then(|i| seq.get(i + 1))
        .map_or("", String::as_str)
}

fn write(path: &str, body: Option<String>) {
    let r = match body {
        Some(b) => std::fs::write(path, b).and_then(|_| {
            std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o644))
        }),
        None => std::fs::remove_file(path),
    };
    if let Err(e) = r {
        if e.kind() != std::io::ErrorKind::NotFound {
            eprintln!("cinder-app5: replaygain {path}: {e}");
        }
    }
}

/// Bring both files up to date; tags are read only when a song or the mode changed. `now`: a song
/// to take as playing (the shell reports one on every track change).
pub fn sync(now: Option<&str>) {
    let mode = mode();
    let mut s = STATE.lock().unwrap();
    if mode == 0 && !s.live {
        return;
    }
    if let Some(n) = now {
        s.cur = n.to_string();
    }
    // Looked up in place: this runs once a second, and the queue can hold thousands of songs.
    let next = after(&s.cur, &crate::queue().pending).to_string();
    let paths = [s.cur.clone(), next];
    for (slot, path) in paths.into_iter().enumerate() {
        if s.done[slot]
            .as_ref()
            .is_some_and(|(p, m)| *p == path && *m == mode)
        {
            continue;
        }
        // An untagged song is unity, so the rename still replaces the last song's gain.
        let q = (mode != 0 && !path.is_empty()).then(|| {
            let g = cinder_core::lyrics::replaygain(&path);
            g.q24(mode == 2).unwrap_or(1 << 24)
        });
        write(FILES[slot], q.map(|q| format!("{q}\n")));
        s.done[slot] = Some((path, mode));
    }
    s.live = mode != 0;
}

/// The shell has handed Sony's player a sequence starting at `uri`: its gain goes in before its
/// first samples.
///
/// # Safety
/// `uri` is NULL or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_replaygain_started(uri: *const libc::c_char) {
    if !uri.is_null() {
        sync(Some(&crate::cstr(uri)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_song_is_the_one_after() {
        let seq: Vec<String> = ["a", "b", "c"].map(String::from).into();
        assert_eq!(after("b", &seq), "c");
        assert_eq!(after("c", &seq), "");
        assert_eq!(after("x", &seq), "");
    }

    #[test]
    fn the_keys_make_the_mode() {
        let _turn = settings::fresh();
        assert_eq!(mode(), 0);
        let _ = settings::set("replaygain_album", "1");
        assert_eq!(mode(), 0, "album alone is off");
        let _ = settings::set("replaygain", "1");
        assert_eq!(mode(), 2);
    }
}
