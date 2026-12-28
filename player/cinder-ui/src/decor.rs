//! A theme's own words and boxes on Now Playing and the lock (owner 12-22: things a theme can add
//! that Cinder does not draw), up to six of each at a size:
//!
//! ```text
//! layout.big.box.1       = 0,44 480x42 fill colour accent round 0      # or `outline`; `over` the cover
//! layout.big.text.1      = 24,52 w240 size 24 align left colour bg font narrow weight 700 "DEPARTURES"
//! layout.big.text.2      = 256,52 w200 size 20 align right "Track {n} of {count}"
//! layout.big.lock.text.1 = 24,300 w432 size 30 align center cells "{clock}"
//! ```
//!
//! The words come last, in double quotes, and may hold live fields ([`FIELDS`]). `x,y` is the
//! box's top-left corner. Nothing here takes a tap, so nothing here can get in the way of one:
//! boxes lie under everything (`over`: over the cover, under the title), words on top. A theme's
//! own seek bars and signs ([`marks`]) are drawn just under the words.

use crate::canvas::Canvas;
use crate::look::parts::Ink;
use crate::look::FontV;
use crate::now_playing::NowPlaying;
use crate::slots::{pair, within, Rect, Spot};
use crate::text::{self, Family, FontSet, TextStyle, Weight};
use crate::theme::Theme;
use crate::widgets::fill_rect;
use embedded_graphics::pixelcolor::Rgb888;

mod marks;

/// How many texts and how many boxes a size takes.
pub const MOST: usize = 6;
pub const TEXTS: [&str; MOST] = ["text.1", "text.2", "text.3", "text.4", "text.5", "text.6"];
pub const BOXES: [&str; MOST] = ["box.1", "box.2", "box.3", "box.4", "box.5", "box.6"];
pub const BARS: [&str; 3] = ["bar.1", "bar.2", "bar.3"];
pub const ICONS: [&str; MOST] = ["icon.1", "icon.2", "icon.3", "icon.4", "icon.5", "icon.6"];
/// The most characters a text holds.
const LONGEST: usize = 80;
/// Nothing goes on the status bar.
const TOP: i32 = crate::chrome::BAR5_H;

/// What `{name}` in a text stands for.
/// `track` is the song's number on its album; `n` is its place in the queue.
pub const FIELDS: [&str; 17] = [
    "title", "artist", "album", "n", "count", "kind", "clock", "date", "played", "left", "length",
    "next", "battery", "year", "track", "khz", "kbps",
];
/// The first three of [`FIELDS`] in capitals.
const CAPS: [&str; 3] = ["TITLE", "ARTIST", "ALBUM"];

/// The live values, in [`FIELDS`]' order; one that is not known here is empty.
#[derive(Default)]
pub struct Values(pub [String; 17]);

#[derive(Clone, Debug, PartialEq)]
pub struct Words {
    x: i32,
    y: i32,
    w: i32,
    size: i32,
    align: &'static str,
    ink: Ink,
    font: Option<FontV>,
    weight: Weight,
    /// Each letter on a card of its own, as a station board or a counter shows it.
    cells: bool,
    words: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    rect: Rect,
    outline: bool,
    ink: Ink,
    round: i32,
    over: bool,
}

/// One size's words, boxes, seek bars and signs, by number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decor {
    texts: [Option<Words>; MOST],
    boxes: [Option<Block>; MOST],
    bars: [Option<marks::Bar>; BARS.len()],
    icons: [Option<marks::Icon>; MOST],
    /// The page these lie on is turned (`np.turn`): words and boxes only.
    turned: bool,
}

/// Whether `slot` is one of these lines.
pub fn is(slot: &str) -> bool {
    [&TEXTS[..], &BOXES, &BARS, &ICONS]
        .iter()
        .any(|k| k.contains(&slot))
}

const ALIGN: [&str; 3] = ["left", "center", "right"];

fn ink(v: Option<&str>) -> Result<Ink, String> {
    v.and_then(Ink::any)
        .ok_or_else(|| format!("`colour` wants {}", Ink::WORDS))
}

