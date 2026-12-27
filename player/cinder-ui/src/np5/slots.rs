//! Layout slots (T4, the canvas "Layout files and the contract" board, owner 12-06): a theme moves
//! Now Playing's parts with one line each, in the board's own words:
//!
//! ```text
//! layout.big.page      = cover 432 @ 24,52  lyrics top-left   # or 480x404; lyrics none
//! layout.big.title     = 24,494 w368  align left  size 34
//! layout.big.like      = 400,498
//! layout.big.back      = 16,48                              # a back arrow; absent unless asked for
//! layout.big.rail      = 24,590 w432
//! layout.big.times     = split                              # remaining | none
//! layout.big.transport = 640  pitch 120  ends shuffle,repeat
//! layout.big.toolbar   = 724  places, library, upnext       # the buttons are a suggestion
//! layout.big.codec     = 40,462                             # the file's kind; `brackets` for Terminal's
//! layout.big.clock     = 0,52 480x250                       # the time and today, large (Clock)
//! layout.big.veil      = 0,424 480x116                      # the cover darkens under the title (Big Art)
//! layout.big.elapsed   = 18,240 456x122                     # the time played, largest (Ledger)
//! layout.big.facts     = 212,56 244x176                     # TITLE, ARTIST, ALBUM in place of the title
//! layout.big.extras    = 24,596 432x100                     # shuffle, like, repeat in a row; or `toolbar`
//! ```
//!
//! Any slot takes `none` (the part is deleted: no picture, no target), and so does each control:
//! `layout.big.transport.prev | play | next | shuffle | repeat = none` (`np5/none.rs`).
//!
//! `big`, `crop` and `huge` are the size table's columns. A line is resolved once, at load: its
//! heights go into [`Geo`] through the table's own limits, and what the table has no number for
//! (left edges, widths, the words) into [`Slots`]. Drawing and taps both read the result, and the
//! contract checks it, so a slot moves a part without its target drifting from what is drawn.
//! A part left out stays where Cinder puts it.
//!
//! Few limits on purpose (owner 12-06: "give people options, don't limit what they can do too
//! much"): any cover size, parts in any order, dead space allowed, the lyrics chip and the times
//! can go. The contract refuses only what makes the player hard to use. A toolbar list is the bar
//! a listener gets until they pick their own. Not yet: `spectrum` and `clock` pages (no visualiser
//! in v0.5 yet). The cover alone may run under the status bar (Big Art): its taps start below it.

use super::Geo;
use crate::canvas::{H, W};
use crate::slots::{at, put, width, within, Spot};

/// Which corner of the cover the lyrics chip sits on, or none.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Corner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Hidden,
}

/// The times under the rail.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Times {
    #[default]
    Split,
    /// Only the time left, at the rail's right end.
    Remaining,
    Hidden,
}

/// A box on the panel: x, y, w, h.
pub(crate) type Rect = (i32, i32, i32, i32);

/// Where shuffle, like and repeat go: in the transport row and beside the title (Cinder's), in a
/// row of their own, or at the toolbar's right end as icons.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Extras {
    #[default]
    Row,
    Band(Rect),
    Toolbar,
    /// `extras = none`: shuffle, like and repeat are gone wherever they were.
    Gone,
}

