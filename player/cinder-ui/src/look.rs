//! Themes v2 (`docs/PLAN_v0.5.md`): a theme is a folder, `cinder_themes/<id>/theme.conf`, that sets
//! Cinder's look as data instead of Rust: colours (a palette by id, or inline), type, shape,
//! density, and one variant for each kit part. [`DataLook`] is the `style::Look` that draws it,
//! through the same boxes and hit tests every built-in style uses, so a theme cannot move a target.
//!
//! ```text
//! # theme.conf: the palette file's `key = value` syntax
//! name        = Ledger
//! format      = 2
//! author      = Ann Example   # shown under the name
//! about       = Ruled lines, no colour
//! version     = 1.2          # digits and dots; Flint offers a newer one
//! palette     = paper        # or day.bg = #…, night.ink = #…: the palette keys, inline
//! type.title  = 30 / 700     # px / weight
//! type.row    = 19 / 600
//! shape.radius = 6           # 0–24
//! shape.cover  = 0           # 0–24
//! density     = big          # compact | big | huge
//! row         = card         # rule | card | plain | mono
//! row.sel     = bar          # wash | bar | caret | ring
//! chip        = fill         # outline | fill | underline | bracket
//! switch      = pill         # square | pill | check
//! play        = ring         # disc | ring | square | text
//! rail        = thin         # line | thin | cells | edge (v0.5's seek bar; edge is a flush bar)
//! toolbar     = icons        # labels | icons | pill | caps | text (v0.5's Now Playing toolbar)
//! type.font   = sans         # sans | mono | serif | slab | narrow | clear | round | pixel: every text role in that family
//! type.font.file = Own.ttf  # a font in the theme's own folder, for every sans role (wins over type.font)
//! picture.frame = frame.png # a square PNG in the folder, at most 480, drawn over the cover on Now Playing
//! type.title.case = as-is    # as-is | upper: Now Playing's title and page headers
//! shape.line  = 1 solid      # 1 | 2, then solid | dashed: rules and hairlines
//! shape.sheet = 0            # 0–24: the top corners of a sheet
//! header      = plain        # plain | caps | center: a v0.5 page header's title
//! return      = slim         # mini | slim          (v0.5's return bar)
//! size.now_playing.huge.title_px = 40   # any number in v0.5's size tables (`sizes`)
//! layout.big.like = 400,498   # Now Playing's slots, in the canvas board's words (`np5::slots`)
//! shape.cover  = circle      # v2: a round cover (also a number 0–24)
//! day.bg.to    = #3a1f4d     # v2: the page fades from bg at the top to this at the bottom (night.bg.to too)
//! day.bg.split = 440         # v2: 0–800, a hard edge at that row instead of a fade
//! colour.title = accent      # v2: accent | ink | sub | #rrggbb, for title artist rail transport toolbar times
//! type.title.font = serif    # v2: a `type.font` word, for title artist times toolbar
//! type.title.size = 56       # v2: px (title 12–72, artist 12–40, times 12–32, toolbar 12–40)
//! picture.sticker.1 = a.png @ 56,50  # v2: PNG at most 192 px a side, panel coordinates; 1 to 4
//! picture.icon.play = play.png       # v2: PNG at most 96 px: play pause next prev shuffle repeat
//! layout.big.transport = column 400,420  # v2: the five controls stacked, top at y, centred on x
//! np.cover    = crop         # whole | crop: the theme's own; a listener may change these (`NP_KEYS`)
//! variation.of = big-art     # v2: a variation: that theme's lines with this file's over them (`vary`)
//! variation.name = Tidy      # its short name among the theme's variations
//! variation.group = Winamp   # in the base: the tile's name when it has variations
//! variation.whole = yes      # a complete theme that only shares the base's tile
//! ```
//!
//! Every key is optional and falls back to Cinder, so `themes/cinder/theme.conf` (all of Cinder's
//! values written out) draws exactly what the code does; a test holds it to that. A theme with any
//! problem is refused with every reason, never half-loaded. Slots for the other screens (lock,
//! Places, the return bar, list rows) and assets come later; their keys are refused until then
//! rather than silently ignored.

pub use files::{
    attach as attach_files, clear as clear_page, clear_np, Decode, Files, BACKGROUNDS,
};
pub use parts::{Ink, PartLook};

use crate::canvas::{Canvas, W};
use crate::kit::{self, Row, RowDress, CHIP_H, LEFT, RIGHT, SWITCH_H, SWITCH_W};
use crate::palette::Palette;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::{Theme, Tokens};
use crate::widgets::{fill_rect, fit, stroke_rect, sty};
use embedded_graphics::pixelcolor::Rgb888;
use std::sync::Arc;

pub mod bundle;
pub mod files;
pub mod import;
pub(crate) mod parts;
mod pattern;
pub(crate) mod shape;
pub mod skin;
mod vary;
mod wear;
pub use vary::{families, group_name, lay_in, lay_over, parse_in, short_name, Laid};
pub use wear::worn_text;

/// The folder themes are read from, next to the settings file.
pub const DIR_NAME: &str = "cinder_themes";
/// The file inside each theme folder.
pub const FILE_NAME: &str = "theme.conf";
/// A theme file is under a kilobyte; anything past this is not one.
pub const MAX_BYTES: u64 = 16 * 1024;
/// The most characters an `about =` line holds.
pub const MAX_ABOUT: usize = 120;
/// The only format this build reads.
pub const FORMAT: u32 = 2;
/// The limits of the two type roles' sizes, and of every `shape.` radius.
pub const TITLE_PX: (f32, f32) = (18.0, 40.0);
pub const ROW_PX: (f32, f32) = (16.0, 28.0);
pub const RADIUS_MAX: i32 = 24;

