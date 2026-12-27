use super::*;
use crate::look::DataLook;
use crate::theme::CINDER;
use std::path::PathBuf;

/// cinder-ui has no PNG reader; these tests hand it a stand-in that reads `w h r g b a` and fills.
fn stub(b: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let t = String::from_utf8_lossy(b);
    let n: Vec<usize> = t.split_whitespace().map_while(|v| v.parse().ok()).collect();
    let [w, h, r, g, b, a] = n[..] else {
        return Err("not a picture".into());
    };
    Ok((w, h, [r as u8, g as u8, b as u8, a as u8].repeat(w * h)))
}

fn folder(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("files-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn font_bytes() -> Vec<u8> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/fonts/AtkinsonHyperlegible-Regular.ttf"
    );
    std::fs::read(p).unwrap()
}

/// `conf`'s theme with its files read from `dir`: the problems, none when it is taken.
fn load(dir: &Path, conf: &str) -> Result<DataLook, Vec<String>> {
    let mut d = DataLook::parse("t", &format!("format = 2\n{conf}"))?;
    match attach(&mut d, dir, stub, &[]) {
        e if e.is_empty() => Ok(d),
        e => Err(e),
    }
}

fn why(r: Result<DataLook, Vec<String>>) -> String {
    r.expect_err("refused").join("\n")
}

#[test]
fn a_frame_and_a_font_are_taken() {
    let d = folder("good");
    std::fs::write(d.join("f.png"), "300 300 232 164 60 255").unwrap();
    std::fs::write(d.join("My.ttf"), font_bytes()).unwrap();
    let t = load(&d, "picture.frame = f.png\ntype.font.file = My.ttf").unwrap();
    assert_eq!(t.files.frame.as_ref().map(|f| (f.w, f.h)), Some((300, 300)));
    assert!(t.files.font.is_some());
    assert_eq!(t.files.bytes(), 300 * 300 * 4);
    // Held: a copy is the same files, not a second set.
    assert_eq!(t.clone(), t);
}

#[test]
fn a_background_is_taken_at_480_by_800_and_held_as_565() {
    let d = folder("bg");
    std::fs::write(d.join("s.png"), "480 800 30 28 26 255").unwrap();
    let mut t = DataLook::parse("t", "format = 2\n").unwrap();
    t.files.names[0] = Some("s.png".into());
    assert!(attach(&mut t, &d, stub, &[]).is_empty());
    assert_eq!(
        t.files.bg.as_ref().map(|p| p.len() * 2),
        Some(480 * 800 * 2)
    );
}

fn bg_problems(tag: &str, pic: &str, own: &str) -> Vec<String> {
    let d = folder(tag);
    std::fs::write(d.join("s.png"), pic).unwrap();
    let mut t = DataLook::parse("t", &format!("format = 2\n{own}")).unwrap();
    t.files.names[0] = Some("s.png".into());
    attach(&mut t, &d, stub, &[])
}

#[test]
fn a_background_of_another_size_is_refused() {
    let e = bg_problems("size", "480 700 30 28 26 255", "").join("\n");
    assert!(
        e.contains("480 x 700") && e.contains("exactly 480 x 800"),
        "{e}"
    );
}

#[test]
fn text_must_stay_readable_on_the_lightest_and_the_darkest_part() {
    // Cinder's day text is light: a light picture hides it, a dark one keeps it.
    let e = bg_problems("light", "480 800 240 236 228 255", "").join("\n");
    assert!(e.contains("day.ink") && e.contains("needs 4.50"), "{e}");
    assert!(bg_problems("dark", "480 800 24 22 20 255", "").is_empty());
    // A light palette's text is dark: a dark picture now hides it, a light one keeps it.
    let tokens = crate::palette::builtins()
        .into_iter()
        .find(|p| p.id == "paper")
        .unwrap()
        .tokens;
    let mut f = Files {
        bg: Some(vec![0x2104u16; 480 * 800].into()),
        ..Default::default()
    };
    assert!(f.unreadable(&tokens)[0]
        .iter()
        .any(|e| e.contains("day.ink")));
    f.bg = Some(vec![0xffffu16; 480 * 800].into());
    assert!(f.unreadable(&tokens)[0].is_empty());
    // One stray bright pixel does not count (2 % is allowed); a bright band does.
    let mut p = vec![0x2104u16; 480 * 800];
    p[0] = 0xffff;
    f.bg = Some(p.clone().into());
    assert!(f.unreadable(&CINDER)[0].is_empty());
    p[..480 * 40].fill(0xffff);
    f.bg = Some(p.into());
    assert!(!f.unreadable(&CINDER)[0].is_empty());
    // Another palette's colours drop a picture they were not made for, and keep the others.
    assert!(f.readable_for(&CINDER).bg.is_none());
}

#[test]
fn night_is_held_to_night_colours() {
    let mut f = Files {
        bg_night: Some(vec![0u16; 480 * 800].into()),
        ..Default::default()
    };
    assert!(f.unreadable(&CINDER)[1].is_empty());
    f.bg_night = Some(vec![0x4208u16; 480 * 800].into());
    assert!(f.unreadable(&CINDER)[1]
        .iter()
        .any(|e| e.contains("night.ink")));
}

