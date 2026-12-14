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
//! - Now Playing's slots (`np5::slots`): every part on the screen, parts that share columns still
//!   stacked in order, and no target in the seek bar's grab band.
//!
//! Still to come: hostile strings measured at both sizes. The speed budget is
//! `cinder-host --check-theme`'s (`render_bench`).

use crate::canvas::{H, W};
use crate::sizes::{Sizes, Table};
use crate::{lib5, np5, shelf5};

mod lock;
mod places;
mod ret;
mod rows;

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
        // Parts only a slot places are named by their slot line.
        let key = match field {
            "codec" | "clock" | "elapsed" | "facts" | "extras" => {
                format!("layout.{}.{field}", self.size)
            }
            _ => format!("size.{}.{}.{field}", self.table, self.size),
        };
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
        let size = if i == 2 {
            np5::Size::Huge
        } else {
            np5::Size::Big
        };
        let (g, sl) = (&s.now_playing[i], &s.np_slots[i]);
        let v = np5::Shown {
            size,
            crop: i == 1,
            small: false,
        };
        now_playing(&mut c, g, &d.now_playing[i], sl, v);
        // A theme with its own small cover keeps its layout at night (`np5::small_cover`).
        np_overlaps(&mut c, g, sl, v, !np5::small_cover(s));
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
    lock::check(s, &mut errs);
    ret::check(s, &mut errs);
    rows::check(s, &mut errs);
    places::check(s, &mut errs);
    errs
}

