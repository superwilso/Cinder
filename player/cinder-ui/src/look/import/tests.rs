//! Tapes through [`tape`], and both readers against input cut short or made at random.

use super::wsz::tests::{bmp8, zip};
use super::*;
use crate::art::Image;

/// A stand-in for the player's decoder: `[b'I', w, w, h, h, grey]` is a flat picture.
pub(super) fn decode(b: &[u8]) -> Option<Image> {
    let [b'I', w0, w1, h0, h1, grey] = *b else {
        return None;
    };
    let w = u16::from_le_bytes([w0, w1]) as usize;
    let h = u16::from_le_bytes([h0, h1]) as usize;
    (w * h <= MAX_SIDE * MAX_SIDE).then(|| Image {
        w,
        h,
        rgb: vec![grey; w * h * 3],
    })
}

pub(super) fn pic(w: u16, h: u16, grey: u8) -> Vec<u8> {
    let (w, h) = (w.to_le_bytes(), h.to_le_bytes());
    vec![b'I', w[0], w[1], h[0], h[1], grey]
}

pub(super) fn read(config: &str, reel: &[Vec<u8>], atlas: Option<&str>) -> Import {
    let files = TapeFiles {
        picture: &pic(800, 480, 9),
        config,
        reel,
        atlas,
    };
    tape(&files, decode).unwrap()
}

fn line<'a>(i: &'a Import, key: &str) -> Option<&'a str> {
    i.lines
        .lines()
        .find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix(" = ")))
}

#[test]
fn a_tape_with_wampy_s_defaults_is_these_lines() {
    let reel: Vec<Vec<u8>> = (0..3).map(|i| pic(200, 100, i)).collect();
    let got = read("", &reel, None);
    let want = "np.turn = left
np.bar = hide
layout.all.page = none
layout.all.title = none
layout.all.like = none
layout.all.rail = none
layout.all.times = none
layout.all.transport = none
layout.all.toolbar = none
layout.all.codec = none
layout.all.pic.1 = 0,0 800x480 sheet tape
layout.all.pic.2 = 134,160 200x100 sheet reel at 0,0 200x100 frames 3 across 3 every 55
layout.all.text.1 = 83,83 w600 size 22 align left colour #000000 weight 600 \"{ARTIST}\"
layout.all.text.2 = 83,118 w600 size 22 align left colour #000000 weight 600 \"{TITLE}\"
layout.all.button.1 = 0,0 267x480 do prev
layout.all.button.2 = 267,0 267x480 do play-pause
layout.all.button.3 = 534,0 266x480 do next
layout.all.button.4 = 680,0 120x100 do places
";
    assert_eq!(got.lines, want);
    assert!(got.whole && got.colours.is_empty());
    let sizes: Vec<_> = got
        .sheets
        .iter()
        .map(|(n, s)| (n.as_str(), s.w, s.h))
        .collect();
    assert_eq!(sizes, [("tape", 800, 480), ("reel", 600, 100)]);
    assert_eq!(got.sheets[0].1.px[0], 0xff09_0909);
    assert_eq!(got.sheets[1].1.px[200], 0xff01_0101, "the second frame");
}

/// The boxes answer as v0.4's `tap_at` does, the higher number first.
#[test]
fn the_buttons_are_where_a_tape_was_tapped() {
    use crate::tape::{tap_at, Tap};
    let got = read("", &[], None);
    let button = |n: usize| {
        let l = line(&got, &format!("layout.all.button.{n}")).unwrap();
        let mut w = l.split_whitespace();
        let (x, y) = w.next().unwrap().split_once(',').unwrap();
        let (bw, bh) = w.next().unwrap().split_once('x').unwrap();
        let n = |s: &str| s.parse::<i32>().unwrap();
        (n(x), n(y), n(bw), n(bh), w.nth(1).unwrap().to_string())
    };
    for (lx, ly) in [
        (0, 0),
        (266, 300),
        (267, 300),
        (533, 0),
        (534, 479),
        (679, 0),
        (680, 0),
        (799, 99),
        (799, 100),
    ] {
        let on = (1..=4)
            .rev()
            .map(button)
            .find(|&(x, y, w, h, _)| (x..x + w).contains(&lx) && (y..y + h).contains(&ly));
        let word = match tap_at(lx, ly) {
            Tap::Prev => "prev",
            Tap::PlayPause => "play-pause",
            Tap::Next => "next",
            Tap::Menu => "places",
        };
        assert_eq!(on.unwrap().4, word, "{lx},{ly}");
    }
}

