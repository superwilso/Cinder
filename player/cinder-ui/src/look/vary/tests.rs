use super::*;
use crate::look::{bundle, files, list_folder, load_folder, read_folder, FILE_NAME};
use std::path::PathBuf;

const BASE: &str = "name = Base\nformat = 2\nauthor = Ann\nabout = The first\nversion = 3\n\
    variation.group = Family\nrow = card\nshape.radius = 6\n\
    layout.big.like = 400,498\nlayout.all.codec = 24,510\n";

fn folders(dirs: &[(&str, &str)]) -> (Vec<DataLook>, Vec<Refused>) {
    load_folder(
        dirs.iter()
            .map(|(id, body)| (id.to_string(), Ok(body.to_string())))
            .collect(),
    )
}

fn get<'a>(ok: &'a [DataLook], id: &str) -> &'a DataLook {
    ok.iter().find(|t| t.id == id).expect(id)
}

fn problems(bad: &[Refused], id: &str) -> String {
    let r = bad.iter().find(|r| r.id == id).expect(id);
    r.problems.join("\n")
}

/// The theme `body` says, as if it had been written out whole.
fn whole(id: &str, body: &str) -> DataLook {
    DataLook::parse(id, body).expect("the text written out")
}

#[test]
fn a_variation_is_its_bases_lines_with_its_own_over_them() {
    let v = "format = 2\nname = Base Tidy\nvariation.of = base\nshape.radius = 2\nrow = default\n";
    let (ok, bad) = folders(&[("base", BASE), ("tidy", v)]);
    assert!(bad.is_empty(), "{bad:?}");
    let mut want = whole(
        "tidy",
        "format = 2\nname = Base Tidy\nshape.radius = 2\n\
         layout.big.like = 400,498\nlayout.all.codec = 24,510\n",
    );
    // Not the base's: who it is (`name`, `about`, `author`, `version`, `variation.*`).
    want.of = Some("base".into());
    assert_eq!(*get(&ok, "tidy"), want);
    let base = get(&ok, "base");
    assert_eq!(base.group.as_deref(), Some("Family"));
    assert_eq!(base.of, None);
}

#[test]
fn an_all_line_takes_the_bases_line_for_one_size_and_default_gives_a_size_back() {
    // `layout.all.like` of the variation takes the base's Big line too.
    let v = "format = 2\nvariation.of = base\nlayout.all.like = 380,476\n";
    // One size of the base's `all` line back to Cinder's: the other two keep it.
    let w = "format = 2\nvariation.of = base\nlayout.big.codec = default\n";
    let (ok, bad) = folders(&[("base", BASE), ("v", v), ("w", w)]);
    assert!(bad.is_empty(), "{bad:?}");
    let written = |id: &str, lines: &str| {
        let head = "format = 2\nrow = card\nshape.radius = 6\n";
        let mut d = whole(id, &format!("{head}{lines}"));
        d.of = Some("base".into());
        d
    };
    let v_want = written(
        "v",
        "layout.all.codec = 24,510\nlayout.all.like = 380,476\n",
    );
    assert_eq!(*get(&ok, "v"), v_want);
    let w_want = written(
        "w",
        "layout.big.like = 400,498\nlayout.crop.codec = 24,510\nlayout.huge.codec = 24,510\n",
    );
    assert_eq!(*get(&ok, "w"), w_want);
    // The base has its own line for one of the other sizes (as winamp-ember's list): that one stands.
    let base = "format = 2\nlayout.all.codec = 24,510\nlayout.huge.codec = 24,400\n";
    let w = "format = 2\nvariation.of = base\nlayout.big.codec = default\n";
    let (ok, bad) = folders(&[("base", base), ("w", w)]);
    assert!(bad.is_empty(), "{bad:?}");
    let mut want = whole(
        "w",
        "format = 2\nlayout.crop.codec = 24,510\nlayout.huge.codec = 24,400\n",
    );
    want.of = Some("base".into());
    assert_eq!(*get(&ok, "w"), want);
}

/// `rail` carries the time line with it, so the order of a base's lines has to hold.
#[test]
fn a_variations_line_stands_where_the_bases_did() {
    let base = "format = 2\nlayout.big.rail = 24,560 w432\nlayout.big.times = split 610\n";
    let v = "format = 2\nvariation.of = base\nlayout.big.times = split 600\n";
    let (ok, bad) = folders(&[("base", base), ("v", v)]);
    assert!(bad.is_empty(), "{bad:?}");
    let mut want = whole("v", &base.replace("610", "600"));
    want.of = Some("base".into());
    assert_eq!(*get(&ok, "v"), want);
}

