use super::super::scripts::{script_of, FONTS};
use super::super::*;
use super::{Item, SLOTS};

/// The repo's copies.
const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/script");

/// Fonts as the program gets them: compiled in, or from `CINDER_PARTS_DIR`.
fn with_fonts() -> FontSet {
    FontSet::load()
}

/// The script fonts from `dir` only.
fn fonts_from(dir: impl Into<std::path::PathBuf>) -> FontSet {
    let mut f = FontSet::load();
    f.shaper.dir = Some(dir.into());
    f
}

fn without_fonts() -> FontSet {
    fonts_from("/nonexistent-script-fonts")
}

fn st(weight: Weight) -> TextStyle {
    TextStyle {
        fam: Family::Sans,
        weight,
        size: 24.0,
        color: Rgb888::new(255, 255, 255),
        tracking: 0.02,
    }
}

fn picture(f: &FontSet, s: &str) -> Canvas {
    let mut c = Canvas::new();
    draw(&mut c, f, 10.0, 100.0, s, &st(Weight::Regular));
    c
}

/// The shaped letters of `s` in the order they are drawn, as the bytes their clusters start at.
fn order(f: &FontSet, s: &str) -> Vec<usize> {
    let line = f.shaper.line(s, Weight::Regular).expect("shaped");
    line.items.iter().map(|i| i.0).collect()
}

#[test]
fn every_font_file_is_the_one_listed() {
    let f = with_fonts();
    for i in 0..SLOTS {
        let name = FONTS[i / 2][i % 2].name;
        assert!(f.shaper.font(i as u8).is_some(), "{name}");
    }
}

#[test]
fn latin_and_chinese_draw_as_before() {
    let _scale = scale_guard();
    let (a, b) = (with_fonts(), without_fonts());
    for s in ["Atlas Hands (2011)", "Ünïcödé – Việt 中文 “x”"] {
        assert!(a.shaper.line(s, Weight::Regular).is_none(), "{s}");
        assert_eq!(picture(&a, s).buf, picture(&b, s).buf, "{s}");
    }
}

#[test]
fn without_the_font_file_a_script_draws_as_before() {
    let _scale = scale_guard();
    let f = without_fonts();
    let s = "فيروز שלום हिन्दी";
    assert!(f.shaper.line(s, Weight::Bold).is_none());
    assert_eq!(cuts(&f, s, &st(Weight::Bold)).count(), s.chars().count());
}

/// A folder with a good copy of every script font.
fn all_fonts(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cinder-script-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for part in FONTS.iter().flatten() {
        std::fs::copy(format!("{ASSETS}/{}", part.name), dir.join(part.name)).unwrap();
    }
    dir
}

/// A word of each of the first scripts in [`FONTS`]; one added later needs none here.
const WORDS: [&str; 3] = ["فيروز", "שלום", "हिन्दी"];

