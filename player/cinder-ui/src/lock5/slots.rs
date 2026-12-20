//! The lock screen's layout slots (T4 step 2, canvas board "Slots · Lock", owner 12-06):
//!
//! ```text
//! layout.big.lock.date   = 240,180 size 22 align center   # new; none by default
//! layout.big.lock.time   = 240,330 size 140 align center  # or none
//! layout.big.lock.cover  = 160 @ 24,560                   # <edge> or <w>x<h> @ x,y, or none
//! layout.big.lock.title  = 204,590 w252 size 26           # x,y [w<n>] [size px] [align a], or none
//! layout.big.lock.artist = 204,630 w252                   # same form, or none
//! layout.big.lock.hint   = 240,770                        # moves, never none
//! ```
//!
//! For text, x,y is the anchor: the left edge, centre or right edge by `align` (left unless said),
//! and y is the baseline. `w` limits the text (it ends in an ellipsis); 432 unless said. A part
//! left out stays where Cinder puts it. The cover is any size, as wide as or wider than it is tall:
//! a band (`480x300`) is the middle of the square cover.

use super::EDGE;
use crate::canvas::{H, W};
use crate::np5::Size;
use crate::slots::{at, done, not_yet, within, Spot};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// A line of text as a theme set it: what it left out is Cinder's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Text {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub size: Option<f32>,
    pub align: Align,
}

/// A part Cinder places, a theme moved, or a theme took away.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Part<T> {
    #[default]
    Cinder,
    Off,
    Set(T),
}

/// What a theme's lock slots set. `Default` is Cinder's own lock.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Slots {
    time: Part<Text>,
    /// Off unless a theme gives it a place.
    date: Option<Text>,
    /// The cover's left, top, width and height.
    cover: Part<(i32, i32, i32, i32)>,
    title: Part<Text>,
    artist: Part<Text>,
    hint: Option<(i32, i32)>,
}

/// A text part, resolved: where, how wide, how big, how aligned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub size: f32,
    pub align: Align,
}

/// Every part the lock shows, resolved. `None` is a part a theme took away.
pub struct Layout {
    pub time: Option<Placed>,
    pub date: Option<Placed>,
    pub cover: Option<(i32, i32, i32, i32)>,
    pub title: Option<Placed>,
    pub artist: Option<Placed>,
    /// The artist is where Cinder puts it, so it may slide down clear of the title's real ink.
    pub artist_own: bool,
    pub hint: (i32, i32),
}

impl Placed {
    /// The box the text may fill: from its top (about its capitals) to just under its baseline.
    pub fn rect(&self) -> (i32, i32, i32, i32) {
        let s = self.size;
        let x = match self.align {
            Align::Left => self.x,
            Align::Center => self.x - self.w / 2,
            Align::Right => self.x - self.w,
        };
        let top = self.y - (s * 0.75) as i32;
        (x, top, self.w, self.y + (s * 0.25).ceil() as i32 - top)
    }
}

/// The lock's parts for `slots`, with Cinder's own where a theme set none. `title_px` and
/// `sub_px` are the library table's.
pub fn layout(sl: &Slots, title_px: f32, sub_px: f32) -> Layout {
    let own = |x, y, size| Placed {
        x,
        y,
        w: W as i32 - 48,
        size,
        align: Align::Center,
    };
    let placed = |t: &Text, size: f32| Placed {
        x: t.x,
        y: t.y,
        w: t.w,
        size: t.size.unwrap_or(size),
        align: t.align,
    };
    let pick = |p: &Part<Text>, d: Placed| match p {
        Part::Cinder => Some(d),
        Part::Off => None,
        Part::Set(t) => Some(placed(t, d.size)),
    };
    let base = 172.0 + EDGE as f32 + 42.0;
    Layout {
        time: pick(&sl.time, own(240, 142, 100.0)),
        date: sl.date.as_ref().map(|t| placed(t, 22.0)),
        cover: match sl.cover {
            Part::Cinder => Some((0, 172, EDGE, EDGE)),
            Part::Off => None,
            Part::Set(c) => Some(c),
        },
        title: pick(&sl.title, own(240, base as i32, title_px + 2.0)),
        artist: pick(&sl.artist, own(240, base as i32 + 32, sub_px)),
        artist_own: sl.artist == Part::Cinder,
        hint: sl.hint.unwrap_or((240, 784)),
    }
}

