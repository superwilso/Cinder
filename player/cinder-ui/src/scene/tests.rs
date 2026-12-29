use super::*;
use crate::look::import::{Import, Sheet};
use crate::look::DataLook;
use crate::preview::{self, Shot};
use crate::text::FontSet;

const BIG: Shot = Shot {
    screen: 0,
    huge: false,
    crop: false,
    night: false,
    sample: 0,
};

fn sheet(w: usize, h: usize, px: u32) -> Sheet {
    Sheet {
        w,
        h,
        px: vec![px; w * h],
    }
}

/// `preview::draw_live`, leaving the process as it found it: a preview turns v0.5's icon strokes on
/// for good, under tests that draw v0.4's.
fn picture(f: &FontSet, d: &DataLook, shot: Shot, live: Live) -> Vec<u32> {
    let _scale = crate::text::scale_guard();
    let was = crate::chrome::is_v5();
    let c = preview::draw_live(f, d, &crate::theme::CINDER, shot, live);
    crate::chrome::set_bare_bar(was);
    c.buf
}

/// `lines` over an empty theme, with sheet `a` (64 x 64, red), sheet `t` (a row of digits) and
/// sheet `h` (8 x 4, red then white).
fn worn(lines: &str) -> (DataLook, Vec<String>) {
    let body = format!("format = 2\nsheet.t.cells = 5x6 digits\n{lines}\n");
    let mut half = sheet(8, 4, 0xffff_0000);
    (half.px.iter_mut().enumerate())
        .filter(|(i, _)| i % 8 > 3)
        .for_each(|(_, p)| *p = 0xffff_ffff);
    let import = Import {
        sheets: vec![
            ("a".into(), sheet(64, 64, 0xffff_0000)),
            ("t".into(), sheet(60, 6, 0xffff_ffff)),
            ("h".into(), half),
        ],
        ..Import::default()
    };
    DataLook::worn("t", &body, &import)
}

fn good(lines: &str) -> DataLook {
    let (d, errs) = worn(lines);
    assert!(errs.is_empty(), "{lines}: {errs:?}");
    d
}

/// One line for every kind of part, with every word it takes.
const EXAMPLES: [(&str, &str); 13] = [
    (
        "pic.1",
        "0,44 480x300 sheet a at 0,0 40x40 sharp circle turn 33 back when playing",
    ),
    (
        "pic.2",
        "134,160 200x100 sheet a at 0,0 16x16 frames 12 across 4 every 55",
    ),
    ("pic.3", "80,140 130x130 disc colour dim size 130 to 60"),
    ("pic.4", "300,60 40x40 cover circle when liked"),
    (
        "button.1",
        "28,632 78x64 do prev sheet a at 0,0 16x16 down 0,16 on 16,0 on-down 16,16 sharp",
    ),
    ("button.2", "0,0 266x480 do time"),
    (
        "slider.1",
        "28,126 433x18 do seek sheet a at 0,0 32x8 thumb 32,0 8x8 thumb-down 40,0 sharp",
    ),
    (
        "slider.2",
        "187,100 119x23 do volume sheet a at 0,0 32x2 levels 28 step 2 thumb 32,0 8x8",
    ),
    ("slider.3", "187,200 119x23 do balance colour accent"),
    (
        "letters.1",
        "84,45 w110 sheet t size 23 align right slide sharp \"{played}\"",
    ),
    ("viz", "42,75 133x28 colours #ef3110 #29ce10"),
    (
        "list",
        "14,237 446x540 row 34 size 18 colour #00ff00 now #ffffff on #0000c6 ground #000000",
    ),
    ("button.24", "400,700 56x56 do sleep"),
];

#[test]
fn every_part_reads_back_from_the_line_the_editor_writes() {
    let mut scene = Scene::default();
    for (slot, line) in EXAMPLES {
        scene.set(slot, line, false).unwrap_or_else(|e| {
            panic!("{slot} = {line}: {e}");
        });
    }
    let mut again = Scene::default();
    let spots = scene.spots(false);
    assert_eq!(spots.len(), EXAMPLES.len());
    for s in &spots {
        again.set(s.slot, &s.value, false).unwrap();
    }
    assert!(scene == again, "{scene:?}\n{again:?}");
    for (slot, _) in EXAMPLES {
        again.set(slot, "none", false).unwrap();
    }
    assert!(again.is_empty());
}