#[test]
fn a_base_that_is_not_there_is_a_variation_or_did_not_load_is_named() {
    let of = |b: &str| format!("format = 2\nvariation.of = {b}\n");
    let (ok, bad) = folders(&[
        ("base", BASE),
        ("lost", &of("nowhere")),
        ("path", &of("../base")),
        ("second", &of("first")),
        ("first", &of("base")),
        ("broken", "format = 2\nrow = cards\n"),
        // Refused for the base, whatever order the two come in.
        ("after", &of("broken")),
        ("zz", &of("broken")),
    ]);
    let ids: Vec<&str> = ok.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["base", "first"]);
    assert_eq!(
        problems(&bad, "lost"),
        "it starts from `nowhere`, which is not on the player"
    );
    assert!(problems(&bad, "path").contains("name the folder"));
    assert!(problems(&bad, "second").contains("`first`, which is a variation itself"));
    for id in ["after", "zz"] {
        assert_eq!(
            problems(&bad, id),
            "it starts from `broken`, which did not load"
        );
    }
}

#[test]
fn read_alone_a_variation_says_so_and_elsewhere_the_new_keys_are_checked() {
    let e = DataLook::parse("v", "format = 2\nvariation.of = base\n").unwrap_err();
    assert_eq!(
        e,
        ["line 2: this is a variation of `base`: it is read with that theme, not alone"]
    );
    // Only that: `default`, a half set of colours and sheets the base names are not faults of its own.
    let half =
        "format = 2\nvariation.of = base\nlayout.big.codec = default\nday.accent = #ff6a24\n";
    let e = DataLook::parse("v", half).unwrap_err();
    assert_eq!(e.len(), 1, "{e:?}");
    // A whole one is a whole theme.
    let d = whole(
        "v",
        "format = 2\nvariation.of = base\nvariation.whole = yes\n",
    );
    assert_eq!((d.of.as_deref(), d.whole), (Some("base"), true));
    for (line, want) in [
        ("variation.whole = yes", "needs `variation.of`"),
        ("variation.whole = no", "wants yes"),
        ("row = default", "`row` wants"),
        (
            "variation.name = \u{1}",
            "`variation.name` wants 1 to 16 characters",
        ),
    ] {
        let e = DataLook::parse("v", &format!("format = 2\n{line}\n")).unwrap_err();
        assert!(e[0].contains(want), "{line}: {e:?}");
    }
}

#[test]
fn a_whole_variation_takes_nothing_and_has_no_default() {
    let v = "format = 2\nvariation.of = base\nvariation.whole = yes\n";
    let w = "format = 2\nvariation.of = base\nvariation.whole = yes\nauthor = default\n";
    let (ok, bad) = folders(&[("base", BASE), ("v", v), ("w", w)]);
    let mut want = DataLook::default();
    (want.id, want.name) = ("v".into(), "v".into());
    (want.of, want.whole) = (Some("base".into()), true);
    assert_eq!(*get(&ok, "v"), want);
    assert!(
        problems(&bad, "w").contains("line 4: `author = default`"),
        "{bad:?}"
    );
}

/// It takes nothing, so a base that is gone or refused costs it only the shared tile.
#[test]
fn a_whole_variation_without_its_base_has_a_tile_of_its_own() {
    let alone = |b: &str| format!("format = 2\nvariation.of = {b}\nvariation.whole = yes\n");
    let (ok, bad) = folders(&[
        ("a", &alone("broken")),
        ("b", &alone("broken")),
        ("broken", "format = 2\nrow = cards\n"),
        ("c", &alone("nowhere")),
        // Of a variation, which shares another's tile.
        ("d", &alone("a")),
    ]);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert_eq!(families(&ok), [vec![0], vec![1], vec![2], vec![3]]);
    // The base refused only once its pictures are looked for.
    let d = temp("whole");
    let base = b"format = 2\npicture.frame = gone.png\n";
    put(&d, "base", &[(FILE_NAME, base)]);
    put(&d, "a", &[(FILE_NAME, alone("base").as_bytes())]);
    let (ok, bad) = read_folder(&d, &[], decode);
    assert_eq!((ok.len(), bad.len()), (1, 1), "{bad:?}");
    assert_eq!(families(&ok), [vec![0]]);
    std::fs::remove_dir_all(&d).unwrap();
}

