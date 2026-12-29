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
    let body = body.as_ref().map(String::as_bytes);
    if let Err(e) = cinder_core::mono_flags::tmp_flag(path, body) {
        eprintln!("cinder-app5: replaygain {path}: {e}");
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
    // Under Repeat one the song after it is itself: the move to "next" then changes nothing.
    let next = {
        let q = crate::queue();
        match q.repeat == crate::queue::REPEAT_ONE {
            true => s.cur.clone(),
            false => after(&s.cur, &q.pending).to_string(),
        }
    };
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
        sync(Some(&crate::words(uri)));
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

    /// A FLAC that is nothing but its track gain.
    fn tagged(name: &str, db: &str) -> String {
        let c = format!("REPLAYGAIN_TRACK_GAIN={db} dB");
        let mut body = [0u32.to_le_bytes(), 1u32.to_le_bytes()].concat();
        body.extend_from_slice(&(c.len() as u32).to_le_bytes());
        body.extend_from_slice(c.as_bytes());
        let mut file = b"fLaC\x84".to_vec();
        file.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]);
        file.extend_from_slice(&body);
        let p = std::env::temp_dir().join(format!("app5-{name}-{}.flac", std::process::id()));
        std::fs::write(&p, file).unwrap();
        p.to_str().unwrap().to_string()
    }

    #[test]
    fn repeat_one_keeps_the_songs_own_gain() {
        let _turn = settings::fresh();
        let (a, b) = (tagged("rg-a", "-6.00"), tagged("rg-b", "-12.00"));
        {
            let mut q = crate::queue();
            q.pending = vec![a.clone(), b.clone()];
            q.repeat = crate::queue::REPEAT_ONE;
        }
        let _ = settings::set("replaygain", "1");
        sync(Some(&a));
        // Each time round, Sony's sequence callback and our engine put the "next" file over the
        // song's own.
        let _ = std::fs::rename(FILES[1], FILES[0]);
        sync(None);
        let own = cinder_core::lyrics::replaygain(&a).q24(false).unwrap();
        assert_eq!(
            std::fs::read_to_string(FILES[0]).unwrap(),
            format!("{own}\n")
        );
        let _ = settings::set("replaygain", "0");
        sync(None);
        let mut q = crate::queue();
        (q.pending, q.repeat) = (Vec::new(), 0);
        for p in [a, b] {
            let _ = std::fs::remove_file(p);
        }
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