macro_rules! variants {
    ($(#[$m:meta])* $name:ident { $($v:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
        pub enum $name { #[default] $($v),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v),+];
            pub fn token(self) -> &'static str { match self { $($name::$v => $s),+ } }
            pub(crate) fn parse(s: &str) -> Option<Self> { Self::ALL.iter().copied().find(|v| v.token() == s) }
            pub(crate) fn words() -> String { Self::ALL.iter().map(|v| v.token()).collect::<Vec<_>>().join(" | ") }
        }
    };
}

pub(crate) use variants;

variants!(
    /// How much room the UI takes. Big is v0.5's default; Compact is v0.4's normal size.
    Density { Big = "big", Huge = "huge", Compact = "compact" }
);
variants!(
    /// A list row: `rule` a hairline under it, `card` a raised panel, `plain` nothing,
    /// `mono` the title in the mono face.
    RowV { Rule = "rule", Card = "card", Plain = "plain", Mono = "mono" }
);
variants!(
    /// The chosen row's mark.
    SelV { Wash = "wash", Bar = "bar", Caret = "caret", Ring = "ring" }
);
variants!(
    /// A chip.
    ChipV { Outline = "outline", Fill = "fill", Underline = "underline", Bracket = "bracket" }
);
variants!(
    /// A switch.
    SwitchV { Square = "square", Pill = "pill", Check = "check" }
);
variants!(
    /// Now Playing's play button (drawn from P2).
    PlayV { Disc = "disc", Ring = "ring", Square = "square", Text = "text" }
);
variants!(
    /// v0.5's seek bar: `line` an 8 px rail and a round thumb, `thin` a 3 px rail and an upright mark,
    /// `cells` 27 equal cells, `edge` a flush bar with no thumb.
    /// `wave` the played part as a wave, `ticks` a ruler's marks, `dots` a row of dots.
    RailV { Line = "line", Thin = "thin", Cells = "cells", Edge = "edge", Wave = "wave", Ticks = "ticks", Dots = "dots" }
);
variants!(
    /// v0.5's Now Playing toolbar: icons over words, icons alone, words in a round bar, words in
    /// capitals, or short bracketed words (`[LIB]`).
    ToolbarV { Labels = "labels", Icons = "icons", Pill = "pill", Caps = "caps", Text = "text" }
);
variants!(
    /// The cover's outline: square corners (rounded by `shape.cover = n`), or one of these. A small cover
    /// (a list row's) keeps corners, for a shape cut out of 64 px is no picture any more.
    ShapeV { Corners = "corners", Circle = "circle", Arch = "arch", Hexagon = "hexagon", Ticket = "ticket", Slant = "slant", Diamond = "diamond" }
);
variants!(
    /// What the cover on Now Playing and the lock is printed in: as it is, in greys, in the page's own two colours,
    /// or in dots.
    FilterV { None = "none", Mono = "mono", Duotone = "duotone", Halftone = "halftone" }
);
variants!(
    /// A faint pattern on the page, in the colour of its lines.
    PatternV { None = "none", Dots = "dots", Grid = "grid", Lines = "lines", Stars = "stars", Checks = "checks" }
);
variants!(
    /// Behind Now Playing's title: a shadow, the accent printed a little off, or an outline.
    EffectV { None = "none", Shadow = "shadow", Print = "print", Outline = "outline" }
);
variants!(
    /// The face of every text role.
    FontV {
        Sans = "sans",
        Mono = "mono",
        Serif = "serif",
        Slab = "slab",
        Narrow = "narrow",
        Clear = "clear",
        Round = "round",
        Pixel = "pixel"
    }
);
variants!(
    /// Now Playing's title and page headers: as written, or in capitals.
    CaseV { AsIs = "as-is", Upper = "upper" }
);
variants!(
    /// A v0.5 page header's title.
    HeaderV { Plain = "plain", Caps = "caps", Center = "center" }
);
variants!(
    /// v0.5's return bar: cover, title and artist, or a slimmer bar with the title alone.
    ReturnV { Mini = "mini", Slim = "slim" }
);

/// Now Playing's switches: a theme sets its own, and a listener may change each one for that
/// theme (Look ▸ Theme ▸ Adjust, owner 12-03). The key, its words for off and on, and Cinder's
/// own. Not `night.…`: that is the palette's night colours.
// ponytail: every theme offers all seven while Now Playing's geometry is shared (np5); a key to
// take one away comes with the layout slots (T4), when a theme can place its own cover.
pub const NP_KEYS: [(&str, [&str; 2], bool); 7] = [
    ("np.cover", ["whole", "crop"], false),
    ("np.count", ["off", "on"], false),
    ("np.tint", ["off", "on"], false),
    ("np.lyrics", ["off", "on"], false),
    ("hud", ["full", "minimal"], true),
    ("np.night_cover", ["small", "big"], false),
    ("np.night_next", ["off", "on"], false),
];

/// A loaded theme. `Default` is Cinder.
#[derive(Clone, Debug, PartialEq)]
pub struct DataLook {
    pub id: String,
    pub name: String,
    /// A palette by id (`palette =`), resolved by the app against the palettes it has.
    pub palette: Option<String>,
    /// Inline colours, already through the palette checks.
    pub colours: Option<Tokens>,
    pub title: (f32, Weight),
    pub row_type: (f32, Weight),
    pub radius: i32,
    pub cover_radius: i32,
    /// `shape.cover = circle` and the other words.
    pub cover_shape: ShapeV,
    /// `cover.filter`.
    pub filter: FilterV,
    /// `page.pattern`.
    pub pattern: PatternV,
    /// `type.title.effect`.
    pub effect: EffectV,
    /// `day.bg.to` and `night.bg.to`, as `0xRRGGBB` before night's dim.
    pub bg_to: [Option<u32>; 2],
    /// `day.bg.split` and `night.bg.split`: the row a hard edge sits at.
    pub bg_split: [Option<i32>; 2],
    /// Title, artist, rail, transport, toolbar, times (`parts::PARTS`).
    pub parts: [PartLook; 6],
    pub density: Density,
    /// `library.*`: how the Library page is arranged (`lib5::arrange`).
    pub library: crate::lib5::arrange::Choice,
    pub row: RowV,
    pub sel: SelV,
    pub chip: ChipV,
    pub switch: SwitchV,
    pub play: PlayV,
    pub rail: RailV,
    pub toolbar: ToolbarV,
    pub ret: ReturnV,
    pub font: FontV,
    pub title_case: CaseV,
    pub header: HeaderV,
    /// `shape.line`: width in px and whether it is dashed.
    pub line_w: i32,
    pub line_dashed: bool,
    pub sheet_radius: i32,
    pub author: Option<String>,
    pub about: Option<String>,
    pub version: Option<String>,
    /// The folder of the theme this is a variation of, and whether it takes nothing from it.
    pub of: Option<String>,
    pub whole: bool,
    /// Its `variation.name`, and a base's `variation.group`.
    pub variation: Option<String>,
    pub group: Option<String>,
    /// v0.5's size tables with this theme's numbers in them.
    pub sizes: crate::sizes::Sizes,
    /// Its own value of each of `NP_KEYS`, in that order: true is the second word.
    pub np: [bool; 7],
    /// The pictures and font it brings: the names here, the files once `read_folder` read them.
    pub files: Files,
    /// The pictures its parts are cut from (`sheet.`), and where a listener's skin or tape comes
    /// from (`art.from`).
    pub sheets: Vec<crate::scene::sheets::SheetDef>,
    pub art_from: crate::scene::sheets::ArtFrom,
    /// `skin.<part>`: its pictures on every page but Now Playing.
    pub skins: skin::Skins,
    /// What the contract found unusual (it loads anyway), one line each.
    pub warnings: Vec<String>,
    /// Every finding that belongs to one part, refused or warned, for an editor's outline.
    pub marks: Vec<crate::contract::Mark>,
}

impl Default for DataLook {
    fn default() -> Self {
        DataLook {
            id: "cinder".into(),
            name: "Cinder".into(),
            palette: None,
            colours: None,
            title: (crate::scale::TITLE, Weight::Bold),
            row_type: (crate::scale::ROW, Weight::SemiBold),
            radius: 0,
            cover_radius: 0,
            cover_shape: ShapeV::Corners,
            filter: FilterV::None,
            pattern: PatternV::None,
            effect: EffectV::None,
            bg_to: [None; 2],
            bg_split: [None; 2],
            parts: [PartLook::default(); 6],
            density: Density::Big,
            library: Default::default(),
            row: RowV::Rule,
            sel: SelV::Wash,
            chip: ChipV::Outline,
            switch: SwitchV::Square,
            play: PlayV::Disc,
            rail: RailV::Line,
            toolbar: ToolbarV::Icons,
            ret: ReturnV::Mini,
            font: FontV::Sans,
            title_case: CaseV::AsIs,
            header: HeaderV::Plain,
            line_w: 1,
            line_dashed: false,
            sheet_radius: 0,
            author: None,
            about: None,
            version: None,
            of: None,
            whole: false,
            variation: None,
            group: None,
            sizes: Default::default(),
            np: NP_KEYS.map(|k| k.2),
            files: Files::default(),
            sheets: Vec::new(),
            art_from: Default::default(),
            skins: Default::default(),
            warnings: Vec::new(),
            marks: Vec::new(),
        }
    }
}

pub(crate) fn weight(s: &str) -> Option<Weight> {
    Some(match s {
        "300" => Weight::Light,
        "400" => Weight::Regular,
        "600" => Weight::SemiBold,
        "700" => Weight::Bold,
        "800" => Weight::ExtraBold,
        _ => return None,
    })
}

/// `19 / 600`: a size in px within `lo..=hi` and a weight.
fn type_role(v: &str, lo: f32, hi: f32) -> Option<(f32, Weight)> {
    let (s, w) = v.split_once('/')?;
    let s: f32 = s.trim().parse().ok()?;
    ((lo..=hi).contains(&s)).then_some(())?;
    Some((s, weight(w.trim())?))
}

impl DataLook {
    /// Parse and check `theme.conf` from the folder `id`. Every problem is reported, as for
    /// palettes: a theme is fixed by copying it back and forth over USB.
    pub fn parse(id: &str, body: &str) -> Result<DataLook, Vec<String>> {
        match DataLook::parse_lenient(id, body) {
            (d, errs) if errs.is_empty() => Ok(d),
            (_, errs) => Err(errs),
        }
    }

    /// What `parse` reads, without refusing: the theme from every good line, and the problems.
    /// The editor draws a theme the player would turn away.
    pub fn parse_lenient(id: &str, body: &str) -> (DataLook, Vec<String>) {
        DataLook::parse_with(id, body, Vec::new())
    }

    /// The theme as its text says it, its pictures and font let go.
    pub fn undressed(mut self) -> DataLook {
        self.files = files::Files {
            names: self.files.names,
            sticker_at: self.files.sticker_at,
            ..Default::default()
        };
        self.sheets.iter_mut().for_each(|s| s.px = None);
        self
    }

    /// `parse_lenient` with `sheets` already in hand: a skin's or a tape's.
    fn parse_with(
        id: &str,
        body: &str,
        sheets: Vec<crate::scene::sheets::SheetDef>,
    ) -> (DataLook, Vec<String>) {
        let mut d = DataLook {
            id: id.to_string(),
            name: id.to_string(),
            sheets,
            ..Default::default()
        };
        let mut errs = Vec::new();
        if !crate::palette::valid_id(id) {
            errs.push(format!(
                "`{id}` cannot be a theme folder name: use lowercase letters, digits, - and _"
            ));
        }
        // One line per line of `body`, so the palette's checks count the file's own.
        let mut colours = vec![""; body.lines().count()];
        d.whole = vary::value(body, "variation.whole") == Some("yes");
        let mut seen: Vec<&str> = Vec::new();
        let mut format = None;
        // Layout lines go in after every size line, whatever their order in the file.
        let mut layout: Vec<(usize, &str, &str)> = Vec::new();
        // `type.<part>.size` lines go in after the layout lines: the part's own size wins.
        let mut sizes_set = false;
        // A variation read without its base: that, and nothing about the half that is missing.
        let mut alone = None;
        for (i, raw) in body.lines().enumerate() {
            if let Some((k, v)) = raw.split_once('=').filter(|l| l.0.trim() == "size.text") {
                if let Err(e) = d.sizes.shrink(uncomment(v).trim()) {
                    errs.push(format!("line {}: `{}` {e}", i + 1, k.trim()));
                }
            }
        }
        for (i, raw) in body.lines().enumerate() {
            let n = i + 1;
            // A comment is a line starting `#`, or ` # ` after a value (a colour is `#1a2b3c`).
            let line = raw.trim();
            let line = if line.starts_with('#') {
                ""
            } else {
                uncomment(line).trim()
            };
            if line.is_empty() {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                errs.push(format!("line {n}: expected `key = value`"));
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            if seen.contains(&k) {
                errs.push(format!("line {n}: `{k}` is set twice"));
                continue;
            }
            seen.push(k);
            if d.whole && v == "default" {
                errs.push(format!(
                    "line {n}: `{k} = default` takes a base's line away, and `variation.whole` takes none"
                ));
                continue;
            }
            let bad = |want: &str| format!("line {n}: `{k}` wants {want}, got `{v}`");
            macro_rules! pick {
                ($field:expr, $ty:ty) => {
                    match <$ty>::parse(v) {
                        Some(x) => $field = x,
                        None => errs.push(bad(&<$ty>::words())),
                    }
                };
            }
            match k {
                "name" | "variation.name" | "variation.group" => {
                    let len = v.chars().count();
                    if len == 0 || len > crate::palette::MAX_NAME || v.chars().any(char::is_control)
                    {
                        errs.push(bad(&format!(
                            "1 to {} characters",
                            crate::palette::MAX_NAME
                        )));
                    } else if k == "name" {
                        d.name = v.to_string();
                    } else if k == "variation.name" {
                        d.variation = Some(v.to_string());
                    } else {
                        d.group = Some(v.to_string());
                    }
                }
                // `vary` takes this line out once it has laid the base under the rest.
                "variation.of" if !d.whole => {
                    alone = Some(format!(
                        "line {n}: this is a variation of `{v}`: it is read with that theme, not alone"
                    ))
                }
                "variation.of" if crate::palette::valid_id(v) => d.of = Some(v.to_string()),
                "variation.of" => errs.push(bad("a theme's folder name")),
                "variation.whole" if v != "yes" => errs.push(bad("yes")),
                "variation.whole" if vary::value(body, "variation.of").is_none() => {
                    errs.push(format!("line {n}: `{k}` needs `variation.of`"))
                }
                "variation.whole" => {}
                "format" => format = Some(v.to_string()),
                "author" | "about" => {
                    let most = if k == "author" {
                        crate::palette::MAX_NAME
                    } else {
                        MAX_ABOUT
                    };
                    let len = v.chars().count();
                    if len == 0 || len > most || v.chars().any(char::is_control) {
                        errs.push(bad(&format!("1 to {most} characters")));
                    } else if k == "author" {
                        d.author = Some(v.to_string());
                    } else {
                        d.about = Some(v.to_string());
                    }
                }
                "version" => {
                    let ok = v.len() <= 16
                        && v.split('.')
                            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
                    if ok {
                        d.version = Some(v.to_string());
                    } else {
                        errs.push(bad("numbers and dots: `1.2`"));
                    }
                }
                "size.text" => {} // read first
                _ if k.starts_with("size.") => {
                    if let Err(e) = d.sizes.set(&k["size.".len()..], v) {
                        errs.push(format!("line {n}: `{k}` {e}"));
                    }
                }
                "palette" => d.palette = Some(v.to_string()),
                "type.title" => match type_role(v, TITLE_PX.0, TITLE_PX.1) {
                    Some(r) => d.title = r,
                    None => errs.push(bad("a size from 18 to 40 and a weight: `30 / 700`")),
                },
                "type.row" => match type_role(v, ROW_PX.0, ROW_PX.1) {
                    Some(r) => d.row_type = r,
                    None => errs.push(bad("a size from 16 to 28 and a weight: `19 / 600`")),
                },
                "type.font" => pick!(d.font, FontV),
                "type.title.case" => pick!(d.title_case, CaseV),
                "header" => pick!(d.header, HeaderV),
                "shape.line" => match v.split_once(' ').map(|(w, s)| (w.trim(), s.trim())) {
                    Some((w @ ("1" | "2"), s @ ("solid" | "dashed"))) => {
                        d.line_w = if w == "1" { 1 } else { 2 };
                        d.line_dashed = s == "dashed";
                    }
                    _ => errs.push(bad("a width 1 or 2 and solid or dashed: `1 dashed`")),
                },
                "shape.sheet" => match v.parse::<i32>() {
                    Ok(r) if (0..=RADIUS_MAX).contains(&r) => d.sheet_radius = r,
                    _ => errs.push(bad("a whole number from 0 to 24")),
                },
                "shape.cover" if ShapeV::parse(v).is_some_and(|s| s != ShapeV::Corners) => {
                    d.cover_shape = ShapeV::parse(v).unwrap_or_default()
                }
                "cover.filter" => pick!(d.filter, FilterV),
                "page.pattern" => pick!(d.pattern, PatternV),
                "type.title.effect" => pick!(d.effect, EffectV),
                "shape.radius" | "shape.cover" => match v.parse::<i32>() {
                    Ok(r) if (0..=RADIUS_MAX).contains(&r) => {
                        *if k == "shape.radius" {
                            &mut d.radius
                        } else {
                            &mut d.cover_radius
                        } = r
                    }
                    _ if k == "shape.cover" => {
                        errs.push(bad(&format!(
                            "a whole number from 0 to 24, or {}",
                            ShapeV::words().replace("corners | ", "")
                        )))
                    }
                    _ => errs.push(bad("a whole number from 0 to 24")),
                },
                "density" => pick!(d.density, Density),
                "library.row" => {
                    if let Err(e) = crate::rows5::parts(&mut d.sizes.rows, v) {
                        errs.push(bad(&e));
                    }
                }
                _ if k.starts_with("library.") => {
                    if let Err(e) = d.library.set(&k["library.".len()..], v) {
                        errs.push(format!("line {n}: `{k}` {e}, got `{v}`"));
                    }
                }
                "row" => pick!(d.row, RowV),
                "row.sel" => pick!(d.sel, SelV),
                "chip" => pick!(d.chip, ChipV),
                "switch" => pick!(d.switch, SwitchV),
                "play" => pick!(d.play, PlayV),
                "rail" => pick!(d.rail, RailV),
                "toolbar" => pick!(d.toolbar, ToolbarV),
                "return" => pick!(d.ret, ReturnV),
                _ if NP_KEYS.iter().any(|e| e.0 == k) => {
                    let i = NP_KEYS.iter().position(|e| e.0 == k).unwrap_or(0);
                    let words = NP_KEYS[i].1;
                    match words.iter().position(|w| *w == v) {
                        Some(j) => d.np[i] = j == 1,
                        None => errs.push(bad(&words.join(" | "))),
                    }
                }
                "day.bg.to" | "night.bg.to" => match crate::palette::parse_colour(v) {
                    Some(c) => d.bg_to[usize::from(k.starts_with('n'))] = Some(c),
                    None => errs.push(bad("a colour: `#3a1f4d`")),
                },
                "day.bg.split" | "night.bg.split" => match v.parse::<i32>() {
                    Ok(y) if (0..=crate::canvas::H as i32).contains(&y) => {
                        d.bg_split[usize::from(k.starts_with('n'))] = Some(y)
                    }
                    _ => errs.push(bad("a row from 0 to 800")),
                },
                _ if k.starts_with("colour.") => {
                    if let Err(e) = parts::set_colour(&mut d, &k["colour.".len()..], v) {
                        errs.push(format!("line {n}: `{k}` {e}, got `{v}`"));
                    }
                }
                _ if k.starts_with("type.")
                    && k.split('.').count() == 3
                    && parts::TYPED.iter().any(|t| k.starts_with(&format!("type.{}.", t.0)))
                    && matches!(k.rsplit('.').next(), Some("font" | "size")) =>
                {
                    let part = k.split('.').nth(1).unwrap_or("");
                    let what = k.rsplit('.').next().unwrap_or("");
                    sizes_set |= what == "size";
                    if let Some(Err(e)) = parts::set_type(&mut d, part, what, v) {
                        errs.push(format!("line {n}: `{k}` {e}, got `{v}`"));
                    }
                }
                "np.bar" => match v {
                    "show" | "hide" => d.sizes.bar_hidden = v == "hide",
                    _ => errs.push(bad("show | hide")),
                },
                "np.turn" => match v {
                    "none" | "left" => d.sizes.turned = v == "left",
                    _ => errs.push(bad("none | left")),
                },
                "art.from" => match crate::scene::sheets::ArtFrom::parse(v) {
                    Some(a) => d.art_from = a,
                    None => errs.push(bad("none | wsz | tape")),
                },
                _ if k.starts_with("sheet.") => {
                    if let Err(e) = crate::scene::sheets::key(&mut d.sheets, &k["sheet.".len()..], v) {
                        errs.push(format!("line {n}: `{k}` {e}, got `{v}`"));
                    }
                }
                _ if k.starts_with("skin.") => {
                    if let Err(e) = skin::set(&mut d.skins, &k["skin.".len()..], v, n) {
                        errs.push(format!("line {n}: `{k}` {e}, got `{v}`"));
                    }
                }
                _ if k.starts_with("day.") || k.starts_with("night.") => colours[i] = line,
                _ if k.starts_with("layout.") => layout.push((n, k, v)),
                _ if !files::BACKGROUNDS && k.starts_with("picture.background") => errs.push(format!(
                    "line {n}: `{k}` is not supported by this version of Cinder yet: a full-screen picture draws too slowly"
                )),
                _ if files::KEYS.contains(&k) => {
                    if let Err(w) = files::set(&mut d, k, v) {
                        errs.push(bad(&w));
                    }
                }
                _ if k.starts_with("asset.") || k == "icons" || k == "type.sans" => errs.push(
                    format!("line {n}: `{k}` is not supported by this version of Cinder yet"),
                ),
                _ => errs.push(format!("line {n}: unknown key `{k}`")),
            }
        }
        // A line for one size wins over `all`, whichever comes first.
        layout.sort_by_key(|(_, k, _)| !k.starts_with("layout.all."));
        for (n, k, v) in layout {
            match d.sizes.set_layout(&k["layout.".len()..], v) {
                Ok(true) => {}
                Ok(false) => errs.push(format!(
                    "line {n}: `{k}` is not supported by this version of Cinder yet"
                )),
                Err(e) => errs.push(format!("line {n}: `{k}` {e}, got `{v}`")),
            }
        }
        if sizes_set {
            parts::apply_sizes(&mut d);
        }
        for (m, mode) in ["day", "night"].into_iter().enumerate() {
            if d.bg_split[m].is_some() && d.bg_to[m].is_none() {
                errs.push(format!("`{mode}.bg.split` needs `{mode}.bg.to`"));
            }
        }
        if d.files.names[1].is_some() && d.files.names[0].is_none() {
            errs.push("`picture.background.night` needs `picture.background` too".into());
        }
        match format.as_deref() {
            Some(f) if f == FORMAT.to_string() => {}
            Some(f) => errs.push(format!("`format = {f}`: this Cinder reads format {FORMAT}")),
            None => errs.push(format!("`format = {FORMAT}` is missing")),
        }
        if colours.iter().any(|l| !l.is_empty()) {
            if d.palette.is_some() {
                errs.push("set `palette` or inline colours, not both".into());
            }
            // The palette parser and its readability rules, unchanged. Its id is never shown.
            let (p, e) = Palette::parse_lenient("theme", &colours.join("\n"));
            d.colours = Some(p.tokens);
            errs.extend(e.into_iter().map(|e| format!("colours: {e}")));
        }
        errs.extend(d.fade_problems());
        errs.extend(crate::scene::sheets::undefined(&d.sheets, &d.sizes.scene));
        errs.extend(crate::scene::sheets::check(&d.sheets, &d.sizes.scene));
        errs.extend(skin::undefined(&d.skins, &d.sheets));
        errs.extend(skin::check(&d.skins, &d.sheets));
        // The contract (T4): the numbers must still make a usable player.
        let found = crate::contract::report(&d.sizes);
        errs.extend(found.problems());
        d.warnings = found.warnings();
        d.marks = found.marks;
        if let Some(why) = alone {
            (errs, d.warnings) = (vec![why], Vec::new());
        }
        (d, errs)
    }

    /// Words lie on the foot of the page too, so a fade's other end has to let them be read as well.
    /// A hard split is left alone: there a theme places its parts by the side they suit.
    fn fade_problems(&self) -> Vec<String> {
        if self.bg_to == [None; 2] {
            return Vec::new();
        }
        let own = self.own_tokens(&crate::palette::builtins()).0;
        let mut out = Vec::new();
        for (m, mode) in ["day", "night"].into_iter().enumerate() {
            let (Some(to), None) = (self.bg_to[m], self.bg_split[m]) else {
                continue;
            };
            let t = Tokens::theme(&own, m == 1, crate::theme::Accent::Amber);
            let foot = crate::theme::rgb(to);
            let f = [crate::palette::DAY, crate::palette::NIGHT][m];
            for (what, ink, need) in [("ink", t.ink, f.ink), ("dim", t.dim, f.dim)] {
                let got = crate::palette::contrast(ink, foot);
                if got < need {
                    out.push(format!(
                        "colours: {mode}.{what} on {mode}.bg.to: contrast {got:.2}, needs at least {need:.2}"
                    ));
                }
            }
        }
        out
    }

    /// Whether a `type.font` face this theme draws from is not on the player, so Sans stands in.
    pub fn font_missing(&self) -> bool {
        // Its own font file, when it has one, is every Sans role's: `type.font` is then not drawn.
        let whole = self.files.font.is_none().then_some(self.font);
        let parts = self.parts.iter().filter_map(|p| p.font);
        parts.chain(whole).any(crate::text::theme_font_missing)
    }

    /// The colours a theme brings: its own, or its palette's among `palettes`. Cinder's when it
    /// has neither, and the palette's id when that one is not there.
    pub fn own_tokens(&self, palettes: &[Palette]) -> (Tokens, Option<String>) {
        match (&self.colours, self.palette.as_deref()) {
            (Some(c), _) => (*c, None),
            (None, Some(id)) if id != crate::palette::BUILTIN_ID => {
                match palettes.iter().find(|p| p.id == id) {
                    Some(p) => (p.tokens, None),
                    None => (crate::theme::CINDER, Some(id.to_string())),
                }
            }
            _ => (crate::theme::CINDER, None),
        }
    }
}

// ── The active theme ────────────────────────────────────────────────────────────────────────

/// The active look in two halves. `text` is all of it but its pictures and font: a few KB, kept for
/// good, so what draws can borrow from it without a lock. `worn` is the whole of it, and the next look
/// takes its place: the pictures go with the last frame that uses them.
#[derive(Clone, Default)]
struct Active {
    text: Option<&'static DataLook>,
    worn: Option<Arc<DataLook>>,
}

#[cfg(not(test))]
static TEXT: std::sync::atomic::AtomicPtr<DataLook> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
#[cfg(not(test))]
static WORN: std::sync::Mutex<Option<Arc<DataLook>>> = std::sync::Mutex::new(None);

// Each test has its own (they run a thread each): one that puts a theme on moved the buttons under
// the test beside it (CI, 12-24).
#[cfg(test)]
thread_local!(static MINE: std::cell::RefCell<Active> = const { std::cell::RefCell::new(Active { text: None, worn: None }) });

#[cfg(not(test))]
impl Active {
    fn text() -> Option<&'static DataLook> {
        // SAFETY: only `put` stores: null, or a leaked Box that is never freed.
        unsafe { TEXT.load(std::sync::atomic::Ordering::Acquire).as_ref() }
    }
    fn worn() -> Option<Arc<DataLook>> {
        WORN.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn put(self) {
        let text = self
            .text
            .map_or(std::ptr::null_mut(), |t| std::ptr::from_ref(t).cast_mut());
        let was = std::mem::replace(
            &mut *WORN.lock().unwrap_or_else(|e| e.into_inner()),
            self.worn,
        );
        TEXT.store(text, std::sync::atomic::Ordering::Release);
        drop(was);
    }
}

#[cfg(test)]
impl Active {
    fn text() -> Option<&'static DataLook> {
        MINE.with_borrow(|a| a.text)
    }
    fn worn() -> Option<Arc<DataLook>> {
        MINE.with_borrow(|a| a.worn.clone())
    }
    fn put(self) {
        MINE.set(self);
    }
}

/// Make `d` the look `Style::Data` draws with.
// ponytail: each switch leaks one look less its pictures (a few KB) so the fn-pointer dress can read
// it without a lock; fine for a theme picked by hand, an arena if themes ever change per frame.
pub fn set_active(d: DataLook) {
    let mut text = d.clone().undressed();
    text.files.own_font = d.files.font.is_some();
    Active {
        text: Some(Box::leak(Box::new(text))),
        worn: Some(Arc::new(d)),
    }
    .put();
    crate::np5::paint::forget();
}

/// [`set_active`] unless `d` already is: a caller that draws again and again (the editor) does not
/// leak a look each time.
pub fn set_active_if_new(d: &DataLook) {
    if *worn() != *d {
        set_active(d.clone());
    }
}

/// Run `f` with `d` active, and the look that was there before back after. Nothing is leaked when
/// `d` already is the active one.
pub fn with_active<R>(d: &DataLook, f: impl FnOnce() -> R) -> R {
    let before = Active {
        text: Active::text(),
        worn: Active::worn(),
    };
    set_active_if_new(d);
    let r = f();
    before.put();
    r
}

/// Cinder's look: the one in force when none was set.
fn cinder() -> &'static Arc<DataLook> {
    static CINDER: std::sync::OnceLock<Arc<DataLook>> = std::sync::OnceLock::new();
    CINDER.get_or_init(Arc::default)
}