#[test]
fn bad_names_are_refused_with_what_a_name_may_be() {
    for bad in [
        "../x.png",
        "a/b.png",
        "a\\b.png",
        ".hid.png",
        "x.gif",
        "x",
        "C:x.png",
        "..png",
        "my frame.png",
        "é.png",
    ] {
        let e = DataLook::parse("t", &format!("format = 2\npicture.frame = {bad}\n"))
            .err()
            .unwrap_or_else(|| panic!("{bad} was taken"));
        assert!(
            e[0].contains("plain name (letters, digits, . - _) ending .png"),
            "{bad}: {e:?}"
        );
    }
    let e = DataLook::parse("t", "format = 2\ntype.font.file = x.png\n").unwrap_err();
    assert!(e[0].contains(".ttf or .otf"), "{e:?}");
    // A background is not read in this build, and says so.
    let e = DataLook::parse("t", "format = 2\npicture.background = s.png\n").unwrap_err();
    assert!(
        e[0].contains("not supported") && e[0].contains("too slowly"),
        "{e:?}"
    );
}

#[test]
fn a_missing_file_is_named_by_its_key() {
    let d = folder("missing");
    let e = why(load(&d, "picture.frame = gone.png"));
    assert!(e.contains("`picture.frame`: gone.png"), "{e}");
}

#[test]
fn a_file_that_is_not_what_it_says_is_refused() {
    let d = folder("fake");
    std::fs::write(d.join("f.png"), "this is text").unwrap();
    std::fs::write(d.join("Own.ttf"), "this is text").unwrap();
    let e = why(load(&d, "picture.frame = f.png\ntype.font.file = Own.ttf"));
    assert!(
        e.contains("not a picture") && e.contains("not a font"),
        "{e}"
    );
    // A frame is square and no larger than 480.
    std::fs::write(d.join("w.png"), "300 200 1 2 3 255").unwrap();
    std::fs::write(d.join("b.png"), "500 500 1 2 3 255").unwrap();
    for n in ["w", "b"] {
        let e = why(load(&d, &format!("picture.frame = {n}.png")));
        assert!(e.contains("square, at most 480"), "{e}");
    }
}

#[test]
fn too_big_is_refused_by_file_and_by_folder() {
    let d = folder("big");
    std::fs::write(d.join("f.png"), vec![b'x'; 1 << 20 | 1]).unwrap();
    std::fs::write(d.join("Own.ttf"), vec![0u8; (1 << 20) + 1]).unwrap();
    let e = why(load(&d, "picture.frame = f.png\ntype.font.file = Own.ttf"));
    assert!(e.matches("far larger").count() == 2, "{e}");
    for n in ["a", "b", "c"] {
        std::fs::write(d.join(format!("{n}.png")), vec![b'x'; 800_000]).unwrap();
    }
    std::fs::write(d.join("g.png"), "100 100 1 2 3 255").unwrap();
    let e = why(load(&d, "picture.frame = g.png"));
    assert!(e.contains("the folder holds") && e.contains("4 MB"), "{e}");
}

#[cfg(unix)]
#[test]
fn a_link_is_refused() {
    let d = folder("link");
    std::fs::write(d.join("real.png"), "100 100 1 2 3 255").unwrap();
    std::os::unix::fs::symlink(d.join("real.png"), d.join("f.png")).unwrap();
    let e = why(load(&d, "picture.frame = f.png"));
    assert!(e.contains("`picture.frame`: f.png: it is a link"), "{e}");
}

#[test]
fn the_folder_reader_refuses_the_theme_whole_and_names_why() {
    let d = folder("read");
    let t = d.join("framed");
    std::fs::create_dir_all(&t).unwrap();
    std::fs::write(
        t.join("theme.conf"),
        "format = 2\npicture.frame = nope.png\n",
    )
    .unwrap();
    let ok = d.join("fine");
    std::fs::create_dir_all(&ok).unwrap();
    std::fs::write(ok.join("theme.conf"), "format = 2\npicture.frame = f.png\n").unwrap();
    std::fs::write(ok.join("f.png"), "64 64 9 9 9 128").unwrap();
    let (good, bad) = crate::look::read_folder(&d, &[], stub);
    assert_eq!(
        good.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(),
        ["fine"]
    );
    assert_eq!(bad.len(), 1);
    assert!(bad[0].problems[0].contains("`picture.frame`: nope.png"));
    assert!(good[0].files.bytes() > 0);

    // The list of themes says the same of each and holds none of their pictures.
    let (listed, refused) = crate::look::list_folder(&d, &[], stub);
    assert_eq!((listed.len(), refused.len()), (1, 1));
    assert_eq!(listed[0], good[0].clone().undressed());
    assert_eq!(listed[0].files.bytes(), 0);
}

