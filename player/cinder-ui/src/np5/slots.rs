//! Layout slots (T4, the canvas "Layout files and the contract" board, owner 12-06): a theme moves
//! Now Playing's parts with one line each, in the board's own words:
//!
//! ```text
//! layout.big.page      = cover 432 @ 24,52  lyrics top-left
//! layout.big.title     = 24,494 w368  align left  size 34
//! layout.big.like      = 400,498
//! layout.big.rail      = 24,590 w432
//! layout.big.times     = split
//! layout.big.transport = 640  pitch 120  ends shuffle,repeat
//! layout.big.toolbar   = 724
//! ```
//!
//! `big`, `crop` and `huge` are the size table's columns. A line is resolved once, at load: its
//! heights go into [`Geo`] through the table's own limits, and what the table has no number for
//! (left edges, widths, the words) into [`Slots`]. Drawing and taps both read the result, and the
//! contract checks it, so a slot moves a part without its target drifting from what is drawn.
//! A part left out stays where Cinder puts it.
//!
//! Not taken: `spectrum` and `clock` pages (the visualiser is not in v0.5 yet), `times = none`
//! (the board's "must keep" list has the times), and a toolbar list (the listener picks the
//! toolbar's buttons; a theme says only where it starts).

use super::Geo;
use crate::canvas::{H, W};
use crate::sizes::Table;

/// The cover sizes a theme may pick: each is one pre-scaled cover, so memory stays bounded.
pub const COVER_EDGES: [i32; 4] = [240, 320, 432, 480];

/// Which corner of the cover the lyrics chip sits on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Corner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// What a theme's slots set that the size table has no number for. `None` is Cinder's own.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Slots {
    /// The cover's left edge and its edge (square).
    pub(crate) cover: Option<(i32, i32)>,
    pub(crate) lyrics: Corner,
    /// The title block's left edge and width.
    pub(crate) title: Option<(i32, i32)>,
    pub(crate) center: bool,
    /// The heart's top-left corner.
    pub(crate) like: Option<(i32, i32)>,
    /// The seek bar's left edge and width.
    pub(crate) rail: Option<(i32, i32)>,
    /// Only the time left, at the rail's right end.
    pub(crate) remaining: bool,
    /// The transport's centres this far apart, about the screen's middle.
    pub(crate) pitch: Option<i32>,
    /// Repeat on the left, shuffle on the right.
    pub(crate) swap_ends: bool,
}

/// `x,y` as two whole numbers.
fn pair(s: &str) -> Option<(i32, i32)> {
    let (a, b) = s.split_once(',')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

fn within(v: i32, lo: i32, hi: i32, what: &str) -> Result<i32, String> {
    if (lo..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{what} {v} is outside {lo} to {hi}"))
    }
}

/// `x,y` on the panel.
fn at(s: Option<&str>, want: &str) -> Result<(i32, i32), String> {
    let (x, y) = s.and_then(pair).ok_or_else(|| format!("wants {want}"))?;
    Ok((within(x, 0, W as i32, "x")?, within(y, 0, H as i32, "y")?))
}

/// `w368`: a width that keeps `x + w` on the panel.
fn width(s: Option<&str>, x: i32, want: &str) -> Result<i32, String> {
    let w = s
        .and_then(|s| s.strip_prefix('w'))
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("wants {want}"))?;
    within(w, 44, W as i32 - x, "width")
}

/// One number into the size table, through its limits.
fn put(g: &mut Geo, field: &str, v: impl ToString) -> Result<(), String> {
    g.set(field, &v.to_string())
        .map_err(|e| format!("moves `{field}` out of range: {e}"))
}