/// The active theme, Cinder's when none was set. It has the names of its pictures and font, not the
/// pictures and font: those are [`worn`]'s.
pub fn active() -> &'static DataLook {
    Active::text().unwrap_or_else(|| cinder())
}

/// The active theme with its pictures and its font. Held for a frame, not kept.
pub fn worn() -> Arc<DataLook> {
    Active::worn().unwrap_or_else(|| cinder().clone())
}

// ── Shapes ──────────────────────────────────────────────────────────────────────────────────

/// `s` as the theme writes titles (`type.title.case`).
pub fn cased(s: &str) -> std::borrow::Cow<'_, str> {
    if active().title_case == CaseV::Upper {
        s.to_uppercase().into()
    } else {
        s.into()
    }
}

/// v0.5's weight of a row's name (`type.row`). The sizes are `size.*`: the px in the key is v0.4's.
pub fn row_weight() -> Weight {
    active().row_type.1
}

/// v0.5's weight of a title and a page's name (`type.title`). Cinder's 700 is drawn at the heaviest
/// there, so a theme that says 700 stands as Cinder does.
pub fn title_weight() -> Weight {
    match active().title.1 {
        Weight::Bold => Weight::ExtraBold,
        w => w,
    }
}

/// A box whose top corners are round (`r`), square below; `fill_rect` at `r == 0`.
pub fn fill_round_top(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, r: i32, col: Rgb888) {
    let r = r.min(w / 2).min(h);
    for dy in 0..r {
        let i = corner_inset(dy, h, r);
        fill_rect(c, x + i, y + dy, w - 2 * i, 1, col);
    }
    fill_rect(c, x, y + r.max(0), w, h - r.max(0), col);
}

