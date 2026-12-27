//! The contract (`docs/PLAN_v0.5.md` Themes v2, T4): what a theme's numbers must still give the
//! listener, checked when the theme loads, with every finding named. Two levels (owner 12-15,
//! "almost anything anywhere"):
//!
//! - REFUSED, the theme does not load, like a parse error: a part off the panel, a size the code
//!   cannot draw (a band with no height), and a Now Playing with no way out of the theme
//!   ([`warn::way_out`]).
//! - WARNING, it loads and the verdict says what is unusual: parts over one another (the one drawn
//!   last takes the tap), a target under 56 px or a band under 44, a deleted control, text that
//!   would end in "…", parts in an unusual order, and every size-table check that is only taste.
//!
//! Every finding is a [`Mark`]: its level, the key to change, the part and the size it belongs
//! to. [`check`] gives the refusals as the parser's lines; [`report`] gives the lot.
//!
//! The speed budget is `cinder-host --check-theme`'s (`render_bench`).

use crate::canvas::{H, W};
use crate::sizes::{Sizes, Table};
use crate::{lib5, np5, shelf5};

mod lock;
mod places;
mod ret;
mod rows;
mod scene;
pub mod warn;
pub mod words;

pub use warn::{Level, Mark, Report};

/// The smallest target a theme should leave.
pub const TARGET: i32 = 56;
/// The smallest seek band and way back.
pub const BAND: i32 = 44;

struct Check<'a> {
    out: &'a mut Report,
    table: &'a str,
    size: &'a str,
}

impl Check<'_> {
    /// The key to change for `field`: parts only a slot places are named by their slot line.
    fn key(&self, field: &str) -> String {
        match field {
            "back" | "codec" | "clock" | "elapsed" | "facts" | "extras" => {
                format!("layout.{}.{field}", self.size)
            }
            _ => format!("size.{}.{}.{field}", self.table, self.size),
        }
    }

    fn slot(&self, field: &str) -> String {
        match self.table {
            "now_playing" => warn::slot_of(field).to_string(),
            _ => String::new(),
        }
    }

    fn fail(&mut self, field: &str, why: String) {
        let (key, slot) = (self.key(field), self.slot(field));
        self.out.refuse(&key, &slot, self.size, why);
    }

    fn warn(&mut self, field: &str, why: String) {
        let (key, slot) = (self.key(field), self.slot(field));
        self.out.warn(&key, &slot, self.size, why);
    }

    /// A finding about where taps go, said once (the toolbar has several targets).
    fn tap_warning(&mut self, slot: &str, why: String) {
        let key = format!("layout.{}.{slot}", self.size);
        let same = |m: &Mark| m.text == why && m.size == self.size;
        if !self.out.marks.iter().any(same) {
            self.out.warn(&key, slot, self.size, why);
        }
    }

    /// `v` (the field's value, or a span named by `field`) is at least `min`, or Cinder's own: a
    /// warning when it is not.
    fn at_least(&mut self, field: &str, v: i32, min: i32, cinder: i32) {
        let min = min.min(cinder);
        if v < min {
            self.warn(field, format!("{v} px is too small to tap; {min} or more"));
        }
    }
}

/// Every reason `s` is refused; empty when it loads.
pub fn check(s: &Sizes) -> Vec<String> {
    report(s).problems()
}