/// What a theme's slots set that the size table has no number for. `None` is Cinder's own.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Slots {
    /// The cover's left edge and width (its height is the table's `cover_h`).
    pub(crate) cover: Option<(i32, i32)>,
    pub(crate) lyrics: Corner,
    /// The title block's left edge and width.
    pub(crate) title: Option<(i32, i32)>,
    pub(crate) center: bool,
    /// The heart's top-left corner.
    pub(crate) like: Option<(i32, i32)>,
    /// The back arrow's top-left corner; none unless a theme asks.
    pub(crate) back: Option<(i32, i32)>,
    /// The seek bar's left edge and width.
    pub(crate) rail: Option<(i32, i32)>,
    pub(crate) times: Times,
    /// A theme placed the transport row: it takes taps in its own band.
    pub(crate) row: bool,
    /// `transport = column x,y`: the controls stacked, the first's top at y, centred on x.
    pub(crate) column: Option<(i32, i32)>,
    /// The transport's centres this far apart, about the screen's middle.
    pub(crate) pitch: Option<i32>,
    /// Repeat on the left, shuffle on the right.
    pub(crate) swap_ends: bool,
    /// The toolbar the theme suggests, until the listener picks one.
    pub(crate) tools: [Option<super::Tool>; 5],
    /// The file's kind on one line: where it starts, and Terminal's `// NOW PLAYING [ ]`.
    pub(crate) codec: Option<(i32, i32, bool)>,
    pub(crate) clock: Option<Rect>,
    pub(crate) veil: Option<Rect>,
    pub(crate) elapsed: Option<Rect>,
    /// TITLE, ARTIST and ALBUM, labelled: in place of the title block, and its tap.
    pub(crate) facts: Option<Rect>,
    pub(crate) extras: Extras,
    /// The parts a theme deleted (`none::PAGE`…): no picture and no target.
    pub(crate) gone: u16,
}

/// `0,52 480x250`: a box on the panel, at least 44 px each way.
fn boxed<'a>(w: &mut impl Iterator<Item = &'a str>, want: &str) -> Result<Rect, String> {
    let (x, y) = at(w.next(), want)?;
    let (bw, bh) = w
        .next()
        .and_then(|s| s.split_once('x'))
        .and_then(|(a, b)| Some((a.parse::<i32>().ok()?, b.parse::<i32>().ok()?)))
        .ok_or_else(|| format!("wants {want}"))?;
    let bw = within(bw, 44, W as i32 - x, "width")?;
    let bh = within(bh, 44, H as i32 - y, "height")?;
    Ok((x, y, bw, bh))
}

/// The key that says whether Night has its own small cover.
pub(crate) const NIGHT_COVER: &str = "np.night_cover";

/// `parts` as Night's small cover leaves them: Cinder places the cover and the title itself, so
/// they lead to the key that turns that off, and what it does not draw is not listed.
pub(crate) fn at_night(g: &Geo, s: &Slots, v: super::Shown, parts: Vec<Spot>) -> Vec<Spot> {
    let cinders = |slot, rect| Spot {
        slot,
        rect,
        value: "small".into(),
        edit: crate::slots::Edit::Style,
        ..Default::default()
    };
    let mut out = Vec::new();
    if !s.gone(super::none::PAGE) {
        out.push(cinders("page", super::cover_rect_of(g, s, v)));
    }
    if !s.gone(super::none::TITLE) {
        out.push(cinders("title", super::small_title(g, s, v)));
    }
    let drawn = |p: &Spot| {
        matches!(p.slot, "like" | "rail" | "times" | "toolbar") || p.slot.starts_with("transport")
    };
    out.extend(parts.into_iter().filter(drawn));
    out
}