/// Inset of row `dy` (0 at the top) of a `h`-tall box with corner radius `r`.
fn corner_inset(dy: i32, h: i32, r: i32) -> i32 {
    let d = if dy < r {
        r - dy
    } else if dy >= h - r {
        dy - (h - r) + 1
    } else {
        0
    };
    if d == 0 {
        return 0;
    }
    let rf = r as f32;
    let k = d as f32 - 0.5;
    (rf - (rf * rf - k * k).max(0.0).sqrt()).round() as i32
}

/// A filled box with round corners; square at `r == 0`, exactly `fill_rect`.
pub fn fill_round(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, r: i32, col: Rgb888) {
    let r = r.min(w / 2).min(h / 2);
    if r <= 0 {
        return fill_rect(c, x, y, w, h, col);
    }
    // The straight middle in one piece: a page of cards is drawn every frame.
    fill_rect(c, x, y + r, w, h - 2 * r, col);
    for dy in 0..r {
        let i = corner_inset(dy, h, r);
        fill_rect(c, x + i, y + dy, w - 2 * i, 1, col);
        fill_rect(c, x + i, y + h - 1 - dy, w - 2 * i, 1, col);
    }
}

/// A `weight`-px outline with round corners; square at `r == 0`, exactly `stroke_rect`.
pub fn stroke_round(
    c: &mut Canvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    r: i32,
    col: Rgb888,
    weight: i32,
) {
    let r = r.min(w / 2).min(h / 2);
    if r <= 0 {
        return stroke_rect(c, x, y, w, h, col, weight as u32);
    }
    // Centred on the edge like `stroke_rect`: a 2 px ring sits 1 px outside the box.
    let o = weight / 2;
    let (x, y, w, h, r) = (x - o, y - o, w + 2 * o, h + 2 * o, r + o);
    let (ir, ih) = ((r - weight).max(0), h - 2 * weight);
    // The straight sides in one piece each; the ends row by row.
    let end = r.max(weight).min(h / 2);
    let m = h - 2 * end;
    fill_rect(c, x, y + end, weight, m, col);
    fill_rect(c, x + w - weight, y + end, weight, m, col);
    for dy in (0..end).chain(end + m..h) {
        let o = corner_inset(dy, h, r);
        let idy = dy - weight;
        if idy < 0 || idy >= ih {
            fill_rect(c, x + o, y + dy, w - 2 * o, 1, col);
            continue;
        }
        let i = weight + if ir > 0 { corner_inset(idy, ih, ir) } else { 0 };
        fill_rect(c, x + o, y + dy, (i - o).max(1), 1, col);
        fill_rect(c, x + w - i, y + dy, (i - o).max(1), 1, col);
    }
}

