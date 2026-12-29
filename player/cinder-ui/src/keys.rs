//! Every key a `theme.conf` takes, for the site and the editor: its kind, group, Cinder's value, its
//! limits and its words. Built from what the parser reads (the `variants!` enums, `NP_KEYS`, the
//! size tables, the palette's key lists); only the keys that have no list to read (the identity
//! keys, `type.`, `shape.`, `layout.`) are written out here. A test feeds every key to the parser,
//! and every key the shipped themes use must be in this list.

use crate::look::{self, DataLook, NP_KEYS};
use crate::palette::{ACCENT_KEYS, NEUTRAL_KEYS};
use crate::sizes::Sizes;
use crate::text::Weight;
use crate::theme::{Accent, Neutrals, CINDER};

/// What a key is worth when it is not written.
#[derive(Clone, Debug, PartialEq)]
pub enum Def {
    None,
    Text(String),
    Num(f32),
}

#[derive(Clone, Debug)]
pub struct Key {
    pub key: String,
    pub group: &'static str,
    pub kind: &'static str,
    pub default: Def,
    pub lo: Option<f32>,
    pub hi: Option<f32>,
    pub options: Vec<&'static str>,
    /// A layout key's words, as a line that parses.
    pub help: Option<&'static str>,
    /// A layout key that takes `none` (the part is deleted): the editor offers Delete there only.
    pub none: bool,
}

const WEIGHTS: [&str; 5] = ["300", "400", "600", "700", "800"];

fn key(key: &str, group: &'static str, kind: &'static str, default: Def) -> Key {
    Key {
        key: key.into(),
        group,
        kind,
        default,
        lo: None,
        hi: None,
        options: Vec::new(),
        help: None,
        none: false,
    }
}

fn choice<T: Copy>(
    k: &str,
    group: &'static str,
    all: &[T],
    word: fn(T) -> &'static str,
    d: T,
) -> Key {
    Key {
        options: tokens(all, word),
        ..key(k, group, "choice", Def::Text(word(d).into()))
    }
}

fn tokens<T: Copy>(all: &[T], word: fn(T) -> &'static str) -> Vec<&'static str> {
    all.iter().map(|v| word(*v)).collect()
}

fn limits(k: Key, lo: f32, hi: f32) -> Key {
    Key {
        lo: Some(lo),
        hi: Some(hi),
        ..k
    }
}

fn text(k: &str, hi: usize, help: &'static str) -> Key {
    Key {
        help: Some(help),
        ..limits(key(k, "about", "text", Def::None), 1.0, hi as f32)
    }
}

pub(crate) fn weight(w: Weight) -> &'static str {
    WEIGHTS[w as usize]
}

fn type_role(k: &str, (px, w): (f32, Weight), (lo, hi): (f32, f32)) -> Key {
    Key {
        options: WEIGHTS.to_vec(),
        ..limits(
            key(
                k,
                "type",
                "type",
                Def::Text(format!("{px} / {}", weight(w))),
            ),
            lo,
            hi,
        )
    }
}

fn hex(c: u32) -> Def {
    Def::Text(format!("#{c:06x}"))
}

fn neutral(n: &Neutrals, i: usize) -> u32 {
    [n.bg, n.panel, n.line, n.ink, n.dim, n.faint][i]
}

/// Now Playing's slots at Big, Big with the cover cropped and Huge, each with a line that parses.
const NP_SLOTS: [(&str, &str); 14] = [
    ("page", "cover 432 @ 24,52 lyrics top-right"),
    ("title", "24,516 w376 align left size 34"),
    ("like", "400,516"),
    ("back", "16,48"),
    ("rail", "24,596 w432"),
    ("times", "split"),
    ("transport", "617 pitch 120 ends shuffle,repeat"),
    ("toolbar", "724 places, library, upnext"),
    ("codec", "24,500 brackets"),
    ("clock", "0,52 480x250"),
    ("veil", "0,424 480x92"),
    ("elapsed", "18,240 456x122"),
    ("facts", "212,56 244x176"),
    ("extras", "row"),
];
/// Each of the transport's five controls: the one thing a line says is `none`.
const NP_BUTTONS: [(&str, &str); 5] = [
    ("transport.prev", "none"),
    ("transport.play", "none"),
    ("transport.next", "none"),
    ("transport.shuffle", "none"),
    ("transport.repeat", "none"),
];
/// The slots of the other screens, at Big and Huge.
const OTHER_SLOTS: [(&str, &str); 19] = [
    ("lock.time", "240,142 size 100 align center"),
    ("lock.date", "240,756 size 20 align center"),
    ("lock.cover", "480 @ 0,172"),
    ("lock.title", "240,694 w432 size 27 align center"),
    ("lock.artist", "240,726 w432 align center"),
    ("lock.hint", "240,784"),
    ("return", "h72 at bottom"),
    ("return.up", "left"),
    ("return.cover", "left"),
    ("return.play", "right"),
    ("return.lines", "title, artist"),
    ("return.progress", "top"),
    ("row.cover", "left 64"),
    ("row.second", "artist"),
    ("row.time", "right"),
    ("row.more", "right"),
    ("row.playing", "bars"),
    ("places.title", "size 31 align left"),
    ("places.tiles", "9 cols 3 h104 icon top sub none"),
];
const PLACES_LIST: (&str, &str) = ("places.list", "cols 1 h64");

