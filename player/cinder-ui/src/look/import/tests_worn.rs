//! What the readers give, worn by a theme and read by the theme parser: no line may be refused.

use super::tests::{pic, read};
use super::wsz::tests::{bmp8, zip};
use super::*;
use crate::look::{files, DataLook};

/// The sheets as a skin has them, with their classic sizes.
const SKIN: [(&str, usize, usize); 12] = [
    ("main", 275, 116),
    ("titlebar", 344, 87),
    ("cbuttons", 136, 36),
    ("numbers", 99, 13),
    ("text", 155, 18),
    ("posbar", 307, 10),
    ("shufrep", 92, 85),
    ("volume", 68, 433),
    ("balance", 68, 433),
    ("playpaus", 42, 9),
    ("monoster", 58, 24),
    ("pledit", 280, 186),
];

const PARTS: &str = r##"
sheet.text.cells = 5x6 classic
sheet.numbers.cells = 9x13 digits
layout.all.pic.1 = 0,44 480x203 sheet main
layout.all.pic.2 = 0,44 480x24 sheet titlebar at 27,0 275x14 sharp
layout.all.pic.3 = 42,75 16x16 sheet playpaus at 0,0 9x9 sharp when playing
layout.all.pic.4 = 300,75 47x21 sheet monoster at 29,0 27x12
layout.all.pic.5 = 0,300 480x320 sheet pledit at 0,0 280x186
layout.all.button.1 = 28,250 40x32 do prev sheet cbuttons at 0,0 23x18 down 0,18
layout.all.button.2 = 70,250 40x32 do next sheet cbuttons at 92,0 22x18 down 92,18
layout.all.button.3 = 280,155 82x26 do shuffle sheet shufrep at 28,0 47x15 down 28,15 on 28,30 on-down 28,45 sharp
layout.all.slider.1 = 28,126 433x18 do seek sheet posbar at 0,0 248x10 thumb 248,0 29x10 thumb-down 278,0 sharp
layout.all.slider.2 = 187,100 119x23 do volume sheet volume at 0,0 68x13 levels 28 step 15 thumb 15,422 14x11 sharp
layout.all.slider.3 = 310,100 66x23 do balance sheet balance at 9,0 38x13 levels 28 step 15 thumb 15,422 14x11 sharp
layout.all.letters.1 = 84,45 w110 sheet numbers size 23 "{played}"
layout.all.letters.2 = 194,47 w269 sheet text size 11 slide sharp "{title}"
layout.all.viz = 42,200 133x28 colours #000000   # the theme's own
layout.all.list = 14,320 446x280 row 34 size 18 colour #111111 now #222222 on #333333
"##;

/// A `wsz` theme with its own sheet for every one a skin may lack.
fn classic() -> String {
    let mut t = String::from("format = 2\nart.from = wsz\n");
    for (name, ..) in SKIN {
        t += &format!("sheet.{name} = {name}.png\n");
    }
    t + PARTS
}

/// The theme's own files, and a decoder for them: width and height, then nothing.
fn held() -> std::collections::BTreeMap<String, Vec<u8>> {
    SKIN.iter()
        .map(|&(n, w, h)| {
            // A theme's digits sheet holds twelve cells; a skin's has eleven and is filled out.
            let w = if n == "numbers" { 108 } else { w };
            let (w, h) = ((w as u16).to_le_bytes(), (h as u16).to_le_bytes());
            (format!("{n}.png"), [w, h].concat())
        })
        .collect()
}

fn own_decode(b: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let side = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
    let (w, h) = (side(0), side(2));
    Ok((w, h, vec![7; w * h * 4]))
}

