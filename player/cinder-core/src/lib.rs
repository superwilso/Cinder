//! Services shared by both Cinder apps: v0.4's `cinder-ffi` and v0.5's `cinder-app5`
//! (docs/PLAN_v0.5.md). Moved out of `cinder-ffi` unchanged; nothing here exports a C symbol or
//! draws, except `flac`: the decoder the audio engine calls by C name, which both apps link once
//! through this crate.

pub mod art_cache;
pub mod art_drive;
pub mod art_load;
pub mod artist_photos;
pub mod books;
pub mod card;
pub mod cast;
pub mod chromecast;
pub mod cue;
pub mod display;
pub mod drive;
pub mod ear_clock;
pub mod fetch_missing;
pub mod flac;
pub mod http_head;
pub mod library;
pub mod liked;
pub mod likes;
pub mod listen_sync;
pub mod lyrics;
pub mod mdns;
pub mod media;
pub mod mono_flags;
pub mod moods;
pub mod net;
pub mod ovl;
pub mod pcm_tap;
pub mod playlist_pictures;
pub mod playlists;
pub mod png_rgba;
pub mod present;
pub mod remote;
pub mod renderer;
pub mod report_clean;
pub mod scrobble;
pub mod series;
pub mod settings;
pub mod shared;
pub mod stats;
pub mod viz_feed;

/// Current wall-clock time as "HH:MM" in LOCAL time (libc localtime_r respects the device TZ).
/// Empty on failure. (Y2038 caveat: on glibc-2.23 32-bit time_t this breaks in 2038 — the
/// device-wide issue, see project goals.)
pub fn current_hhmm() -> String {
    unsafe {
        let mut t: libc::time_t = 0;
        libc::time(&mut t);
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return String::new();
        }
        format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
    }
}

/// Temp file + fsync + rename, for settings, views, stats, likes and playlists. `/contents` is
/// removable flash a user unplugs, so a torn write must leave the previous file, never half of one.
pub fn write_atomic(
    path: impl AsRef<std::path::Path>,
    body: impl AsRef<[u8]>,
) -> std::io::Result<()> {
    use std::io::Write;
    let path = path.as_ref();
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let res = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(body.as_ref())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// The file's bytes, or `None` when it is not there. Any other failure is an error: a file that is
/// there and cannot be read must not be taken for an empty one and written over.
pub fn read_if_there(path: impl AsRef<std::path::Path>) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(body) => Ok(Some(body)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Put the calling thread behind everything that makes sound.
///
/// The cover decoder and the thumbnail builder each take about a third of a second of CPU at a
/// time, and with the screen off there is one core online: the same core Sony's decoder and the
/// Bluetooth encoder run on, at the same priority these threads were born with. Nice 10 gives them
/// about a tenth of a contended core and all of an idle one, so a cover is as quick as before on a
/// lit screen and can no longer hold up audio on a dark one. A thread can always lower its own
/// priority; on Linux `setpriority` with a thread id moves that one thread.
pub fn lower_thread_priority() {
    #[cfg(target_os = "linux")]
    unsafe {
        let tid = libc::syscall(libc::SYS_gettid) as libc::id_t;
        libc::setpriority(libc::PRIO_PROCESS as _, tid, 10);
    }
}
