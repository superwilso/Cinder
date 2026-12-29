use super::*;
use crate::kit::Trail;
use crate::style::{Look, Style};
use crate::FontSet;

#[test]
fn a_hash_in_quotes_is_a_word_and_not_a_comment() {
    assert_eq!(uncomment("name = Neon # mine"), "name = Neon");
    let words = r#"text.1 = 24,60 w200 "No. # 3""#;
    assert_eq!(uncomment(words), words);
    assert_eq!(uncomment(&format!("{words} # a \"b\"")), words);
    assert_eq!(uncomment(r#"name = 12" mix # mine"#), r#"name = 12" mix"#);
}

#[test]
fn the_cinder_theme_file_is_cinder() {
    assert_eq!(
        DataLook::parse("cinder", CINDER_CONF),
        Ok(DataLook::default())
    );
}

#[test]
fn the_cinder_theme_draws_exactly_what_the_code_does() {
    // The text size is process-wide; another test changing it between the two draws moved a pixel.
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    for night in [false, true] {
        let mut t = if night { Theme::night() } else { Theme::day() };
        let want = kit_preview(&t, &f).to_rgb_bytes();
        t.style = Style::Data;
        assert!(
            kit_preview(&t, &f).to_rgb_bytes() == want,
            "night={night}: the Cinder theme moved a pixel"
        );
    }
}

#[test]
fn every_problem_is_reported_with_its_line() {
    let e = DataLook::parse(
        "ledger",
        "format = 2\nrow = cards\nshape.radius = 40\ntype.row = 19 / 500\nrow = rule\nwhat = 1\nlayout.places = list\n",
    )
    .unwrap_err();
    let all = e.join("\n");
    for want in [
        "line 2: `row` wants rule | card | plain | mono, got `cards`",
        "line 3: `shape.radius` wants a whole number from 0 to 24",
        "line 4: `type.row`",
        "line 5: `row` is set twice",
        "line 6: unknown key `what`",
        "line 7: `layout.places` is not supported",
    ] {
        assert!(all.contains(want), "missing {want:?} in:\n{all}");
    }
}

#[test]
fn the_v5_part_keys_parse() {
    let d = DataLook::parse(
        "p",
        "format = 2\nrail = thin\ntoolbar = pill\nreturn = slim\n",
    )
    .unwrap();
    assert_eq!(
        (d.rail, d.toolbar, d.ret),
        (RailV::Thin, ToolbarV::Pill, ReturnV::Slim)
    );
    let e = DataLook::parse("p", "format = 2\ntoolbar = tabs\n").unwrap_err();
    assert!(
        e[0].contains("`toolbar` wants labels | icons | pill"),
        "{e:?}"
    );
}

/// Now Playing's switches (Adjust, owner 12-03): a theme's own, each word named when wrong, and
/// `night.` still the palette's.
#[test]
fn the_now_playing_switches_parse() {
    let d = DataLook::parse(
        "p",
        "format = 2\nnp.cover = crop\nhud = full\nnp.night_next = on\nnight.bg = #000000\n",
    )
    .unwrap();
    assert_eq!(d.np, [true, false, false, false, false, false, true]);
    assert_eq!(d.colours.unwrap().night.bg, 0);
    assert!(DataLook::default().np[4], "Cinder’s readout is Minimal");
    let e = DataLook::parse("p", "format = 2\nnp.tint = yes\n").unwrap_err();
    assert!(e[0].contains("`np.tint` wants off | on"), "{e:?}");
}

#[test]
fn a_theme_without_format_2_is_refused() {
    assert!(DataLook::parse("a", "name = A\n").unwrap_err()[0].contains("format = 2"));
    assert!(DataLook::parse("a", "format = 3\n").unwrap_err()[0].contains("format 2"));
}

#[test]
fn inline_colours_go_through_the_palette_checks() {
    let ok = DataLook::parse("slate", "format = 2\nday.bg = #0e1116\n").unwrap();
    assert_eq!(ok.colours.unwrap().day.bg, 0x0e1116);
    let unreadable = DataLook::parse("x", "format = 2\nday.ink = #0d0c0b\n").unwrap_err();
    assert!(
        unreadable.iter().all(|e| e.starts_with("colours: ")),
        "{unreadable:?}"
    );
    let both = DataLook::parse("x", "format = 2\npalette = paper\nday.bg = #0e1116\n").unwrap_err();
    assert!(both.iter().any(|e| e.contains("not both")));
}

#[test]
fn the_board_example_parses_apart_from_what_comes_later() {
    let body = "name = Ledger\nformat = 2\npalette = paper\ntype.title = 34 / 800\ntype.row = 21 / 600\n\
                shape.radius = 6\nshape.cover = 12\ndensity = big\nrow = card # rule | card\nrow.sel = bar\n\
                chip = fill\nswitch = pill\nplay = ring\n";
    let d = DataLook::parse("ledger", body).unwrap();
    assert_eq!(
        (d.row, d.sel, d.chip, d.switch, d.play),
        (
            RowV::Card,
            SelV::Bar,
            ChipV::Fill,
            SwitchV::Pill,
            PlayV::Ring
        )
    );
    assert_eq!((d.radius, d.cover_radius, d.title.0), (6, 12, 34.0));
}

/// What changed between two canvases outside rows `y0..y1` (and columns `x0..x1`).
fn outside(a: &[u8], b: &[u8], (x0, y0, x1, y1): (i32, i32, i32, i32)) -> usize {
    (0..a.len() / 3)
        .filter(|&i| {
            let (x, y) = ((i % W) as i32, (i / W) as i32);
            !(x >= x0 && x < x1 && y >= y0 && y < y1) && a[i * 3..i * 3 + 3] != b[i * 3..i * 3 + 3]
        })
        .count()
}

/// The fixed boxes are the tap test's, so no variant may draw outside them (but for the 1 px a
/// 2 px ring sits outside its edge, as Cinder's own chip ring does).
#[test]
fn every_variant_draws_inside_its_box() {
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    let t = Theme::day();
    let mut blank = Canvas::new();
    blank.fill(t.bg);
    let blank = blank.to_rgb_bytes();
    for radius in [0, 6, 24] {
        for &row in RowV::ALL {
            for &sel in SelV::ALL {
                let d = DataLook {
                    row,
                    sel,
                    radius,
                    ..Default::default()
                };
                let mut c = Canvas::new();
                c.fill(t.bg);
                d.row(
                    &mut c,
                    &t,
                    &f,
                    200,
                    64,
                    &Row::new("Atlas Hands").sel(true).trail(Trail::Switch(true)),
                );
                assert_eq!(
                    outside(&c.to_rgb_bytes(), &blank, (0, 199, W as i32, 265)),
                    0,
                    "{row:?} {sel:?} r{radius}"
                );
            }
        }
        for &chip in ChipV::ALL {
            let d = DataLook {
                chip,
                radius,
                ..Default::default()
            };
            let mut c = Canvas::new();
            c.fill(t.bg);
            d.chips(&mut c, &t, &f, 300, &["15", "30", "45"], Some(1), 3);
            assert_eq!(
                outside(&c.to_rgb_bytes(), &blank, (0, 299, W as i32, 301 + CHIP_H)),
                0,
                "{chip:?} r{radius}"
            );
        }
        for &switch in SwitchV::ALL {
            for on in [false, true] {
                let d = DataLook {
                    switch,
                    radius,
                    ..Default::default()
                };
                let mut c = Canvas::new();
                c.fill(t.bg);
                d.switch(&mut c, &t, 100, 100, on);
                assert_eq!(
                    outside(
                        &c.to_rgb_bytes(),
                        &blank,
                        (100, 100, 100 + SWITCH_W, 100 + SWITCH_H)
                    ),
                    0,
                    "{switch:?} {on}"
                );
            }
        }
    }
}

#[test]
fn round_shapes_at_radius_0_are_the_square_ones() {
    let col = Rgb888::new(200, 100, 50);
    let (mut a, mut b) = (Canvas::new(), Canvas::new());
    fill_round(&mut a, 10, 10, 50, 30, 0, col);
    stroke_round(&mut a, 100, 10, 50, 30, 0, col, 2);
    fill_rect(&mut b, 10, 10, 50, 30, col);
    stroke_rect(&mut b, 100, 10, 50, 30, col, 2);
    assert!(a.to_rgb_bytes() == b.to_rgb_bytes());
}

#[test]
fn every_shipped_theme_loads() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/themes");
    let mut n = 0;
    for e in std::fs::read_dir(dir).unwrap() {
        let e = e.unwrap();
        let id = e.file_name().into_string().unwrap();
        let body = std::fs::read_to_string(e.path().join(FILE_NAME)).unwrap();
        if let Err(p) = DataLook::parse(&id, &body) {
            panic!("{id}: {p:?}");
        }
        n += 1;
    }
    assert!(n >= 4);
}

#[test]
fn the_folder_loads_what_is_good_and_names_what_is_not() {
    let good = "format = 2\nname = Mine\nrow = card\n";
    let mut dirs: Vec<(String, Result<String, String>)> = vec![
        ("mine".into(), Ok(good.into())),
        ("ledger".into(), Ok(good.into())),
        ("Caps".into(), Ok(good.into())),
        (
            "broken".into(),
            Ok("format = 2\nname = Broken\nrow = cards\n".into()),
        ),
        ("gone".into(), Err("permission denied".into())),
    ];
    for i in 0..MAX_THEMES {
        dirs.push((format!("t{i:03}"), Ok(good.into())));
    }
    let (ok, bad) = load_folder(dirs);
    assert_eq!(ok.len(), MAX_THEMES, "one more is refused");
    assert!(ok.iter().any(|d| d.id == "mine" && d.name == "Mine"));
    let why = |id: &str| {
        bad.iter()
            .find(|r| r.id == id)
            .map(|r| r.problems.join("; "))
    };
    assert!(why("ledger").unwrap().contains("built-in"));
    assert!(why("Caps")
        .unwrap()
        .contains("cannot be a theme folder name"));
    assert!(why("gone").unwrap().contains("could not be read"));
    assert_eq!(
        bad.iter().find(|r| r.id == "broken").unwrap().name,
        "Broken"
    );
    assert!(why(&format!("t{:03}", MAX_THEMES - 1))
        .unwrap()
        .contains("only the first"));
    let v = verdicts(&ok, &bad);
    assert!(
        v.contains("mine\tok\n") && v.contains("broken\tline 3: `row` wants"),
        "{v}"
    );
    assert_eq!(builtins().len(), 7);
    assert_eq!(builtins()[0], DataLook::default());
}

#[test]
fn the_size_author_and_version_keys_parse() {
    let d = DataLook::parse(
        "p",
        "format = 2\nauthor = Ann\nabout = Ruled lines\nversion = 1.2\nsize.library.huge.row_h = 120\n",
    )
    .unwrap();
    assert_eq!(d.author.as_deref(), Some("Ann"));
    assert_eq!(d.about.as_deref(), Some("Ruled lines"));
    assert_eq!(d.version.as_deref(), Some("1.2"));
    assert_eq!(d.sizes.library[1].row_h, 120);
    let all = DataLook::parse(
        "p",
        "format = 2\nversion = 1.x\nsize.library.huge.row_h = 2\nsize.np.big.top = 1\n",
    )
    .unwrap_err()
    .join("\n");
    for want in [
        "line 2: `version` wants numbers and dots",
        "line 3: `size.library.huge.row_h` wants a whole number from 56 to 200, got `2`",
        "line 4: `size.np.big.top` names a table: now_playing | library | shelf",
    ] {
        assert!(all.contains(want), "missing {want:?} in:\n{all}");
    }
}

/// Fuzzing (Themes v2 decision 12-02): random theme files, built from real keys, near-miss keys and
/// hostile values. A theme can be refused, never crash, and one that loads keeps every size number
/// within its limits. Seeded, so a failure repeats; no extra dependency.
#[test]
fn a_random_theme_is_refused_or_loaded_never_a_crash() {
    let mut keys: Vec<String> = crate::sizes::Sizes::keys()
        .into_iter()
        .map(|k| k.key)
        .collect();
    keys.extend(
        [
            "name",
            "format",
            "author",
            "about",
            "version",
            "palette",
            "type.title",
            "type.row",
            "shape.radius",
            "row",
            "row.sel",
            "chip",
            "switch",
            "play",
            "rail",
            "toolbar",
            "return",
            "day.bg",
            "night.ink",
            "np.cover",
            "np.night_cover",
            "hud",
            "size.",
            "size.library",
            "size.library.big",
            "size..",
            "layout.np",
            "layout.big.page",
            "layout.huge.title",
            "layout.crop.like",
            "layout.big.rail",
            "layout.huge.transport",
            "layout.big.toolbar",
            "layout.big.times",
            "layout.big.lock.date",
            "layout.crop.lock.time",
            "layout.huge.return",
            "layout.big.return.play",
            "layout.big.row.more",
            "layout.huge.places.tiles",
            "layout.big.places",
            "asset.x",
            "sheet.a",
            "sheet.a.cells",
            "sheet.日",
            "np.bar",
            "np.turn",
            "art.from",
            "layout.all.pic.1",
            "layout.big.button.24",
            "layout.huge.slider.4",
            "layout.crop.letters.6",
            "layout.all.viz",
            "layout.all.list",
            "layout.all.back",
            "layout.all.lock.date",
            "",
            "=",
        ]
        .map(String::from),
    );
    let values = [
        "",
        "0",
        "-1",
        "1",
        "2.5",
        "56",
        "200",
        "9999999999",
        "NaN",
        "inf",
        "-inf",
        "1e9",
        "30 / 700",
        "/",
        "#000000",
        "#zzzzzz",
        "rule",
        "crop",
        "on",
        "pill",
        "thin",
        "slim",
        "2",
        "1.2.3",
        "..",
        "\u{0}",
        "日本語",
        "x = y = z",
        " # ",
        "ʼ",
        "\u{202e}abc",
        "cover 432 @ 24,52 lyrics top-right",
        "cover 240 @ 24,60",
        "24,494 w368 align center size 34",
        "400,498",
        "24,590 w432",
        "632 pitch 104 ends repeat,shuffle",
        "remaining",
        "724",
        "-5,99999 w-1",
        "a.png",
        "9x13 digits",
        "9999x9999 classic",
        "left",
        "wsz",
        "hide",
        "0,0 480x800 sheet a",
        "0,0 10x10 do next sheet a at 0,0 9999x1",
        "0,0 w9999 sheet a size 8 \"{title}\"",
    ];
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut loaded = 0;
    for _ in 0..4000 {
        let mut body = String::from("format = 2\n");
        for _ in 0..next(8) {
            let k = &keys[next(keys.len())];
            let v = values[next(values.len())];
            body.push_str(&format!("{k} = {v}\n"));
        }
        if let Ok(d) = DataLook::parse("fuzz", &body) {
            loaded += 1;
            let s = &d.sizes;
            for k in crate::sizes::Sizes::keys() {
                let rest = &k.key["size.".len()..];
                let mut probe = s.clone();
                // Re-setting the loaded value must pass its own limits.
                let (t, r) = rest.split_once('.').unwrap();
                let (size, field) = r.split_once('.').unwrap();
                let got = match t {
                    "now_playing" => {
                        let i = ["big", "crop", "huge"]
                            .iter()
                            .position(|x| *x == size)
                            .unwrap();
                        crate::sizes::Table::get(&s.now_playing[i], field)
                    }
                    "library" => {
                        crate::sizes::Table::get(&s.library[usize::from(size == "huge")], field)
                    }
                    _ => crate::sizes::Table::get(&s.shelf[usize::from(size == "huge")], field),
                }
                .unwrap();
                assert!(
                    (k.field.lo..=k.field.hi).contains(&got),
                    "{} = {got}",
                    k.key
                );
                probe.set(rest, &got.to_string()).unwrap();
            }
        }
    }
    assert!(
        loaded > 100,
        "only {loaded} of 4000 loaded: the generator is too hostile to test loads"
    );
}

#[test]
fn the_look_wide_keys_parse() {
    let d = DataLook::parse(
        "p",
        "format = 2\ntype.font = mono\ntype.title.case = upper\nshape.line = 2 dashed\nshape.sheet = 16\nheader = center\nrail = cells\ntoolbar = text\n",
    )
    .unwrap();
    assert_eq!(
        (
            d.font,
            d.title_case,
            d.line_w,
            d.line_dashed,
            d.sheet_radius
        ),
        (FontV::Mono, CaseV::Upper, 2, true, 16)
    );
    assert_eq!(
        (d.header, d.rail, d.toolbar),
        (HeaderV::Center, RailV::Cells, ToolbarV::Text)
    );
}

#[test]
fn the_look_wide_keys_refuse_bad_values() {
    let e = DataLook::parse(
        "p",
        "format = 2\ntype.font = bold\ntype.title.case = lower\nshape.line = 3 solid\nshape.sheet = 30\nheader = left\nrail = bar\ntoolbar = word\n",
    )
    .unwrap_err()
    .join("\n");
    for k in [
        "type.font",
        "type.title.case",
        "shape.line",
        "shape.sheet",
        "header",
        "rail",
        "toolbar",
    ] {
        assert!(e.contains(&format!("`{k}` wants")), "{k} in:\n{e}");
    }
}

/// Tests run side by side: a theme one of them puts on is not on in another.
#[test]
fn a_theme_put_on_in_one_test_is_not_on_in_the_next() {
    let other = DataLook {
        row: RowV::Card,
        ..DataLook::default()
    };
    assert!(*active() != other);
    std::thread::scope(|s| {
        s.spawn(|| {
            set_active(other.clone());
            assert!(*active() == other);
        });
    });
    assert!(*active() != other);
}

/// The active look is process-wide: tests that draw with one take turns.
pub(crate) static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn the_v2_keys_are_read() {
    let d = DataLook::parse(
        "p",
        "format = 2\nshape.cover = circle\nday.bg.to = #3a1f4d\nday.bg.split = 440\nnight.bg.to = #0a0510\n\
         colour.title = accent\ncolour.times = #fff3e0\ntype.artist.font = mono\ntype.artist.size = 18\n\
         type.title.size = 56\ntype.toolbar.size = 17\npicture.sticker.2 = a.png @ 5,6\npicture.icon.next = n.png\n\
         layout.big.transport = column 400,100\n",
    )
    .unwrap();
    assert_eq!(d.cover_shape, ShapeV::Circle);
    assert_eq!(
        (d.bg_to, d.bg_split),
        ([Some(0x3a1f4d), Some(0x0a0510)], [Some(440), None])
    );
    assert_eq!(d.parts[parts::T_TITLE].ink, Some(Ink::Accent));
    assert_eq!(d.parts[parts::T_TIMES].ink, Some(Ink::Hex(0xfff3e0)));
    assert_eq!(d.parts[parts::T_ARTIST].font, Some(FontV::Mono));
    assert_eq!(d.parts[parts::T_TOOLBAR].size, Some(17.0));
    // The title's size reaches every column's table, and its line grows to hold it.
    assert!(d
        .sizes
        .now_playing
        .iter()
        .all(|g| g.title_px == 56.0 && g.title_lh >= 62));
    assert_eq!(d.sizes.now_playing[0].artist_px, 18.0);
    assert_eq!(d.files.sticker_at[1], (5, 6));
    assert_eq!(d.files.names[5].as_deref(), Some("a.png"));
    assert_eq!(d.files.names[10].as_deref(), Some("n.png"));
    assert_eq!(d.sizes.np_slots[0].column, Some((400, 100)));
}

#[test]
fn the_v2_keys_refuse_bad_values_by_line() {
    for (line, want) in [
        (
            "shape.cover = square",
            "line 2: `shape.cover` wants a whole number from 0 to 24, or circle | arch",
        ),
        ("day.bg.to = blue", "line 2: `day.bg.to` wants a colour"),
        (
            "night.bg.split = 900\nnight.bg.to = #000000",
            "line 2: `night.bg.split` wants a row from 0 to 800",
        ),
        ("day.bg.split = 400", "`day.bg.split` needs `day.bg.to`"),
        (
            "colour.title = red",
            "line 2: `colour.title` wants accent | ink | sub | #rrggbb",
        ),
        (
            "colour.cover = ink",
            "line 2: `colour.cover` has no part `cover`",
        ),
        (
            "type.title.size = 99",
            "line 2: `type.title.size` wants a size from 12 to 72",
        ),
        (
            "type.artist.font = comic",
            "line 2: `type.artist.font` wants sans | mono",
        ),
        (
            "type.rail.font = mono",
            "line 2: unknown key `type.rail.font`",
        ),
        (
            "picture.sticker.1 = a.png",
            "line 2: `picture.sticker.1` wants a file in the theme's own folder and where it goes",
        ),
        (
            "picture.sticker.1 = a.png @ 500,6",
            "x 500 is outside 0 to 480",
        ),
        (
            "picture.sticker.5 = a.png @ 5,6",
            "unknown key `picture.sticker.5`",
        ),
        (
            "picture.icon.like = a.png",
            "unknown key `picture.icon.like`",
        ),
        (
            "picture.icon.play = a.jpg",
            "`picture.icon.play` wants a file in the theme's own folder",
        ),
        (
            "layout.big.transport = column 400",
            "line 2: `layout.big.transport` wants",
        ),
        (
            "layout.big.transport = column 400,420 pitch 90",
            "a column has no pitch",
        ),
    ] {
        let e = DataLook::parse("p", &format!("format = 2\n{line}\n"))
            .unwrap_err()
            .join("\n");
        assert!(e.contains(want), "{line}: {e}");
    }
}

#[test]
fn a_fade_must_leave_the_words_readable_at_the_foot() {
    let day =
        |more: &str| DataLook::parse("p", &format!("format = 2\nday.bg.to = #e0e0e0\n{more}"));
    let e = day("").unwrap_err().join("\n");
    assert!(e.contains("day.ink on day.bg.to: contrast"), "{e}");
    assert!(day("day.bg.split = 400\n").is_ok());
    assert!(DataLook::parse("p", "format = 2\nday.bg.to = #202020\n").is_ok());
}

/// Pages are cleared in bands as they scroll, so a pattern may not depend on where a band starts.
#[test]
fn a_pattern_joins_up_across_bands_and_stays_faint() {
    use crate::canvas::{Canvas, H, W};
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let t = Tokens::theme(&crate::theme::CINDER, false, crate::theme::Accent::Amber);
    let page = |p: PatternV, bands: &[(i32, i32)]| {
        let d = DataLook {
            pattern: p,
            ..Default::default()
        };
        let mut c = Canvas::new();
        with_active(&d, || {
            (bands.iter()).for_each(|&(y, h)| clear_page(&mut c, &t, y, h));
        });
        c
    };
    let plain = page(PatternV::None, &[(0, H as i32)]);
    for &p in &PatternV::ALL[1..] {
        let whole = page(p, &[(0, H as i32)]);
        let split = page(p, &[(333, H as i32 - 333), (0, 333)]);
        let (a, b) = (&whole.buf, &split.buf);
        assert!(a == b, "{p:?} depends on the band");
        let marked = (a.iter().zip(&plain.buf)).filter(|(x, y)| x != y).count();
        assert!((100..=W * H / 2).contains(&marked), "{p:?}: {marked}");
    }
}

#[test]
fn a_fade_runs_from_bg_to_the_foot_and_a_split_is_a_hard_edge() {
    use crate::canvas::{Canvas, H};
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let t = Tokens::theme(&crate::theme::CINDER, false, crate::theme::Accent::Amber);
    let row = |d: &DataLook, y: usize| {
        with_active(d, || {
            let mut c = Canvas::new();
            clear_page(&mut c, &t, 0, H as i32);
            c.buf[y * crate::canvas::W]
        })
    };
    let plain = DataLook::default();
    // Built, not read: white is no foot for Cinder's light letters, but the easiest end to measure.
    let fade = DataLook {
        bg_to: [Some(0xffffff), None],
        ..Default::default()
    };
    let split =
        DataLook::parse("p", "format = 2\nday.bg.to = #ffffff\nday.bg.split = 400\n").unwrap();
    assert_eq!(row(&plain, 799), crate::canvas::to_u32(t.bg));
    assert_eq!(row(&fade, 0), crate::canvas::to_u32(t.bg));
    assert_eq!(row(&fade, 799), 0xffffff);
    let mid = row(&fade, 400) & 0xff;
    assert!((0x80..0x8a).contains(&mid), "{mid:x}");
    assert_eq!(
        (row(&split, 399), row(&split, 400)),
        (crate::canvas::to_u32(t.bg), 0xffffff)
    );
}