fn skin(names: &[&str]) -> Import {
    let sheets: Vec<(String, Vec<u8>)> = SKIN
        .iter()
        .filter(|s| names.contains(&s.0))
        .map(|&(n, w, h)| (format!("{n}.bmp"), bmp8(w, h)))
        .collect();
    let colours = "[Text]\r\nNormal=#00FF00\r\nCurrent=#FFFFFF\r\nSelectedBG=#0000FF\r\n";
    let mut members: Vec<(&str, &[u8], bool)> = sheets
        .iter()
        .map(|(n, b)| (n.as_str(), &b[..], true))
        .collect();
    let viz = "239,49,16\r\n".repeat(24);
    members.push(("pledit.txt", colours.as_bytes(), false));
    members.push(("viscolor.txt", viz.as_bytes(), true));
    wsz(&zip(&members)).unwrap()
}

/// Worn, then the theme's own files read, as the app does it: every complaint.
fn wear(theme: &str, import: &Import) -> (DataLook, Vec<String>) {
    let (mut d, mut errs) = DataLook::worn("t", theme, import);
    let (more, missing) = files::attach_held(&mut d, &held(), own_decode);
    errs.extend(more);
    errs.extend(missing);
    (d, errs)
}

fn size(d: &DataLook, sheet: &str) -> Option<(usize, usize)> {
    let s = d.sheets.iter().find(|s| s.name == sheet)?;
    s.px.as_ref().map(|p| (p.w, p.h))
}

#[test]
fn a_whole_skin_loads_and_gives_its_sheets_and_colours() {
    let all: Vec<&str> = SKIN.iter().map(|s| s.0).collect();
    let import = skin(&all);
    assert_eq!(import.sheets.len(), 12);
    let (d, errs) = wear(&classic(), &import);
    assert_eq!(errs, Vec::<String>::new());
    for (name, sheet) in &import.sheets {
        assert_eq!(size(&d, name), Some((sheet.w, sheet.h)), "{name}");
    }
    let scene = &d.sizes.scene[0];
    assert_eq!(scene.pics.iter().flatten().count(), 5);
    assert_eq!(scene.sliders.iter().flatten().count(), 3);
    let viz = scene.viz.as_ref().unwrap();
    assert_eq!(viz.colours.len(), 16);
    let list = format!("{:?}", scene.spots(false));
    assert!(
        list.contains("colour #00ff00 now #ffffff on #0000ff ground #000000"),
        "{list}"
    );
}

#[test]
fn a_skin_with_sheets_missing_leaves_the_theme_s() {
    let import = skin(&["main", "cbuttons"]);
    let (d, errs) = wear(&classic(), &import);
    assert_eq!(errs, Vec::<String>::new());
    let theirs = |n: &str| {
        let s = d.sheets.iter().find(|s| s.name == n).unwrap();
        s.px.as_ref().unwrap().px[0]
    };
    assert_eq!(theirs("main"), 0xffff_0000, "the skin's");
    assert_eq!(theirs("volume"), 0x0707_0707, "the theme's");
    assert_eq!(d.sizes.scene[0].sliders.iter().flatten().count(), 3);
}

#[test]
fn a_tape_loads_and_takes_the_theme_s_parts_place() {
    let theme = classic().replace("art.from = wsz", "art.from = tape");
    let frames: Vec<Vec<u8>> = (0..3).map(|i| pic(200, 100, i)).collect();
    let many: Vec<Vec<u8>> = (0..120).map(|i| pic(40, 40, i)).collect();
    let config =
        "title: 60,40,600,#ffffff\nartist: 60,80,600,#ffffff\ntitleformat: $TITLE ($year)\n";
    for reel in [&frames, &many] {
        let (d, errs) = wear(&theme, &read(config, reel, None));
        assert_eq!(errs, Vec::<String>::new());
        let scene = &d.sizes.scene[0];
        assert_eq!(scene.pics.iter().flatten().count(), 2);
        assert_eq!(scene.buttons.iter().flatten().count(), 4);
        assert!(scene.viz.is_none() && scene.list.is_none());
        let turning = scene.pics[1].as_ref().unwrap().frames.as_ref().unwrap();
        assert_eq!(turning.n as usize, reel.len());
    }
}
