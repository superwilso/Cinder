//! Cassette tapes off the drive for the Cassette style (`cinder_ui::tape`), from Cinder's folder
//! and from Wampy's, which use the same layout:
//!
//!   <root>/tape/<name>/  the first picture by name (800×480) and an optional config.txt
//!   <root>/reel/<name>/  every picture, shown in name order; or one atlas picture with atlas.txt,
//!                        a line `x y w h` per frame
//!   cassette.txt in a music folder: `tape: <name>` and `reel: <name>` for the songs in it
//!
//! Pictures are JPEG, PNG, BMP, or ETC1 `.pkm` (how Wampy stores a built tape and reel atlas),
//! all through the cover decoder. Nothing of any tape or reel ships with Cinder.

use cinder_ui::art::Image;
use cinder_ui::tape::{parse_config, Tape};
use std::path::{Path, PathBuf};

/// Where tapes are looked for, in order: a name in Cinder's folder wins over the same name in
/// Wampy's (the user's own, on the drive; not Wampy's install under /system).
pub const ROOTS: [&str; 2] = [
    "/contents/cinder_cassette",
    "/contents/wampy/skins/cassette",
];

/// More frames than this, or more pixels than `MAX_REEL_BYTES` across them, are left out: the
/// player shares its memory with everything else.
const MAX_FRAMES: usize = 120;
const MAX_REEL_BYTES: usize = 24 << 20;

