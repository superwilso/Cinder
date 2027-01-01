//! `skin.` lines: each refusal, each part on a screen that shows it, and no plain page colour left
//! over a picture.

use super::*;
use crate::canvas::{to_u32, Canvas};
use crate::look::import::Sheet;
use crate::look::{files, set_active};
use crate::preview::{self, Shot};
use crate::text::FontSet;
use std::sync::Arc;

/// One 40 px band of the test sheet per piece, each a colour of its own.
const BANDS: usize = 13;

fn colour(band: usize) -> Rgb888 {
    Rgb888::new(20 + 18 * band as u8, 250 - 18 * band as u8, 200)
}

fn sheet() -> Sheet {
    let (w, h) = (480, 40 * BANDS);
    let px = (0..w * h)
        .map(|i| 0xff00_0000 | to_u32(colour(i / w / 40)))
        .collect();
    Sheet { w, h, px }
}

/// Every part dressed; the number after each is its band.
const ALL_PARTS: &str = "\
skin.page = art at 0,0 40x40
skin.header = art at 0,40 40x40
skin.button = art at 0,80 40x40 on 0,120
skin.chip = art at 0,160 40x40 on 0,200
skin.shuffle = art at 0,240 40x40
skin.row = art at 0,280 40x40 on 0,320
skin.switch = art at 0,360 40x30 on 0,400
skin.sheet = art at 0,440 40x40
skin.return = art at 0,480 40x40
";

fn dress(lines: &str, sheet: Sheet) -> DataLook {
    let body = format!("format = 2\nsheet.art = art.png\n{lines}");
    let mut d = DataLook::parse("probe", &body).unwrap();
    d.sheets[0].px = Some(Arc::new(sheet));
    d
}

fn count(c: &Canvas, col: Rgb888) -> usize {
    c.buf.iter().filter(|&&p| p == to_u32(col)).count()
}

fn shot(f: &FontSet, d: &DataLook, screen: usize) -> Canvas {
    let shot = Shot {
        screen,
        huge: false,
        crop: false,
        night: false,
        sample: 0,
    };
    // `preview::draw` also sets the status bar's style for good: put it back.
    let bare = crate::chrome::is_v5();
    let c = preview::draw(f, d, &d.own_tokens(&[]).0, shot);
    crate::chrome::set_bare_bar(bare);
    c
}

/// What `settle` says of `lines` over `sheet`: the check a theme's folder gets.
fn settled(lines: &str, sheet: Sheet) -> String {
    files::settle(&mut dress(lines, sheet), &[]).join("\n")
}

#[test]
fn a_bad_line_is_refused_with_its_number() {
    let refused = |line: &str| {
        let body = format!("format = 2\nsheet.art = art.png\n{line}\n");
        DataLook::parse("probe", &body).unwrap_err().join("\n")
    };
    for (line, why) in [
        ("skin.knob = art", "has no part `knob`"),
        ("skin.button = Art!", "a sheet's name first"),
        ("skin.button = art edge 1,2", "one number or four"),
        ("skin.button = art at 0,0 20x20 edge 10", "leaves no middle"),
        ("skin.button = art wide", "does not know `wide`"),
        ("skin.button = art ink mauve", "`ink` wants"),
        ("skin.header = art on 0,40", "takes no `on`"),
        ("skin.page = art ink ink", "no `edge` or `ink`"),
        ("skin.switch = art", "needs `on x,y`"),
        ("skin.switch = art on 0,30 ink ink", "has no words"),
        ("skin.button = keys", "set `sheet.keys`"),
    ] {
        let e = refused(line);
        assert!(e.contains("line 3") && e.contains(why), "{line}: {e}");
    }
}

#[test]
fn the_pictures_are_checked_too() {
    let mut see_through = sheet();
    see_through.px[5] = 0x8000_0000;
    for (line, sheet, why) in [
        (
            "skin.button = art at 0,500 40x40",
            sheet(),
            "cuts outside sheet",
        ),
        (
            "skin.button = art at 0,0 40x40 on 0,500",
            sheet(),
            "cuts outside sheet",
        ),
        ("skin.button = art edge 260", sheet(), "leaves no middle"),
        ("skin.page = art", sheet(), "at most 480 x 160"),
        (
            "skin.page = art at 0,0 40x40",
            see_through,
            "must be opaque",
        ),
    ] {
        let e = settled(line, sheet);
        assert!(e.contains("line 3") && e.contains(why), "{line}: {e}");
    }
}