/// Problems give the line of the file they are in, and say when that is the base's.
#[test]
fn a_problem_names_its_file_and_line() {
    let v = "format = 2\n\n# words\nvariation.of = base\nrow = cards\n";
    let (_, bad) = folders(&[("base", BASE), ("v", v)]);
    assert!(problems(&bad, "v").starts_with("line 5: `row` wants"));
    // The base's picture, at line 4, is off the page once the variation turns it on its side.
    let base = "format = 2\nname = Base\n\nlayout.all.pic.1 = 0,600 100x100 disc colour #000000\n";
    let v = "format = 2\nvariation.of = base\nnp.turn = left\n";
    let (_, bad) = folders(&[("base", base), ("v", v)]);
    let p = problems(&bad, "v");
    assert!(p.starts_with("in base: line 4: `layout.all.pic.1`"), "{p}");
    // Inline colours are checked as a palette is: their lines are the file's too.
    let v = "format = 2\nvariation.of = base\n\nday.bg = no\n";
    let (_, bad) = folders(&[("base", BASE), ("v", v)]);
    assert!(
        problems(&bad, "v").starts_with("colours: line 4:"),
        "{bad:?}"
    );
}

/// A drive folder's variation may start from a built-in or a bundle theme; a theme of the bundle's
/// never from a drive folder.
#[test]
fn a_base_is_found_among_the_built_ins_the_drive_and_the_bundle() {
    let of = |b: &str| format!("format = 2\nvariation.of = {b}\n");
    let (ok, bad) = folders(&[("a", &of("big-art")), ("b", &of("pixel"))]);
    assert!(bad.is_empty(), "{bad:?}");
    let big = whole(
        "big-art",
        crate::look::BUILTIN
            .iter()
            .find(|b| b.0 == "big-art")
            .unwrap()
            .1,
    );
    assert_eq!(get(&ok, "a").cover_radius, big.cover_radius);
    assert_eq!(get(&ok, "a").sizes, big.sizes);
    // The drive's own `pixel` comes before the bundle's.
    let (ok, _) = folders(&[
        ("b", &of("pixel")),
        ("pixel", "format = 2\nshape.radius = 9\n"),
    ]);
    assert_eq!(get(&ok, "b").radius, 9);
    let d = temp("laid");
    std::fs::create_dir_all(d.join("pixel")).unwrap();
    std::fs::write(
        d.join("pixel").join(FILE_NAME),
        "format = 2\nshape.radius = 9\n",
    )
    .unwrap();
    let radius = |root| parse_in("b", &of("pixel"), root).unwrap().radius;
    assert_eq!(radius(Some(&d)), 9);
    assert_ne!(radius(None), 9);
    std::fs::remove_dir_all(&d).unwrap();
}

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("cinder-vary-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put(root: &std::path::Path, id: &str, files: &[(&str, &[u8])]) {
    std::fs::create_dir_all(root.join(id)).unwrap();
    for (name, bytes) in files {
        std::fs::write(root.join(id).join(name), bytes).unwrap();
    }
}

/// Stands in for the player's PNG reader: the first two bytes are the picture's side.
fn decode(b: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let side = usize::from(*b.first().ok_or("empty")?);
    Ok((side, side, vec![255; side * side * 4]))
}

fn frame_side(t: &DataLook) -> Option<usize> {
    t.files.frame.as_ref().map(|f| f.w)
}

#[test]
fn a_variation_draws_its_bases_pictures_unless_it_has_its_own() {
    let d = temp("files");
    let base = "format = 2\npicture.frame = frame.png\n";
    let of = |more: &str| format!("format = 2\nvariation.of = base\n{more}");
    put(
        &d,
        "base",
        &[(FILE_NAME, base.as_bytes()), ("frame.png", &[20])],
    );
    put(&d, "same", &[(FILE_NAME, of("").as_bytes())]);
    put(
        &d,
        "own",
        &[(FILE_NAME, of("").as_bytes()), ("frame.png", &[30])],
    );
    let whole = of("variation.whole = yes\npicture.frame = frame.png\n");
    put(&d, "alone", &[(FILE_NAME, whole.as_bytes())]);
    let (ok, bad) = read_folder(&d, &[], decode);
    assert_eq!(frame_side(get(&ok, "same")), Some(20));
    assert_eq!(frame_side(get(&ok, "own")), Some(30));
    // `whole` takes no file either.
    assert!(problems(&bad, "alone").contains("frame.png"), "{bad:?}");
    // Listed, none of them holds a picture.
    let (listed, _) = list_folder(&d, &[], decode);
    assert!(listed.iter().all(|t| t.files.bytes() == 0));

    // The base refused for its picture: so is every variation of it, its own picture or not.
    std::fs::remove_file(d.join("base/frame.png")).unwrap();
    let (ok, bad) = read_folder(&d, &[], decode);
    assert!(ok.is_empty(), "{ok:?}");
    for id in ["same", "own"] {
        assert_eq!(
            problems(&bad, id),
            "it starts from `base`, which did not load"
        );
    }
    std::fs::remove_dir_all(&d).unwrap();
}

