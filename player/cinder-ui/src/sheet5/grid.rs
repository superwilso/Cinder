//! The Places sheet's layout slots (T4 step 2, canvas board "Slots · Places", owner 12-06; sizes,
//! gap, alignment, the box and the title, owner 12-22):
//!
//! ```text
//! layout.big.places.title = size 31 align left
//! layout.big.places.tiles = 9 cols 3 h104 gap 8 icon top iconsize 30 size 27 sub on subsize 21 align left box outline
//! layout.big.places.list  = cols 1 h64 size 25 icon on iconsize 26
//! ```
//!
//! `title`: its size and side, or `none`. `tiles` is how many places become tiles (0 to 9; the rest
//! are the list), their columns (1 to 3), height (72 to 200) and the space between them; where the
//! icon sits (`top` | `left` | `none`) and its size; the name's size; whether a tile has its second
//! line (`sub on` | `none`) and that one's size; where the words stand (`left` | `center`); and what
//! a tile stands on (`outline` | `filled` | `none`). `list` is the rows' columns (1 or 2), height (56
//! to 120), size and icons. Every word after the count is optional; what a line leaves out stays
//! Cinder's, and a list height left out is the rows sharing the room. Which places show and in what
//! order stays the listener's choice; what does not fit scrolls.

use crate::np5::Size;
use crate::slots::within;

/// The sheet's content width.
const ROOM: i32 = 432;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconAt {
    Top,
    Left,
    Hidden,
}

/// What a tile stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileBox {
    Outline,
    Filled,
    Bare,
}

/// How the Places sheet is laid out. [`Grid::of`] is Cinder's own grid at a size.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub(crate) huge: bool,
    /// The title's size and whether it is centred; `None` hides it.
    pub(crate) title: Option<(i32, bool)>,
    pub(crate) tiles: usize,
    pub(crate) tile_cols: i32,
    pub(crate) tile_h: i32,
    /// The space between tiles, and between the list's columns.
    pub(crate) gap: i32,
    pub(crate) icon: IconAt,
    pub(crate) icon_px: i32,
    /// `None`: Cinder's, which is smaller in three columns.
    pub(crate) name: Option<i32>,
    pub(crate) sub: bool,
    pub(crate) sub_px: i32,
    pub(crate) center: bool,
    pub(crate) under: TileBox,
    pub(crate) list_cols: i32,
    /// `None`: the rows share the room there is, up to 88 px.
    pub(crate) list_h: Option<i32>,
    pub(crate) list_px: i32,
    /// `None`: as the tiles have theirs.
    pub(crate) list_icon: Option<bool>,
    pub(crate) list_icon_px: i32,
}

impl Grid {
    pub(crate) fn of(size: Size) -> Self {
        let huge = size == Size::Huge;
        let px = |big, h| if huge { h } else { big };
        Grid {
            huge,
            title: Some((px(31, 36), false)),
            tiles: 6,
            tile_cols: 2,
            // Huge: three rows of tiles and four of the list still fit without scrolling.
            tile_h: px(112, 124),
            gap: 8,
            icon: IconAt::Top,
            icon_px: px(30, 34),
            name: None,
            sub: true,
            sub_px: px(21, 24),
            center: false,
            under: TileBox::Outline,
            list_cols: 2,
            list_h: None,
            list_px: px(25, 30),
            list_icon: None,
            list_icon_px: px(26, 30),
        }
    }

    pub(crate) fn tile_w(&self) -> i32 {
        (ROOM - (self.tile_cols - 1) * self.gap) / self.tile_cols
    }

    pub(crate) fn list_w(&self) -> i32 {
        (ROOM - (self.list_cols - 1) * self.gap) / self.list_cols
    }

    /// The tile name's size. Three columns leave a tile 138 px, where the full size cuts "Bluetooth".
    pub(crate) fn name_px(&self) -> i32 {
        self.name.unwrap_or(match (self.tile_cols, self.huge) {
            (3, false) => 22,
            (3, true) => 25,
            (_, false) => 27,
            (_, true) => 32,
        })
    }

    /// The space between a tile's edge and its words.
    pub(crate) fn pad(&self) -> i32 {
        [16, 10][usize::from(self.tile_cols == 3)]
    }

    pub(crate) fn list_icons(&self) -> bool {
        self.list_icon.unwrap_or(self.icon != IconAt::Hidden)
    }

    /// The least height a tile's icon and lines need.
    pub(crate) fn tile_needs(&self) -> i32 {
        let sub = if self.sub { self.sub_px * 13 / 10 } else { 0 };
        match self.icon {
            IconAt::Top => 22 + self.icon_px + self.name_px() + sub,
            IconAt::Left => (self.name_px() + sub).max(self.icon_px) + 8,
            IconAt::Hidden => self.name_px() + sub + 8,
        }
    }
}