#[test]
fn a_config_s_formats_become_live_words() {
    let got = read(
        "artistx: -1\n\
         titlex: 10\ntitley: 20\ntitlewidth: 300\ntextcolor: #FF8000\n\
         titleformat: $track. $TITLE ($duration, $year) \"{n}\" # $Other\n\
         albumx: 5000\nalbumy: -3\n",
        &[],
        None,
    );
    assert_eq!(line(&got, "layout.all.text.1"), None, "a negative x hides");
    let title = line(&got, "layout.all.text.2").unwrap();
    assert_eq!(
        title,
        "10,21 w300 size 22 align left colour #ff8000 weight 600 \
         \"{track}. {TITLE} ({length}, {year}) '(n)' # $Other\""
    );
    // The theme parser takes the line as written.
    let written = "24,52 w300 size 22 align left colour #ff8000 weight 600 \"{track}. {TITLE} ({length}, {year}) '(n)' # $Other\"";
    let theme = format!("format = 2\nlayout.all.text.1 = {written}");
    assert_eq!(
        crate::look::DataLook::parse_lenient("t", &theme).1,
        [] as [String; 0]
    );
    let album = line(&got, "layout.all.text.3").unwrap();
    assert!(album.starts_with("756,0 w44 "), "kept on the page: {album}");
    // 80 characters, and no field cut in half.
    let long = format!("titleformat: {}$title$title", "é".repeat(70));
    let got = read(&long, &[], None);
    let title = line(&got, "layout.all.text.2").unwrap();
    assert!(
        title.ends_with(&format!("\"{}{{title}}\"", "é".repeat(70))),
        "{title}"
    );
}

#[test]
fn unequal_frames_share_the_largest_cell() {
    let got = read(
        "reelx: -50\nreely: 4000\n",
        &[pic(10, 4, 1), b"not a picture".to_vec(), pic(4, 10, 2)],
        None,
    );
    assert_eq!(
        line(&got, "layout.all.pic.2"),
        Some("0,470 10x10 sheet reel at 0,0 10x10 frames 2 across 2 every 55")
    );
    let s = &got.sheets[1].1;
    assert_eq!((s.w, s.h), (20, 10));
    assert_eq!(s.px[0], 0, "above the wide frame is see-through");
    assert_eq!(s.px[3 * 20], 0xff01_0101);
    assert_eq!(s.px[13], 0xff02_0202, "the tall one, in the middle");
    // One frame is a still picture.
    let got = read("", &[pic(10, 4, 1)], None);
    assert_eq!(
        line(&got, "layout.all.pic.2"),
        Some("134,160 10x4 sheet reel at 0,0 10x4")
    );
}

#[test]
fn an_atlas_is_cut_by_its_lines() {
    let got = read(
        "",
        &[pic(8, 4, 3)],
        Some("0 0 4 4\n4 0 4 4\n6 0 4 4\n1 2 3\n0 0 0 0\nx y w h\n"),
    );
    let s = &got.sheets[1].1;
    assert_eq!((s.w, s.h), (8, 4), "the frame off the atlas is left out");
}

#[test]
fn a_reel_stops_at_the_limits() {
    let many: Vec<Vec<u8>> = (0..130).map(|_| pic(100, 100, 1)).collect();
    let got = read("", &many, None);
    let l = line(&got, "layout.all.pic.2").unwrap();
    assert!(l.ends_with("frames 120 across 40 every 55"), "{l}");
    // Frames the size of the page: every eighth, eight times as long, is what a page may hold.
    let big: Vec<Vec<u8>> = (0..60).map(|i| pic(2000, 2000, i)).collect();
    let got = read("", &big, None);
    let l = line(&got, "layout.all.pic.2").unwrap();
    assert!(l.ends_with("frames 8 across 4 every 440"), "{l}");
    let (_, errs) = crate::look::DataLook::worn("t", "format = 2\nart.from = tape\n", &got);
    assert_eq!(errs, Vec::<String>::new(), "the player takes it");
    let s = &got.sheets[1].1;
    assert_eq!(s.px[800] & 0xff, 8, "the second is the folder's ninth");
    let s = &got.sheets[1].1;
    assert!(s.w <= MAX_SIDE && s.h <= MAX_SIDE, "{} x {}", s.w, s.h);
    assert!(line(&got, "layout.all.pic.2")
        .unwrap()
        .contains(" 800x480 "));
}