#[test]
fn a_line_that_cannot_be_is_refused() {
    for (slot, line, turned) in [
        ("pic.1", "400,0 100x10 cover", false),
        ("pic.1", "-1,0 10x10 cover", false),
        ("pic.1", "0,0 10x10", false),
        ("pic.1", "0,0 10x10 disc turn 33", false),
        ("pic.1", "0,0 10x10 sheet a frames 4", false),
        ("pic.1", "0,0 10x10 sheet a cover", false),
        ("pic.1", "0,0 99999999999x10 cover", false),
        ("button.1", "0,0 10x10", false),
        ("button.1", "0,0 10x10 do fly", false),
        ("button.1", "0,0 10x10 do prev down 0,0", false),
        ("slider.1", "0,0 100x10 do seek thumb 0,0 8x8", false),
        ("letters.1", "0,0 w100 sheet t size 9999 \"a\"", false),
        ("letters.1", "0,799 w100 sheet t size 8 \"a\"", false),
        ("viz", "0,0 8x8", false),
        ("list", "0,0 100x100 row 20 size 30", false),
        // A turned page is 800 x 480, and no other.
        ("pic.1", "700,0 10x10 cover", false),
        ("pic.1", "0,700 10x10 cover", true),
    ] {
        let mut s = Scene::default();
        assert!(s.set(slot, line, turned).is_err(), "{slot} = {line}");
        assert!(s.is_empty());
    }
    assert!(Scene::default()
        .set("pic.1", "700,0 10x10 cover", true)
        .is_ok());
}

#[test]
fn a_line_for_one_size_wins_over_all_whichever_comes_first() {
    for lines in [
        "layout.all.viz = 0,0 16x8\nlayout.huge.viz = 0,100 16x8",
        "layout.huge.viz = 0,100 16x8\nlayout.all.viz = 0,0 16x8",
    ] {
        let d = good(lines);
        let at = |i: usize| d.sizes.scene[i].viz.as_ref().map(|v| v.rect.1);
        assert_eq!((at(0), at(1), at(2)), (Some(0), Some(0), Some(100)));
    }
    let d = good("layout.all.viz = 0,0 16x8\nlayout.crop.viz = none");
    assert_eq!(d.sizes.scene[1].viz, None);
    // Cinder's own parts take `all` too.
    let d = good("layout.all.back = 16,48");
    assert!(d.sizes.np_slots.iter().all(|s| s.back == Some((16, 48))));
    assert!(worn("layout.all.lock.date = 0,0").1[0].contains("Now Playing"));
}

#[test]
fn a_cut_outside_its_sheet_and_a_name_nobody_gave_are_refused() {
    for (line, want) in [
        (
            "layout.all.pic.1 = 0,0 10x10 sheet a at 60,60 8x8",
            "outside sheet a",
        ),
        ("layout.all.pic.1 = 0,0 10x10 sheet nobody", "nobody"),
        (
            "layout.all.button.1 = 0,0 56x56 do next sheet a at 0,0 40x40 down 40,0",
            "outside sheet a",
        ),
        (
            "layout.all.letters.1 = 0,0 w100 sheet a size 20 \"x\"",
            "cells",
        ),
        ("sheet.x = ../x.png", "plain name"),
    ] {
        let errs = worn(line).1;
        assert!(errs.iter().any(|e| e.contains(want)), "{line}: {errs:?}");
    }
    let many: String = (1..=MOVING + 1)
        .map(|i| format!("layout.all.pic.{i} = 0,0 40x40 sheet a turn 10\n"))
        .collect();
    let errs = worn(&many).1;
    assert!(errs.iter().any(|e| e.contains("move")), "{errs:?}");
}

#[test]
fn a_picture_over_the_whole_page_needs_no_clearing() {
    let t = preview::theme(&crate::theme::CINDER, false);
    let from = |lines: &str| {
        crate::look::set_active(good(lines));
        draw::covers_from(&t, 0)
    };
    assert_eq!(from("layout.all.pic.1 = 0,0 480x800 sheet a"), 0);
    assert!(from("layout.all.pic.1 = 0,0 480x799 sheet a") > 0);
    assert!(from("layout.all.pic.1 = 0,0 480x800 sheet a when playing") > 0);
    assert!(from("layout.all.pic.1 = 0,0 480x800 sheet a circle") > 0);
    assert!(from("") > 0);
}

