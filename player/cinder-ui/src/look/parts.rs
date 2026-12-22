//! A theme's own ink, face and size for one Now Playing part (`colour.<part>`,
//! `type.<part>.font`, `type.<part>.size`) and the colours the page fades between
//! (`day.bg.to`, `night.bg.split`). Read with the rest of `theme.conf`; drawn by `np5::paint` and
//! `look::clear`.

use super::{DataLook, FontV};
use crate::theme::Theme;
use embedded_graphics::pixelcolor::Rgb888;

/// The parts `colour.` names, in the order `DataLook::parts` holds them.
pub const PARTS: [&str; 6] = ["title", "artist", "rail", "transport", "toolbar", "times"];
/// The parts that also take a face and a size, and the sizes they take.
pub const TYPED: [(&str, f32, f32); 4] = [
    ("title", 12.0, 72.0),
    ("artist", 12.0, 40.0),
    ("times", 12.0, 32.0),
    ("toolbar", 12.0, 40.0),
];
pub const T_TITLE: usize = 0;
pub const T_ARTIST: usize = 1;
pub const T_RAIL: usize = 2;
pub const T_TRANSPORT: usize = 3;
pub const T_TOOLBAR: usize = 4;
pub const T_TIMES: usize = 5;

/// `colour.<part>`: one of the page's inks, or a colour of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ink {
    Accent,
    Ink,
    Sub,
    Hex(u32),
    /// The three a theme's own words and boxes (`decor`) take besides.
    Panel,
    Line,
    Page,
}

impl Ink {
    /// What [`Ink::any`] takes.
    pub const WORDS: &'static str = "accent | ink | sub | panel | line | bg | #rrggbb";

    pub fn any(v: &str) -> Option<Ink> {
        Some(match v {
            "panel" => Ink::Panel,
            "line" => Ink::Line,
            "bg" => Ink::Page,
            _ => return Ink::parse(v),
        })
    }

    /// As a line writes it.
    pub fn word(self) -> String {
        match self {
            Ink::Accent => "accent".into(),
            Ink::Ink => "ink".into(),
            Ink::Sub => "sub".into(),
            Ink::Panel => "panel".into(),
            Ink::Line => "line".into(),
            Ink::Page => "bg".into(),
            Ink::Hex(c) => format!("#{c:06x}"),
        }
    }

    pub fn parse(v: &str) -> Option<Ink> {
        Some(match v {
            "accent" => Ink::Accent,
            "ink" => Ink::Ink,
            "sub" => Ink::Sub,
            _ => Ink::Hex(crate::palette::parse_colour(v.strip_prefix('#')?)?),
        })
    }

    /// As `t` shows it: a colour of the theme's own is dimmed at night like the palette's.
    pub fn on(self, t: &Theme) -> Rgb888 {
        match self {
            Ink::Accent => t.acc,
            Ink::Ink => t.ink,
            Ink::Sub => t.dim,
            Ink::Panel => t.panel,
            Ink::Line => t.line,
            Ink::Page => t.bg,
            Ink::Hex(c) => scaled(c, if t.night { Theme::NIGHT_DIM_PCT } else { 100 }),
        }
    }
}

/// `0xRRGGBB` scaled toward black by `pct`.
pub fn scaled(c: u32, pct: u32) -> Rgb888 {
    let ch = |s: u32| ((c >> s) & 255) * pct / 100;
    Rgb888::new(ch(16) as u8, ch(8) as u8, ch(0) as u8)
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct PartLook {
    pub ink: Option<Ink>,
    pub font: Option<FontV>,
    pub size: Option<f32>,
}

/// `colour.<part> = v`.
pub(super) fn set_colour(d: &mut DataLook, part: &str, v: &str) -> Result<(), String> {
    let i = PARTS
        .iter()
        .position(|p| *p == part)
        .ok_or_else(|| format!("has no part `{part}`: {}", PARTS.join(" | ")))?;
    d.parts[i].ink = Some(Ink::parse(v).ok_or("wants accent | ink | sub | #rrggbb")?);
    Ok(())
}

/// `type.<part>.font = v` or `type.<part>.size = v`; `None` when `part` takes neither. A size is
/// kept for after the layout lines (`size.now_playing`'s tables are set by then).
pub(super) fn set_type(
    d: &mut DataLook,
    part: &str,
    what: &str,
    v: &str,
) -> Option<Result<(), String>> {
    let (_, lo, hi) = *TYPED.iter().find(|t| t.0 == part)?;
    let i = PARTS.iter().position(|p| *p == part)?;
    Some(match what {
        "font" => FontV::parse(v)
            .map(|f| d.parts[i].font = Some(f))
            .ok_or_else(|| format!("wants {}", FontV::words())),
        "size" => match v.parse::<f32>() {
            Ok(s) if (lo..=hi).contains(&s) => {
                d.parts[i].size = Some(s);
                Ok(())
            }
            _ => Err(format!("wants a size from {lo} to {hi}")),
        },
        _ => return None,
    })
}

/// Put the sizes `type.<part>.size` asked for in the size tables (the toolbar's is drawn from
/// `parts`): the title's line grows with it.
pub(super) fn apply_sizes(d: &mut DataLook) {
    use crate::slots::put;
    for g in d.sizes.now_playing.iter_mut() {
        for (i, field) in [
            (T_TITLE, "title_px"),
            (T_ARTIST, "artist_px"),
            (T_TIMES, "times_px"),
        ] {
            if let Some(s) = d.parts[i].size {
                let _ = put(g, field, s);
            }
        }
        if d.parts[T_TITLE].size.is_some() {
            let lh = g.title_lh.max(g.title_px.ceil() as i32 + 6);
            let _ = put(g, "title_lh", lh);
        }
    }
}

/// `day.bg.to` and `.split` in force for this page, if the theme fades.
pub fn fade(d: &DataLook, night: bool) -> Option<(u32, Option<i32>)> {
    let m = usize::from(night);
    d.bg_to[m].map(|to| (to, d.bg_split[m]))
}