/// Everything the contract finds in `s`: the refusals and the warnings, as marks.
pub fn report(s: &Sizes) -> Report {
    let d = Sizes::default();
    let mut out = Report::default();
    for (i, size) in ["big", "crop", "huge"].iter().enumerate() {
        let mut c = Check {
            out: &mut out,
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
            ends: false,
        };
        now_playing(&mut c, g, &d.now_playing[i], sl, v);
        // A turned page draws none of Cinder's parts.
        if s.turned {
            continue;
        }
        // A theme with its own small cover keeps its layout at night (`np5::small_cover`).
        np_overlaps(&mut c, g, sl, v, !np5::small_cover(s));
        let before = c.out.marks.len();
        warn::deleted(c.out, c.size, sl);
        let said = c.out.marks.split_off(before);
        let missed = said
            .into_iter()
            .filter(|m| !scene::replaces(&s.scene[i], &m.slot));
        c.out.marks.extend(missed);
        warn::cut_text(c.out, c.size, g, sl);
    }
    scene::check(s, &mut out);
    warn::way_out(&mut out, s);
    for (i, size) in ["big", "huge"].iter().enumerate() {
        let mut c = Check {
            out: &mut out,
            table: "library",
            size,
        };
        library(&mut c, &s.library[i], &d.library[i]);
        let mut c = Check {
            out: &mut out,
            table: "shelf",
            size,
        };
        shelf(&mut c, &s.shelf[i], &d.shelf[i]);
    }
    lock::check(s, &mut out);
    ret::check(s, &mut out);
    rows::check(s, &mut out);
    places::check(s, &mut out);
    out
}

fn now_playing(c: &mut Check, g: &np5::Geo, cinder: &np5::Geo, sl: &np5::Slots, v: np5::Shown) {
    use np5::none;
    // A target is only checked while its part is there.
    use crate::now_playing::Hit;
    let present = |f: &str| match f {
        "heart" => !sl.gone_hit(Hit::Like),
        "side_w" => !(sl.gone_hit(Hit::Shuffle) && sl.gone_hit(Hit::Repeat)),
        "skip_w" => !(sl.gone(none::PREV) && sl.gone(none::NEXT)),
        "play_w" => !sl.gone(none::PLAY),
        _ => true,
    } && (f == "heart" || !sl.gone(none::TRANSPORT));
    for f in ["heart", "side_w", "skip_w", "play_w", "row_h"] {
        let (v, d) = (g.get(f).unwrap() as i32, cinder.get(f).unwrap() as i32);
        if present(f) {
            c.at_least(f, v, TARGET, d);
        }
    }
    let h = H as i32;
    if !sl.gone(none::TOOLBAR) {
        c.at_least("bar_top", h - g.bar_top, TARGET, h - cinder.bar_top);
        if g.bar_top >= h {
            // Nothing to draw it in.
            c.fail(
                "bar_top",
                format!("{} leaves the toolbar no room", g.bar_top),
            );
        } else if g.bar_top > h - BAND {
            c.warn(
                "bar_top",
                format!("{} leaves the toolbar no room", g.bar_top),
            );
        }
    }
    if !sl.gone(none::RAIL) {
        let band = g.rail_bot - g.rail_top;
        let min = BAND.min(cinder.rail_bot - cinder.rail_top);
        let why = format!("{band} px is too small to tap; {min} or more");
        if band < 1 {
            // A band with no height is nothing to draw or grab.
            c.fail("rail_bot", why);
        } else if band < min {
            c.warn("rail_bot", why);
        }
    }
    if g.top < crate::chrome::BAR5_H {
        c.warn(
            "top",
            format!("{} px leaves no room for the status bar", g.top),
        );
    }
    if let (Some(p), false) = (sl.pitch, sl.gone(none::TRANSPORT)) {
        if p < TARGET {
            let key = format!("layout.{}.transport", c.size);
            let why = format!("pitch {p} px puts the controls closer than {TARGET} px");
            c.out.warn(&key, "transport", c.size, why);
        }
    }
    let across = 2 * g.side_w + 2 * g.skip_w + g.play_w;
    if across > W as i32 - 20 && !sl.gone(none::TRANSPORT) {
        c.warn(
            "play_w",
            format!(
                "the five controls are {across} px across; the screen holds {}",
                W - 20
            ),
        );
    }
    if g.title_lh < g.title_px as i32 && !sl.gone(none::TITLE) {
        c.warn("title_lh", "a line is shorter than the title's text".into());
    }
    // Parts may go anywhere, in any order and over one another: where they go is the theme's
    // choice (owner 12-06, 12-15). Over one another is a warning; off the panel is not allowed.
    // 2 px is the title's descender over the heart. A part on the theme's veil (Big Art) sits on
    // the cover by design.
    let parts = np5::parts(g, sl, v);
    let on_veil = |b: &(i32, i32, i32, i32)| {
        sl.veil.is_some_and(|(x, y, w, h)| {
            b.0 >= x && b.1 >= y && b.0 + b.2 <= x + w && b.1 + b.3 <= y + h
        })
    };
    for (i, (first, a)) in parts.iter().enumerate() {
        for (field, b) in &parts[i + 1..] {
            // The back arrow sits on the cover, as the lyrics chip does.
            if *first == "cover_h" && (on_veil(b) || *field == "back") {
                continue;
            }
            if (*first, *field) == ("times_base", "row_top") && np5::clears_the_times(g, sl) {
                continue;
            }
            let ox = (a.0 + a.2).min(b.0 + b.2) - a.0.max(b.0);
            let oy = (a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1);
            if ox > 0 && oy > 2 {
                let (p, q) = (warn::slot_of(first), warn::slot_of(field));
                let key = format!("layout.{}.{q}", c.size);
                let why = format!("{} and {} overlap", warn::plain(p), warn::plain(q));
                c.out.warn(&key, q, c.size, why);
            }
        }
    }
    warn::order(c.out, c.size, &parts);
    for (field, (x, y, w, ph)) in parts {
        if w == 0 {
            continue;
        }
        if x < 0 || y < 0 || x + w > W as i32 || y + ph > h {
            c.fail(field, format!("{w} × {ph} at {x},{y} runs off the screen"));
        } else if y < crate::chrome::BAR5_H && field != "cover_h" {
            // The cover alone may run under the bar (Big Art): it is a picture, and its taps
            // start below the bar.
            c.warn(field, format!("starts at {y}, under the status bar"));
        }
    }
    if let np5::slots::Extras::Band((_, _, w, bh)) = sl.extras {
        if w / 3 < TARGET || bh < TARGET {
            c.warn(
                "extras",
                format!(
                    "shuffle, like and repeat get {} × {bh} px each; {TARGET} or more",
                    w / 3
                ),
            );
        }
    }
}