#[test]
fn pictures_go_by_their_state_and_the_songs_clock() {
    let f = FontSet::load();
    let draw = |lines: &str, clock_ms: u64| {
        let live = Live {
            clock_ms,
            ..preview::live()
        };
        // Cinder's own parts gone, so the pictures show: they lie under them.
        let d = good(&format!("layout.all.page = none\n{lines}"));
        picture(&f, &d, BIG, live)
    };
    let bare = draw("", 0);
    // The sample is playing: `paused` shows nothing of its own.
    let when = |w: &str| {
        draw(
            &format!("layout.all.pic.1 = 0,100 40x40 sheet a when {w}"),
            0,
        )
    };
    assert!(when("playing") != bare);
    assert!(when("paused") == bare);
    let frames = "layout.all.pic.1 = 0,100 16x16 sheet t at 0,0 5x6 frames 4 every 100";
    assert!(draw(frames, 0) == draw(frames, 99));
    assert!(draw(frames, 0) == draw(frames, 400), "round again");
    let turn = "layout.all.pic.1 = 0,100 40x40 sheet a turn 30";
    assert!(draw(turn, 0) != draw(turn, 250));
    assert!(draw(turn, 250) == draw(turn, 250));
    assert!(draw(turn, u64::MAX) != bare);
}

/// Lines made of the right words in the wrong places: refused, or loaded and drawn.
#[test]
fn a_random_scene_is_refused_or_drawn_never_a_crash() {
    const POOL: &[&str] = &[
        "",
        "-1",
        "0",
        "1",
        "2",
        "8",
        "55",
        "64",
        "479",
        "480",
        "799",
        "800",
        "4095",
        "4096",
        "4097",
        "2147483647",
        "99999999999",
        "NaN",
        "0,0",
        "1,1",
        "-1,-1",
        "63,63",
        "479,799",
        "799,479",
        "4095,4095",
        "0x0",
        "1x1",
        "8x8",
        "16x8",
        "480x800",
        "800x480",
        "4096x4096",
        "sheet",
        "a",
        "t",
        "at",
        "turn",
        "back",
        "frames",
        "across",
        "every",
        "disc",
        "cover",
        "circle",
        "colour",
        "size",
        "to",
        "when",
        "playing",
        "do",
        "seek",
        "volume",
        "next",
        "thumb",
        "thumb-down",
        "levels",
        "step",
        "w0",
        "w8",
        "w480",
        "align",
        "right",
        "slide",
        "sharp",
        "row",
        "now",
        "on",
        "down",
        "colours",
        "#ff0000",
        "accent",
        "\"{title}\"",
        "\"",
        "日本語",
        "\u{0}",
        "none",
    ];
    let f = FontSet::load();
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let (mut loaded, mut drawn) = (0, 0);
    for _ in 0..6000 {
        let mut lines = String::new();
        if next(5) == 0 {
            lines.push_str("np.turn = left\n");
        }
        for _ in 0..1 + next(3) {
            let (slot, example) = EXAMPLES[next(EXAMPLES.len())];
            let size = ["all", "big", "crop", "huge"][next(4)];
            let mut words: Vec<&str> = example.split(' ').collect();
            for _ in 0..next(3) {
                let i = next(words.len());
                match next(4) {
                    0 => drop(words.remove(i)),
                    1 => words.insert(i, POOL[next(POOL.len())]),
                    _ => words[i] = POOL[next(POOL.len())],
                }
                if words.is_empty() {
                    break;
                }
            }
            lines.push_str(&format!("layout.{size}.{slot} = {}\n", words.join(" ")));
        }
        let (d, errs) = worn(&lines);
        if !errs.is_empty() {
            continue;
        }
        loaded += 1;
        // Every tenth, to keep the test short.
        if loaded % 10 != 0 {
            continue;
        }
        drawn += 1;
        let shot = Shot {
            huge: next(2) == 0,
            night: next(2) == 0,
            crop: next(2) == 0,
            ..BIG
        };
        let live = Live {
            clock_ms: [0, 7, 59_999, u64::MAX][next(4)],
            press: [None, Some(Control::Button(0)), Some(Control::Slider(1))][next(3)],
            volume: [0.0, 0.5, 1.0][next(3)],
            ..preview::live()
        };
        picture(&f, &d, shot, live);
    }
    assert!(
        loaded > 300 && drawn > 30,
        "{loaded} loaded, {drawn} drawn: the lines are all nonsense"
    );
}

