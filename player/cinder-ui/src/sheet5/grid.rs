//! The Places sheet's layout slots (T4 step 2, canvas board "Slots · Places", owner 12-06):
//!
//! ```text
//! layout.big.places.tiles = 9  cols 3  h104  icon top  sub none
//! layout.big.places.list  = cols 1  h64
//! ```
//!
//! `tiles` is how many places become tiles (0 to 9; the rest are the list), then the tiles'
//! columns (1 to 3), height (72 to 200), where the icon sits (`top` | `left` | `none`) and whether
//! a tile has its second line (`sub on` | `none`). `list` is the rows' columns (1 or 2) and height
//! (56 to 120). Every word after the count is optional; what a line leaves out stays Cinder's, and
//! a list height left out is the rows sharing the room. Which places show and in what order stays
//! the listener's choice; what does not fit scrolls.

use crate::np5::Size;
use crate::slots::within;

/// The space between tiles, and between the list's columns.
pub(crate) const GAP: i32 = 8;
/// The sheet's content width.
const ROOM: i32 = 432;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconAt {
    Top,
    Left,
    Hidden,
}

/// How the Places sheet is laid out. `Default` is Cinder's own grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub(crate) tiles: usize,
    pub(crate) tile_cols: i32,
    pub(crate) tile_h: i32,
    pub(crate) icon: IconAt,
    pub(crate) sub: bool,
    pub(crate) list_cols: i32,
    /// `None`: the rows share the room there is, up to 88 px.
    pub(crate) list_h: Option<i32>,
}

impl Default for Grid {
    fn default() -> Self {
        Grid {
            tiles: 6,
            tile_cols: 2,
            tile_h: 112,
            icon: IconAt::Top,
            sub: true,
            list_cols: 2,
            list_h: None,
        }
    }
}

impl Grid {
    pub(crate) fn tile_w(&self) -> i32 {
        (ROOM - (self.tile_cols - 1) * GAP) / self.tile_cols
    }

    pub(crate) fn list_w(&self) -> i32 {
        (ROOM - (self.list_cols - 1) * GAP) / self.list_cols
    }
}

fn want<'a>(w: &mut impl Iterator<Item = &'a str>, what: &str) -> Result<&'a str, String> {
    w.next().ok_or_else(|| format!("wants {what}"))
}

fn num(s: &str, lo: i32, hi: i32, what: &str) -> Result<i32, String> {
    let v = s.parse().map_err(|_| format!("wants {what} as a number"))?;
    within(v, lo, hi, what)
}

/// Set part `part` (`tiles` or `list`) from its line `v`. Nothing is set from a bad line.
pub(crate) fn set(g: &mut Grid, part: &str, v: &str) -> Result<(), String> {
    let mut g2 = g.clone();
    let mut w = v.split_whitespace().peekable();
    match part {
        "tiles" => {
            const WANT: &str = "`9 cols 3 h104 icon top sub none`";
            let n = w.next().ok_or_else(|| format!("wants {WANT}"))?;
            g2.tiles = num(n, 0, 9, "the tile count")? as usize;
            while let Some(k) = w.next() {
                match k {
                    "cols" => g2.tile_cols = num(want(&mut w, "cols 1 to 3")?, 1, 3, "cols")?,
                    "icon" => {
                        g2.icon = match want(&mut w, "icon top | left | none")? {
                            "top" => IconAt::Top,
                            "left" => IconAt::Left,
                            "none" => IconAt::Hidden,
                            _ => return Err("`icon` wants top | left | none".into()),
                        }
                    }
                    "sub" => {
                        g2.sub = match want(&mut w, "sub on | none")? {
                            "on" => true,
                            "none" => false,
                            _ => return Err("`sub` wants on | none".into()),
                        }
                    }
                    _ => match k.strip_prefix('h') {
                        Some(h) => g2.tile_h = num(h, 72, 200, "the tile height")?,
                        None => return Err(format!("does not know `{k}`; wants {WANT}")),
                    },
                }
            }
        }
        "list" => {
            const WANT: &str = "`cols 1 h64`";
            if w.peek().is_none() {
                return Err(format!("wants {WANT}"));
            }
            while let Some(k) = w.next() {
                match k {
                    "cols" => g2.list_cols = num(want(&mut w, "cols 1 or 2")?, 1, 2, "cols")?,
                    _ => match k.strip_prefix('h') {
                        Some(h) => g2.list_h = Some(num(h, 56, 120, "the row height")?),
                        None => return Err(format!("does not know `{k}`; wants {WANT}")),
                    },
                }
            }
        }
        _ => return Err(format!("has no part `{part}`: tiles | list")),
    }
    *g = g2;
    Ok(())
}

/// The active theme's Places grid at `size`.
pub(crate) fn grid(size: Size) -> &'static Grid {
    &crate::look::active().sizes.places[usize::from(size == Size::Huge)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_and_list_lines_read_and_refuse() {
        let mut g = Grid::default();
        set(&mut g, "tiles", "9 cols 3 h104 icon top sub none").unwrap();
        set(&mut g, "list", "cols 1 h64").unwrap();
        assert_eq!((g.tiles, g.tile_cols, g.tile_h, g.sub), (9, 3, 104, false));
        assert_eq!((g.list_cols, g.list_h), (1, Some(64)));
        // A word left out stays; the count alone is a line.
        set(&mut g, "tiles", "0").unwrap();
        assert_eq!((g.tiles, g.tile_cols), (0, 3));
        let before = g.clone();
        for (p, v) in [
            ("tiles", "6 h50"),
            ("tiles", "6 cols 4"),
            ("tiles", "10"),
            ("tiles", "6 icon up"),
            ("tiles", "6 cols"),
            ("list", ""),
            ("list", "cols 3"),
            ("list", "h130"),
            ("list", "cols 1 wide"),
            ("rows", "cols 1"),
        ] {
            assert!(set(&mut g, p, v).is_err(), "{p} {v}");
            assert_eq!(g, before, "{p} {v} sets nothing");
        }
    }
}