fn now_playing(c: &mut Check, g: &np5::Geo, cinder: &np5::Geo, sl: &np5::Slots, v: np5::Shown) {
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
    if g.top < crate::chrome::BAR5_H {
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
    // No two parts on top of each other, in any order and with any space between them: where
    // they go is the theme's choice (owner 12-06). 2 px is the title's descender over the heart.
    // A part on the theme's veil (Big Art) sits on the cover by design.
    let parts = np5::parts(g, sl, v);
    let on_veil = |b: &(i32, i32, i32, i32)| {
        sl.veil.is_some_and(|(x, y, w, h)| {
            b.0 >= x && b.1 >= y && b.0 + b.2 <= x + w && b.1 + b.3 <= y + h
        })
    };
    for (i, (first, a)) in parts.iter().enumerate() {
        for (field, b) in &parts[i + 1..] {
            if *first == "cover_h" && on_veil(b) {
                continue;
            }
            if (*first, *field) == ("times_base", "row_top") && np5::clears_the_times(g, sl) {
                continue;
            }
            let ox = (a.0 + a.2).min(b.0 + b.2) - a.0.max(b.0);
            let oy = (a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1);
            if ox > 0 && oy > 2 {
                c.fail(field, format!("at {},{} overlaps {first}", b.0, b.1));
            }
        }
    }
    for (field, (x, y, w, ph)) in parts {
        if w == 0 {
            continue;
        }
        if x < 0 || y < 0 || x + w > W as i32 || y + ph > h {
            c.fail(field, format!("{w} × {ph} at {x},{y} runs off the screen"));
        } else if y < crate::chrome::BAR5_H && field != "cover_h" {
            // The cover alone may run under the bar (Big Art): it is a picture, and its taps
            // start below the bar.
            c.fail(field, format!("starts at {y}, under the status bar"));
        }
    }
    if let np5::slots::Extras::Band((_, _, w, bh)) = sl.extras {
        if w / 3 < TARGET || bh < TARGET {
            c.fail(
                "extras",
                format!(
                    "shuffle, like and repeat get {} × {bh} px each; {TARGET} or more",
                    w / 3
                ),
            );
        }
    }
    if g.bar_top > h - BAND {
        c.fail(
            "bar_top",
            format!("{} leaves the toolbar no room", g.bar_top),
        );
    }
}

/// No target covers another where a tap lands, and none sits in the seek bar's grab band. The
/// band behind the title (this song's actions) is left out: the heart and lyrics sit on it on
/// purpose, and a tap finds them first.
fn np_overlaps(c: &mut Check, g: &np5::Geo, sl: &np5::Slots, v: np5::Shown, night: bool) {
    use crate::now_playing::{Hit, Shape};
    for small in [false, night] {
        let l = np5::layout_of(g, sl, np5::Shown { small, ..v }, true, 5);
        let rects: Vec<(Hit, i32, i32, i32, i32)> = l
            .regions()
            .iter()
            .filter_map(|(s, hit)| match s {
                Shape::Rect { x, y, w, h } if *hit != Hit::Info => Some((*hit, *x, *y, *w, *h)),
                _ => None,
            })
            .collect();
        let when = if small { " at night" } else { "" };
        for (hit, _, y, _, h) in &rects {
            if *y < l.rail.grab_bot && l.rail.grab_top < y + h {
                c.fail_column(format!("{hit:?} sits in the seek bar's band{when}"));
            }
        }
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                let ox = (a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1);
                let oy = (a.2 + a.4).min(b.2 + b.4) - a.2.max(b.2);
                if ox > 0 && oy > 0 {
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

    fn laid_out(lines: &[(&str, &str)]) -> Result<Sizes, String> {
        let mut s = Sizes::default();
        for (k, v) in lines {
            assert!(s.set_layout(k, v)?, "{k} is a slot");
        }
        Ok(s)
    }

    /// The canvas board's layout (with a transport that fits Cinder's buttons), and one with the
    /// title beside a small cover: both load, and taps land on what is drawn.
    #[test]
    fn a_theme_s_slots_load_when_they_keep_the_contract() {
        let board = laid_out(&[
            ("big.page", "cover 432 @ 24,52 lyrics top-right"),
            ("big.title", "24,494 w368 align left size 34"),
            ("big.like", "400,498"),
            ("big.rail", "24,590 w432"),
            ("big.times", "split"),
            ("big.transport", "624 pitch 104 ends repeat,shuffle"),
            ("big.toolbar", "724"),
        ])
        .unwrap();
        assert_eq!(check(&board), Vec::<String>::new());
        let beside = laid_out(&[
            ("huge.page", "cover 240 @ 24,60"),
            ("huge.title", "280,100 w176"),
            ("huge.like", "396,240"),
        ])
        .unwrap();
        assert_eq!(check(&beside), Vec::<String>::new());

        use crate::now_playing::Hit;
        let v = np5::Shown {
            size: np5::Size::Big,
            crop: false,
            small: false,
        };
        let l = np5::layout_of(&board.now_playing[0], &board.np_slots[0], v, true, 4);
        assert_eq!(l.hit(430, 528), Some(Hit::Like));
        assert_eq!(l.hit(100, 520), Some(Hit::Info));
        assert_eq!(l.hit(32, 676), Some(Hit::Repeat), "the ends traded");
        assert_eq!(l.hit(448, 676), Some(Hit::Shuffle));
        assert_eq!(l.hit(240, 676), Some(Hit::PlayPause));
        assert_eq!((l.rail.x0, l.rail.w), (24, 432));
    }

    /// Parts in another order (the transport above the seek bar) with room left over: the theme's
    /// choice. The moved row takes taps in its own band.
    #[test]
    fn slots_may_reorder_parts_and_leave_space() {
        let s = laid_out(&[
            ("big.page", "cover 320 @ 80,52 lyrics none"),
            ("big.title", "24,380 w368"),
            ("big.like", "400,380"),
            ("big.transport", "450"),
            ("big.rail", "24,570 w432"),
            ("big.times", "none"),
        ])
        .unwrap();
        assert_eq!(check(&s), Vec::<String>::new());
        use crate::now_playing::Hit;
        let v = np5::Shown {
            size: np5::Size::Big,
            crop: false,
            small: false,
        };
        let l = np5::layout_of(&s.now_playing[0], &s.np_slots[0], v, true, 4);
        assert_eq!(l.hit(240, 494), Some(Hit::PlayPause));
        assert_eq!(l.hit(240, 650), None, "nothing under the moved row");
        assert_eq!(l.at(Hit::Lyrics), None, "lyrics none");
    }

    /// A toolbar line's buttons are the theme's suggestion; no line, no suggestion.
    #[test]
    fn a_theme_may_suggest_its_toolbar() {
        use np5::Tool;
        assert_eq!(np5::tools_of(&Sizes::default()), None);
        let s = laid_out(&[("huge.toolbar", "sound, places, lyrics")]).unwrap();
        assert_eq!(check(&s), Vec::<String>::new());
        assert_eq!(
            np5::tools_of(&s),
            Some(vec![Tool::Sound, Tool::Places, Tool::Lyrics])
        );
    }

    #[test]
    fn the_return_bar_keeps_the_contract_or_is_told_why() {
        let board = [
            ("big.return", "h60 at bottom"),
            ("big.return.cover", "none"),
            ("big.return.play", "left"),
            ("big.return.up", "none"),
            ("big.return.lines", "title, time"),
            ("big.return.progress", "top"),
        ];
        assert_eq!(check(&laid_out(&board).unwrap()), Vec::<String>::new());
        let top = laid_out(&[("huge.return", "h72 at top")]).unwrap();
        assert_eq!(check(&top), Vec::<String>::new());
        let e = laid_out(&[("big.return", "h50")]).unwrap_err();
        assert!(e.contains("ret_h"), "{e}");
        let e = laid_out(&[("big.return.lines", "title, title")]).unwrap_err();
        assert!(e.contains("twice"), "{e}");
        let e = check(&laid_out(&[("big.return.lines", "title, artist, time")]).unwrap());
        assert!(e.is_empty(), "72 high holds three lines");
        let e = check(
            &laid_out(&[
                ("big.return", "h56"),
                ("big.return.lines", "title, artist, time"),
            ])
            .unwrap(),
        );
        assert!(
            e.join("").contains("`layout.big.return`: three lines"),
            "{e:?}"
        );
    }

    #[test]
    fn slots_that_break_the_contract_are_told_why() {
        let all = |lines: &[(&str, &str)]| check(&laid_out(lines).unwrap()).join("\n");
        let e = all(&[("big.like", "400,590")]);
        assert!(e.contains("Like sits in the seek bar's band"), "{e}");
        let e = all(&[("big.transport", "633 pitch 120")]);
        assert!(
            e.contains("`size.now_playing.big.row_top`: 544 × 100 at -32,633 runs off"),
            "{e}"
        );
        let e = all(&[("huge.page", "cover 432 @ 24,44")]);
        assert!(
            e.contains("`size.now_playing.huge.title_top`: at 24,374 overlaps cover_h"),
            "{e}"
        );
        // The cover alone may run under the status bar (Big Art); the codec line may not.
        let e = all(&[("big.page", "cover 240 @ 24,20")]);
        assert!(!e.contains("under the status bar"), "{e}");
        let e = all(&[("big.codec", "24,20")]);
        assert!(
            e.contains("`layout.big.codec`: starts at 20, under the status bar"),
            "{e}"
        );
        // A title on the veil sits on the cover by design; off it, it overlaps.
        let on = [
            ("big.page", "cover 480x540 @ 0,0"),
            ("big.veil", "0,424 480x116"),
            ("big.title", "24,434 w432"),
            ("big.rail", "0,562 w480"),
            ("big.extras", "toolbar"),
        ];
        assert!(!all(&on).contains("title_top"), "{}", all(&on));
        let off = [on[0], on[2], on[3], on[4]];
        assert!(all(&off).contains("title_top`: at 24,434 overlaps cover_h"));
        let e = all(&[("big.extras", "24,596 120x100")]);
        assert!(
            e.contains("`layout.big.extras`: shuffle, like and repeat get 40"),
            "{e}"
        );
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
            "`size.now_playing.huge.rail_top`: at 24,300 overlaps cover_h",
            "`size.library.big.chip_h`: 50 px is too small to tap; 56 or more",
            "`size.library.huge.chip_h`: 100 px does not fit in `chips_h` (76)",
            "`size.shelf.big.name_px`: two lines of text do not fit in a 84 px row",
            "`size.now_playing.big`: Like and Next overlap",
        ] {
            assert!(all.contains(want), "missing {want:?} in:\n{all}");
        }
    }
}