#[test]
fn a_picture_of_another_size_fills_the_page_and_a_bad_one_is_refused() {
    let at = |p: &[u8]| {
        let files = TapeFiles {
            picture: p,
            config: "",
            reel: &[],
            atlas: None,
        };
        tape(&files, decode)
    };
    let got = at(&pic(8, 8, 5)).unwrap();
    assert_eq!((got.sheets[0].1.w, got.sheets[0].1.h), (800, 480));
    assert_eq!(got.sheets.len(), 1, "no reel, no sheet for one");
    assert!(at(b"").is_err());
    assert!(at(&pic(5000, 1, 0)).is_err());
    assert!(at(&pic(0, 9, 0)).is_err());
}

/// xorshift: the same "random" input every run.
struct Random(u64);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

#[test]
fn a_tape_made_at_random_does_not_panic() {
    const BITS: [&str; 24] = [
        "\n",
        ":",
        " ",
        "$title",
        "$TITLE",
        "$",
        "{",
        "}",
        "\"",
        "#",
        "-",
        "1e40",
        "nan",
        "99999",
        "titlex",
        "titley",
        "titlewidth",
        "titleformat",
        "textcolor",
        "reelx",
        "artisty",
        "é",
        "\u{1}",
        "4",
    ];
    let mut r = Random(1);
    for _ in 0..500 {
        let mut txt = || {
            (0..r.next(60))
                .map(|_| BITS[r.next(BITS.len())])
                .collect::<String>()
        };
        let (config, atlas) = (txt(), txt());
        let reel: Vec<Vec<u8>> = (0..r.next(4))
            .map(|_| {
                let mut b = pic(r.next(40) as u16, r.next(40) as u16, 7);
                b.truncate(b.len() - r.next(8) / 7);
                b
            })
            .collect();
        let got = read(&config, &reel, (r.next(2) == 0).then_some(&atlas));
        for l in got.lines.lines().filter(|l| l.contains(".text.")) {
            let (head, words) = l.split_once('"').unwrap();
            assert!(words.strip_suffix('"').unwrap().chars().count() <= 80);
            assert!(!words[..words.len() - 1].contains('"'), "{head}{words}");
        }
    }
}

#[test]
fn a_skin_cut_short_or_scribbled_on_does_not_panic() {
    let main = bmp8(16, 8);
    let mut rle = main.clone();
    rle[0x1E] = 1;
    let region: &[u8] = b"[Normal]\nNumPoints=3\nPointList=0,0,9,0,9,9\n";
    let good = zip(&[
        ("main.bmp", &main, true),
        ("text.bmp", &rle, false),
        ("region.txt", region, false),
        ("pledit.txt", b"Normal=#123456", true),
    ]);
    assert!(wsz(&good).is_ok());
    for n in 0..good.len() {
        let _ = wsz(&good[..n]);
    }
    let mut r = Random(2);
    for _ in 0..3000 {
        let mut z = good.clone();
        for _ in 0..1 + r.next(6) {
            let at = r.next(z.len());
            z[at] = [0, 1, 0x7f, 0x80, 0xff, r.next(256) as u8][r.next(6)];
        }
        let _ = wsz(&z);
        // The same scribbles on a sheet itself, past the zip.
        let mut b = if r.next(2) == 0 {
            main.clone()
        } else {
            rle.clone()
        };
        for _ in 0..1 + r.next(8) {
            let at = 2 + r.next(b.len() - 2);
            b[at] = [0, 1, 0x80, 0xff, r.next(256) as u8][r.next(5)];
        }
        b.truncate(r.next(b.len() + 1));
        let _ = wsz(&zip(&[("main.bmp", &b, false)]));
    }
}
