//! The contract (`docs/PLAN_v0.5.md` Themes v2, T4): what a theme's numbers must still give the
//! listener, checked when the theme loads, with every failure named. One failure and the theme is
//! refused whole, like a parse error, so a theme can look different but never be harder to use.
//!
//! This first slice checks the size tables (T3) column by column:
//! - every target is 56 px or more, the way back and the seek band 44 or more, and none smaller
//!   than Cinder's own where Cinder's is smaller still (Cinder's seek band at Big is 28: noted in
//!   the plan, not a theme's fault);
//! - Now Playing's bands run top to bottom without covering each other, inside the screen, and the
//!   five controls fit across it;
//! - text fits the box it is drawn in, and a list still has room for a row.
//!
//! - Now Playing's targets, laid out as a tap finds them, never cover one another (by day and at
//!   night, cover whole or cropped, with lyrics and a full toolbar).
//!
//! Still to come with slots (T4's second half): hostile strings measured at both sizes, and the
//! speed budget (`render_bench`, in `cinder-host --check-theme`).

use crate::canvas::{H, W};
use crate::sizes::{Sizes, Table};
use crate::{lib5, np5, shelf5};

/// The smallest target a theme may leave.
pub const TARGET: i32 = 56;
/// The smallest seek band and way back.
pub const BAND: i32 = 44;

struct Check<'a> {
    errs: Vec<String>,
    table: &'a str,
    size: &'a str,
}

impl Check<'_> {
    fn fail(&mut self, field: &str, why: String) {
        let key = format!("size.{}.{}.{field}", self.table, self.size);
        self.errs.push(format!("`{key}`: {why}"));
    }

    /// A failure of the column as a whole, not of one number in it.
    fn fail_column(&mut self, why: String) {
        let key = format!("size.{}.{}", self.table, self.size);
        self.errs.push(format!("`{key}`: {why}"));
    }

    /// `v` (the field's value, or a span named by `field`) is at least `min`, or Cinder's own.
    fn at_least(&mut self, field: &str, v: i32, min: i32, cinder: i32) {
        let min = min.min(cinder);
        if v < min {
            self.fail(field, format!("{v} px is too small to tap; {min} or more"));
        }
    }
}

/// Every reason `s` breaks the contract; empty when it holds.
pub fn check(s: &Sizes) -> Vec<String> {
    let d = Sizes::default();
    let mut errs = Vec::new();
    for (i, size) in ["big", "crop", "huge"].iter().enumerate() {
        let mut c = Check {
            errs: Vec::new(),
            table: "now_playing",
            size,
        };
        now_playing(&mut c, &s.now_playing[i], &d.now_playing[i]);
        let size = if i == 2 {
            np5::Size::Huge
        } else {
            np5::Size::Big
        };
        np_overlaps(&mut c, &s.now_playing[i], size, i == 1);
        errs.append(&mut c.errs);
    }
    for (i, size) in ["big", "huge"].iter().enumerate() {
        let mut c = Check {
            errs: Vec::new(),
            table: "library",
            size,
        };
        library(&mut c, &s.library[i], &d.library[i]);
        errs.append(&mut c.errs);
        let mut c = Check {
            errs: Vec::new(),
            table: "shelf",
            size,
        };
        shelf(&mut c, &s.shelf[i], &d.shelf[i]);
        errs.append(&mut c.errs);
    }
    errs
}

fn now_playing(c: &mut Check, g: &np5::Geo, cinder: &np5::Geo) {
    for f in ["heart", "side_w", "skip_w", "play_w", "row_h"] {
        let (v, d) = (g.get(f).unwrap() as i32, cinder.get(f).unwrap() as i32);
        c.at_least(f, v, TARGET, d);
    }
    let h = H as i32;
    c.at_least("bar_top", h - g.bar_top, TARGET, h - cinder.bar_top);
    c.at_least(
        "rail_bot",
        g.rail_bot - g.rail_top,
        BAND,
        cinder.rail_bot - cinder.rail_top,
    );
    if g.top < crate::chrome::STATUS_H {
        c.fail(
            "top",
            format!("{} px leaves no room for the status bar", g.top),
        );
    }
    let across = 2 * g.side_w + 2 * g.skip_w + g.play_w;
    if across > W as i32 - 20 {
        c.fail(
            "play_w",
            format!(
                "the five controls are {across} px across; the screen holds {}",
                W - 20
            ),
        );
    }
    if g.title_lh < g.title_px as i32 {
        c.fail("title_lh", "a line is shorter than the title's text".into());
    }
    // Top to bottom, as `np5`'s own test lays them: each band starts where the last ended (2 px
    // of overlap is the title's descender over the heart's box).
    let play = (g.row_top + g.row_h / 2 - g.play_w / 2, g.play_w);
    let bands = [
        ("cover_h", (g.cover_top, g.cover_h)),
        ("title_top", (g.title_top, g.heart)),
        ("rail_top", (g.rail_top, g.rail_bot - g.rail_top)),
        (
            "times_base",
            (g.times_base - g.times_px as i32, g.times_px as i32),
        ),
        ("row_top", play),
        ("bar_top", (g.bar_top, h - g.bar_top)),
    ];
    for w in bands.windows(2) {
        let ((_, a), (field, b)) = (w[0], w[1]);
        if b.0 < a.0 + a.1 - 2 {
            c.fail(
                field,
                format!("starts at {}, inside {} above it", b.0, w[0].0),
            );
        }
    }
    if g.cover_top < g.top {
        c.fail("cover_top", "the cover starts under the status bar".into());
    }
    if g.bar_top > h - BAND {
        c.fail(
            "bar_top",
            format!("{} leaves the toolbar no room", g.bar_top),
        );
    }
}

