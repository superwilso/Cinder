//! The share and USB storage: one flag (`remote::usb_held`) for phone uploads and the share alike.
//! Each test looks at what is on the disk and on the wire, not at how the share names its part
//! files.

use super::*;
use std::io::Read;

type Locks = (
    std::sync::MutexGuard<'static, ()>,
    std::sync::MutexGuard<'static, ()>,
);

fn ask(port: u16, req: &[u8]) -> String {
    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    c.write_all(req).unwrap();
    let mut out = Vec::new();
    let _ = c.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

fn put_head(path: &str, len: usize) -> Vec<u8> {
    format!("PUT {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: {len}\r\n\r\n")
        .into_bytes()
}

/// A share on a fresh folder, stopped again when dropped.
struct Share {
    root: PathBuf,
    port: u16,
    _locks: Locks,
}
impl Share {
    fn new(tag: &str) -> Self {
        let locks = serial();
        let root = std::env::temp_dir().join(format!("cinder-drive-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let port = start(&root, None, "k7m2qx9p", false).unwrap();
        Share {
            root,
            port,
            _locks: locks,
        }
    }
    /// Every file in the share, part files included.
    fn files(&self) -> Vec<String> {
        fs::read_dir(&self.root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect()
    }
}
impl Drop for Share {
    fn drop(&mut self) {
        crate::remote::usb_storage(false);
        stop();
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let from = Instant::now();
    while !done() {
        assert!(from.elapsed() < Duration::from_secs(5), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn requests_are_refused_while_the_computer_has_the_drive() {
    let s = Share::new("held");
    crate::remote::usb_storage(true);
    let put = [put_head("/k7m2qx9p/a.flac", 3), b"abc".to_vec()].concat();
    assert!(ask(s.port, &put).starts_with("HTTP/1.1 503"));
    let list = b"PROPFIND /k7m2qx9p/ HTTP/1.1\r\nHost: x\r\nConnection: close\r\nDepth: 1\r\nContent-Length: 0\r\n\r\n";
    assert!(ask(s.port, list).starts_with("HTTP/1.1 503"));
    assert!(s.files().is_empty(), "nothing landed");

    crate::remote::usb_storage(false);
    assert!(
        ask(s.port, &put).starts_with("HTTP/1.1 201"),
        "and again once it is given back"
    );
    assert_eq!(s.files(), ["a.flac"]);
}

#[test]
fn a_dropped_upload_leaves_no_file() {
    let s = Share::new("drop");
    let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    c.write_all(&put_head("/k7m2qx9p/a.flac", 100)).unwrap();
    c.write_all(b"only ten b").unwrap();
    wait_until("the upload to start", uploading);
    drop(c);
    wait_until("the upload to end", || !uploading());
    assert!(s.files().is_empty(), "{:?}", s.files());
}

#[test]
fn usb_storage_cuts_an_upload_that_has_gone_quiet() {
    let s = Share::new("cut");
    let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    c.write_all(&put_head("/k7m2qx9p/a.flac", 100)).unwrap();
    c.write_all(b"half").unwrap();
    wait_until("the upload to start", uploading);
    // The link now says nothing; the shell must still get the drive within its wait.
    let from = Instant::now();
    crate::remote::usb_storage(true);
    assert!(from.elapsed() < Duration::from_secs(2), "handed over late");
    assert!(!uploading());
    assert!(
        s.files().is_empty(),
        "the part file went too: {:?}",
        s.files()
    );
    let mut rest = Vec::new();
    let _ = c.read_to_end(&mut rest); // the share closed it: this returns
}

/// A client that gave up on a stalled upload sends the file again, and the old connection then dies.
#[test]
fn a_retried_upload_survives_the_stalled_one() {
    let s = Share::new("retry");
    let part_len = |n: u64| {
        fs::read_dir(&s.root)
            .unwrap()
            .flatten()
            .any(|e| e.metadata().is_ok_and(|m| m.len() == n))
    };
    let mut a = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    a.write_all(&put_head("/k7m2qx9p/a.flac", 100)).unwrap();
    a.write_all(b"only ten b").unwrap();
    wait_until("the first upload to start", || part_len(10));
    let mut b = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    b.write_all(&put_head("/k7m2qx9p/a.flac", 3)).unwrap();
    b.write_all(b"a").unwrap();
    wait_until("the second upload to start", || part_len(1));
    drop(a);
    std::thread::sleep(Duration::from_millis(500)); // the first one's end
    assert!(uploading(), "USB storage would not wait for the second");
    b.write_all(b"bc").unwrap();
    let mut out = Vec::new();
    let _ = b.read_to_end(&mut out);
    let out = String::from_utf8_lossy(&out);
    assert!(out.starts_with("HTTP/1.1 201"), "{out}");
    assert_eq!(fs::read(s.root.join("a.flac")).unwrap(), b"abc");
    assert_eq!(s.files(), ["a.flac"]);
}