/// Every part with a box that a slot places, with the line that puts it there. A part a theme
/// took away (times none, no heart) has no box and is left out.
pub(crate) fn lines(g: &Geo, s: &Slots, v: super::Shown) -> Vec<Spot> {
    use super::none;
    use super::{cover_rect_of, has_heart, heart_rect, rail_x, row, title_block_h, title_x};
    use super::{CODEC_H, CODEC_W};
    let part = |slot, rect, value| Spot {
        slot,
        rect,
        value,
        ..Default::default()
    };
    // A deleted part is listed too, so an editor can offer it back.
    let gone = |slot| Spot {
        slot,
        rect: (0, 0, 0, 0),
        value: "none".into(),
        ..Default::default()
    };
    let at = |(x, y, w, h): Rect| format!("{x},{y} {w}x{h}");
    let mut out = Vec::new();
    if s.gone(none::PAGE) {
        out.push(gone("page"));
    } else {
        let (x, y, w, h) = cover_rect_of(g, s, v);
        let size = if w == h {
            w.to_string()
        } else {
            format!("{w}x{h}")
        };
        let corner = match s.lyrics {
            Corner::TopLeft => "top-left",
            Corner::TopRight => "top-right",
            Corner::BottomLeft => "bottom-left",
            Corner::BottomRight => "bottom-right",
            Corner::Hidden => "none",
        };
        out.push(part(
            "page",
            (x, y, w, h),
            format!("cover {size} @ {x},{y} lyrics {corner}"),
        ));
    }
    if s.gone(none::TITLE) {
        out.push(gone("title"));
    } else if s.facts.is_none() {
        let (tx, tw) = title_x(g, s);
        let align = if s.center { "center" } else { "left" };
        out.push(part(
            "title",
            (tx, g.title_top, tw, title_block_h(g)),
            // No `size`: setting it re-fits the line height, and the box with it.
            format!("{tx},{} w{tw} align {align}", g.title_top),
        ));
    }
    if has_heart(s) {
        let r = heart_rect(g, s);
        out.push(part("like", r, format!("{},{}", r.0, r.1)));
    } else if s.gone(none::LIKE) {
        out.push(gone("like"));
    }
    out.push(s.back.map_or_else(
        || gone("back"),
        |(x, y)| part("back", super::back_chip_at(x, y), format!("{x},{y}")),
    ));
    if s.gone(none::RAIL) {
        out.push(gone("rail"));
    } else {
        let (rx, rw) = rail_x(s);
        let band = g.rail_bot - g.rail_top;
        out.push(part(
            "rail",
            (rx, g.rail_top, rw, band),
            format!("{rx},{} w{rw}", (g.rail_top + g.rail_bot) / 2),
        ));
    }
    if s.times == Times::Hidden {
        out.push(gone("times"));
    } else {
        let (rx, rw) = rail_x(s);
        let word = if s.times == Times::Split {
            "split"
        } else {
            "remaining"
        };
        let px = g.times_px as i32;
        out.push(part(
            "times",
            (rx, g.times_base - px, rw, px),
            format!("{word} {}", g.times_base),
        ));
    }
    let r = row(g, s);
    if r.is_empty() {
        out.push(gone("transport"));
    } else {
        let mut line = match s.column {
            Some((x, y)) => format!("column {x},{y}"),
            None => g.row_top.to_string(),
        };
        if let Some(p) = s.pitch {
            line += &format!(" pitch {p}");
        }
        line += if s.swap_ends {
            " ends repeat,shuffle"
        } else {
            " ends shuffle,repeat"
        };
        out.push(part("transport", super::transport_box(g, s), line));
    }
    if !s.gone(none::TRANSPORT) {
        for (slot, bit, _) in none::BUTTONS {
            if s.gone(bit) {
                out.push(gone(slot));
            }
        }
    }
    if s.gone(none::TOOLBAR) {
        out.push(gone("toolbar"));
    } else {
        let mut line = g.bar_top.to_string();
        if s.tools[0].is_some() {
            let words: Vec<&str> = s.tools.iter().flatten().map(|t| t.token()).collect();
            line += &format!(" {}", words.join(", "));
        }
        out.push(part(
            "toolbar",
            (0, g.bar_top, W as i32, H as i32 - g.bar_top),
            line,
        ));
    }
    match s.codec {
        Some((x, y, brackets)) => {
            let line = format!("{x},{y}{}", if brackets { " brackets" } else { "" });
            out.push(part(
                "codec",
                (x, y, CODEC_W.min(W as i32 - x), CODEC_H),
                line,
            ));
        }
        None => out.push(gone("codec")),
    }
    for (slot, r) in [
        ("clock", s.clock),
        ("veil", s.veil),
        ("elapsed", s.elapsed),
        ("facts", s.facts),
    ] {
        out.push(r.map_or_else(|| gone(slot), |r| part(slot, r, at(r))));
    }
    match s.extras {
        Extras::Band(r) => out.push(part("extras", r, at(r))),
        Extras::Gone => out.push(gone("extras")),
        _ => {}
    }
    out
}