/// `words` with their fields filled in; `None` when they are all fields and none has a value
/// (nothing playing), so "/ " is not left standing.
pub(crate) fn filled(words: &str, v: &Values) -> Option<String> {
    let (mut out, mut any, mut live) = (words.to_string(), false, false);
    for (i, f) in FIELDS.iter().chain(&CAPS).enumerate() {
        if !fields(words).any(|named| named == *f) {
            continue;
        }
        // Capitals are made only for words that ask: this runs every frame.
        let val: std::borrow::Cow<str> = match i.checked_sub(FIELDS.len()) {
            None => v.0[i].as_str().into(),
            Some(c) => v.0[c].to_uppercase().into(),
        };
        live = true;
        any |= !val.is_empty();
        out = out.replace(&format!("{{{f}}}"), &val);
    }
    (any || !live).then_some(out)
}

/// Each `{field}` in `words`, known or not.
fn fields(words: &str) -> impl Iterator<Item = &str> {
    (words.split('{').skip(1))
        .filter_map(|s| s.split_once('}'))
        .map(|(field, _)| field)
}

/// Whether `words` hold the live field `field`, whatever its case: `{ALBUM}` needs the album looked
/// up as `{album}` does. No allocation, for this is asked every frame.
pub(crate) fn names(words: &str, field: &str) -> bool {
    fields(words).any(|f| f.eq_ignore_ascii_case(field))
}

/// A `{field}` no value stands for: it is drawn as it is written, as an unfinished `{` is.
fn unknown(words: &str) -> Option<&str> {
    fields(words).find(|f| !FIELDS.contains(f) && !CAPS.contains(f))
}

fn text(v: &str, turned: bool) -> Result<Words, String> {
    const WANT: &str = "`24,52 w240 size 24 align left \"Side A\"`, with `colour`, `font`, `weight` and `cells` if you like";
    let (head, words) = v
        .split_once('"')
        .and_then(|(h, r)| Some((h, r.strip_suffix('"')?)))
        .ok_or("wants its words last, in double quotes: `24,52 w240 size 24 \"Side A\"`")?;
    let n = words.chars().count();
    if n == 0 || n > LONGEST || words.contains('"') {
        return Err(format!(
            "wants 1 to {LONGEST} characters between the quotes"
        ));
    }
    let mut it = head.split_whitespace();
    let (wide, high) = crate::scene::page(turned);
    let (x, y) = it
        .next()
        .and_then(pair)
        .ok_or_else(|| format!("wants {WANT}"))?;
    let x = within(x, 0, wide, "x")?;
    let w = (it.next().and_then(|s| s.strip_prefix('w')))
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("wants {WANT}"))?;
    let w = within(w, 44, wide - x, "width")?;
    // A turned page has no status bar to keep clear of.
    let top = if turned { 0 } else { TOP };
    let mut t = Words {
        x,
        y: within(y, top, high - 12, "y")?,
        w,
        size: 22,
        align: ALIGN[0],
        ink: Ink::Ink,
        font: None,
        weight: Weight::Regular,
        cells: false,
        words: words.into(),
    };
    while let Some(k) = it.next() {
        match k {
            "cells" => t.cells = true,
            "size" => {
                let px = it.next().and_then(|n| n.parse().ok());
                t.size = within(px.ok_or("`size` wants whole pixels")?, 12, 160, "size")?;
            }
            "align" => {
                let a = it.next().unwrap_or("");
                t.align = (ALIGN.iter().find(|o| **o == a))
                    .ok_or_else(|| format!("`align` wants {}", ALIGN.join(" | ")))?;
            }
            "colour" => t.ink = ink(it.next())?,
            "font" => {
                let f = it.next().and_then(FontV::parse);
                t.font = Some(f.ok_or_else(|| format!("`font` wants {}", FontV::words()))?);
            }
            "weight" => {
                let w = it.next().and_then(crate::look::weight);
                t.weight = w.ok_or("`weight` wants 300 | 400 | 600 | 700 | 800")?;
            }
            _ => return Err(format!("does not know `{k}`")),
        }
    }
    within(t.y + t.height(), 0, high, "its foot")?;
    Ok(t)
}

/// `x,y` and `<w>x<h>`: a box on the screen, clear of the status bar.
fn area<'a>(
    it: &mut impl Iterator<Item = &'a str>,
    want: &str,
    turned: bool,
) -> Result<Rect, String> {
    let (wide, high) = crate::scene::page(turned);
    let (x, y) = it
        .next()
        .and_then(pair)
        .ok_or_else(|| format!("wants {want}"))?;
    let x = within(x, 0, wide, "x")?;
    let (w, h) = it
        .next()
        .and_then(|s| s.split_once('x'))
        .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
        .ok_or_else(|| format!("wants {want}"))?;
    let y = within(y, if turned { 0 } else { TOP }, high - 1, "y")?;
    let w = within(w, 1, wide - x, "width")?;
    Ok((x, y, w, within(h, 1, high - y, "height")?))
}

