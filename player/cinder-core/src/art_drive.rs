//! Winamp skins and cassette tapes off the drive (`docs/STYLES.md`), in Cinder's folders and
//! Wampy's, read into what a theme is made of (`cinder_ui::look::import`). Only the drive's
//! `contents` folder is read: a link that leads out of it is not there, and every file is weighed
//! before it is read.

use cinder_ui::look::import::{self, Import, TapeFiles};
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Wsz,
    Tape,
}

/// The drive on the player.
pub const CONTENTS: &str = "/contents";

/// Where skins and tapes are looked for, in order: a name in the first wins over the same name in
/// Wampy's folder (the user's own, on the drive; not Wampy's install under /system).
const WSZ_DIRS: [&str; 2] = ["", "wampy/skins/winamp"];
const TAPE_ROOTS: [&str; 2] = ["cinder_cassette", "wampy/skins/cassette"];

const MAX_WSZ: u64 = 16 << 20;
const MAX_PICTURE: u64 = 16 << 20;
/// A reel's files together, undecoded.
const MAX_REEL: u64 = 32 << 20;
/// `config.txt`, `atlas.txt`, `cassette.txt`.
const MAX_TEXT: u64 = 64 << 10;
const MAX_FRAMES: usize = 120;

/// A name of one file or folder: not a path, and not a hidden file (a Mac leaves `._name` beside
/// each file it copies, which sorts before the real one).
fn plain(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', '\0'])
}

/// `p` with its links followed, when that is still under `contents`.
fn inside(contents: &Path, p: &Path) -> Option<PathBuf> {
    let p = p.canonicalize().ok()?;
    p.starts_with(contents.canonicalize().ok()?).then_some(p)
}

/// The bytes of a plain file of at most `most`.
fn bytes(path: &Path, most: u64) -> Result<Vec<u8>, String> {
    let why = |e: std::io::Error| format!("{}: {e}", path.display());
    let meta = std::fs::metadata(path).map_err(why)?;
    if !meta.is_file() || meta.len() > most {
        return Err(format!(
            "{}: not a file of at most {most} bytes",
            path.display()
        ));
    }
    let mut out = Vec::new();
    let file = std::fs::File::open(path).map_err(why)?;
    file.take(most).read_to_end(&mut out).map_err(why)?;
    Ok(out)
}

/// A text file under `contents`; None when there is none to read.
fn text(contents: &Path, path: &Path) -> Option<String> {
    let body = bytes(&inside(contents, path)?, MAX_TEXT).ok()?;
    Some(String::from_utf8_lossy(&body).into_owned())
}

/// The plain names in `dir` that `keep` takes, in order, with where each really is. Following a
/// link costs a few calls, and the top of a drive can hold thousands of files: hence `keep` first.
fn entries(contents: &Path, dir: &Path, keep: impl Fn(&str) -> bool) -> Vec<(String, PathBuf)> {
    let read = inside(contents, dir).and_then(|d| std::fs::read_dir(d).ok());
    let mut out: Vec<(String, PathBuf)> = (read.into_iter().flatten().flatten())
        .filter_map(|e| {
            let name = (e.file_name().into_string().ok()).filter(|n| plain(n) && keep(n))?;
            Some((name, inside(contents, &e.path())?))
        })
        .collect();
    out.sort();
    out
}

fn has_extension(name: &str, of: &[&str]) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, e)| of.iter().any(|o| e.eq_ignore_ascii_case(o)))
}

fn pictures(contents: &Path, dir: &Path) -> Vec<(String, PathBuf)> {
    let mut all = entries(contents, dir, |n| {
        has_extension(n, &["jpg", "jpeg", "png", "bmp", "pkm"])
    });
    all.retain(|e| e.1.is_file());
    all
}

/// The `.wsz` files (by file name) or tape folders on the drive, by name, each name once.
pub fn list(kind: Kind) -> Vec<String> {
    list_in(Path::new(CONTENTS), kind)
}