/// Every key, in the order an editor shows them.
pub fn all() -> Vec<Key> {
    let d = DataLook::default();
    let mut out = vec![
        text("name", crate::palette::MAX_NAME, "Paper Soft"),
        text("author", crate::palette::MAX_NAME, "Your name"),
        text("about", look::MAX_ABOUT, "Light, round and centred"),
        text("version", 16, "1.0"),
        Key {
            options: vec!["2"],
            ..key("format", "about", "choice", Def::Text("2".into()))
        },
        choice(
            "density",
            "about",
            look::Density::ALL,
            look::Density::token,
            d.density,
        ),
        Key {
            help: Some("paper"),
            ..key("palette", "colours", "text", Def::None)
        },
    ];
    for (mode, night) in [("day", false), ("night", true)] {
        let n = if night { &CINDER.night } else { &CINDER.day };
        for (i, k) in NEUTRAL_KEYS.iter().enumerate() {
            out.push(key(
                &format!("{mode}.{k}"),
                "colours",
                "colour",
                hex(neutral(n, i)),
            ));
        }
    }
    for (i, k) in ACCENT_KEYS.iter().enumerate() {
        let a = Accent::Amber.tokens(i >= 3);
        let c = [a.acc, a.acc_ink, a.row_sel][i % 3];
        out.push(key(k, "colours", "colour", hex(c)));
    }
    for (k, group, help) in [
        ("picture.background", "colours", "sky.png"),
        ("picture.background.night", "colours", "sky-night.png"),
        ("picture.frame", "shape", "frame.png"),
        ("picture.sticker.1", "shape", "sticker.png @ 56,50"),
        ("picture.sticker.2", "shape", "sticker.png @ 317,57"),
        ("picture.sticker.3", "shape", "sticker.png @ 323,313"),
        ("picture.sticker.4", "shape", "sticker.png @ 53,324"),
        ("picture.icon.play", "parts", "play.png"),
        ("picture.icon.pause", "parts", "pause.png"),
        ("picture.icon.next", "parts", "next.png"),
        ("picture.icon.prev", "parts", "prev.png"),
        ("picture.icon.shuffle", "parts", "shuffle.png"),
        ("picture.icon.repeat", "parts", "repeat.png"),
    ]
    .into_iter()
    .filter(|k| look::BACKGROUNDS || !k.0.starts_with("picture.background"))
    {
        out.push(Key {
            help: Some(help),
            ..key(k, group, "text", Def::None)
        });
    }
    // The pictures parts are cut from: a theme names its sheets as it likes, `art` here.
    for (k, help) in [("sheet.art", "art.png"), ("sheet.art.cells", "9x13 digits")] {
        out.push(Key {
            help: Some(help),
            ..key(k, "pictures", "text", Def::None)
        });
    }
    // Pictures on every page but Now Playing, cut from a sheet.
    for (k, help) in [
        ("skin.page", "art at 0,0 480x160"),
        ("skin.header", "art at 0,0 480x88 edge 8"),
        ("skin.button", "art at 0,0 120x56 edge 12 on 0,56"),
        ("skin.chip", "art at 0,0 120x48 edge 12 on 0,48"),
        ("skin.shuffle", "art at 0,0 448x64 edge 16"),
        ("skin.row", "art at 0,0 480x80 edge 8 on 0,80"),
        ("skin.switch", "art at 0,0 52x30 on 0,30"),
        ("skin.sheet", "art at 0,0 480x160 edge 16 tile"),
        ("skin.return", "art at 0,0 480x80 edge 8"),
    ] {
        out.push(Key {
            help: Some(help),
            ..key(k, "pictures", "text", Def::None)
        });
    }
    for (k, words) in [
        ("np.bar", &["show", "hide"][..]),
        ("np.turn", &["none", "left"][..]),
        ("art.from", &crate::scene::sheets::ArtFrom::WORDS[..]),
    ] {
        out.push(Key {
            options: words.to_vec(),
            ..key(k, "pictures", "choice", Def::Text(words[0].into()))
        });
    }
    out.push(limits(
        key("size.text", "type", "whole", Def::Num(100.0)),
        *crate::sizes::TEXT.start() as f32,
        *crate::sizes::TEXT.end() as f32,
    ));
    out.push(type_role("type.title", d.title, look::TITLE_PX));
    out.push(type_role("type.row", d.row_type, look::ROW_PX));
    out.push(choice(
        "type.font",
        "type",
        look::FontV::ALL,
        look::FontV::token,
        d.font,
    ));
    out.push(Key {
        help: Some("MyFont.ttf"),
        ..key("type.font.file", "type", "text", Def::None)
    });
    out.push(choice(
        "type.title.case",
        "type",
        look::CaseV::ALL,
        look::CaseV::token,
        d.title_case,
    ));
    let line = format!(
        "{} {}",
        d.line_w,
        if d.line_dashed { "dashed" } else { "solid" }
    );
    out.push(Key {
        options: vec!["1", "2", "solid", "dashed"],
        ..key("shape.line", "shape", "line", Def::Text(line))
    });
    for (k, v) in [
        ("shape.sheet", d.sheet_radius),
        ("shape.radius", d.radius),
        ("shape.cover", d.cover_radius),
    ] {
        let r = limits(
            key(k, "shape", "whole", Def::Num(v as f32)),
            0.0,
            look::RADIUS_MAX as f32,
        );
        // `shape.cover` also takes a word: the cover is round.
        let options = if k == "shape.cover" {
            look::ShapeV::ALL[1..].iter().map(|s| s.token()).collect()
        } else {
            Vec::new()
        };
        out.push(Key { options, ..r });
    }
    for (k, group, words) in [
        (
            "cover.filter",
            "shape",
            tokens(look::FilterV::ALL, look::FilterV::token),
        ),
        (
            "page.pattern",
            "shape",
            tokens(look::PatternV::ALL, look::PatternV::token),
        ),
        (
            "type.title.effect",
            "type",
            tokens(look::EffectV::ALL, look::EffectV::token),
        ),
    ] {
        out.push(Key {
            default: Def::Text(words[0].into()),
            options: words,
            ..key(k, group, "choice", Def::None)
        });
    }
    // v2: the page's fade, each part's ink, face and size.
    for (mode, foot) in [("day", "#3a1f4d"), ("night", "#0a0510")] {
        out.push(Key {
            help: Some(foot),
            ..key(&format!("{mode}.bg.to"), "colours", "colour", Def::None)
        });
        out.push(Key {
            help: Some("440"),
            ..limits(
                key(&format!("{mode}.bg.split"), "colours", "whole", Def::None),
                0.0,
                crate::canvas::H as f32,
            )
        });
    }
    // What Cinder draws each part in.
    for (part, own) in look::parts::PARTS
        .iter()
        .zip(["ink", "sub", "accent", "ink", "ink", "sub"])
    {
        out.push(key(
            &format!("colour.{part}"),
            "colours",
            "text",
            Def::Text(own.into()),
        ));
    }
    for (part, lo, hi) in look::parts::TYPED {
        out.push(choice(
            &format!("type.{part}.font"),
            "type",
            look::FontV::ALL,
            look::FontV::token,
            if part == "times" {
                look::FontV::Mono
            } else {
                d.font
            }, // drawn mono as they stand
        ));
        let px = match part {
            "title" => crate::np5::BIG.title_px,
            "artist" => crate::np5::BIG.artist_px,
            "times" => crate::np5::BIG.times_px,
            _ => 20.0,
        };
        out.push(limits(
            key(&format!("type.{part}.size"), "type", "number", Def::Num(px)),
            lo,
            hi,
        ));
    }
    out.push(choice(
        "header",
        "parts",
        look::HeaderV::ALL,
        look::HeaderV::token,
        d.header,
    ));
    out.push(choice(
        "row",
        "parts",
        look::RowV::ALL,
        look::RowV::token,
        d.row,
    ));
    out.push(choice(
        "row.sel",
        "parts",
        look::SelV::ALL,
        look::SelV::token,
        d.sel,
    ));
    out.push(choice(
        "chip",
        "parts",
        look::ChipV::ALL,
        look::ChipV::token,
        d.chip,
    ));
    out.push(choice(
        "switch",
        "parts",
        look::SwitchV::ALL,
        look::SwitchV::token,
        d.switch,
    ));
    out.push(choice(
        "play",
        "parts",
        look::PlayV::ALL,
        look::PlayV::token,
        d.play,
    ));
    out.push(choice(
        "rail",
        "parts",
        look::RailV::ALL,
        look::RailV::token,
        d.rail,
    ));
    out.push(choice(
        "toolbar",
        "parts",
        look::ToolbarV::ALL,
        look::ToolbarV::token,
        d.toolbar,
    ));
    out.push(choice(
        "return",
        "parts",
        look::ReturnV::ALL,
        look::ReturnV::token,
        d.ret,
    ));
    {
        use crate::lib5::arrange::*;
        out.extend([
            choice(
                "library.layout",
                "parts",
                Arrange::ALL,
                Arrange::token,
                Arrange::Name,
            ),
            choice(
                "library.shuffle",
                "parts",
                ShuffleAt::ALL,
                ShuffleAt::token,
                ShuffleAt::Bar,
            ),
            choice(
                "library.rows",
                "parts",
                Spacing::ALL,
                Spacing::token,
                Spacing::Normal,
            ),
            choice(
                "library.covers",
                "parts",
                Covers::ALL,
                Covers::token,
                Covers::Square,
            ),
            choice(
                "library.headings",
                "parts",
                Headings::ALL,
                Headings::token,
                Headings::Off,
            ),
        ]);
    }
    for (k, help) in [
        ("library.lists", "songs, albums, audiobooks, genres"),
        ("library.row", "cover dots"),
    ] {
        out.push(Key {
            help: Some(help),
            ..key(k, "parts", "text", Def::None)
        });
    }
    for (k, words, on) in NP_KEYS {
        out.push(Key {
            options: words.to_vec(),
            ..key(
                k,
                "now_playing",
                "choice",
                Def::Text(words[usize::from(on)].into()),
            )
        });
    }
    for k in crate::sizes::Sizes::keys() {
        let kind = if k.field.whole { "whole" } else { "number" };
        let n = limits(
            key(&k.key, "sizes", kind, Def::Num(k.default)),
            k.field.lo,
            k.field.hi,
        );
        out.push(n);
    }
    // Which layout keys take `none`: the ones the parser accepts it for.
    let layout = |k: String, help| Key {
        help: Some(help),
        none: Sizes::default()
            .set_layout(k.strip_prefix("layout.").unwrap_or(&k), "none")
            .is_ok(),
        ..key(&k, "layout", "layout", Def::None)
    };
    // `all`: the three columns at once.
    for size in ["all", "big", "crop", "huge"] {
        for (slot, help) in (NP_SLOTS.into_iter().chain(NP_BUTTONS))
            .chain(own_lines())
            .chain(scene_lines())
        {
            out.push(layout(format!("layout.{size}.{slot}"), help));
        }
    }
    for size in ["big", "huge"] {
        for (slot, help) in OTHER_SLOTS.into_iter().chain([PLACES_LIST]) {
            out.push(layout(format!("layout.{size}.{slot}"), help));
        }
        for (slot, help) in own_lines() {
            out.push(layout(format!("layout.{size}.lock.{slot}"), help));
        }
    }
    out
}

