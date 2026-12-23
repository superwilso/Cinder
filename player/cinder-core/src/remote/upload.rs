//! Songs sent from a paired phone's browser into the player's music folder, and the rule that keeps
//! them off the drive while a computer has it (USB storage). v0.4's full page and v0.5's phone page
//! both come through [`upload`], so the checks live once.

use super::{note_uploaded, refuse, reply, url_decode, Request};
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Where uploads land: a folder of their own in the player's music folder.
pub const UPLOAD_DIR: &str = "/contents/MUSIC/Uploads";
/// The audio files the player plays; anything else is refused before a byte is written.
const AUDIO_EXT: &[&str] = &[
    "mp3", "flac", "m4a", "aac", "wav", "aif", "aiff", "wma", "dsf", "dff", "ape", "ogg", "opus",
];
const MAX_UPLOAD: u64 = 2 << 30; // 2 GB, the largest file vfat on the player is happy with
/// One song is written at a time: they share the part file.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
/// A computer has the drives (the shell is handing /contents over or already has).
static USB_HELD: AtomicBool = AtomicBool::new(false);
/// Uploads between their first check and their last write.
static RUNNING: AtomicUsize = AtomicUsize::new(0);
/// A phone that sends nothing for this long loses its upload.
const STALL: Duration = Duration::from_secs(15);
/// How long the shell waits for a running upload to stop before it hands the drive over. An
/// upload looks at the flag every chunk and every 200 ms of silence, so it stops far sooner.
const HAND_OVER_WAIT: Duration = Duration::from_secs(2);