/// Every line over an empty page, so what it draws is all there is.
fn alone(f: &FontSet, lines: &str) -> Vec<u32> {
    let d = good(&format!("layout.all.page = none\n{lines}"));
    picture(f, &d, BIG, preview::live())
}

#[test]
fn letters_say_the_songs_rate_and_its_album_is_asked_for() {
    let f = FontSet::load();
    let say = |words: &str| {
        alone(
            &f,
            &format!("layout.all.letters.1 = 40,200 w300 sheet t size 24 \"{words}\""),
        )
    };
    let bare = alone(&f, "");
    // The sample song: 44 kHz, 921 kbps.
    assert!(say("{khz}") == say("44") && say("44") != bare);
    assert!(say("{kbps}") == say("921"));
    crate::look::set_active(good(
        "layout.all.letters.1 = 40,200 w300 sheet t size 24 \"{album}\"",
    ));
    assert!(crate::np5::shows_album());
}

#[test]
fn a_list_covers_what_is_under_it_with_its_ground() {
    let f = FontSet::load();
    let list = |more: &str| {
        let list = format!("layout.all.list = 40,200 200x100 row 25 size 16 {more}");
        let c = alone(
            &f,
            &format!("layout.all.pic.1 = 0,100 480x300 sheet a\n{list}"),
        );
        // Inside its lower right corner, where no word reaches; just outside it.
        (c[298 * 480 + 238] & 0xff_ffff, c[302 * 480 + 238])
    };
    let (under, out) = list("");
    let (ground, same) = list("ground #102030");
    assert_ne!(under, ground);
    assert_eq!((ground, same), (0x10_2030, out));
}

#[test]
fn a_narrow_visualiser_has_fewer_bars_each_the_loudest_of_its_few() {
    let all: Vec<f32> = (0..64).map(|i| i as f32).collect();
    assert_eq!(live::fewer(&all, 320), None, "5 px each");
    let few = live::fewer(&all, 28).unwrap();
    assert_eq!(few, [15.0, 31.0, 47.0, 63.0]);
    assert_eq!(live::fewer(&all, 0).unwrap(), [63.0]);
}

/// The sample is playing: Play is lit, Pause is not.
#[test]
fn play_shows_its_on_face_while_a_song_plays() {
    let f = FontSet::load();
    let one = |act: &str, cut: &str| {
        alone(
            &f,
            &format!("layout.all.button.1 = 40,200 40x40 do {act} sheet h at {cut}"),
        )
    };
    let (red, white) = (one("next", "0,0 4x4"), one("next", "4,0 4x4"));
    assert!(red != white);
    assert!(one("play", "0,0 4x4 on 4,0") == white);
    assert!(one("pause", "0,0 4x4 on 4,0") == red);
}

#[test]
fn a_pixel_that_is_almost_solid_is_read_as_solid() {
    let mut all = Vec::new();
    sheets::key(&mut all, "s", "s.png").unwrap();
    let decode = |_: &[u8]| {
        let px = [
            [1, 2, 3, 255],
            [1, 2, 3, 254],
            [1, 2, 3, 250],
            [1, 2, 3, 249],
            [0; 4],
        ];
        Ok((5, 1, px.concat()))
    };
    let mut errs = Vec::new();
    sheets::load(&mut all, &|_, _| Ok(Vec::new()), decode, &mut errs);
    assert!(errs.is_empty(), "{errs:?}");
    let alpha: Vec<u32> = (sheets::pixels(&all, "s").unwrap().px.iter())
        .map(|p| p >> 24)
        .collect();
    assert_eq!(alpha, [255, 255, 255, 249, 0]);
}