/// The lines of a theme's own words, boxes, seek bars and signs: the same ones everywhere.
fn own_lines() -> impl Iterator<Item = (&'static str, &'static str)> {
    let texts = crate::decor::TEXTS.map(|s| (s, "24,52 w240 size 24 align left \"Side A\""));
    let boxes = crate::decor::BOXES.map(|s| (s, "0,44 480x42 fill colour panel"));
    let bars = crate::decor::BARS.map(|s| (s, "24,736 432x24 colour accent"));
    let icons = crate::decor::ICONS.map(|s| (s, "24,60 size 32 heart colour accent"));
    (texts.into_iter().chain(boxes)).chain(bars.into_iter().chain(icons))
}

/// The lines of a theme's pictures and controls (`scene`): Now Playing only.
fn scene_lines() -> impl Iterator<Item = (&'static str, &'static str)> {
    use crate::scene::*;
    let pics = PIC_SLOTS.map(|s| (s, "0,44 480x300 disc colour dim"));
    let buttons = BUTTON_SLOTS.map(|s| (s, "0,0 266x480 do prev"));
    let sliders = SLIDER_SLOTS.map(|s| (s, "28,126 433x18 do seek"));
    let letters = LETTER_SLOTS.map(|s| (s, "84,45 w110 sheet art size 23 \"{played}\""));
    let one = [
        ("viz", "42,75 133x28 colours #29ce10"),
        ("list", "14,237 446x540 row 34 size 18"),
    ];
    (pics.into_iter().chain(buttons))
        .chain(sliders.into_iter().chain(letters))
        .chain(one)
}