fn pictures(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                        matches!(
                            e.to_ascii_lowercase().as_str(),
                            "jpg" | "jpeg" | "png" | "bmp" | "pkm"
                        )
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// `<root>/<kind>/<name>` in the first root that has it.
fn find_dir(roots: &[&str], kind: &str, name: &str) -> Option<PathBuf> {
    roots
        .iter()
        .map(|r| Path::new(r).join(kind).join(name))
        .find(|d| d.is_dir())
}

/// The tape folders under every root, by name, each name once.
pub fn names_in(roots: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = roots
        .iter()
        .filter_map(|r| std::fs::read_dir(Path::new(r).join("tape")).ok())
        .flat_map(|d| {
            d.flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

/// The `cassette.txt` beside `audio_path`, if any: the tape and the reel it names.
pub fn folder_choice(audio_path: &str) -> Option<(Option<String>, Option<String>)> {
    let txt = std::fs::read_to_string(Path::new(audio_path).parent()?.join("cassette.txt")).ok()?;
    let (mut tape, mut reel) = (None, None);
    for line in txt.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let v = v.trim().to_string();
            match k.trim().to_ascii_lowercase().as_str() {
                "tape" if !v.is_empty() => tape = Some(v),
                "reel" if !v.is_empty() => reel = Some(v),
                _ => {}
            }
        }
    }
    Some((tape, reel))
}

fn read_picture(p: &Path) -> Option<Image> {
    std::fs::read(p)
        .ok()
        .and_then(|b| cinder_core::art_load::decode(&b))
}

/// The `w`×`h` piece of `img` at (`x`, `y`); None when it does not fit inside.
fn crop(img: &Image, x: usize, y: usize, w: usize, h: usize) -> Option<Image> {
    if w == 0 || h == 0 || x.checked_add(w)? > img.w || y.checked_add(h)? > img.h {
        return None;
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    for row in y..y + h {
        let o = (row * img.w + x) * 3;
        rgb.extend_from_slice(&img.rgb[o..o + w * 3]);
    }
    Some(Image { w, h, rgb })
}

/// A reel's frames: cut from its atlas when it has `atlas.txt`, else one picture each.
fn reel_frames(dir: &Path, name: &str) -> Vec<Image> {
    let mut frames = Vec::new();
    let mut bytes = 0;
    let mut push = |img: Image, frames: &mut Vec<Image>| {
        bytes += img.rgb.len();
        if frames.len() == MAX_FRAMES || bytes > MAX_REEL_BYTES {
            eprintln!(
                "cinder-ffi: reel {name}: stopped at {} frames (memory cap)",
                frames.len()
            );
            return false;
        }
        frames.push(img);
        true
    };
    let atlas = std::fs::read_to_string(dir.join("atlas.txt"))
        .ok()
        .and_then(|txt| {
            let pic = pictures(dir).into_iter().find(|p| {
                p.file_stem()
                    .is_some_and(|s| s.eq_ignore_ascii_case("atlas"))
            })?;
            Some((txt, read_picture(&pic)?))
        });
    if let Some((txt, img)) = atlas {
        for line in txt.lines() {
            let n: Vec<usize> = line
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            let Some(f) = (n.len() == 4)
                .then(|| crop(&img, n[0], n[1], n[2], n[3]))
                .flatten()
            else {
                continue;
            };
            if !push(f, &mut frames) {
                break;
            }
        }
        return frames;
    }
    for p in pictures(dir) {
        let Some(img) = read_picture(&p) else {
            continue;
        };
        if !push(img, &mut frames) {
            break;
        }
    }
    frames
}

/// Tape `name` from the first of `roots` that has it, with its reel or `reel` in its place. None
/// when the folder has no readable picture.
pub fn load(roots: &[&str], name: &str, reel: Option<&str>) -> Option<Tape> {
    let dir = find_dir(roots, "tape", name)?;
    let image = pictures(&dir).iter().find_map(|p| read_picture(p))?;
    let image = if (image.w, image.h) == (800, 480) {
        image
    } else {
        image.scaled_to(800, 480)
    };
    let config = std::fs::read_to_string(dir.join("config.txt"))
        .map(|t| parse_config(&t))
        .unwrap_or_default();
    let reel_name = reel.unwrap_or(&config.reel).to_string();
    let frames = find_dir(roots, "reel", &reel_name)
        .map(|d| reel_frames(&d, &reel_name))
        .unwrap_or_default();
    eprintln!(
        "cinder-ffi: tape {name} loaded from {}, reel {reel_name}: {} frame(s)",
        dir.display(),
        frames.len()
    );
    Some(Tape {
        image,
        reel: frames,
        config,
        name: name.to_string(),
    })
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

    #[test]
    fn a_wampy_tape_folder_loads_with_its_reel_and_folder_choice() {
        let root = std::env::temp_dir().join(format!("cinder-tape-{}", std::process::id()));
        let tape = root.join("tape/chf");
        let reel = root.join("reel/other");
        let music = root.join("music");
        for d in [&tape, &reel, &music] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(tape.join("cas.bmp"), bmp([255, 0, 0])).unwrap();
        std::fs::write(tape.join("config.txt"), "titlex: 5\n").unwrap();
        for i in 0..3 {
            std::fs::write(reel.join(format!("r{i}.bmp")), bmp([0, 0, 255])).unwrap();
        }
        std::fs::write(music.join("cassette.txt"), "tape: chf\nreel: other\n").unwrap();
        std::fs::create_dir_all(root.join("tape/empty")).unwrap();
        let r = root.to_str().unwrap();
        let got = load(&[r], "chf", None);
        let names = names_in(&[r]);
        let choice = folder_choice(music.join("song.flac").to_str().unwrap());
        let empty = load(&[r], "empty", None);
        std::fs::remove_dir_all(&root).ok();
        let t = got.expect("the tape loads");
        assert_eq!((t.image.w, t.image.h), (800, 480), "scaled to the panel");
        assert_eq!(t.reel.len(), 3);
        assert_eq!(t.config.title.x, 5.0);
        assert_eq!(names, ["chf", "empty"]);
        assert_eq!(choice, Some((Some("chf".into()), Some("other".into()))));
        assert!(empty.is_none(), "a folder with no picture is not a tape");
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

    #[test]
    fn wampy_built_tapes_load_from_either_folder() {
        let tmp = std::env::temp_dir().join(format!("cinder-tape2-{}", std::process::id()));
        let (cinder, wampy) = (tmp.join("cinder"), tmp.join("wampy"));
        let mk = |d: &Path| std::fs::create_dir_all(d).unwrap();
        // Wampy's folder: a built tape (tape.pkm) and an atlas reel of 3 lines, one off the picture.
        mk(&wampy.join("tape/ahf"));
        std::fs::write(wampy.join("tape/ahf/tape.pkm"), pkm(8, 8, [15, 0, 0])).unwrap();
        std::fs::write(wampy.join("tape/ahf/config.txt"), "reel: metal\n").unwrap();
        mk(&wampy.join("reel/metal"));
        std::fs::write(wampy.join("reel/metal/atlas.pkm"), pkm(8, 4, [0, 0, 15])).unwrap();
        std::fs::write(
            wampy.join("reel/metal/atlas.txt"),
            "0 0 4 4\n4 0 4 4\n6 0 4 4\n",
        )
        .unwrap();
        // The same name in both: Cinder's folder wins.
        mk(&wampy.join("tape/same"));
        std::fs::write(wampy.join("tape/same/t.bmp"), bmp([0, 255, 0])).unwrap();
        mk(&cinder.join("tape/same"));
        std::fs::write(cinder.join("tape/same/t.bmp"), bmp([255, 255, 255])).unwrap();
        let roots = [cinder.to_str().unwrap(), wampy.to_str().unwrap()];
        let names = names_in(&roots);
        let ahf = load(&roots, "ahf", None);
        let same = load(&roots, "same", None);
        std::fs::remove_dir_all(&tmp).ok();
        assert_eq!(names, ["ahf", "same"], "each name once");
        let t = ahf.expect("a .pkm tape loads");
        assert_eq!((t.image.w, t.image.h), (800, 480));
        assert_eq!(&t.image.rgb[..3], &[255, 2, 2]);
        assert_eq!(t.reel.len(), 2, "the frame off the atlas is left out");
        assert_eq!((t.reel[1].w, t.reel[1].h), (4, 4));
        assert_eq!(&t.reel[1].rgb[..3], &[2, 2, 255]);
        assert_eq!(
            &same.unwrap().image.rgb[..3],
            &[255, 255, 255],
            "Cinder's copy"
        );
    }
}