/// Each script's Regular missing or damaged: that script draws as before and the others are
/// shaped. A Bold missing or damaged is the Regular.
#[test]
fn each_script_font_missing_or_damaged_takes_only_its_own_script() {
    let _scale = scale_guard();
    let dir = all_fonts("damaged");
    let plain = without_fonts();
    let s = st(Weight::Regular);
    for (script, word) in WORDS.iter().enumerate() {
        assert_eq!(script_of(word.chars().next().unwrap()), Some(script as u8));
        for (weight, part) in FONTS[script].iter().enumerate() {
            let file = dir.join(part.name);
            let good = std::fs::read(&file).unwrap();
            let mut flipped = good.clone();
            flipped[200] ^= 1;
            for bad in [
                None,
                Some(flipped),
                Some(good[..good.len() / 2].to_vec()),
                Some([good.clone(), vec![0]].concat()),
                Some(Vec::new()),
            ] {
                match &bad {
                    Some(bytes) => std::fs::write(&file, bytes).unwrap(),
                    None => std::fs::remove_file(&file).unwrap(),
                }
                let f = fonts_from(&dir);
                for (other, w) in WORDS.iter().enumerate().filter(|&(o, _)| o != script) {
                    assert!(f.shaper.line(w, Weight::Regular).is_some(), "{other} {w}");
                    assert!(f.shaper.line(w, Weight::Bold).is_some(), "{other} {w}");
                }
                if weight == 0 {
                    assert!(f.shaper.line(word, Weight::Regular).is_none(), "{word}");
                    assert_eq!(picture(&f, word).buf, picture(&plain, word).buf, "{word}");
                    assert_eq!(cuts(&f, word, &s).count(), word.chars().count());
                    // The Bold is still there for bold text.
                    assert!(f.shaper.line(word, Weight::Bold).is_some(), "{word}");
                } else {
                    let bold = f.shaper.line(word, Weight::Bold).expect("the Regular");
                    let used = |i: &(usize, Item)| match i.1 {
                        Item::Glyph { font, .. } => Some(font),
                        Item::Ch(_) => None,
                    };
                    assert_eq!(bold.items.iter().find_map(used), Some(script as u8 * 2));
                }
            }
            std::fs::write(&file, good).unwrap();
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn right_to_left_and_mixed_text_is_in_the_order_it_is_read() {
    let f = with_fonts();
    // Hebrew: the last letter is leftmost.
    assert_eq!(order(&f, "אבג"), [4, 2, 0]);
    assert!(rtl(&f, "אבג", &st(Weight::Regular)));
    // Latin first: left to right, the Hebrew word turned inside it.
    assert_eq!(order(&f, "ab אב"), [0, 1, 2, 5, 3]);
    assert!(!rtl(&f, "ab אב", &st(Weight::Regular)));
    // Numbers inside right-to-left text still read left to right, on its left.
    assert_eq!(order(&f, "אב 12"), [5, 6, 4, 2, 0]);
    // Brackets face the other way.
    let line = f.shaper.line("אב (ab)", Weight::Regular).unwrap();
    let drawn: String = line
        .items
        .iter()
        .filter_map(|&(_, i)| match i {
            Item::Ch(c) => Some(c),
            Item::Glyph { .. } => None,
        })
        .collect();
    assert_eq!(drawn, "(ab) ");
}

#[test]
fn letters_are_joined_and_cut_only_between_clusters() {
    let _scale = scale_guard();
    let f = with_fonts();
    let s = st(Weight::Regular);
    let cuts = |text| cuts(&f, text, &s).collect::<Vec<_>>();
    // A vowel sign stays on its letter.
    assert_eq!(cuts("بَ"), ["بَ".len()]);
    // A letter joined to the next is narrower than the two set apart (U+200C).
    assert!(measure(&f, "بب", &s) < measure(&f, "ب\u{200c}ب", &s));
    // The vowel sign drawn before its consonant stays with it.
    assert_eq!(cuts("कि"), ["कि".len()]);
    // A mark or joiner from outside the script stays in its letter's font.
    for text in ["ש\u{301}", "ب\u{200c}ب"] {
        let line = f.shaper.line(text, Weight::Regular).unwrap();
        let theirs = |i: &(usize, Item)| matches!(i.1, Item::Glyph { .. });
        assert!(line.items.iter().all(theirs), "{text}");
    }
    // Virama and consonants: the conjunct is whole.
    assert_eq!(cuts("क्ष"), ["क्ष".len()]);
}

#[test]
fn cutting_and_wrapping_agree_with_the_measured_width() {
    let _scale = scale_guard();
    let f = with_fonts();
    let s = st(Weight::SemiBold);
    for text in [
        "فيروز - أعطني الناي وغني فالغنا سر الوجود",
        "Artist – שיר ארוך מאוד על הים והשמיים בלילה",
        "लता मंगेशकर के सदाबहार हिन्दी गीतों का संग्रह",
    ] {
        for max in (60..240).step_by(7).map(|w| w as f32) {
            let cut = crate::widgets::fit(&f, text, &s, max);
            assert!(cut.ends_with('…') && cut.len() < text.len(), "{cut}");
            assert!(measure(&f, &cut, &s) <= max, "{cut}");
            let kept = cut.len() - '…'.len_utf8();
            assert!(
                kept == 0 || cuts(&f, text, &s).any(|at| at == kept),
                "{cut}"
            );
        }
        for line in crate::widgets::wrap(&f, text, &s, 120.0) {
            assert!(measure(&f, line.trim_end(), &s) <= 120.0, "{line}");
        }
        // The pen ends where the measure says.
        let mut c = Canvas::new();
        let end = draw(&mut c, &f, 10.0, 100.0, text, &s);
        assert!((end - 10.0 - measure(&f, text, &s)).abs() < 0.5, "{text}");
    }
}

/// Song names are whatever a file says.
#[test]
fn no_string_panics() {
    let _scale = scale_guard();
    let f = with_fonts();
    let pool: Vec<char> = "a 1.()«»\n\t\0\u{1b}\u{200c}\u{200d}\u{200e}\u{200f}\u{202a}\u{202b}\u{202c}\
        \u{202d}\u{202e}\u{2066}\u{2067}\u{2068}\u{2069}\u{feff}\u{fffd}\u{2028}\u{2029}\u{0300}\
        \u{064b}\u{0651}\u{0644}\u{0627}\u{0628}\u{0660}\u{061c}\u{fefc}\u{fdfa}\u{05d0}\u{05b0}\
        \u{fb1d}\u{093f}\u{094d}\u{0915}\u{0937}\u{0902}\u{093c}\u{0964}\u{1cd0}\u{0e31}中😀\u{10ffff}"
        .chars()
        .collect();
    let mut seed = 0x2545f4914f6cdd1du64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let s = st(Weight::Regular);
    let mut c = Canvas::new();
    for _ in 0..3000 {
        let n = next(24);
        let text: String = (0..n).map(|_| pool[next(pool.len())]).collect();
        assert!(measure(&f, &text, &s).is_finite(), "{text:?}");
        draw(&mut c, &f, -20.0, 10.0, &text, &s);
        crate::widgets::fit(&f, &text, &s, next(200) as f32);
        crate::widgets::wrap(&f, &text, &s, next(200) as f32);
        for at in cuts(&f, &text, &s) {
            assert!(text.is_char_boundary(at), "{text:?} {at}");
        }
        f.ink_reach(&text, &s);
    }
    // Very long: one letter, many marks, many direction changes.
    for unit in ["ب", "ِ", "a א ", "\u{202e}", "क्"] {
        let long = unit.repeat(20_000);
        assert!(measure(&f, &long, &s).is_finite());
        crate::widgets::fit(&f, &long, &s, 400.0);
        crate::widgets::wrap(&f, &long, &s, 400.0);
        draw(&mut c, &f, 0.0, 100.0, &long, &s);
    }
}

#[test]
fn a_right_to_left_line_too_long_for_its_box_starts_at_its_right_end() {
    let _scale = scale_guard();
    let f = with_fonts();
    let s = st(Weight::Regular);
    let title = "שיר ארוך מאוד על הים והשמיים בלילה";
    crate::widgets::set_marquee_ms(0);
    let mut moving = Canvas::new();
    crate::widgets::marquee(&mut moving, &f, 10.0, 100.0, title, &s, 150.0);
    let mut at_end = Canvas::new();
    at_end.set_clip_x(10, 160);
    let x = 10.0 - (measure(&f, title, &s) - 150.0);
    draw(&mut at_end, &f, x, 100.0, title, &s);
    assert_eq!(moving.buf, at_end.buf);
}

/// A page of names too long for their rows is shaped once, not in every frame: all the prefixes
/// tried in cutting them fit in the cache, with room to spare.
#[test]
fn a_page_of_long_names_is_shaped_once() {
    let _scale = scale_guard();
    let f = with_fonts();
    let page = || {
        for row in 0..12 {
            for weight in [Weight::SemiBold, Weight::Regular] {
                let name = format!("{row} {}", "الموسيقى العربية الجميلة ".repeat(40));
                crate::widgets::fit(&f, &name, &st(weight), 400.0);
            }
        }
        f.shaper.lines.borrow().each_ref().map(HashMap::len)
    };
    let first = page();
    assert_eq!(page(), first, "the second frame shaped more");
    assert!(
        first.iter().all(|&n| n > 0 && n < super::LINES_MAX / 2),
        "{first:?}"
    );
}

/// Library ▸ Songs, Compact: the dot stays between the name and a Hebrew artist.
#[test]
fn the_dot_of_a_compact_row_follows_the_name() {
    use crate::{canvas::W, lib5};
    use lib5::{Order, State, View};
    let _scale = scale_guard();
    let (f, t) = (with_fonts(), crate::theme::Theme::day());
    let page = |artist: &str| {
        let mut lib = crate::model::Library::sample();
        for s in &mut lib.songs {
            (s.title, s.artist) = ("Atlas".into(), artist.into());
        }
        lib.prepare_order();
        let mut st = State::default();
        st.set_view(View::Songs);
        st.set_layout_word("compact");
        let src = lib5::Src {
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
        let rows = Order::default().update(&src, &st).to_vec();
        let now = lib5::Playing {
            id: None,
            title: "",
            artist: "",
            art: "",
            album: 0,
            cover: None,
            playing: false,
            ends: false,
            elapsed: "",
            progress: 0.0,
            up_new: 0,
        };
        let mut c = Canvas::new();
        lib5::render(
            &mut c,
            &t,
            &f,
            &src,
            &rows,
            &st,
            crate::np5::Size::Big,
            &now,
        );
        c.buf
    };
    let (latin, hebrew) = (page("Milo"), page("להקה"));
    // From the left edge to just past the dot, which is the first thing after the name.
    let ink = |b: &[u32], x: usize| (300..700).any(|y| b[y * W + x] != b[y * W + 300]);
    let name_end = (20..200).rev().find(|&x| ink(&latin, x)).unwrap();
    assert_ne!(latin, hebrew);
    let gap = |x: usize| (x..x + 6).all(|x| !ink(&latin, x));
    let after_name = (40..name_end).find(|&x| gap(x)).unwrap();
    let dot = (after_name..name_end).find(|&x| ink(&latin, x)).unwrap();
    let end = (dot..name_end).find(|&x| !ink(&latin, x)).unwrap();
    for x in 0..=end {
        for y in 300..700 {
            assert_eq!(latin[y * W + x], hebrew[y * W + x], "{x} {y}");
        }
    }
}