fn num(v: f32) -> String {
    format!("{v}")
}

/// `all()` as keys.json.
pub fn json() -> String {
    use crate::json::json_str;
    let rows: Vec<String> = all()
        .iter()
        .map(|k| {
            let mut s = format!(
                "{{\"key\":{},\"group\":{},\"kind\":{},\"default\":{}",
                json_str(&k.key),
                json_str(k.group),
                json_str(k.kind),
                match &k.default {
                    Def::None => "null".into(),
                    Def::Text(t) => json_str(t),
                    Def::Num(n) => num(*n),
                }
            );
            for (name, v) in [("lo", k.lo), ("hi", k.hi)] {
                if let Some(v) = v {
                    s.push_str(&format!(",\"{name}\":{}", num(v)));
                }
            }
            if !k.options.is_empty() {
                let o: Vec<String> = k.options.iter().map(|o| json_str(o)).collect();
                s.push_str(&format!(",\"options\":[{}]", o.join(",")));
            }
            if let Some(h) = k.help {
                s.push_str(&format!(",\"help\":{}", json_str(h)));
            }
            if k.none {
                s.push_str(",\"none\":true");
            }
            if k.key.starts_with("picture.") || k.key == "sheet.art" {
                s.push_str(",\"file\":\"png\"");
            } else if k.key == "type.font.file" {
                s.push_str(",\"file\":\"font\"");
            }
            s + "}"
        })
        .collect();
    format!("[{}]", rows.join(",\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines that must stand beside `k` for the parser to take it: an accent comes with all six.
    fn with(k: &Key) -> String {
        let one = |k: &str, v: String| format!("{k} = {v}\n");
        if ACCENT_KEYS.contains(&k.key.as_str()) {
            let others = all()
                .into_iter()
                .filter(|o| ACCENT_KEYS.contains(&o.key.as_str()));
            return others.map(|o| one(&o.key, text_of(&o))).collect();
        }
        // A hard edge needs the colour it changes to.
        if let Some(mode) = k.key.strip_suffix(".bg.split") {
            return format!("{mode}.bg.to = #000000\n{}", one(&k.key, text_of(k)));
        }
        if let Some(sheet) = k.key.strip_suffix(".cells") {
            return format!("{sheet} = art.png\n{}", one(&k.key, text_of(k)));
        }
        if k.key.starts_with("skin.") {
            return format!("sheet.art = art.png\n{}", one(&k.key, text_of(k)));
        }
        one(&k.key, text_of(k))
    }

    fn text_of(k: &Key) -> String {
        match (&k.default, k.help) {
            (Def::Text(t), _) => t.clone(),
            (Def::Num(n), _) => num(*n),
            (Def::None, Some(h)) => h.to_string(),
            _ => panic!("{} has neither a default nor an example", k.key),
        }
    }

    #[test]
    fn every_key_is_accepted_with_its_default_or_its_example() {
        let mut bad = Vec::new();
        for k in all() {
            let head = if k.key == "format" {
                ""
            } else {
                "format = 2\n"
            };
            let body = format!("{head}{}", with(&k));
            // A layout line alone may crowd Cinder's own parts: that is the contract's say, not
            // the line's. What the line itself says is checked.
            let e = DataLook::parse_lenient("probe", &body).1;
            let e: Vec<_> = e
                .iter()
                .filter(|e| k.kind != "layout" || e.starts_with("line "))
                .collect();
            if !e.is_empty() {
                bad.push(format!("{}: {e:?}", k.key));
            }
        }
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    }

    #[test]
    fn every_key_the_shipped_themes_use_is_listed() {
        let known: Vec<String> = all().into_iter().map(|k| k.key).collect();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/themes");
        let mut missing = Vec::new();
        for e in std::fs::read_dir(root).unwrap().flatten() {
            let body = std::fs::read_to_string(e.path().join(look::FILE_NAME)).unwrap();
            for l in body.lines() {
                let k = l.split('=').next().unwrap_or("").trim();
                if !l.trim_start().starts_with('#')
                    && l.contains('=')
                    // A sheet's name is the theme's own.
                    && !k.starts_with("sheet.")
                    && !known.iter().any(|n| n == k)
                {
                    missing.push(format!("{}: {k}", e.file_name().to_string_lossy()));
                }
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn the_json_is_one_list_with_every_key_once() {
        let j = json();
        assert!(j.starts_with("[{\"key\":\"name\"") && j.ends_with("}]"));
        let mut names: Vec<String> = all().into_iter().map(|k| k.key).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n);
    }
}