/// No target covers another where a tap lands. The band behind the title (this song's actions)
/// is left out: the heart and lyrics sit on it on purpose, and a tap finds them first.
fn np_overlaps(c: &mut Check, g: &np5::Geo, size: np5::Size, crop: bool) {
    use crate::now_playing::{Hit, Shape};
    for small in [false, true] {
        let l = np5::layout_of(g, np5::Shown { size, crop, small }, true, 5);
        let rects: Vec<(Hit, i32, i32, i32, i32)> = l
            .regions()
            .iter()
            .filter_map(|(s, hit)| match s {
                Shape::Rect { x, y, w, h } if *hit != Hit::Info => Some((*hit, *x, *y, *w, *h)),
                _ => None,
            })
            .collect();
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                let ox = (a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1);
                let oy = (a.2 + a.4).min(b.2 + b.4) - a.2.max(b.2);
                if ox > 0 && oy > 0 {
                    let when = if small { " at night" } else { "" };
                    c.fail_column(format!("{:?} and {:?} overlap{when}", a.0, b.0));
                }
            }
        }
    }
}

fn library(c: &mut Check, g: &lib5::Geo, cinder: &lib5::Geo) {
    for f in ["row_h", "chip_h", "ret_h", "play"] {
        let (v, d) = (g.get(f).unwrap() as i32, cinder.get(f).unwrap() as i32);
        c.at_least(f, v, TARGET, d);
    }
    c.at_least("head_h", g.head_h, BAND, cinder.head_h);
    let inside = [
        ("chip_h", g.chip_h, g.chips_h, "chips_h"),
        ("cover", g.cover, g.row_h, "row_h"),
        ("sub_base", g.sub_base, g.row_h, "row_h"),
        ("ret_cover", g.ret_cover, g.ret_h, "ret_h"),
        ("play", g.play, g.ret_h, "ret_h"),
    ];
    for (field, v, room, of) in inside {
        if v > room {
            c.fail(field, format!("{v} px does not fit in `{of}` ({room})"));
        }
    }
    if g.title_base >= g.sub_base {
        c.fail(
            "title_base",
            "the title sits on or below the second line".into(),
        );
    }
    let texts = [
        ("head_px", g.head_px, g.head_h),
        ("chip_px", g.chip_px, g.chip_h),
        ("ret_title_px", g.ret_title_px + g.ret_sub_px, g.ret_h),
    ];
    for (field, px, room) in texts {
        if px as i32 > room {
            c.fail(field, format!("text of {px} px does not fit in {room}"));
        }
    }
    let list = g.top + g.head_h + g.chips_h;
    if list + g.row_h > H as i32 - g.ret_h {
        c.fail("row_h", "the Library has no room for one row".into());
    }
}

fn shelf(c: &mut Check, g: &shelf5::Geo, cinder: &shelf5::Geo) {
    c.at_least("row", g.row, TARGET, cinder.row);
    if (g.name_px + g.sub_px) as i32 > g.row {
        c.fail(
            "name_px",
            format!("two lines of text do not fit in a {} px row", g.row),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cinder_keeps_its_own_contract() {
        assert_eq!(check(&Sizes::default()), Vec::<String>::new());
    }

    #[test]
    fn a_theme_that_shrinks_a_target_or_stacks_bands_is_told_why() {
        let mut s = Sizes::default();
        s.set("now_playing.big.play_w", "48").unwrap();
        s.set("now_playing.huge.rail_top", "300").unwrap();
        s.set("library.big.chip_h", "50").unwrap();
        s.set("library.huge.chip_h", "100").unwrap();
        s.set("shelf.big.name_px", "48").unwrap();
        s.set("shelf.big.sub_px", "40").unwrap();
        // A heart grown to 120 reaches down into the transport row.
        s.set("now_playing.big.heart", "120").unwrap();
        let all = check(&s).join("\n");
        for want in [
            "`size.now_playing.big.play_w`: 48 px is too small to tap; 56 or more",
            "`size.now_playing.huge.rail_top`: starts at 300, inside title_top above it",
            "`size.library.big.chip_h`: 50 px is too small to tap; 56 or more",
            "`size.library.huge.chip_h`: 100 px does not fit in `chips_h` (76)",
            "`size.shelf.big.name_px`: two lines of text do not fit in a 84 px row",
            "`size.now_playing.big`: Like and Next overlap",
        ] {
            assert!(all.contains(want), "missing {want:?} in:\n{all}");
        }
    }
}