pub fn list_in(contents: &Path, kind: Kind) -> Vec<String> {
    let mut names = Vec::new();
    match kind {
        Kind::Wsz => {
            for dir in WSZ_DIRS {
                let all = entries(contents, &contents.join(dir), |n| {
                    has_extension(n, &["wsz"])
                });
                names.extend(all.into_iter().filter(|e| e.1.is_file()).map(|e| e.0));
            }
        }
        Kind::Tape => {
            for root in TAPE_ROOTS {
                let all = entries(contents, &contents.join(root).join("tape"), |_| true);
                names.extend(all.into_iter().filter(|e| e.1.is_dir()).map(|e| e.0));
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

/// Skin or tape `name`, one of [`list`]'s.
pub fn read(kind: Kind, name: &str) -> Result<Import, String> {
    read_in(Path::new(CONTENTS), kind, name, None)
}

/// `reel`: a tape's reel in place of the one its `config.txt` names.
pub fn read_in(
    contents: &Path,
    kind: Kind,
    name: &str,
    reel: Option<&str>,
) -> Result<Import, String> {
    if !plain(name) {
        return Err(format!("{name}: not a name"));
    }
    match kind {
        Kind::Wsz => {
            let file = WSZ_DIRS
                .iter()
                .find_map(|d| inside(contents, &contents.join(d).join(name)))
                .ok_or_else(|| format!("{name} is not there"))?;
            import::wsz(&bytes(&file, MAX_WSZ)?).map_err(|e| format!("{name}: {e}"))
        }
        Kind::Tape => tape(contents, name, reel).map_err(|e| format!("tape {name}: {e}")),
    }
}

/// `<root>/<kind>/<name>` in the first root that has it.
fn folder(contents: &Path, kind: &str, name: &str) -> Option<PathBuf> {
    TAPE_ROOTS
        .iter()
        .filter_map(|r| inside(contents, &contents.join(r).join(kind).join(name)))
        .find(|d| d.is_dir())
}

fn tape(contents: &Path, name: &str, reel: Option<&str>) -> Result<Import, String> {
    let dir = folder(contents, "tape", name).ok_or("is not there")?;
    let first = pictures(contents, &dir).into_iter().next();
    let picture = bytes(&first.ok_or("has no picture")?.1, MAX_PICTURE)?;
    let config = text(contents, &dir.join("config.txt")).unwrap_or_default();
    let reel = reel.map_or_else(
        || cinder_ui::tape::parse_config(&config).reel,
        str::to_string,
    );
    let (frames, atlas) = match folder(contents, "reel", &reel).filter(|_| plain(&reel)) {
        Some(d) => reel_files(contents, &d),
        None => Default::default(),
    };
    let files = TapeFiles {
        picture: &picture,
        config: &config,
        reel: &frames,
        atlas: atlas.as_deref(),
    };
    import::tape(&files, crate::art_load::decode)
}

/// A reel's files: its atlas and `atlas.txt`, else every picture, as many as fit.
fn reel_files(contents: &Path, dir: &Path) -> (Vec<Vec<u8>>, Option<String>) {
    let all = pictures(contents, dir);
    if let Some(txt) = text(contents, &dir.join("atlas.txt")) {
        let atlas = all.iter().find(|(n, _)| {
            n.rsplit_once('.')
                .is_some_and(|(stem, _)| stem.eq_ignore_ascii_case("atlas"))
        });
        if let Some(body) = atlas.and_then(|a| bytes(&a.1, MAX_PICTURE).ok()) {
            return (vec![body], Some(txt));
        }
    }
    let mut room = MAX_REEL;
    let frames = (all.iter().take(MAX_FRAMES))
        .map_while(|(_, p)| {
            let body = bytes(p, room.min(MAX_PICTURE)).ok()?;
            room -= body.len() as u64;
            Some(body)
        })
        .collect();
    (frames, None)
}

/// The tape and the reel the `cassette.txt` beside `song` names.
pub fn folder_choice(song: &str) -> (Option<String>, Option<String>) {
    let (mut tape, mut reel) = (None, None);
    let txt = Path::new(song).parent().and_then(|d| {
        let p = d.join("cassette.txt");
        // A link is not followed: a music folder has no drive to keep it on.
        std::fs::symlink_metadata(&p)
            .ok()?
            .is_file()
            .then_some(())?;
        bytes(&p, MAX_TEXT).ok()
    });
    for line in String::from_utf8_lossy(&txt.unwrap_or_default()).lines() {
        if let Some((k, v)) = line.split_once(':') {
            let v = Some(v.trim().to_string()).filter(|v| plain(v));
            match k.trim().to_ascii_lowercase().as_str() {
                "tape" => tape = v.or(tape),
                "reel" => reel = v.or(reel),
                _ => {}
            }
        }
    }
    (tape, reel)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2×2 24-bit BMP of one colour.
    fn bmp(rgb: [u8; 3]) -> Vec<u8> {
        let mut b = b"BM".to_vec();
        let data = [rgb[2], rgb[1], rgb[0], rgb[2], rgb[1], rgb[0], 0, 0].repeat(2);
        b.extend_from_slice(&(54 + data.len() as u32).to_le_bytes());
        b.extend_from_slice(&[0; 4]);
        b.extend_from_slice(&54u32.to_le_bytes());
        b.extend_from_slice(&40u32.to_le_bytes());
        b.extend_from_slice(&2i32.to_le_bytes());
        b.extend_from_slice(&2i32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&24u16.to_le_bytes());
        b.extend_from_slice(&[0; 24]);
        b.extend_from_slice(&data);
        b
    }

    /// A zip of one stored `main.bmp`.
    fn skin() -> Vec<u8> {
        let (name, body) = (b"main.bmp", bmp([1, 2, 3]));
        let size = (body.len() as u32).to_le_bytes();
        let len = (name.len() as u16).to_le_bytes();
        let mut z = b"PK\x03\x04".to_vec();
        z.extend_from_slice(&[0; 14]);
        z.extend_from_slice(&[size, size].concat());
        z.extend_from_slice(&[len[0], len[1], 0, 0]);
        z.extend_from_slice(name);
        z.extend_from_slice(&body);
        let at = (z.len() as u32).to_le_bytes();
        z.extend_from_slice(b"PK\x01\x02");
        z.extend_from_slice(&[0; 16]);
        z.extend_from_slice(&[size, size].concat());
        z.extend_from_slice(&len);
        z.extend_from_slice(&[0; 16]); // no extras, stored, at offset 0
        z.extend_from_slice(name);
        z.extend_from_slice(b"PK\x05\x06\0\0\0\0\x01\0\x01\0\0\0\0\0");
        z.extend_from_slice(&at);
        z.extend_from_slice(&[0, 0]);
        z
    }

    /// An ETC1 `.pkm`, `w`×`h` (multiples of 4), every block one flat colour (4-bit channels).
    fn pkm(w: u16, h: u16, rgb4: [u32; 3]) -> Vec<u8> {
        let mut b = b"PKM 10".to_vec();
        for v in [0, w, h, w, h] {
            b.extend_from_slice(&v.to_be_bytes());
        }
        let [r, g, bl] = rgb4;
        let hi = (r << 28) | (r << 24) | (g << 20) | (g << 16) | (bl << 12) | (bl << 8);
        for _ in 0..(w as usize / 4) * (h as usize / 4) {
            b.extend_from_slice(&hi.to_be_bytes());
            b.extend_from_slice(&0u32.to_be_bytes());
        }
        b
    }

    /// An empty drive of its own.
    fn drive(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("art-drive-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(drive: &Path, path: &str, body: &[u8]) {
        let p = drive.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }

    /// A sheet's size, and its first pixel.
    fn sheet(i: &Import, name: &str) -> Option<(usize, usize, u32)> {
        let s = &i.sheets.iter().find(|s| s.0 == name)?.1;
        Some((s.w, s.h, s.px[0]))
    }

    #[test]
    fn a_wampy_tape_folder_loads_with_its_reel_and_folder_choice() {
        let d = drive("folder");
        put(&d, "cinder_cassette/tape/chf/cas.bmp", &bmp([255, 0, 0]));
        put(&d, "cinder_cassette/tape/chf/._cas.bmp", b"a Mac's");
        put(&d, "cinder_cassette/tape/chf/config.txt", b"titlex: 5\n");
        for i in 0..3 {
            let at = format!("cinder_cassette/reel/other/r{i}.bmp");
            put(&d, &at, &bmp([0, 0, 255]));
        }
        put(&d, "cinder_cassette/reel/other/broken.png", b"not one");
        put(
            &d,
            "MUSIC/cassette.txt",
            b"tape: chf\nreel: other\nreel: ../x\n",
        );
        std::fs::create_dir_all(d.join("cinder_cassette/tape/empty")).unwrap();
        let t = read_in(&d, Kind::Tape, "chf", None).expect("the tape loads");
        assert_eq!(sheet(&t, "tape"), Some((800, 480, 0xffff_0000)));
        assert_eq!(sheet(&t, "reel"), Some((6, 2, 0xff00_00ff)), "three frames");
        assert!(t.lines.contains("5,118 w600"), "{}", t.lines);
        assert_eq!(list_in(&d, Kind::Tape), ["chf", "empty"]);
        let song = d.join("MUSIC/song.flac");
        assert_eq!(
            folder_choice(song.to_str().unwrap()),
            (Some("chf".into()), Some("other".into()))
        );
        assert_eq!(folder_choice("http://radio/x"), (None, None));
        let empty = read_in(&d, Kind::Tape, "empty", None).unwrap_err();
        assert!(empty.contains("no picture"), "{empty}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn wampy_built_tapes_load_from_either_folder() {
        let d = drive("built");
        let w = "wampy/skins/cassette";
        put(
            &d,
            &format!("{w}/tape/ahf/tape.pkm"),
            &pkm(8, 8, [15, 0, 0]),
        );
        put(&d, &format!("{w}/tape/ahf/config.txt"), b"reel: metal\n");
        let atlas = pkm(8, 4, [0, 0, 15]);
        put(&d, &format!("{w}/reel/metal/atlas.pkm"), &atlas);
        put(
            &d,
            &format!("{w}/reel/metal/atlas.txt"),
            b"0 0 4 4\n4 0 4 4\n6 0 4 4\n",
        );
        // The same name in both: Cinder's folder wins.
        put(&d, &format!("{w}/tape/same/t.bmp"), &bmp([0, 255, 0]));
        put(&d, "cinder_cassette/tape/same/t.bmp", &bmp([255, 255, 255]));
        assert_eq!(list_in(&d, Kind::Tape), ["ahf", "same"], "each name once");
        let t = read_in(&d, Kind::Tape, "ahf", None).expect("a .pkm tape loads");
        assert_eq!(sheet(&t, "tape"), Some((800, 480, 0xffff_0202)));
        assert_eq!(sheet(&t, "reel"), Some((8, 4, 0xff02_02ff)));
        let same = read_in(&d, Kind::Tape, "same", None).unwrap();
        assert_eq!(
            sheet(&same, "tape").unwrap().2,
            0xffff_ffff,
            "Cinder's copy"
        );
        assert_eq!(sheet(&same, "reel"), None, "no reel called `other` here");
        let given = read_in(&d, Kind::Tape, "same", Some("metal")).unwrap();
        assert_eq!(sheet(&given, "reel"), Some((8, 4, 0xff02_02ff)));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn skins_are_found_in_both_folders_and_the_first_wins() {
        let d = drive("skins");
        put(&d, "a.WSZ", &skin());
        put(&d, "b.wsz", b"not a zip");
        put(&d, "._a.wsz", b"a Mac's");
        put(&d, "notes.txt", b"");
        put(&d, "wampy/skins/winamp/b.wsz", &skin());
        put(&d, "wampy/skins/winamp/c.wsz", &skin());
        assert_eq!(list_in(&d, Kind::Wsz), ["a.WSZ", "b.wsz", "c.wsz"]);
        let got = read_in(&d, Kind::Wsz, "c.wsz", None).unwrap();
        assert_eq!(sheet(&got, "main"), Some((275, 116, 0xff01_0203)));
        assert!(read_in(&d, Kind::Wsz, "a.WSZ", None).is_ok());
        let b = read_in(&d, Kind::Wsz, "b.wsz", None).unwrap_err();
        assert!(b.contains("main.bmp"), "the first folder's copy: {b}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn nothing_is_read_from_off_the_drive_or_past_its_size() {
        use std::os::unix::fs::symlink;
        let (d, out) = (drive("links"), drive("links-out"));
        put(&out, "secret.wsz", &skin());
        put(&out, "tape/t.bmp", &bmp([1, 1, 1]));
        std::fs::create_dir_all(d.join("cinder_cassette/tape")).unwrap();
        symlink(out.join("secret.wsz"), d.join("link.wsz")).unwrap();
        symlink(out.join("tape"), d.join("cinder_cassette/tape/link")).unwrap();
        symlink(out.join("secret.wsz"), d.join("cassette.txt")).unwrap();
        assert!(list_in(&d, Kind::Wsz).is_empty());
        assert!(list_in(&d, Kind::Tape).is_empty());
        assert!(read_in(&d, Kind::Wsz, "link.wsz", None).is_err());
        assert!(read_in(&d, Kind::Tape, "link", None).is_err());
        let beside = d.join("song.flac");
        assert_eq!(folder_choice(beside.to_str().unwrap()), (None, None));
        // Names that are paths, from the player's settings or a tape's `config.txt`.
        for name in ["..", "../links-out", "a/b", "", ".x"] {
            assert!(read_in(&d, Kind::Tape, name, None).is_err(), "{name:?}");
        }
        put(&d, "cinder_cassette/tape/t/t.bmp", &bmp([1, 1, 1]));
        put(
            &d,
            "cinder_cassette/tape/t/config.txt",
            b"reel: ../tape/t\n",
        );
        let t = read_in(&d, Kind::Tape, "t", None).unwrap();
        assert_eq!(sheet(&t, "reel"), None);
        let big = std::fs::File::create(d.join("big.wsz")).unwrap();
        big.set_len(MAX_WSZ + 1).unwrap();
        let e = read_in(&d, Kind::Wsz, "big.wsz", None).unwrap_err();
        assert!(e.contains("at most"), "{e}");
        std::fs::remove_dir_all(&d).unwrap();
        std::fs::remove_dir_all(&out).unwrap();
    }
}