// ── The dress ───────────────────────────────────────────────────────────────────────────────
// RowDress takes plain fns, so each reads the active theme for its numbers.

fn title_sans(t: &Theme, sel: bool) -> text::TextStyle {
    let (s, w) = active().row_type;
    sty(Family::Sans, w, s, if sel { t.acc } else { t.ink }, 0.0)
}
fn title_mono(t: &Theme, sel: bool) -> text::TextStyle {
    let (s, _) = active().row_type;
    sty(
        Family::Mono,
        Weight::Regular,
        s - 2.0,
        if sel { t.acc } else { t.ink },
        0.04,
    )
}
fn sel_bar(c: &mut Canvas, t: &Theme, _: &FontSet, y: i32, h: i32) {
    fill_rect(c, 0, y, 4, h, t.acc)
}
fn sel_caret(c: &mut Canvas, t: &Theme, f: &FontSet, y: i32, h: i32) {
    let st = sty(Family::Mono, Weight::Bold, 16.0, t.acc, 0.0);
    text::draw(c, f, 4.0, (y + h / 2 + 6) as f32, ">", &st);
}
fn sel_ring(c: &mut Canvas, t: &Theme, _: &FontSet, y: i32, h: i32) {
    stroke_round(
        c,
        LEFT - 12,
        y + 2,
        RIGHT - LEFT + 24,
        h - 4,
        active().radius,
        t.acc,
        2,
    )
}
fn no_rule(_: &mut Canvas, _: &Theme, _: i32) {}