#[test]
fn words_that_cannot_be_read_on_their_piece_are_refused() {
    let flat = |argb| Sheet {
        w: 40,
        h: 40,
        px: vec![argb; 1600],
    };
    let (white, black) = (|| flat(0xffff_ffff), || flat(0xff00_0000));
    let e = settled("skin.button = art ink #fefefe", white());
    assert!(e.contains("line 3: `skin.button` the day words (ink) reaches contrast"));
    assert!(e.contains("needs 4.50"), "{e}");
    // With no ink of its own a button's icons are in the accent, held to its floor.
    let e = settled("skin.button = art", white());
    assert!(e.contains("day icons (accent)"), "{e}");
    // Cinder's own words are light: on white they are lost.
    let e = settled("skin.row = art", white());
    assert!(e.contains("`skin.row` the day words (ink)"), "{e}");
    assert_eq!(settled("skin.row = art", black()), "");
    // A header that names its ink writes its marks in it, so the accent is not asked of its piece.
    assert_eq!(settled("skin.header = art ink #000000", white()), "");
    let e = settled("skin.header = art", white());
    assert!(e.contains("day accent words"), "{e}");
    // A palette the listener picks may not suit the piece: the part is left out then.
    let mut d = dress("skin.row = art", black());
    let tokens = d.own_tokens(&[]).0;
    readable_for(&mut d, &tokens);
    assert!(d.skins[Part::Row as usize].is_some());
    d.skins[Part::Row as usize].as_mut().unwrap().ink = Ink::any("#000000");
    readable_for(&mut d, &tokens);
    assert!(d.skins[Part::Row as usize].is_none());
}

#[test]
fn every_part_is_drawn_plain_and_chosen() {
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    let d = dress(ALL_PARTS, sheet());
    let shows = |c: &Canvas, band: usize, what: &str| {
        assert!(count(c, colour(band)) > 40, "{what}: band {band}");
    };
    // Songs: the page, header, chips, Shuffle, rows (one playing) and the return bar.
    let songs = shot(&f, &d, 1);
    for band in [0, 1, 4, 6, 7, 8, 12] {
        shows(&songs, band, "Songs");
    }
    // Settings: a switch off and one on.
    let settings = shot(&f, &d, 6);
    for band in [1, 7, 9, 10] {
        shows(&settings, band, "Settings");
    }
    // A sheet, its tiles.
    shows(&shot(&f, &d, 3), 11, "Places");
    // What the preview's screens do not have: the trial bar's two buttons and the chosen chip.
    let t = preview::theme(&d.own_tokens(&[]).0, false);
    let mut c = Canvas::new();
    crate::theme5::trial(&mut c, &t, &f, crate::np5::Size::Big, "Look", "10 s");
    shows(&c, 2, "Go back");
    shows(&c, 3, "Keep");
    crate::parts5::chip(&mut c, &t, 0, 0, 120, 48, crate::parts5::Chip::On);
    shows(&c, 5, "a chosen chip");
    // Now Playing keeps its own page.
    let bare = dress("", sheet());
    let page_only = dress("skin.page = art at 0,0 40x40", sheet());
    assert!(shot(&f, &page_only, 0).buf == shot(&f, &bare, 0).buf);
}