/// What a target is called in a warning, and the part it belongs to.
fn target(hit: crate::now_playing::Hit) -> (&'static str, &'static str) {
    use crate::now_playing::Hit;
    match hit {
        Hit::Lyrics => ("the lyrics button", "page"),
        Hit::Like => ("the heart", "like"),
        Hit::Back => ("the back arrow", "back"),
        Hit::Info => ("the title", "title"),
        Hit::PlayPause => ("Play", "transport"),
        Hit::Prev => ("Previous", "transport"),
        Hit::Next => ("Next", "transport"),
        Hit::Shuffle => ("Shuffle", "transport"),
        Hit::Repeat => ("Repeat", "transport"),
        Hit::Toolbar(_) => ("the bottom buttons", "toolbar"),
        Hit::Menu => ("the menu", ""),
    }
}

/// A tap goes to the part drawn last, so targets may cover one another; this says where they do,
/// and where one sits in the seek bar's grab band. The band behind the title (this song's
/// actions) is left out: the heart and lyrics sit on it on purpose, and a tap finds them first.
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
        if !sl.gone(np5::none::RAIL) {
            for (hit, _, y, _, h) in &rects {
                if *y < l.rail.grab_bot && l.rail.grab_top < y + h {
                    let (name, slot) = target(*hit);
                    let text = format!("{name} is in the seek bar's tap area{when}");
                    c.tap_warning(slot, text);
                }
            }
        }
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                let ox = (a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1);
                let oy = (a.2 + a.4).min(b.2 + b.4) - a.2.max(b.2);
                if ox > 0 && oy > 0 {
                    let ((p, _), (q, slot)) = (target(a.0), target(b.0));
                    if p != q {
                        let text = format!("the tap areas of {p} and {q} overlap{when}: {p} wins");
                        c.tap_warning(slot, text);
                    }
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
    // The arranged page's bands, unless a theme takes one away (0). Shuffle keeps 12 px of air.
    for (f, least) in [("tools_h", BAND), ("shuffle_h", BAND + 12)] {
        let (v, d) = (g.get(f).unwrap() as i32, cinder.get(f).unwrap() as i32);
        if v > 0 {
            c.at_least(f, v, least, d);
        }
    }
    let inside = [
        // Two rows of chips and the 8 px between them (owner 12-16).
        ("chip_h", 2 * g.chip_h + 8, g.chips_h, "chips_h"),
        ("cover", g.cover, g.row_h, "row_h"),
        ("sub_base", g.sub_base, g.row_h, "row_h"),
        ("ret_cover", g.ret_cover, g.ret_h, "ret_h"),
        ("play", g.play, g.ret_h, "ret_h"),
    ];
    for (field, v, room, of) in inside {
        if v > room {
            c.warn(field, format!("{v} px does not fit in `{of}` ({room})"));
        }
    }
    if g.title_base >= g.sub_base {
        c.warn(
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
            c.warn(field, format!("text of {px} px does not fit in {room}"));
        }
    }
    let list = g.top + g.head_h + g.chips_h;
    if list + g.row_h > H as i32 - g.ret_h {
        c.warn("row_h", "the Library has no room for one row".into());
    }
}