/// Every part the lock shows with a box, and the line that puts it there. Cinder's own date is
/// not shown, so it has none.
pub(crate) fn lines(sl: &Slots, title_px: f32, sub_px: f32) -> Vec<Spot> {
    let l = layout(sl, title_px, sub_px);
    let text = |slot, p: Option<Placed>| {
        p.map(|p| {
            let align = match p.align {
                Align::Left => "left",
                Align::Center => "center",
                Align::Right => "right",
            };
            let line = format!(
                "{},{} w{} size {} align {align}",
                p.x,
                p.y,
                p.w,
                p.size.round()
            );
            Spot {
                slot,
                rect: p.rect(),
                value: line,
                ..Default::default()
            }
        })
    };
    let cover = l.cover.map(|(x, y, w, h)| {
        let size = if w == h {
            w.to_string()
        } else {
            format!("{w}x{h}")
        };
        Spot {
            slot: "cover",
            rect: (x, y, w, h),
            value: format!("{size} @ {x},{y}"),
            ..Default::default()
        }
    });
    let hint = Spot {
        slot: "hint",
        rect: (l.hint.0 - 216, l.hint.1 - 13, 432, 17),
        value: format!("{},{}", l.hint.0, l.hint.1),
        ..Default::default()
    };
    // A part the theme deleted is listed too (`none`), so an editor can offer it back.
    let gone = |slot| Spot {
        slot,
        rect: (0, 0, 0, 0),
        value: "none".into(),
        ..Default::default()
    };
    [
        text("time", l.time).unwrap_or_else(|| gone("time")),
        text("date", l.date).unwrap_or_else(|| gone("date")),
        cover.unwrap_or_else(|| gone("cover")),
        text("title", l.title).unwrap_or_else(|| gone("title")),
        text("artist", l.artist).unwrap_or_else(|| gone("artist")),
        hint,
    ]
    .into_iter()
    .collect()
}

const TEXT: &str =
    "`204,590`, then `w252`, `size 26` and `align left | center | right` if you like";

fn text(v: &str) -> Result<Part<Text>, String> {
    if v.trim() == "none" {
        return Ok(Part::Off);
    }
    let mut w = v.split_whitespace().peekable();
    let (x, y) = at(w.next(), TEXT)?;
    let mut t = Text {
        x,
        y,
        w: W as i32 - 48,
        size: None,
        align: Align::Left,
    };
    if let Some(n) = w.next_if(|s| s.starts_with('w')) {
        let n = n[1..].parse().map_err(|_| format!("wants {TEXT}"))?;
        t.w = within(n, 44, W as i32, "width")?;
    }
    while let Some(k) = w.next() {
        match (k, w.next()) {
            ("size", Some(px)) => {
                let px = px.parse().map_err(|_| "`size` wants whole pixels")?;
                t.size = Some(within(px, 12, 160, "size")? as f32);
            }
            ("align", Some("left")) => t.align = Align::Left,
            ("align", Some("center")) => t.align = Align::Center,
            ("align", Some("right")) => t.align = Align::Right,
            ("align", _) => return Err("`align` wants left | center | right".into()),
            _ => return Err(format!("does not know `{k}`")),
        }
    }
    Ok(Part::Set(t))
}