impl crate::style::Look for DataLook {
    fn name(&self) -> &'static str {
        // Settings names themes from the folder list, not through Look.
        "Theme"
    }
    fn token(&self) -> &'static str {
        "theme"
    }
    fn about(&self) -> &'static str {
        ""
    }

    fn row(&self, c: &mut Canvas, t: &Theme, f: &FontSet, y: i32, h: i32, r: &Row) -> i32 {
        let base = &kit::CINDER_ROW;
        if self.row == RowV::Card {
            fill_round(
                c,
                LEFT - 12,
                y + 3,
                RIGHT - LEFT + 24,
                h - 6,
                self.radius,
                t.panel,
            );
        }
        let d = RowDress {
            title: if self.row == RowV::Mono {
                title_mono
            } else {
                title_sans
            },
            sub: base.sub,
            value: base.value,
            sel: match self.sel {
                SelV::Wash => base.sel,
                SelV::Bar => sel_bar,
                SelV::Caret => sel_caret,
                SelV::Ring => sel_ring,
            },
            rule: if self.row == RowV::Rule {
                base.rule
            } else {
                no_rule
            },
            open: base.open,
        };
        kit::row_dressed(c, t, f, y, h, r, &d)
    }

    fn switch(&self, c: &mut Canvas, t: &Theme, x: i32, y: i32, on: bool) {
        match self.switch {
            SwitchV::Square => kit::cinder_switch(c, t, x, y, on),
            SwitchV::Pill => {
                let col = if on { t.acc } else { t.ctrl() };
                if on {
                    fill_round(c, x, y, SWITCH_W, SWITCH_H, SWITCH_H / 2, col);
                } else {
                    stroke_round(c, x, y, SWITCH_W, SWITCH_H, SWITCH_H / 2, col, 1);
                }
                let k = 16;
                let kx = if on { x + SWITCH_W - 3 - k } else { x + 3 };
                fill_round(
                    c,
                    kx,
                    y + 3,
                    k,
                    k,
                    k / 2,
                    if on { t.acc_ink } else { t.dim },
                );
            }
            SwitchV::Check => {
                let s = SWITCH_H;
                let bx = x + SWITCH_W - s;
                if on {
                    fill_round(c, bx, y, s, s, self.radius.min(4), t.acc);
                    fill_rect(c, bx + 7, y + 7, s - 14, s - 14, t.acc_ink);
                } else {
                    stroke_round(c, bx, y, s, s, self.radius.min(4), t.ctrl(), 1);
                }
            }
        }
    }

    fn chips(
        &self,
        c: &mut Canvas,
        t: &Theme,
        f: &FontSet,
        y: i32,
        labels: &[&str],
        sel: Option<usize>,
        cols: usize,
    ) -> i32 {
        if self.chip == ChipV::Outline && self.radius == 0 {
            return kit::cinder_chips(c, t, f, y, labels, sel, cols);
        }
        let mono = self.chip == ChipV::Bracket;
        let fam = if mono { Family::Mono } else { Family::Sans };
        let size = kit::chip_text_size(
            f,
            labels,
            cols,
            fam,
            Weight::SemiBold,
            if mono { 32 } else { 16 },
        );
        let r = self.radius;
        for (i, l) in labels.iter().enumerate() {
            let l = crate::i18n::text(l);
            let (x, w) = kit::chip_span(i, cols);
            let on = sel == Some(i);
            let mut ink = t.ink;
            match self.chip {
                ChipV::Outline => {
                    if on {
                        fill_round(c, x, y, w, CHIP_H, r, t.row_sel);
                        stroke_round(c, x, y, w, CHIP_H, r, t.acc, 2);
                    } else {
                        stroke_round(c, x, y, w, CHIP_H, r, t.ctrl(), 1);
                    }
                }
                ChipV::Fill => {
                    fill_round(c, x, y, w, CHIP_H, r, if on { t.acc } else { t.panel });
                    if on {
                        ink = t.acc_ink;
                    }
                }
                ChipV::Underline => {
                    fill_rect(
                        c,
                        x,
                        y + CHIP_H - if on { 3 } else { 1 },
                        w,
                        if on { 3 } else { 1 },
                        if on { t.acc } else { t.line },
                    );
                    if !on {
                        ink = t.dim;
                    }
                }
                ChipV::Bracket => {
                    if !on {
                        ink = t.dim;
                    }
                }
            }
            let st = sty(fam, Weight::SemiBold, size, ink, 0.0);
            let s = fit(f, l, &st, (w - if mono { 32 } else { 16 }) as f32);
            let tw = text::measure(f, &s, &st);
            let tx = x as f32 + (w as f32 - tw) / 2.0;
            let base = (y + CHIP_H / 2 + 6) as f32;
            text::draw(c, f, tx, base, &s, &st);
            if mono && on {
                let b = sty(fam, Weight::SemiBold, size, t.acc, 0.0);
                text::draw(c, f, tx - text::measure(f, "[", &b) - 2.0, base, "[", &b);
                text::draw(c, f, tx + tw + 2.0, base, "]", &b);
            }
        }
        y + CHIP_H
    }

    fn primary_button(&self, c: &mut Canvas, t: &Theme, f: &FontSet, y: i32, label: &str) -> i32 {
        if self.radius == 0 {
            return kit::cinder_primary_button(c, t, f, y, label);
        }
        fill_round(c, LEFT, y, RIGHT - LEFT, kit::BUTTON_H, self.radius, t.acc);
        let st = sty(
            Family::Sans,
            Weight::Bold,
            crate::scale::ROW,
            t.acc_ink,
            0.0,
        );
        let s = fit(f, label, &st, (RIGHT - LEFT - 24) as f32);
        let tw = text::measure(f, &s, &st);
        text::draw(
            c,
            f,
            (W as f32 - tw) / 2.0,
            (y + kit::BUTTON_H / 2 + 7) as f32,
            &s,
            &st,
        );
        y + kit::BUTTON_H
    }
}