#[test]
fn a_round_cover_over_a_tiled_page_leaves_no_plain_colour() {
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    let blue = Sheet {
        w: 40,
        h: 40,
        px: vec![0xff00_00ff; 1600],
    };
    let see_through = "skin.page = art\n";
    let d = dress(see_through, blue);
    set_active(d.clone());
    let t = preview::theme(&d.own_tokens(&[]).0, false);
    let mut lib = crate::model::Library::sample();
    lib.prepare_order();
    let mut st = crate::lib5::State::default();
    st.set_view(crate::lib5::View::Artists);
    let src = crate::lib5::Src {
        lib: &lib,
        thumbs: &Default::default(),
        liked: &Default::default(),
        playlists: &lib.playlists,
        grid: &Default::default(),
        joined: &[],
        picked: &[],
        heads: &[],
        books: &crate::lib5::NO_BOOKS,
        recent: &[],
    };
    let rows = crate::lib5::Order::default().update(&src, &st).to_vec();
    let now = preview::playing(None, "Song", "Artist");
    let mut c = Canvas::new();
    let size = crate::np5::Size::Big;
    crate::look::clear_page(&mut c, &t, 0, crate::canvas::H as i32);
    crate::lib5::render(&mut c, &t, &f, &src, &rows, &st, size, &now);
    assert_eq!(count(&c, t.bg), 0);
}

#[test]
fn a_variation_takes_its_base_s_skin_and_none_takes_it_away() {
    let root = std::env::temp_dir().join(format!("cinder-skin-vary-{}", std::process::id()));
    std::fs::create_dir_all(root.join("base")).unwrap();
    let base = "format = 2\nname = Base\nsheet.art = art.png\nskin.row = art\nskin.chip = art\n";
    std::fs::write(root.join("base/theme.conf"), base).unwrap();
    let body = "variation.of = base\nname = Other\nskin.chip = none\n";
    let d = crate::look::parse_in("other", body, Some(&root)).unwrap();
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(d.skins[Part::Row as usize].as_ref().unwrap().sheet, "art");
    assert!(d.skins[Part::Chip as usize].is_none());
}

#[test]
fn a_part_s_words_are_sampled_once_not_every_frame() {
    let d = dress("skin.chip = art ink #ffffff", sheet());
    set_active(d.clone());
    let t = preview::theme(&d.own_tokens(&[]).0, false);
    let first = words(&t, Part::Chip);
    assert_eq!(first.acc, first.ink, "a chip's marks take its ink");
    // Another test taking a new look may drop what is kept between two calls, not twenty times.
    assert!((0..20).any(|_| {
        let before = super::draw::SAMPLED.get();
        assert_eq!(words(&t, Part::Chip).dim, first.dim);
        super::draw::SAMPLED.get() == before
    }));
}

#[test]
fn prepared_pieces_stay_within_their_limit() {
    let d = dress("skin.row = art", sheet());
    set_active(d.clone());
    let t = preview::theme(&d.own_tokens(&[]).0, false);
    let mut c = Canvas::new();
    for h in 700..712 {
        assert!(super::draw(&mut c, &t, Part::Row, (0, 0, 480, h), false).is_some());
    }
    let kept = super::draw::KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let held: usize = kept.iter().map(|k| k.1.px).sum();
    assert!(held > 0 && held <= super::draw::MOST_KEPT, "{held} px kept");
}

/// A 40 x 40 sheet of one `argb`.
fn flat(argb: u32) -> Sheet {
    Sheet {
        w: 40,
        h: 40,
        px: vec![argb; 1600],
    }
}

fn worn_theme(d: &DataLook) -> Theme {
    set_active(d.clone());
    preview::theme(&d.own_tokens(&[]).0, false)
}

#[test]
fn a_see_through_sheet_shows_the_panel_not_the_screen_behind() {
    let f = FontSet::load();
    let d = dress("skin.sheet = art", flat(0));
    let t = worn_theme(&d);
    let loud = Rgb888::new(255, 0, 255);
    let mut c = Canvas::new();
    c.fill(loud);
    crate::parts5::sheet(&mut c, &t, &f, 300, "Close");
    // Below the round corners nothing of the screen behind is left.
    assert_eq!(c.buf[400 * 480 + 4], to_u32(t.panel));
    assert!(c.buf[400 * 480..].iter().all(|&p| p != to_u32(loud)));
}