/// Set slot `slot` from its line `v`. Every word is checked; nothing is set from a bad line.
pub fn set(g: &mut Geo, s: &mut Slots, slot: &str, v: &str) -> Result<(), String> {
    let (mut g2, mut s2) = (*g, *s);
    let words: Vec<&str> = v.split_whitespace().collect();
    let mut w = words.iter().copied();
    let extra = |rest: &mut dyn Iterator<Item = &str>| match rest.next() {
        Some(x) => Err(format!("does not know `{x}`")),
        None => Ok(()),
    };
    match slot {
        "page" => {
            const WANT: &str = "`cover 432 @ 24,52`, then `lyrics top-left` if you like";
            match w.next() {
                Some("cover") => {}
                Some("spectrum" | "clock") => {
                    return Err("pages other than `cover` are not supported yet".into())
                }
                _ => return Err(format!("wants {WANT}")),
            }
            let edge: i32 = w
                .next()
                .and_then(|e| e.parse().ok())
                .filter(|e| COVER_EDGES.contains(e))
                .ok_or_else(|| "wants a cover size: 240 | 320 | 432 | 480".to_string())?;
            if w.next() != Some("@") {
                return Err(format!("wants {WANT}"));
            }
            let (x, y) = at(w.next(), WANT)?;
            if x + edge > W as i32 || y + edge > H as i32 {
                return Err(format!("a {edge} px cover at {x},{y} runs off the screen"));
            }
            put(&mut g2, "cover_top", y)?;
            put(&mut g2, "cover_h", edge)?;
            s2.cover = Some((x, edge));
            while let Some(k) = w.next() {
                match (k, w.next()) {
                    ("lyrics", Some(c)) => {
                        s2.lyrics = match c {
                            "top-left" => Corner::TopLeft,
                            "top-right" => Corner::TopRight,
                            "bottom-left" => Corner::BottomLeft,
                            "bottom-right" => Corner::BottomRight,
                            _ => return Err(
                                "`lyrics` wants top-left | top-right | bottom-left | bottom-right"
                                    .into(),
                            ),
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
            s2.remaining = match w.next() {
                Some("split") => false,
                Some("remaining") => true,
                _ => return Err("wants split | remaining".into()),
            };
            extra(&mut w)?;
        }
        "transport" => {
            const WANT: &str = "`640`, then `pitch 120` and `ends shuffle,repeat` if you like";
            let y: i32 = w
                .next()
                .and_then(|y| y.parse().ok())
                .ok_or_else(|| format!("wants {WANT}"))?;
            put(&mut g2, "row_top", y)?;
            while let Some(k) = w.next() {
                match (k, w.next()) {
                    ("pitch", Some(p)) => {
                        let p = p.parse().map_err(|_| "`pitch` wants a whole number")?;
                        s2.pitch = Some(within(p, 56, 120, "pitch")?);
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
            let Some(Ok(y)) = w.next().map(|y| y.trim_end_matches(',').parse::<i32>()) else {
                return Err(
                    "wants where the toolbar starts: `724`. Its buttons are the \
                            listener's to pick"
                        .into(),
                );
            };
            extra(&mut w)?;
            put(&mut g2, "bar_top", y)?;
        }
        _ => {
            return Err(format!(
                "has no slot `{slot}`: page | title | like | rail | times | transport | toolbar"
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
        assert!(try_set("times", "remaining").unwrap().1.remaining);
        assert_eq!(try_set("like", "400,498").unwrap().1.like, Some((400, 498)));
    }

    #[test]
    fn a_bad_line_says_what_it_wants_and_sets_nothing() {
        for (slot, v, want) in [
            ("page", "cover 400 @ 0,44", "240 | 320 | 432 | 480"),
            ("page", "cover 480 @ 24,44", "runs off the screen"),
            ("page", "clock", "not supported yet"),
            ("page", "cover 432 @ 24,52 lyrics middle", "top-left"),
            ("title", "24,494", "w368"),
            ("title", "24,494 w600", "width 600 is outside"),
            ("like", "400", "400,498"),
            ("rail", "24,10 w432", "out of range"),
            ("times", "none", "split | remaining"),
            ("transport", "640 pitch 200", "pitch 200"),
            ("toolbar", "places, library", "listener's to pick"),
            ("wat", "1", "page | title"),
        ] {
            let e = try_set(slot, v).unwrap_err();
            assert!(e.contains(want), "{slot} = {v}: {e}");
        }
        let (mut g, mut s) = (super::super::BIG, Slots::default());
        assert!(set(&mut g, &mut s, "title", "24,494 w368 size 99").is_err());
        assert_eq!((g, s), (super::super::BIG, Slots::default()));
    }
}