/// The size limit is on the files of both folders, a name the variation has counted once.
#[test]
fn the_folder_limit_counts_both_folders() {
    let d = temp("limit");
    let pad = vec![20u8; (files::MAX_FOLDER / 2) as usize + 1];
    let base = "format = 2\npicture.frame = frame.png\n";
    let v = "format = 2\nvariation.of = base\n";
    put(
        &d,
        "base",
        &[
            (FILE_NAME, base.as_bytes()),
            ("frame.png", &[20]),
            ("a.bin", &pad),
        ],
    );
    put(&d, "v", &[(FILE_NAME, v.as_bytes()), ("b.bin", &pad)]);
    let (ok, bad) = read_folder(&d, &[], decode);
    assert_eq!(ok.len(), 1);
    assert!(problems(&bad, "v").contains("the folder holds"), "{bad:?}");
    // The same name in both: the variation's file stands in the base's place.
    std::fs::rename(d.join("v/b.bin"), d.join("v/a.bin")).unwrap();
    assert!(read_folder(&d, &[], decode).1.is_empty());
    std::fs::remove_dir_all(&d).unwrap();
}

/// A drive folder may start from a bundle theme and draw its pictures.
#[test]
fn a_variation_of_a_bundle_theme_draws_the_bundles_pictures() {
    let d = temp("bundle");
    let base = bundle::files_of("two-tone");
    put(
        &d,
        "mine",
        &[(FILE_NAME, b"format = 2\nvariation.of = two-tone\n")],
    );
    let flat = |_: &[u8]| Ok((20, 20, vec![255; 20 * 20 * 4]));
    let (ok, bad) = read_folder(&d, &crate::palette::builtins(), flat);
    let mine = ok.first().unwrap_or_else(|| panic!("{bad:?}"));
    let held = mine.files.names.iter().flatten().count();
    assert!(
        held > 0
            && mine
                .files
                .names
                .iter()
                .flatten()
                .all(|n| base.contains_key(n))
    );
    assert!(mine.files.bytes() > 0);
    std::fs::remove_dir_all(&d).unwrap();
}

/// A base past the 32 the player loads takes its variations with it; a folder named as a built-in
/// takes none, as the built-in is still there.
#[test]
fn a_refused_folder_takes_its_variations_only_when_it_is_the_base() {
    let of = |b: &str| format!("format = 2\nvariation.of = {b}\n");
    let mut dirs: Vec<(String, String)> = (0..crate::look::MAX_THEMES - 1)
        .map(|i| (format!("t{i:02}"), "format = 2\n".into()))
        .collect();
    dirs.extend([
        ("aa".into(), of("zz")),
        ("zz".into(), "format = 2\n".into()),
    ]);
    let dirs: Vec<(&str, &str)> = dirs.iter().map(|d| (&*d.0, &*d.1)).collect();
    let (ok, bad) = folders(&dirs);
    assert!(ok.iter().all(|t| t.id != "aa"));
    assert_eq!(
        problems(&bad, "aa"),
        "it starts from `zz`, which did not load"
    );

    let (ok, _) = folders(&[("cinder", "format = 2\n"), ("mine", &of("cinder"))]);
    assert_eq!(get(&ok, "mine").of.as_deref(), Some("cinder"));
}

#[test]
fn families_put_the_base_first_and_name_each_member() {
    let t = |id: &str, name: &str, of: Option<&str>| {
        let mut d = DataLook::default();
        (d.id, d.name, d.of) = (id.into(), name.into(), of.map(str::to_string));
        d
    };
    let mut themes = vec![
        t("cinder", "Cinder", None),
        // A drive variation of a theme listed later.
        t("mine", "Deck Mine", Some("deck")),
        t("ledger", "Ledger", None),
        t("cinder-small", "Cinder Small", Some("cinder")),
        t("deck", "Deck", None),
        t("clear", "See-through", Some("deck")),
    ];
    themes[4].group = Some("Cassette".into());
    themes[4].variation = Some("Plain".into());
    themes[2].group = Some("Books".into());
    let fam = families(&themes);
    assert_eq!(fam, [vec![0, 3], vec![2], vec![4, 1, 5]]);
    let names: Vec<&str> = fam.iter().map(|f| group_name(&themes, f)).collect();
    // A group's name is for a theme with variations.
    assert_eq!(names, ["Cinder", "Ledger", "Cassette"]);
    let short = |i: usize, b: usize| short_name(&themes[i], &themes[b]).to_string();
    assert_eq!(short(0, 0), "Normal");
    assert_eq!(short(3, 0), "Small");
    assert_eq!(short(4, 4), "Plain");
    assert_eq!(short(1, 4), "Mine");
    assert_eq!(short(5, 4), "See-through");
}