/// Set slot `slot` from its line `v`. Every word is checked; nothing is set from a bad line.
pub fn set(g: &mut Geo, s: &mut Slots, slot: &str, v: &str) -> Result<(), String> {
    let (mut g2, mut s2) = (*g, *s);
    if v.trim() == "none" && super::none::delete(&mut s2, slot) {
        *s = s2;
        return Ok(());
    }
    if slot.contains('.') && super::none::takes(slot) {
        return Err("wants `none`: the one control is deleted, or it stays".into());
    }
    super::none::restore(&mut s2, slot);
    let words: Vec<&str> = v.split_whitespace().collect();
    let mut w = words.iter().copied();
    let extra = |rest: &mut dyn Iterator<Item = &str>| match rest.next() {
        Some(x) => Err(format!("does not know `{x}`")),
        None => Ok(()),
    };
    match slot {
        "page" => {
            const WANT: &str = "`cover 432 @ 24,52` or `cover 480x404 @ 0,44`, then \
                                `lyrics top-left` if you like";
            match w.next() {
                Some("cover") => {}
                Some("spectrum" | "clock") => {
                    return Err("pages other than `cover` are not supported yet".into())
                }
                _ => return Err(format!("wants {WANT}")),
            }
            // `432` is square; `480x404` a band of the cover.
            let size = w.next().unwrap_or("");
            let (cw, ch) = match size.split_once('x') {
                Some((a, b)) => (a.parse::<i32>().ok(), b.parse::<i32>().ok()),
                None => (size.parse().ok(), size.parse().ok()),
            };
            let (Some(cw), Some(ch)) = (cw, ch) else {
                return Err(format!("wants {WANT}"));
            };
            let cw = within(cw, 64, W as i32, "cover width")?;
            if w.next() != Some("@") {
                return Err(format!("wants {WANT}"));
            }
            let (x, y) = at(w.next(), WANT)?;
            if x + cw > W as i32 || y + ch > H as i32 {
                return Err(format!(
                    "a {cw} × {ch} cover at {x},{y} runs off the screen"
                ));
            }
            put(&mut g2, "cover_top", y)?;
            put(&mut g2, "cover_h", ch)?;
            s2.cover = Some((x, cw));
            while let Some(k) = w.next() {
                match (k, w.next()) {
                    ("lyrics", Some(c)) => {
                        s2.lyrics = match c {
                            "top-left" => Corner::TopLeft,
                            "top-right" => Corner::TopRight,
                            "bottom-left" => Corner::BottomLeft,
                            "bottom-right" => Corner::BottomRight,
                            "none" => Corner::Hidden,
                            _ => {
                                return Err("`lyrics` wants top-left | top-right | bottom-left | \
                                            bottom-right | none"
                                    .into())
                            }
                        }
                    }
                    _ => return Err(format!("does not know `{k}`")),
                }
            }
        }
        "title" => {
            const WANT: &str =
                "`24,494 w368`, then `align left | center` and `size 34` if you like";
            let (x, y) = at(w.next(), WANT)?;
            let tw = width(w.next(), x, WANT)?;
            put(&mut g2, "title_top", y)?;
            s2.title = Some((x, tw));
            while let Some(k) = w.next() {
                match (k, w.next()) {
                    ("align", Some("left")) => s2.center = false,
                    ("align", Some("center")) => s2.center = true,
                    ("align", _) => return Err("`align` wants left | center".into()),
                    ("size", Some(px)) => {
                        put(&mut g2, "title_px", px)?;
                        // A line at least as tall as the text.
                        let lh = g2.title_lh.max(g2.title_px.ceil() as i32 + 6);
                        put(&mut g2, "title_lh", lh)?;
                    }
                    _ => return Err(format!("does not know `{k}`")),
                }
            }
        }
        "like" => {
            let (x, y) = at(w.next(), "`400,498`: the heart's top-left corner")?;
            extra(&mut w)?;
            s2.like = Some((x, y));
        }
        "back" => {
            let (x, y) = at(w.next(), "`16,48`: the back arrow's top-left corner")?;
            extra(&mut w)?;
            s2.back = Some((x, y));
        }
        "rail" => {
            const WANT: &str = "`24,590 w432`: the bar's left end and middle, and its width";
            let (x, y) = at(w.next(), WANT)?;
            let rw = width(w.next(), x, WANT)?;
            extra(&mut w)?;
            // The grab band keeps its height about the new middle; the times follow it.
            let band = g2.rail_bot - g2.rail_top;
            let dy = y - band / 2 - g2.rail_top;
            let (top, bot, times) = (g2.rail_top + dy, g2.rail_bot + dy, g2.times_base + dy);
            put(&mut g2, "rail_top", top)?;
            put(&mut g2, "rail_bot", bot)?;
            put(&mut g2, "times_base", times)?;
            s2.rail = Some((x, rw));
        }
        "times" => {
            s2.times = match w.next() {
                Some("split") => Times::Split,
                Some("remaining") => Times::Remaining,
                Some("none") => Times::Hidden,
                _ => {
                    return Err(
                        "wants split | remaining | none, then the line's foot if you like".into(),
                    )
                }
            };
            // `remaining 380`: the line's foot, above the rail if a theme likes (Ledger).
            if let Some(y) = w.next() {
                let y: i32 = y
                    .parse()
                    .map_err(|_| format!("wants the line's foot as a number, got `{y}`"))?;
                put(&mut g2, "times_base", y)?;
            }
            extra(&mut w)?;
        }
        "codec" => {
            let (x, y) = at(w.next(), "`40,462`, then `brackets` if you like")?;
            let brackets = match w.next() {
                None => false,
                Some("brackets") => true,
                Some(x) => return Err(format!("does not know `{x}`")),
            };
            s2.codec = Some((x, y, brackets));
        }
        "clock" | "veil" | "elapsed" | "facts" => {
            let r = boxed(&mut w, "`x,y` and `WxH`: `0,52 480x250`")?;
            extra(&mut w)?;
            *match slot {
                "clock" => &mut s2.clock,
                "veil" => &mut s2.veil,
                "elapsed" => &mut s2.elapsed,
                _ => &mut s2.facts,
            } = Some(r);
        }
        "extras" => {
            s2.extras = match words.first() {
                Some(&"toolbar") => {
                    w.next();
                    Extras::Toolbar
                }
                Some(&"row") => {
                    w.next();
                    Extras::Row
                }
                _ => Extras::Band(boxed(&mut w, "`24,596 432x100`, `toolbar` or `row`")?),
            };
            extra(&mut w)?;
        }
        "transport" => {
            const WANT: &str = "`640`, then `pitch 120` and `ends shuffle,repeat` if you like, or \
                                `column 400,420`";
            let first = w.next().ok_or_else(|| format!("wants {WANT}"))?;
            let y: i32 = if first == "column" {
                let (x, y) = at(w.next(), WANT)?;
                s2.column = Some((x, y));
                y
            } else {
                s2.column = None;
                first.parse().map_err(|_| format!("wants {WANT}"))?
            };
            put(&mut g2, "row_top", y)?;
            s2.row = true;
            while let Some(k) = w.next() {
                match (k, w.next()) {
                    ("pitch", _) if s2.column.is_some() => {
                        return Err("`pitch` is for a row: a column has no pitch".into())
                    }
                    ("pitch", Some(p)) => {
                        let p = p.parse().map_err(|_| "`pitch` wants a whole number")?;
                        s2.pitch = Some(within(p, 1, 240, "pitch")?);
                    }
                    ("ends", Some("shuffle,repeat")) => s2.swap_ends = false,
                    ("ends", Some("repeat,shuffle")) => s2.swap_ends = true,
                    ("ends", _) => {
                        return Err("`ends` wants shuffle,repeat | repeat,shuffle".into())
                    }
                    _ => return Err(format!("does not know `{k}`")),
                }
            }
        }
        "toolbar" => {
            // Where it starts, its buttons, or both: `724 places, library, upnext`.
            let mut rest = v.trim();
            let num = rest.split_whitespace().next().unwrap_or("");
            if let Ok(y) = num.parse::<i32>() {
                put(&mut g2, "bar_top", y)?;
                rest = rest[num.len()..].trim();
            }
            if !rest.is_empty() {
                let mut tools = [None; 5];
                let words: Vec<&str> = rest.split(',').map(str::trim).collect();
                if !(2..=5).contains(&words.len()) {
                    return Err("wants 2 to 5 buttons, split by commas".into());
                }
                for (i, word) in words.iter().enumerate() {
                    let t = super::Tool::from_token(word).ok_or_else(|| {
                        let all: Vec<&str> = super::Tool::ALL.iter().map(|t| t.token()).collect();
                        format!("has no button `{word}`: {}", all.join(" | "))
                    })?;
                    if tools.contains(&Some(t)) {
                        return Err(format!("names `{word}` twice"));
                    }
                    tools[i] = Some(t);
                }
                s2.tools = tools;
            } else if num.parse::<i32>().is_err() {
                return Err("wants where the toolbar starts, its buttons, or both: \
                            `724 places, library, upnext`"
                    .into());
            }
        }
        _ => {
            return Err(format!(
                "has no slot `{slot}`: page | title | like | rail | times | transport | toolbar | \
                 codec | clock | veil | elapsed | facts | extras"
            ))
        }
    }
    (*g, *s) = (g2, s2);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn try_set(slot: &str, v: &str) -> Result<(Geo, Slots), String> {
        let (mut g, mut s) = (super::super::BIG, Slots::default());
        set(&mut g, &mut s, slot, v).map(|_| (g, s))
    }

    #[test]
    fn the_board_s_lines_resolve() {
        let (g, s) = try_set("page", "cover 432 @ 24,52  lyrics top-right").unwrap();
        assert_eq!(
            (g.cover_top, g.cover_h, s.cover),
            (52, 432, Some((24, 432)))
        );
        assert_eq!(s.lyrics, Corner::TopRight);
        let (g, s) = try_set("title", "24,494 w368  align center  size 34").unwrap();
        assert_eq!(
            (g.title_top, g.title_px, s.title, s.center),
            (494, 34.0, Some((24, 368)), true)
        );
        assert!(g.title_lh >= 40);
        let (g, s) = try_set("rail", "24,590 w432").unwrap();
        assert_eq!(s.rail, Some((24, 432)));
        assert_eq!((g.rail_top + g.rail_bot) / 2, 590);
        assert_eq!(
            g.times_base - g.rail_bot,
            super::super::BIG.times_base - super::super::BIG.rail_bot
        );
        let (g, s) = try_set("transport", "640 pitch 100 ends repeat,shuffle").unwrap();
        assert_eq!((g.row_top, s.pitch, s.swap_ends), (640, Some(100), true));
        assert_eq!(try_set("toolbar", "730").unwrap().0.bar_top, 730);
        assert_eq!(try_set("times", "none").unwrap().1.times, Times::Hidden);
        let (g, s) = try_set("page", "cover 480x404 @ 0,44 lyrics none").unwrap();
        assert_eq!(
            (g.cover_h, s.cover, s.lyrics),
            (404, Some((0, 480)), Corner::Hidden)
        );
        assert_eq!(
            try_set("page", "cover 300 @ 90,60").unwrap().1.cover,
            Some((90, 300))
        );
        let (g, s) = try_set("toolbar", "730 places, library, sound").unwrap();
        use super::super::Tool;
        assert_eq!(g.bar_top, 730);
        assert_eq!(
            s.tools[..4],
            [
                Some(Tool::Places),
                Some(Tool::Library),
                Some(Tool::Sound),
                None
            ]
        );
        assert_eq!(
            try_set("toolbar", "upnext, places").unwrap().0.bar_top,
            super::super::BIG.bar_top
        );
        assert_eq!(try_set("like", "400,498").unwrap().1.like, Some((400, 498)));
        assert_eq!(
            try_set("codec", "24,468 brackets").unwrap().1.codec,
            Some((24, 468, true))
        );
        assert_eq!(
            try_set("codec", "40,462").unwrap().1.codec,
            Some((40, 462, false))
        );
        assert_eq!(
            try_set("clock", "0,52 480x250").unwrap().1.clock,
            Some((0, 52, 480, 250))
        );
        assert_eq!(
            try_set("veil", "0,424 480x116").unwrap().1.veil,
            Some((0, 424, 480, 116))
        );
        assert_eq!(
            try_set("elapsed", "18,240 456x122").unwrap().1.elapsed,
            Some((18, 240, 456, 122))
        );
        assert_eq!(
            try_set("facts", "212,56 244x176").unwrap().1.facts,
            Some((212, 56, 244, 176))
        );
        assert_eq!(
            try_set("extras", "24,596 432x100").unwrap().1.extras,
            Extras::Band((24, 596, 432, 100))
        );
        assert_eq!(
            try_set("extras", "toolbar").unwrap().1.extras,
            Extras::Toolbar
        );
        let (g, s) = try_set("times", "remaining 380").unwrap();
        assert_eq!((g.times_base, s.times), (380, Times::Remaining));
    }

    #[test]
    fn a_column_stacks_the_controls_and_a_tight_pitch_is_a_warning() {
        let (g, s) = try_set("transport", "column 400,100").unwrap();
        assert_eq!((g.row_top, s.column), (100, Some((400, 100))));
        let r = super::super::row(&g, &s);
        assert!(r.iter().all(|c| c.1 == 400));
        let ys = super::super::centres_y(&g, &s, &r);
        assert_eq!(ys[0], 100 + 64 / 2);
        assert_eq!(ys[1], 100 + 64 + 100 / 2);
        let (x, y, w, h) = super::super::transport_box(&g, &s);
        assert_eq!((x, y, w, h), (350, 100, 100, 64 + 100 + 100 + 100 + 64));
        // A row after a column puts the column away.
        let (mut g2, mut s2) = (g, s);
        set(&mut g2, &mut s2, "transport", "600").unwrap();
        assert_eq!(s2.column, None);
        assert!(try_set("transport", "column 400,100 pitch 90").is_err());
        let d = crate::look::DataLook::parse_lenient(
            "p",
            "format = 2\nlayout.big.transport = 600 pitch 30\n",
        )
        .0;
        assert!(
            d.warnings.iter().any(|w| w.contains("pitch 30")),
            "{:?}",
            d.warnings
        );
        assert!(d.marks.iter().any(|m| m.key == "layout.big.transport"));
    }

    #[test]
    fn a_bad_line_says_what_it_wants_and_sets_nothing() {
        for (slot, v, want) in [
            ("page", "cover 40 @ 0,44", "cover width 40 is outside"),
            ("page", "cover 480 @ 24,44", "runs off the screen"),
            ("page", "clock", "not supported yet"),
            ("page", "cover 432 @ 24,52 lyrics middle", "top-left"),
            ("title", "24,494", "w368"),
            ("title", "24,494 w600", "width 600 is outside"),
            ("like", "400", "400,498"),
            ("rail", "24,10 w432", "out of range"),
            ("times", "hide", "split | remaining | none"),
            ("transport", "640 pitch 300", "pitch 300"),
            ("toolbar", "places, more", "no button `more`"),
            ("toolbar", "places, places", "twice"),
            ("toolbar", "places", "2 to 5"),
            ("wat", "1", "page | title"),
            ("codec", "40,462 loud", "`loud`"),
            ("clock", "0,52", "480x250"),
            ("clock", "0,52 480x20", "height 20 is outside"),
            ("veil", "100,424 480x116", "width 480 is outside"),
            ("extras", "beside", "toolbar"),
            ("extras", "toolbar now", "`now`"),
            ("times", "split soon", "foot as a number"),
        ] {
            let e = try_set(slot, v).unwrap_err();
            assert!(e.contains(want), "{slot} = {v}: {e}");
        }
        let (mut g, mut s) = (super::super::BIG, Slots::default());
        assert!(set(&mut g, &mut s, "title", "24,494 w368 size 99").is_err());
        assert_eq!((g, s), (super::super::BIG, Slots::default()));
    }
}