type Refusal = (&'static str, String);

fn upload_dir() -> String {
    std::env::var("CINDER_UPLOAD_DIR").unwrap_or_else(|_| UPLOAD_DIR.to_string())
}

/// The computer is about to have the drives (`true`) or has given them back (`false`).
///
/// Uploads are refused while it holds them, and one already running is stopped and its part file
/// deleted: a phone can send the song again, but a file half-written into a drive the computer is
/// reading, or into the player's own flash under an unmounted /contents, cannot be taken back.
/// Waiting for the song to finish instead would keep the computer waiting on a slow phone.
/// Returns once no upload is writing, or after [`HAND_OVER_WAIT`].
pub fn usb_storage(held: bool) {
    USB_HELD.store(held, Ordering::SeqCst);
    if !held {
        return;
    }
    // The shared drive's uploads obey the same flag (`drive.rs`).
    crate::drive::abort_uploads();
    let from = Instant::now();
    while (RUNNING.load(Ordering::SeqCst) > 0 || crate::drive::uploading())
        && from.elapsed() < HAND_OVER_WAIT
    {
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn usb_held() -> bool {
    USB_HELD.load(Ordering::SeqCst)
}

/// A file name an upload may use: no folders, no dots in front, no control characters, a known
/// audio extension, at most 180 bytes. None = refused.
pub fn upload_name(raw: &str) -> Option<String> {
    let n = url_decode(raw);
    let n = n.trim();
    if n.is_empty()
        || n.len() > 180
        || n.starts_with('.')
        || n.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || n.chars().any(|c| c.is_control())
    {
        return None;
    }
    let ext = n.rsplit_once('.')?.1.to_ascii_lowercase();
    AUDIO_EXT.contains(&ext.as_str()).then(|| n.to_string())
}

struct Running;
impl Running {
    fn new() -> Running {
        RUNNING.fetch_add(1, Ordering::SeqCst);
        Running
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(super) fn locked() -> Refusal {
    (
        "423 Locked",
        "The computer has the drive; try again when USB storage is off".into(),
    )
}

/// A short write to the drive from outside an upload (the account files): refused while a computer
/// has it, and [`usb_storage`] waits for it as it does for an upload.
pub(super) fn on_drive<T>(write: impl FnOnce() -> T) -> Result<T, Refusal> {
    let _running = Running::new();
    if usb_held() {
        return Err(locked());
    }
    Ok(write())
}

/// Copy `len` bytes of `r` into `f`, stopping if the computer takes the drive or the phone goes
/// quiet. The reader should time out in short turns (the server sets 200 ms) so the flag is seen.
fn copy_body(r: &mut impl Read, f: &mut impl Write, len: u64) -> Result<(), Refusal> {
    let broke = || {
        (
            "400 Bad Request",
            "The upload stopped part-way; nothing was kept".to_string(),
        )
    };
    let (mut left, mut buf, mut quiet) = (len, vec![0u8; 64 << 10], Instant::now());
    while left > 0 {
        if usb_held() {
            return Err(locked());
        }
        let want = buf.len().min(left as usize);
        match r.read(&mut buf[..want]) {
            Ok(0) => return Err(broke()),
            Ok(n) => {
                f.write_all(&buf[..n]).map_err(|_| broke())?;
                left -= n as u64;
                quiet = Instant::now();
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                if quiet.elapsed() > STALL {
                    return Err(broke());
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return Err(broke()),
        }
    }
    Ok(())
}

/// Stream an upload to the Uploads folder under a temporary name, then rename it into place. A name
/// that is taken gets " (2)", " (3)"… — an upload never replaces a file. The name is checked by
/// [`upload_name`], so the file can only land directly inside that one folder.
fn upload(raw: &str, len: u64, r: &mut impl Read) -> Result<String, Refusal> {
    let _running = Running::new();
    if usb_held() {
        return Err(locked());
    }
    let name = upload_name(raw).ok_or((
        "400 Bad Request",
        "Only music files, by name, can be sent".into(),
    ))?;
    if len == 0 || len > MAX_UPLOAD {
        return Err((
            "413 Payload Too Large",
            "That file is empty or too big".into(),
        ));
    }
    let dir = upload_dir();
    let cannot = || {
        (
            "500 Internal Server Error",
            "Cannot make the Uploads folder".to_string(),
        )
    };
    // A link in its place could point the write anywhere.
    if std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(cannot());
    }
    std::fs::create_dir_all(&dir).map_err(|_| cannot())?;
    let _one_at_a_time = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    // Another upload may have held the lock while the computer took the drive.
    if usb_held() {
        return Err(locked());
    }
    let tmp = format!("{dir}/.upload.part");
    let mut f = std::fs::File::create(&tmp).map_err(|_| {
        (
            "500 Internal Server Error",
            "Cannot write to the player".into(),
        )
    })?;
    let copied = copy_body(r, &mut f, len);
    let synced = copied.is_ok() && f.sync_all().is_ok();
    drop(f);
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if !synced || usb_held() {
        let _ = std::fs::remove_file(&tmp);
        return Err(if synced {
            locked()
        } else {
            (
                "400 Bad Request",
                "The upload stopped part-way; nothing was kept".into(),
            )
        });
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
    let mut dest = format!("{dir}/{name}");
    for i in 2..1000 {
        if !std::path::Path::new(&dest).exists() {
            break;
        }
        dest = format!("{dir}/{stem} ({i}).{ext}");
    }
    std::fs::rename(&tmp, &dest)
        .map_err(|_| ("500 Internal Server Error", "Cannot save the file".into()))?;
    note_uploaded(1);
    Ok(dest.rsplit('/').next().unwrap_or("").to_string())
}

/// Take one song from a PUT. The body is read in short turns so a computer taking the drive stops
/// it within a fraction of a second, whatever the phone is doing.
pub(super) fn put_upload(c: &mut TcpStream, name: &str, req: &Request, r: &mut impl Read) {
    let _ = c.set_read_timeout(Some(Duration::from_millis(200)));
    match upload(name, req.len(), r) {
        Ok(name) => reply(c, "201 Created", "text/plain", "", name.as_bytes()),
        Err((st, why)) => refuse(c, st, &why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// These tests share the Uploads env var, the USB flag and the uploaded count.
    fn setup(tag: &str) -> (std::sync::MutexGuard<'static, ()>, std::path::PathBuf) {
        let g = super::super::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("cinder-up-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::env::set_var("CINDER_UPLOAD_DIR", &dir);
        usb_storage(false);
        super::super::take_uploaded();
        (g, dir)
    }

    fn files(dir: &std::path::Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    #[test]
    fn a_song_arrives_whole_and_is_counted_once() {
        let (_g, dir) = setup("ok");
        let name = upload("A%20b.flac", 4, &mut Cursor::new(b"fLaC".to_vec())).unwrap();
        assert_eq!(name, "A b.flac");
        assert_eq!(std::fs::read(dir.join("A b.flac")).unwrap(), b"fLaC");
        let again = upload("A%20b.flac", 4, &mut Cursor::new(b"fLaC".to_vec())).unwrap();
        assert_eq!(again, "A b (2).flac", "never over a file");
        assert_eq!(
            files(&dir),
            ["A b (2).flac", "A b.flac"],
            "no part file left"
        );
        assert_eq!(super::super::take_uploaded(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_broken_upload_keeps_nothing() {
        let (_g, dir) = setup("partial");
        let e = upload("x.mp3", 10, &mut Cursor::new(b"short".to_vec())).unwrap_err();
        assert!(e.0.starts_with("400"));
        assert_eq!(files(&dir), Vec::<String>::new());
        assert_eq!(super::super::take_uploaded(), 0, "no rescan for nothing");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn names_and_sizes_are_confined() {
        let (_g, dir) = setup("names");
        for bad in [
            "..%2Fx.mp3",
            "a%2Fb.mp3",
            "%2Fetc%2Fx.mp3",
            ".x.mp3",
            "x.sh",
        ] {
            let e = upload(bad, 1, &mut Cursor::new(b"x".to_vec())).unwrap_err();
            assert!(e.0.starts_with("400"), "{bad}");
        }
        let e = upload("a.mp3", 0, &mut Cursor::new(vec![])).unwrap_err();
        assert!(e.0.starts_with("413"));
        let e = upload("a.mp3", MAX_UPLOAD + 1, &mut Cursor::new(vec![])).unwrap_err();
        assert!(e.0.starts_with("413"));
        assert_eq!(files(&dir), Vec::<String>::new());
        #[cfg(unix)]
        {
            // The Uploads folder itself being a link is refused.
            let out = std::env::temp_dir().join(format!("cinder-up-out-{}", std::process::id()));
            std::fs::create_dir_all(&out).unwrap();
            std::os::unix::fs::symlink(&out, &dir).unwrap();
            let e = upload("a.mp3", 1, &mut Cursor::new(b"x".to_vec())).unwrap_err();
            assert!(e.0.starts_with("500"));
            assert_eq!(files(&out), Vec::<String>::new(), "nothing escaped");
            let _ = std::fs::remove_file(&dir);
            let _ = std::fs::remove_dir_all(out);
        }
    }

    #[test]
    fn refused_while_the_computer_has_the_drive() {
        let (_g, dir) = setup("held");
        usb_storage(true);
        let e = upload("a.mp3", 1, &mut Cursor::new(b"x".to_vec())).unwrap_err();
        assert!(e.0.starts_with("423"), "{e:?}");
        assert!(!dir.exists(), "not even the folder is made");
        usb_storage(false);
        assert!(upload("a.mp3", 1, &mut Cursor::new(b"x".to_vec())).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A reader that hands out a chunk, then waits as a slow phone does, until told to go on.
    struct Slow {
        sent: bool,
        gate: std::sync::mpsc::Receiver<()>,
        started: std::sync::mpsc::Sender<()>,
    }
    impl Read for Slow {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            if !self.sent {
                self.sent = true;
                b[..4].copy_from_slice(b"fLaC");
                let _ = self.started.send(());
                return Ok(4);
            }
            match self.gate.recv_timeout(Duration::from_millis(50)) {
                Ok(()) => Ok(0),
                Err(_) => Err(ErrorKind::WouldBlock.into()),
            }
        }
    }

    #[test]
    fn usb_storage_during_an_upload_stops_it_cleanly() {
        let (_g, dir) = setup("race");
        let (go, gate) = std::sync::mpsc::channel();
        let (started, running) = std::sync::mpsc::channel();
        let mut slow = Slow {
            sent: false,
            gate,
            started,
        };
        let t = std::thread::spawn(move || upload("a.flac", 1000, &mut slow));
        running.recv().unwrap();
        let from = Instant::now();
        usb_storage(true);
        assert!(
            from.elapsed() < HAND_OVER_WAIT,
            "the upload stopped by itself"
        );
        assert_eq!(
            RUNNING.load(Ordering::SeqCst),
            0,
            "nothing writes after the hand-over"
        );
        let e = t.join().unwrap().unwrap_err();
        assert!(e.0.starts_with("423"));
        assert_eq!(files(&dir), Vec::<String>::new(), "the part file went too");
        assert_eq!(super::super::take_uploaded(), 0);
        drop(go);
        usb_storage(false);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A song written through the share and one sent by a phone are one batch for the shell: it
    /// takes the count once and rescans once.
    #[test]
    fn share_writes_and_phone_uploads_make_one_rescan() {
        use std::io::{Read, Write};
        let _g = crate::drive::serial();
        let dir = std::env::temp_dir().join(format!("cinder-up-both-{}", std::process::id()));
        let share = dir.join("share");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&share).unwrap();
        std::env::set_var("CINDER_UPLOAD_DIR", dir.join("phone"));
        super::super::take_uploaded();

        let port = crate::drive::start(&share, None, "k7m2qx9p", false).unwrap();
        let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(b"PUT /k7m2qx9p/a.flac HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: 3\r\n\r\nabc")
            .unwrap();
        let mut answer = String::new();
        let _ = c.read_to_string(&mut answer);
        assert!(answer.starts_with("HTTP/1.1 201"), "{answer}");
        upload("b.mp3", 1, &mut Cursor::new(b"x".to_vec())).unwrap();
        crate::drive::stop();

        assert_eq!(super::super::take_uploaded(), 2, "both counted together");
        assert_eq!(
            super::super::take_uploaded(),
            0,
            "and the shell rescans once"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