/// The kit parts a theme dresses, one of each state, the way screens draw them: the `--v5`
/// preview and the tests' reference sheet.
pub fn kit_preview(t: &Theme, f: &FontSet) -> Canvas {
    use crate::kit::Trail;
    let mut c = Canvas::new();
    c.fill(t.bg);
    let mut y = kit::section_label(&mut c, t, f, 56, "Playback", None);
    for r in [
        Row::new("Sleep timer").trail(Trail::Value("30 MIN")),
        Row::new("Atlas Hands")
            .sub("Benjamin Francis Leftwich")
            .sel(true),
        Row::new("Bluetooth").trail(Trail::Switch(true)),
        Row::new("Gapless").trail(Trail::Switch(false)),
        Row::new("Palette").trail(Trail::Open("CINDER")),
        Row::new("Home screen").trail(Trail::Tag("HOME")),
    ] {
        y = kit::row(&mut c, t, f, y, kit::ROW_H(), &r);
    }
    y = kit::section_label(&mut c, t, f, y + 8, "Sleep after", None);
    y = kit::chips(&mut c, t, f, y, &["15", "30", "45", "60"], Some(1));
    kit::primary_button(&mut c, t, f, y + 24, "Pair new device");
    c
}

/// Cinder's own theme, as the file that ships.
pub const CINDER_CONF: &str = include_str!("../themes/cinder/theme.conf");

/// The themes that ship inside Cinder, Cinder's first. The `--v5` previews draw the same files.
pub const BUILTIN: [(&str, &str); 7] = [
    ("cinder", CINDER_CONF),
    ("big-art", include_str!("../themes/big-art/theme.conf")),
    ("ledger", include_str!("../themes/ledger/theme.conf")),
    (
        "paper-soft",
        include_str!("../themes/paper-soft/theme.conf"),
    ),
    ("nocturne", include_str!("../themes/nocturne/theme.conf")),
    ("terminal", include_str!("../themes/terminal/theme.conf")),
    ("clock", include_str!("../themes/clock/theme.conf")),
];