fn cover(v: &str) -> Result<Part<(i32, i32, i32, i32)>, String> {
    const WANT: &str =
        "`160 @ 24,560` or `480x300 @ 0,172` (its size, then where its top-left goes), or `none`";
    if v.trim() == "none" {
        return Ok(Part::Off);
    }
    let mut w = v.split_whitespace();
    let size = w.next().unwrap_or("");
    let (a, b) = size.split_once('x').unwrap_or((size, size));
    let (Ok(a), Ok(b)) = (a.parse::<i32>(), b.parse::<i32>()) else {
        return Err(format!("wants {WANT}"));
    };
    let cw = within(a, 64, EDGE, "cover width")?;
    let ch = within(b, 64, EDGE, "cover height")?;
    if ch > cw {
        return Err(format!(
            "wants a cover as wide as it is tall or wider, not {cw} × {ch}"
        ));
    }
    if w.next() != Some("@") {
        return Err(format!("wants {WANT}"));
    }
    let (x, y) = at(w.next(), WANT)?;
    done(&mut w)?;
    if x + cw > W as i32 || y + ch > H as i32 {
        return Err(format!(
            "a {cw} × {ch} cover at {x},{y} runs off the screen"
        ));
    }
    Ok(Part::Set((x, y, cw, ch)))
}

/// Set lock part `part` from its line `v`. Nothing is set from a bad line.
pub(crate) fn set(s: &mut Slots, part: &str, v: &str) -> Result<(), String> {
    let mut s2 = s.clone();
    match part {
        "time" => s2.time = text(v)?,
        "date" => {
            s2.date = match text(v)? {
                Part::Set(t) => Some(t),
                _ => None,
            }
        }
        "title" => s2.title = text(v)?,
        "artist" => s2.artist = text(v)?,
        "cover" => s2.cover = cover(v)?,
        "hint" => {
            if v.trim() == "none" {
                return Err("cannot be `none`: the hint says how to unlock".into());
            }
            let mut w = v.split_whitespace();
            s2.hint = Some(at(w.next(), "`240,770`: where the hint is centred")?);
            done(&mut w)?;
        }
        _ => return not_yet(part),
    }
    *s = s2;
    Ok(())
}

/// The active theme's lock slots at `size`.
pub(crate) fn slots(size: Size) -> &'static Slots {
    &crate::look::active().sizes.lock[usize::from(size == Size::Huge)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn try_set(part: &str, v: &str) -> Result<Slots, String> {
        let mut s = Slots::default();
        set(&mut s, part, v).map(|_| s)
    }

    #[test]
    fn the_board_s_lines_resolve() {
        let l = |s: &Slots| layout(s, 25.0, 21.0);
        let d = l(&Slots::default());
        assert_eq!(
            (d.cover, d.hint, d.date),
            (Some((0, 172, 480, 480)), (240, 784), None)
        );
        assert_eq!(d.title.unwrap().y, 694);
        let s = try_set("title", "204,590 w252 size 26").unwrap();
        let t = l(&s).title.unwrap();
        assert_eq!(
            (t.x, t.y, t.w, t.size, t.align),
            (204, 590, 252, 26.0, Align::Left)
        );
        let s = try_set("date", "240,180 size 22 align center").unwrap();
        assert_eq!(l(&s).date.unwrap().align, Align::Center);
        assert_eq!(
            l(&try_set("cover", "160 @ 24,560").unwrap()).cover,
            Some((24, 560, 160, 160))
        );
        assert_eq!(
            l(&try_set("cover", "480x300 @ 0,172").unwrap()).cover,
            Some((0, 172, 480, 300))
        );
        assert_eq!(l(&try_set("time", "none").unwrap()).time, None);
        assert_eq!(l(&try_set("hint", "240,770").unwrap()).hint, (240, 770));
    }

    #[test]
    fn a_bad_line_says_what_it_wants_and_sets_nothing() {
        for (part, v, want) in [
            ("hint", "none", "cannot be `none`"),
            ("hint", "240", "240,770"),
            ("title", "204", "204,590"),
            ("title", "204,590 size 4", "size 4 is outside"),
            ("title", "204,590 align up", "left | center | right"),
            ("artist", "204,630 w20", "width 20 is outside"),
            ("cover", "40 @ 0,0", "cover width 40 is outside"),
            ("cover", "120x160 @ 0,0", "or wider"),
            ("cover", "300 @ 300,0", "runs off the screen"),
            ("cover", "160", "wants `160 @ 24,560`"),
            ("wat", "1", "has no slot `wat`"),
        ] {
            let e = try_set(part, v).unwrap_err();
            assert!(e.contains(want), "{part} = {v}: {e}");
        }
    }
}