fn block(v: &str, turned: bool) -> Result<Block, String> {
    const WANT: &str = "`0,44 480x42 fill`, with `colour`, `round` and `over` if you like";
    let mut it = v.split_whitespace();
    let mut b = Block {
        rect: area(&mut it, WANT, turned)?,
        outline: false,
        ink: Ink::Panel,
        round: 0,
        over: false,
    };
    while let Some(k) = it.next() {
        match k {
            "fill" => b.outline = false,
            "outline" => b.outline = true,
            "over" => b.over = true,
            "colour" => b.ink = ink(it.next())?,
            "round" => {
                let r = it.next().and_then(|n| n.parse().ok());
                b.round = within(r.ok_or("`round` wants whole pixels")?, 0, 400, "round")?;
            }
            _ => return Err(format!("does not know `{k}`")),
        }
    }
    Ok(b)
}

impl Words {
    /// The letters' line, descenders in. Cells stand a little clear of theirs.
    fn height(&self) -> i32 {
        self.size * if self.cells { 14 } else { 12 } / 10
    }

    fn line(&self) -> String {
        let mut s = format!(
            "{},{} w{} size {} align {} colour {}",
            self.x,
            self.y,
            self.w,
            self.size,
            self.align,
            self.ink.word()
        );
        if let Some(f) = self.font {
            s += &format!(" font {}", f.token());
        }
        s += &format!(" weight {}", crate::keys::weight(self.weight));
        if self.cells {
            s += " cells";
        }
        format!("{s} \"{}\"", self.words)
    }

    fn style(&self, col: Rgb888) -> TextStyle {
        let (face, px) = (Family::Sans, self.size as f32);
        crate::np5::paint::styled(self.font, face, self.weight, px, col, 0.0)
    }

    /// A card's width.
    fn cell(&self) -> i32 {
        self.size * 8 / 10
    }

    /// Why these words do not show as they are meant to, if they do not. `slides`: long ones do.
    fn odd(&self, f: &FontSet, v: &Values, slides: bool) -> Option<String> {
        if let Some(field) = unknown(&self.words) {
            return Some(format!(
                "{{{field}}} stands for nothing the player knows, so it is shown as it is written"
            ));
        }
        let none = |ch: &char| text::probe_glyph(f, *ch) == u8::MAX;
        // Scripts Sony's own fonts have are drawn on the player, whatever this computer has.
        let missing = (self.words.chars()).find(|ch| none(ch) && !text::device_chain_covers(*ch));
        if let Some(ch) = missing {
            return Some(format!("the player's letters have no {ch}"));
        }
        let words = filled(&self.words, v)?;
        let (n, room) = (words.chars().count() as i32, self.w / self.cell());
        if self.cells {
            return (n > room).then(|| format!("only the first {room} letters have a card"));
        }
        let w = text::measure(f, &words, &self.style(Rgb888::new(0, 0, 0)));
        (!slides && w > self.w as f32).then(|| {
            format!("\u{201c}{words}\u{201d} is wider than its box, so its end is cut off")
        })
    }

    fn draw(&self, c: &mut Canvas, t: &Theme, f: &FontSet, v: &Values, slide: bool, turned: bool) {
        // Filling and measuring the line is most of its cost: not for a frame of other rows. A
        // size's room around the box, for letters that reach out of it.
        let (_, y, _, h) = crate::scene::phys(turned, (self.x, self.y, self.w, self.height()));
        if !c.sees(y - self.size, h + 2 * self.size) {
            return;
        }
        let Some(words) = filled(&self.words, v) else {
            return;
        };
        let col = self.ink.on(t);
        let px = self.size as f32;
        let st = self.style(col);
        if self.cells {
            return self.board(c, t, f, &words, &st, turned);
        }
        let w = text::measure(f, &words, &st);
        let room = self.w as f32;
        let spare = (room - w).max(0.0);
        let x = self.x as f32
            + match self.align {
                "center" => spare / 2.0,
                "right" => spare,
                _ => 0.0,
            };
        let base = self.y as f32 + px * 0.95;
        if turned {
            // The page's columns are the panel's rows.
            let tail = match slide && w > room {
                true => crate::widgets::slid(w - room),
                false => 0.0,
            };
            let shown = match slide {
                true => words,
                false => crate::widgets::fit(f, &words, &st, room),
            };
            c.set_clip_y(self.x, self.x + self.w);
            text::draw_land(c, f, (x - tail, base), &shown, &st, f32::MAX);
            c.clear_clip();
        } else if slide {
            crate::widgets::marquee(c, f, x, base, &words, &st, room);
        } else {
            text::draw(
                c,
                f,
                x,
                base,
                &crate::widgets::fit(f, &words, &st, room),
                &st,
            );
        }
    }