fn shelf(c: &mut Check, g: &shelf5::Geo, cinder: &shelf5::Geo) {
    c.at_least("row", g.row, TARGET, cinder.row);
    if (g.name_px + g.sub_px) as i32 > g.row {
        c.warn(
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
        assert_eq!(report(&Sizes::default()), Report::default());
        // And every theme that ships loads without a warning.
        for d in crate::look::builtins() {
            assert_eq!(d.warnings, Vec::<String>::new(), "{}", d.id);
        }
    }

    /// Every refusal, then every warning, one to a line.
    fn told(s: &Sizes) -> String {
        let r = report(s);
        [r.problems(), r.warnings()].concat().join("\n")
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
            ends: false,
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
            ends: false,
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
        assert_eq!(told(&laid_out(&board).unwrap()), "");
        let top = laid_out(&[("huge.return", "h72 at top")]).unwrap();
        assert_eq!(told(&top), "");
        let e = laid_out(&[("big.return", "h50")]).unwrap_err();
        assert!(e.contains("ret_h"), "{e}");
        let e = laid_out(&[("big.return.lines", "title, title")]).unwrap_err();
        assert!(e.contains("twice"), "{e}");
        let e = told(&laid_out(&[("big.return.lines", "title, artist, time")]).unwrap());
        assert!(e.is_empty(), "72 high holds three lines");
        // Three lines in a 56 px bar: taste, so it loads with a warning.
        let s = laid_out(&[
            ("big.return", "h56"),
            ("big.return.lines", "title, artist, time"),
        ])
        .unwrap();
        assert!(check(&s).is_empty());
        assert!(
            report(&s)
                .warnings()
                .join("")
                .contains("three lines need a bar 72 px high"),
            "{}",
            told(&s)
        );
    }

    #[test]
    fn slots_that_break_the_contract_are_told_why() {
        let all = |lines: &[(&str, &str)]| told(&laid_out(lines).unwrap());
        // Like in the seek bar's band: a warning, and it loads.
        let s = laid_out(&[("big.like", "400,590")]).unwrap();
        assert!(check(&s).is_empty());
        let e = told(&s);
        assert!(e.contains("the heart is in the seek bar's tap area"), "{e}");
        // Off the panel is refused, in the old words.
        let s = laid_out(&[("big.transport", "633 pitch 120")]).unwrap();
        assert!(
            check(&s)
                .join("")
                .contains("`size.now_playing.big.row_top`: 544 × 100 at -32,633 runs off"),
            "{:?}",
            check(&s)
        );
        // A cover over the title: a warning that names both parts and the line to change.
        let s = laid_out(&[("huge.page", "cover 432 @ 24,44")]).unwrap();
        assert!(check(&s).is_empty());
        let r = report(&s);
        assert!(
            r.warnings()
                .contains(&"the cover and the title overlap (huge)".to_string()),
            "{}",
            told(&s)
        );
        let m = r
            .marks
            .iter()
            .find(|m| m.text.contains("cover and the title"))
            .unwrap();
        assert_eq!(
            (m.level, m.key.as_str(), m.slot.as_str(), m.size.as_str()),
            (Level::Warning, "layout.huge.title", "title", "huge")
        );
        // The cover alone may run under the status bar (Big Art); the codec line may not (warning).
        let e = all(&[("big.page", "cover 240 @ 24,20")]);
        assert!(!e.contains("under the status bar"), "{e}");
        let s = laid_out(&[("big.codec", "24,20")]).unwrap();
        assert!(check(&s).is_empty());
        let m = report(&s);
        let m = m.marks.iter().find(|m| m.slot == "codec").unwrap();
        assert_eq!(
            (m.level, m.key.as_str(), m.text.as_str()),
            (
                Level::Warning,
                "layout.big.codec",
                "starts at 20, under the status bar"
            )
        );
        // A title on the veil sits on the cover by design; off it, it overlaps.
        let on = [
            ("big.page", "cover 480x540 @ 0,0"),
            ("big.veil", "0,424 480x116"),
            ("big.title", "24,434 w432"),
            ("big.rail", "0,562 w480"),
            ("big.extras", "toolbar"),
        ];
        assert!(!all(&on).contains("page and title"), "{}", all(&on));
        let off = [on[0], on[2], on[3], on[4]];
        assert!(all(&off).contains("the cover and the title overlap"));
        let s = laid_out(&[("big.extras", "24,596 120x100")]).unwrap();
        assert!(check(&s).is_empty());
        assert!(
            told(&s).contains("shuffle, like and repeat get 40"),
            "{}",
            told(&s)
        );
    }

    #[test]
    fn the_arranged_librarys_bands_are_checked() {
        let mut s = Sizes::default();
        // The tabs and the words are the only way to some lists: they cannot be taken away.
        for k in ["library.big.tabs_h", "library.big.switch_h"] {
            assert!(s.set(k, "0").is_err(), "{k}");
        }
        s.set("library.big.shuffle_h", "40").unwrap();
        s.set("library.big.tools_h", "0").unwrap();
        let all = told(&s);
        assert!(
            all.contains("40 px is too small to tap; 56 or more (big)"),
            "{all}"
        );
        assert!(!all.contains("tools_h"), "{all}");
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
        // All of it is taste: the theme loads.
        assert_eq!(check(&s), Vec::<String>::new());
        let all = told(&s);
        for want in [
            "48 px is too small to tap; 56 or more (big)",
            "the cover and the seek bar overlap (huge)",
            "50 px is too small to tap; 56 or more (big)",
            "208 px does not fit in `chips_h` (164) (huge)",
            "two lines of text do not fit in a 84 px row (big)",
            "the tap areas of Next and the heart overlap: Next wins (big)",
        ] {
            assert!(all.contains(want), "missing {want:?} in:\n{all}");
        }
        // The winner the warning names is the one a tap gets: the earlier target.
        let v = np5::Shown {
            size: np5::Size::Big,
            crop: false,
            small: false,
            ends: false,
        };
        let l = np5::layout_of(&s.now_playing[0], &s.np_slots[0], v, true, 5);
        use crate::now_playing::Hit;
        let [next, heart] = [Hit::Next, Hit::Like].map(|h| l.at(h).unwrap().bounds());
        let (x, y) = (next.0.max(heart.0), next.1.max(heart.1));
        assert!(
            y < heart.1 + heart.3 && x < heart.0 + heart.2,
            "they overlap"
        );
        assert_eq!(l.hit(x, y), Some(Hit::Next));
        // Zero height is not taste: a seek band of nothing, a toolbar below the panel.
        let mut s = Sizes::default();
        s.set("now_playing.big.rail_bot", "560").unwrap();
        s.set("now_playing.big.bar_top", "800").unwrap();
        let e = check(&s).join("\n");
        assert!(
            e.contains("`size.now_playing.big.rail_bot`: -25 px is too small to tap; 28 or more"),
            "{e}"
        );
        assert!(
            e.contains("`size.now_playing.big.bar_top`: 800 leaves the toolbar no room"),
            "{e}"
        );
    }
}