#[test]
fn a_frame_is_drawn_over_the_cover_box_and_the_font_replaces_sans() {
    use crate::text::{Family, FontSet, Weight};
    let _turn = crate::look::tests::TURN
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let d = folder("draw");
    std::fs::write(d.join("f.png"), "50 50 200 100 0 255").unwrap();
    std::fs::write(d.join("My.ttf"), font_bytes()).unwrap();
    let t = load(&d, "picture.frame = f.png\ntype.font.file = My.ttf").unwrap();
    crate::look::with_active(&t, || {
        let th = CINDER.theme(false, crate::theme::Accent::Amber);
        let mut c = Canvas::new();
        c.fill(th.bg);
        let spec = crate::np5::paint::Spec {
            rect: (40, 100, 100, 80),
            cover: None,
            frame: true,
            op: 1.0,
            veil: None,
            bar: 0,
        };
        crate::np5::paint::draw_layer(&mut c, &th, &spec);
        assert_eq!(c.buf[100 * W + 40], 0xc86400);
        assert_eq!(c.buf[179 * W + 139], 0xc86400);
        assert_eq!(c.buf[100 * W + 39], crate::canvas::to_u32(th.bg));
        assert_eq!(c.buf[180 * W + 40], crate::canvas::to_u32(th.bg));
        let st = crate::widgets::sty(Family::Sans, Weight::Bold, 20.0, th.ink, 0.0);
        assert!(st.fam == Family::Theme(crate::text::FILE_FACE));
        let f = FontSet::load();
        assert!(crate::text::measure(&f, "Hello", &st) > 0.0);
    });
    assert!(
        crate::widgets::sty(
            Family::Sans,
            Weight::Bold,
            20.0,
            embedded_graphics::pixelcolor::Rgb888::new(1, 2, 3),
            0.0
        )
        .fam == Family::Sans
    );
}

/// Each theme's own font draws its own letters, and goes with its theme.
#[test]
fn a_theme_s_font_is_let_go_and_the_next_one_s_letters_are_its_own() {
    use crate::text::{measure, Family, FontSet, Weight};
    let _turn = crate::look::tests::TURN
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _scale = crate::text::scale_guard();
    let d = folder("fonts");
    let theme = |bytes: &[u8]| {
        std::fs::write(d.join("My.ttf"), bytes).unwrap();
        load(&d, "type.font.file = My.ttf").unwrap()
    };
    let serif = include_bytes!("../../../assets/fonts/CinderSerif-Regular.ttf");
    let f = FontSet::load();
    let wide = |f: &FontSet| {
        let ink = embedded_graphics::pixelcolor::Rgb888::new(1, 2, 3);
        let st = crate::widgets::sty(Family::Sans, Weight::Bold, 20.0, ink, 0.0);
        measure(f, "Wavelength", &st)
    };
    crate::look::with_active(&DataLook::default(), || {
        let one = theme(&font_bytes());
        let gone = std::sync::Arc::downgrade(&one.files.font.as_ref().unwrap().0);
        crate::look::set_active(one);
        let first = wide(&f);
        crate::look::set_active(theme(serif));
        assert!(gone.upgrade().is_none(), "the font of a theme taken off");
        let second = wide(&f);
        assert_eq!(second, wide(&FontSet::load()), "drawn from its own font");
        assert_ne!(first, second);
        crate::look::set_active(DataLook::default());
        assert_eq!(wide(&f), wide(&FontSet::load()));
    });
}

#[test]
fn stickers_and_icons_are_taken_by_the_frame_s_rules() {
    let d = folder("stick");
    std::fs::write(d.join("s.png"), "192 100 1 2 3 255").unwrap();
    std::fs::write(d.join("i.png"), "96 96 1 2 3 255").unwrap();
    let t = load(
        &d,
        "picture.sticker.3 = s.png @ 100,50\npicture.icon.repeat = i.png\npicture.icon.play = i.png",
    )
    .unwrap();
    assert_eq!(
        t.files.stickers[2].as_ref().map(|f| (f.w, f.h)),
        Some((192, 100))
    );
    assert_eq!(t.files.sticker_at[2], (100, 50));
    assert!(t.files.icons[5].is_some() && t.files.icons[0].is_some() && t.files.icons[1].is_none());
    assert_eq!(t.files.bytes(), (192 * 100 + 2 * 96 * 96) * 4);
    for (conf, png, want) in [
        (
            "picture.sticker.1 = b.png @ 0,0",
            "193 10 1 1 1 255",
            "at most 192 x 192",
        ),
        (
            "picture.sticker.1 = b.png @ 300,0",
            "192 10 1 1 1 255",
            "runs off the screen",
        ),
        (
            "picture.sticker.1 = b.png @ 0,790",
            "10 20 1 1 1 255",
            "runs off the screen",
        ),
        (
            "picture.icon.next = b.png",
            "97 10 1 1 1 255",
            "at most 96 x 96",
        ),
        ("picture.icon.next = c.png", "", "c.png"),
    ] {
        std::fs::write(d.join("b.png"), png).unwrap();
        let e = why(load(&d, conf));
        assert!(e.contains(want), "{conf}: {e}");
    }
}