    /// A letter a card, each card split across its middle. What does not fit is left off.
    fn board(
        &self,
        c: &mut Canvas,
        t: &Theme,
        f: &FontSet,
        words: &str,
        st: &TextStyle,
        turned: bool,
    ) {
        let (cw, h) = (self.cell(), self.height());
        let n = (words.chars().count() as i32).min(self.w / cw);
        let spare = self.w - n * cw;
        let x0 = self.x
            + match self.align {
                "center" => spare / 2,
                "right" => spare,
                _ => 0,
            };
        // Every card, then every letter: a W is as wide as its card, and the next one would cut it.
        for i in 0..n {
            let x = x0 + i * cw;
            let (px, py, pw, ph) = crate::scene::phys(turned, (x + 1, self.y, cw - 2, h));
            crate::look::fill_round(c, px, py, pw, ph, 3, t.panel);
            let cut = (x + 1, self.y + h / 2, cw - 2, 1);
            let (px, py, pw, ph) = crate::scene::phys(turned, cut);
            fill_rect(c, px, py, pw, ph, t.bg);
        }
        let st = TextStyle {
            size: st.size * 0.85,
            ..*st
        };
        let base = self.y as f32 + h as f32 / 2.0 + st.size * 0.36;
        for (i, ch) in (0..n).zip(words.chars()) {
            let s = ch.to_uppercase().to_string();
            let left = (cw as f32 - text::measure(f, &s, &st)) / 2.0;
            let at = ((x0 + i * cw) as f32 + left, base);
            match turned {
                true => text::draw_land(c, f, at, &s, &st, f32::MAX),
                false => text::draw(c, f, at.0, at.1, &s, &st),
            };
        }
    }
}

impl Block {
    fn line(&self) -> String {
        let (x, y, w, h) = self.rect;
        let kind = if self.outline { "outline" } else { "fill" };
        let over = if self.over { " over" } else { "" };
        let ink = self.ink.word();
        format!(
            "{x},{y} {w}x{h} {kind} colour {ink} round {}{over}",
            self.round
        )
    }

    fn draw(&self, c: &mut Canvas, t: &Theme, turned: bool) {
        let ((x, y, w, h), col) = (crate::scene::phys(turned, self.rect), self.ink.on(t));
        if self.outline {
            crate::look::stroke_round(c, x, y, w, h, self.round, col, 2);
        } else {
            crate::look::fill_round(c, x, y, w, h, self.round, col);
        }
    }
}

impl Decor {
    /// Set `slot` ([`is`]) from its line; `none` takes it away.
    pub fn set(&mut self, slot: &str, v: &str, turned: bool) -> Result<(), String> {
        let gone = v.trim() == "none";
        self.turned = turned;
        if let Some(i) = TEXTS.iter().position(|s| *s == slot) {
            self.texts[i] = (!gone).then(|| text(v, turned)).transpose()?;
        } else if let Some(i) = BOXES.iter().position(|s| *s == slot) {
            self.boxes[i] = (!gone).then(|| block(v, turned)).transpose()?;
        } else if let Some(i) = BARS.iter().position(|s| *s == slot) {
            self.bars[i] = (!gone).then(|| marks::bar(v)).transpose()?;
        } else if let Some(i) = ICONS.iter().position(|s| *s == slot) {
            self.icons[i] = (!gone).then(|| marks::icon(v)).transpose()?;
        }
        Ok(())
    }

    pub(crate) fn has_words(&self) -> bool {
        self.texts.iter().any(Option::is_some)
    }