/// The steppers of a Settings row and Up Next's grips stand on the row, over its ground: a card's
/// or a theme's solid piece drew over them.
#[test]
fn a_row_s_ground_never_covers_what_stands_on_it() {
    use crate::set5::{Kind, Row};
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    for (lines, sheet) in [
        ("row = card", sheet()),
        ("skin.row = art", flat(0xff00_0000)),
        // Dark words on a pale row: the stepper's number too.
        ("skin.row = art ink #010203", flat(0xffff_ffff)),
    ] {
        let d = dress(lines, sheet);
        let t = worn_theme(&d);
        let on = words(&t, Part::Row);
        let size = crate::np5::Size::Big;
        let step = crate::step5::Step::round("07".into());
        let rows = [Row {
            label: String::new(),
            sub: String::new(),
            kind: Kind::Step(vec![step]),
        }];
        let laid = crate::set5::settings(&f, &t, size, &rows);
        let now = preview::playing(None, "Song", "Artist");
        let mut c = Canvas::new();
        let none = Default::default();
        crate::set5::render(&mut c, &t, &f, &none, size, "Clock", &rows, &laid, 0, &now);
        let top = crate::lib5::geo(size).top as usize;
        let ink = |c: &Canvas, x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
            let want = to_u32(on.ink);
            y.flat_map(|y| x.clone().map(move |x| c.buf[y * 480 + x]))
                .filter(|&p| p == want)
                .count()
        };
        assert!(
            ink(&c, 24..456, top + 60..top + 240) > 0,
            "{lines}: the stepper"
        );

        let find = |_: i64| None;
        let up = crate::up5::Up {
            size,
            now: None,
            next: &[1],
            hist: &[],
            left: "",
            scroll: 0,
            drag: None,
            sure: false,
            list: None,
            joined: &[],
            now_joined: false,
            again: false,
            swipe: false,
            undo: true,
        };
        let mut c = Canvas::new();
        crate::up5::render(&mut c, &t, &f, &none, &find, &up, &now);
        // The grip's column, left of the cover: more than the ground's one colour and a rule.
        let column: std::collections::HashSet<u32> = (crate::lib5::geo(size).top + 100..600)
            .flat_map(|y| (16..36).map(move |x| (x, y)))
            .map(|(x, y)| c.buf[y as usize * 480 + x as usize])
            .collect();
        assert!(column.contains(&to_u32(on.faint)), "{lines}: the grip");
    }
}

#[test]
fn cinder_s_own_boxes_on_a_dressed_part_take_the_piece_s_colour() {
    let white = Rgb888::new(255, 255, 255);
    let solid = dress("skin.sheet = art ink #000000", flat(0xffff_ffff));
    let t = worn_theme(&solid);
    let w = words(&t, Part::Sheet);
    assert_eq!((w.bg, w.panel), (white, white));
    // A piece that is see-through leaves them as they are.
    let clear = dress("skin.sheet = art ink #ffffff", flat(0x10ff_ffff));
    let t = worn_theme(&clear);
    let w = words(&t, Part::Sheet);
    assert_eq!((w.bg, w.panel), (t.bg, t.panel));
}

#[test]
fn the_words_of_a_wide_part_are_checked_from_side_to_side() {
    // White at the left, where a header's name and a row's title start.
    let mut left = sheet();
    for (i, p) in left.px.iter_mut().enumerate() {
        *p = if i % 480 < 120 {
            0xffff_ffff
        } else {
            0xff00_0000
        };
    }
    for lines in ["skin.header = art", "skin.row = art edge 200,4,200,4"] {
        let e = settled(lines, left.clone());
        assert!(e.contains("day words (ink)"), "{lines}: {e}");
    }
    // A sheet writes its chosen line in the accent: checked with no ink of its own, and in the ink
    // where the accent cannot be read.
    let e = settled("skin.sheet = art", flat(0xffff_ffff));
    assert!(e.contains("`skin.sheet` the day accent words"), "{e}");
    let d = dress("skin.sheet = art ink #000000", flat(0xffc8_c8c8));
    let w = words(&worn_theme(&d), Part::Sheet);
    assert_eq!(w.acc, w.ink);
}

#[test]
fn a_half_see_through_row_on_a_page_is_refused_as_slow() {
    let mut tinted = sheet();
    tinted.px[480 * 40..].fill(0x8000_0000);
    let lines = "skin.page = art at 0,0 40x40\nskin.row = art at 0,40 40x40";
    let e = settled(lines, tinted.clone());
    assert!(e.contains("line 4: `skin.row` is half see-through"), "{e}");
    assert_eq!(settled("skin.row = art at 0,40 40x40", tinted), "");
}