fn want<'a>(w: &mut impl Iterator<Item = &'a str>, what: &str) -> Result<&'a str, String> {
    w.next().ok_or_else(|| format!("wants {what}"))
}

fn num(s: &str, lo: i32, hi: i32, what: &str) -> Result<i32, String> {
    let v = s.parse().map_err(|_| format!("wants {what} as a number"))?;
    within(v, lo, hi, what)
}

fn flag(s: &str, yes: &str, no: &str, what: &str) -> Result<bool, String> {
    match s {
        _ if s == yes => Ok(true),
        _ if s == no => Ok(false),
        _ => Err(format!("`{what}` wants {yes} | {no}")),
    }
}

/// Set part `part` (`title`, `tiles` or `list`) from its line `v`. Nothing is set from a bad line.
pub(crate) fn set(g: &mut Grid, part: &str, v: &str) -> Result<(), String> {
    let mut g2 = g.clone();
    let mut w = v.split_whitespace().peekable();
    match part {
        "title" => {
            const WANT: &str = "`size 31 align left` or `none`";
            if v.trim() == "none" {
                g2.title = None;
            } else {
                if w.peek().is_none() {
                    return Err(format!("wants {WANT}"));
                }
                let (mut px, mut center) = Grid::of(size_of(g)).title.unwrap_or_default();
                while let Some(k) = w.next() {
                    match k {
                        "size" => px = num(want(&mut w, "size 16 to 56")?, 16, 56, "size")?,
                        "align" => {
                            let v = want(&mut w, "align left | center")?;
                            center = flag(v, "center", "left", k)?;
                        }
                        _ => return Err(format!("does not know `{k}`; wants {WANT}")),
                    }
                }
                g2.title = Some((px, center));
            }
        }
        "tiles" => {
            const WANT: &str = "`9 cols 3 h104 icon top sub none`";
            let n = w.next().ok_or_else(|| format!("wants {WANT}"))?;
            g2.tiles = num(n, 0, 9, "the tile count")? as usize;
            while let Some(k) = w.next() {
                match k {
                    "cols" => g2.tile_cols = num(want(&mut w, "cols 1 to 3")?, 1, 3, k)?,
                    "gap" => g2.gap = num(want(&mut w, "gap 0 to 24")?, 0, 24, k)?,
                    "icon" => {
                        g2.icon = match want(&mut w, "icon top | left | none")? {
                            "top" => IconAt::Top,
                            "left" => IconAt::Left,
                            "none" => IconAt::Hidden,
                            _ => return Err("`icon` wants top | left | none".into()),
                        }
                    }
                    "iconsize" => g2.icon_px = num(want(&mut w, "iconsize 16 to 80")?, 16, 80, k)?,
                    "size" => g2.name = Some(num(want(&mut w, "size 16 to 44")?, 16, 44, k)?),
                    "sub" => g2.sub = flag(want(&mut w, "sub on | none")?, "on", "none", k)?,
                    "subsize" => g2.sub_px = num(want(&mut w, "subsize 14 to 32")?, 14, 32, k)?,
                    "align" => {
                        let v = want(&mut w, "align left | center")?;
                        g2.center = flag(v, "center", "left", k)?;
                    }
                    "box" => {
                        g2.under = match want(&mut w, "box outline | filled | none")? {
                            "outline" => TileBox::Outline,
                            "filled" => TileBox::Filled,
                            "none" => TileBox::Bare,
                            _ => return Err("`box` wants outline | filled | none".into()),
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
                    "cols" => g2.list_cols = num(want(&mut w, "cols 1 or 2")?, 1, 2, k)?,
                    "size" => g2.list_px = num(want(&mut w, "size 16 to 44")?, 16, 44, k)?,
                    "icon" => {
                        let v = want(&mut w, "icon on | none")?;
                        g2.list_icon = Some(flag(v, "on", "none", k)?);
                    }
                    "iconsize" => {
                        g2.list_icon_px = num(want(&mut w, "iconsize 16 to 56")?, 16, 56, k)?
                    }
                    _ => match k.strip_prefix('h') {
                        Some(h) => g2.list_h = Some(num(h, 56, 120, "the row height")?),
                        None => return Err(format!("does not know `{k}`; wants {WANT}")),
                    },
                }
            }
        }
        _ => return Err(format!("has no part `{part}`: title | tiles | list")),
    }
    *g = g2;
    Ok(())
}

fn size_of(g: &Grid) -> Size {
    [Size::Big, Size::Huge][usize::from(g.huge)]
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
        let mut g = Grid::of(Size::Big);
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