    /// Whether some words hold the live field `field`: the player looks up only what is shown.
    pub(crate) fn names(&self, field: &str) -> bool {
        (self.texts.iter().flatten()).any(|w| names(&w.words, field))
    }

    /// Each line of words that will not show as it is meant to, and why.
    pub(crate) fn odd(&self, f: &FontSet, v: &Values, slides: bool) -> Vec<(&'static str, String)> {
        (TEXTS.iter().zip(&self.texts))
            .filter_map(|(s, w)| Some((*s, w.as_ref()?.odd(f, v, slides)?)))
            .collect()
    }

    /// The boxes under everything, or those over the cover.
    pub fn boxes(&self, c: &mut Canvas, t: &Theme, over: bool) {
        for b in self.boxes.iter().flatten().filter(|b| b.over == over) {
            b.draw(c, t, self.turned);
        }
    }

    /// The seek bars, the signs, then the words, for what `np` plays. `slide`: words too long for
    /// their box slide, as a title does; else they end in "…".
    pub fn over(
        &self,
        c: &mut Canvas,
        t: &Theme,
        f: &FontSet,
        np: &NowPlaying,
        v: &Values,
        slide: bool,
    ) {
        if !self.turned {
            for b in self.bars.iter().flatten() {
                b.draw(c, t, np);
            }
            for i in self.icons.iter().flatten() {
                i.draw(c, t, np);
            }
        }
        for w in self.texts.iter().flatten() {
            w.draw(c, t, f, v, slide, self.turned);
        }
    }