/// How many themes are listed: the drive's folders first, then the bundle's. A variation counts as
/// one. Cinder's own are not counted.
pub const MAX_THEMES: usize = 128;

/// What a theme past [`MAX_THEMES`] is told.
pub fn one_too_many() -> String {
    format!("only the first {MAX_THEMES} themes are loaded")
}

pub fn builtins() -> Vec<DataLook> {
    BUILTIN
        .iter()
        .map(|(id, body)| DataLook::parse(id, body).expect("a built-in theme loads"))
        .collect()
}

/// A theme folder that did not load, and every reason.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub id: String,
    /// Its `name =` when that line could be read, else the folder's name.
    pub name: String,
    pub problems: Vec<String>,
}

/// `line` without its comment, ` # ` and what follows. In `"quotes"` a # is one of the words.
fn uncomment(line: &str) -> &str {
    let cut = |from: usize| line[from..].find(" # ").map(|i| from + i);
    let open = line.find('"');
    let shut = open.and_then(|a| line[a + 1..].find('"').map(|b| a + 1 + b));
    let at = match (cut(0), open, shut) {
        (Some(i), Some(a), Some(b)) if a < i && i < b => cut(b),
        (i, ..) => i,
    };
    at.map_or(line, |i| &line[..i])
}

/// What the theme folder holds, as (folder name, its `theme.conf` or why it could not be read),
/// in any order: the ones that load, by id, and the ones that do not.
pub fn load_folder(dirs: Vec<(String, Result<String, String>)>) -> (Vec<DataLook>, Vec<Refused>) {
    let mut dirs = dirs;
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    let (mut ok, mut bad) = (Vec::new(), Vec::new());
    for (id, body) in &dirs {
        let id = id.clone();
        let name = body
            .as_ref()
            .ok()
            .and_then(|b| vary::value(b, "name"))
            .filter(|n| !n.is_empty())
            .map_or_else(|| id.clone(), str::to_string);
        let problems = if BUILTIN.iter().any(|(b, _)| *b == id) {
            vec![format!("`{id}` is a built-in theme: rename the folder")]
        } else if ok.len() == MAX_THEMES {
            vec![one_too_many()]
        } else {
            match (body.as_ref()).map_err(|e| vec![format!("{FILE_NAME} could not be read ({e})")])
            {
                Ok(body) => match vary::parse_among(&id, body, &dirs) {
                    Ok(d) => {
                        ok.push(d);
                        continue;
                    }
                    Err(p) => p,
                },
                Err(p) => p,
            }
        };
        bad.push(Refused { id, name, problems });
    }
    let of = vary::bases(&ok);
    vary::orphans(&mut ok, &mut bad, &of);
    (ok, bad)
}

/// `path` is a file, not a link, of at most `max` bytes.
fn guard(path: &std::path::Path, max: u64) -> Result<(), String> {
    let m = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if m.file_type().is_symlink() {
        return Err("it is a link".into());
    }
    size_ok(m.len(), max)
}

fn size_ok(len: u64, max: u64) -> Result<(), String> {
    if len > max {
        return Err(format!("{len} bytes, far larger than it should be"));
    }
    Ok(())
}

/// A file read whole, refused when it is a link or larger than `max`.
pub fn read_small(path: &std::path::Path, max: u64) -> Result<String, String> {
    guard(path, max)?;
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

/// The theme folders in `dir` (a folder that is missing is empty), read as the player reads them:
/// the files a theme names are read with `decode` and checked against the colours it resolves to
/// among `palettes`.
pub fn read_folder(
    dir: &std::path::Path,
    palettes: &[Palette],
    decode: Decode,
) -> (Vec<DataLook>, Vec<Refused>) {
    read_each(dir, palettes, decode, |d| d)
}

/// [`read_folder`], with each theme's pictures and font let go as soon as they have been checked, so
/// a drive full of picture themes costs one theme's room at a time.
pub fn list_folder(
    dir: &std::path::Path,
    palettes: &[Palette],
    decode: Decode,
) -> (Vec<DataLook>, Vec<Refused>) {
    read_each(dir, palettes, decode, DataLook::undressed)
}

/// Theme folder `id` of `dir` alone, as [`list_folder`] lists it. None: there is no such folder.
pub fn list_one(
    dir: &std::path::Path,
    id: &str,
    palettes: &[Palette],
    decode: Decode,
) -> Option<Result<DataLook, Vec<String>>> {
    let body = vary::on_drive(dir, id)?;
    Some(body.map_err(|e| vec![e]).and_then(|body| {
        let mut d = vary::parse_in(id, &body, Some(dir))?;
        let problems = files::attach(&mut d, &dir.join(id), decode, palettes);
        problems.is_empty().then(|| d.undressed()).ok_or(problems)
    }))
}

fn read_each(
    dir: &std::path::Path,
    palettes: &[Palette],
    decode: Decode,
    keep: fn(DataLook) -> DataLook,
) -> (Vec<DataLook>, Vec<Refused>) {
    let dirs = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            let ty = e.file_type().ok()?;
            if id.starts_with('.') || !(ty.is_dir() || ty.is_symlink()) {
                return None;
            }
            let body = if ty.is_symlink() {
                Err("the folder is a link".to_string())
            } else {
                read_small(&e.path().join(FILE_NAME), MAX_BYTES)
            };
            Some((id, body))
        })
        .collect();
    let (ok, mut bad) = load_folder(dirs);
    let of = vary::bases(&ok);
    let mut ok: Vec<DataLook> = ok
        .into_iter()
        .filter_map(|mut d| {
            let at = dir.join(&d.id);
            let problems = files::attach(&mut d, &at, decode, palettes);
            if problems.is_empty() {
                return Some(keep(d));
            }
            bad.push(Refused {
                id: d.id,
                name: d.name,
                problems,
            });
            None
        })
        .collect();
    vary::orphans(&mut ok, &mut bad, &of);
    (ok, bad)
}

/// `verdicts.tsv` beside the themes: each folder and the player's verdict, one line per problem,
/// for Flint to show. The palettes' format (`contracts/palettes/verdicts.tsv`).
pub fn verdicts(ok: &[DataLook], bad: &[Refused]) -> String {
    let mut lines: Vec<(String, String)> = Vec::new();
    for d in ok {
        lines.push((d.id.clone(), "ok".into()));
        lines.extend(
            d.warnings
                .iter()
                .map(|w| (d.id.clone(), format!("warning: {w}"))),
        );
    }
    for r in bad {
        lines.extend(r.problems.iter().map(|p| (r.id.clone(), p.clone())));
    }
    lines.sort_by(|a, b| a.0.cmp(&b.0));
    let mut s = String::from(
        "# Written by the player: each theme folder and its verdict, one line per problem.\n",
    );
    for (id, v) in lines {
        s.push_str(&format!("{id}\t{v}\n"));
    }
    s
}

#[cfg(test)]
pub(crate) mod tests;