    /// Every one with its box and its line, for the editor: boxes first, so words lie on top.
    pub fn spots(&self) -> Vec<Spot> {
        let spot = |slot, rect, value| Spot {
            slot,
            rect: crate::scene::phys(self.turned, rect),
            value,
            ..Default::default()
        };
        let boxes = (BOXES.iter().zip(&self.boxes))
            .filter_map(|(s, b)| b.as_ref().map(|b| spot(*s, b.rect, b.line())));
        let texts = TEXTS.iter().zip(&self.texts).filter_map(|(s, w)| {
            w.as_ref()
                .map(|w| spot(*s, (w.x, w.y, w.w, w.height()), w.line()))
        });
        let bars = (BARS.iter().zip(&self.bars))
            .filter_map(|(s, b)| b.as_ref().map(|b| spot(*s, b.rect, b.line())));
        let icons = (ICONS.iter().zip(&self.icons))
            .filter_map(|(s, i)| i.as_ref().map(|i| spot(*s, i.rect(), i.line())));
        boxes.chain(bars).chain(icons).chain(texts).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{H, W};

    fn one(slot: &str, v: &str) -> Result<Decor, String> {
        let mut d = Decor::default();
        d.set(slot, v, false).map(|_| d)
    }

    #[test]
    fn a_line_comes_back_as_it_was_read() {
        for (slot, v) in [
            (
                "text.1",
                "24,52 w240 size 24 align left colour bg font narrow weight 700 \"SIDE A\"",
            ),
            (
                "text.6",
                "24,300 w432 size 60 align center colour #aabbcc weight 300 cells \"{clock}\"",
            ),
            ("box.1", "0,44 480x42 fill colour accent round 0"),
            ("box.6", "10,60 460x1 outline colour #112233 round 8 over"),
            ("bar.1", "24,736 432x24 colour accent"),
            ("bar.3", "0,790 480x10 style edge colour #aabbcc"),
            ("icon.1", "24,60 size 32 heart colour accent"),
            ("icon.6", "440,700 size 40 state colour ink"),
        ] {
            let d = one(slot, v).unwrap();
            assert_eq!(d.spots()[0].value, v);
            let mut gone = d.clone();
            gone.set(slot, "none", false).unwrap();
            assert_eq!(gone, Decor::default());
        }
    }

    #[test]
    fn a_bad_line_says_what_it_wants() {
        let e = |s, v| one(s, v).unwrap_err();
        assert!(e("text.1", "24,52 w240 Side A").contains("double quotes"));
        assert!(e("text.1", "24,10 w240 \"a\"").contains("y 10"));
        assert!(e("text.1", "24,780 w240 size 40 \"a\"").contains("foot"));
        assert!(e("text.1", "400,60 w240 \"a\"").contains("width"));
        assert!(e("box.1", "0,60 480x900").contains("height"));
        assert!(e("box.1", "0,60 480x20 colour pink").contains("accent"));
        assert!(e("box.1", "0,60 480x20 wavy").contains("`wavy`"));
        assert!(e("bar.1", "0,60 480x90").contains("height"));
        assert!(e("bar.1", "0,60 480x20 style zigzag").contains("ticks"));
        assert!(e("icon.1", "0,60 size 30").contains("heart"));
        assert!(e("icon.1", "0,60 cat").contains("`cat`"));
        assert!(e("icon.1", "460,60 size 40 note").contains("right side"));
    }

    /// Every style stays inside the box its line gives, at both ends of the song and between.
    #[test]
    fn a_seek_bar_keeps_to_its_box() {
        let (f, t) = (FontSet::load(), Theme::day());
        for style in crate::look::RailV::words().split(" | ") {
            for at in [0.0, 0.37, 1.0] {
                for h in [8, 24, 60] {
                    let d = one("bar.1", &format!("60,300 360x{h} style {style}")).unwrap();
                    let mut c = Canvas::new();
                    crate::look::clear_page(&mut c, &t, 0, H as i32);
                    let blank = c.buf.clone();
                    let np = NowPlaying {
                        progress: at,
                        ..crate::np5::sample()
                    };
                    d.over(&mut c, &t, &f, &np, &Values::default(), false);
                    let out = (0..W * H).filter(|i| c.buf[*i] != blank[*i]).find(|i| {
                        let (x, y) = ((i % W) as i32, (i / W) as i32);
                        !(60..=420).contains(&x) || !(299..=300 + h).contains(&y)
                    });
                    let where_ = out.map(|i| (i % W, i / W));
                    assert_eq!(where_, None, "{style} {h} px at {at}");
                    assert!(c.buf != blank, "{style} {h} px at {at} drew nothing");
                }
            }
        }
    }

    /// A heart is there while the song is liked, and nothing is while nothing plays.
    #[test]
    fn a_sign_follows_its_state() {
        let (f, t) = (FontSet::load(), Theme::day());
        let draws = |line: &str, np: NowPlaying| {
            let mut c = Canvas::new();
            let blank = c.buf.clone();
            let d = one("icon.1", line).unwrap();
            d.over(&mut c, &t, &f, &np, &Values::default(), false);
            c.buf != blank
        };
        let np = crate::np5::sample;
        let heart = "24,60 size 40 heart";
        assert!(draws(heart, np()));
        assert!(!draws(
            heart,
            NowPlaying {
                liked: false,
                ..np()
            }
        ));
        assert!(!draws(
            "24,60 size 40 state",
            NowPlaying { title: "", ..np() }
        ));
        assert!(!draws(
            "24,60 size 40 repeat",
            NowPlaying { repeat: 0, ..np() }
        ));
    }

    #[test]
    fn fields_fill_and_an_empty_one_leaves_nothing_behind() {
        let d = one("text.1", "24,52 w240 \"Track {n} of {count}\"").unwrap();
        let w = d.texts[0].as_ref().unwrap();
        let mut v = Values::default();
        assert_eq!(filled(&w.words, &v), None);
        (v.0[3], v.0[4]) = ("3".into(), "12".into());
        assert_eq!(filled(&w.words, &v).unwrap(), "Track 3 of 12");
        assert!(d.names("count") && !d.names("date"));
        let d2 = one("text.1", "24,52 w240 \"{ALBUM}\"").unwrap();
        assert!(d2.names("album"));
        // One still being typed, and one from a later player, are words like any other.
        for words in ["Track {", "Track {n", "{nope}"] {
            let d = one("text.1", &format!("24,52 w240 \"{words}\"")).unwrap();
            let w = d.texts[0].as_ref().unwrap();
            assert_eq!(filled(&w.words, &Values::default()).unwrap(), words);
        }
        let d = one("text.1", "24,52 w240 \"{TITLE} / {album}, {year}\"").unwrap();
        let w = d.texts[0].as_ref().unwrap();
        let mut v = Values::default();
        (v.0[0], v.0[2], v.0[13]) = ("Night Train".into(), "Ferns".into(), "1977".into());
        assert_eq!(filled(&w.words, &v).unwrap(), "NIGHT TRAIN / Ferns, 1977");
        assert!(d.names("title") && d.names("year"));
    }
}
