//! The `layout.` lines of a [`Scene`]: each reads back from what `line` writes, and a bad one says
//! what is wanted.

use super::*;
use crate::slots::{pair, Spot};
use std::str::SplitWhitespace;

/// The longest side of a sheet, and so of a piece of one.
pub(super) const SIDE: i32 = 4096;
const MOST_FRAMES: i32 = 120;
/// The most characters a line of letters holds.
const LONGEST: usize = 80;
pub const ALIGN: [&str; 3] = ["left", "center", "right"];

pub(crate) type Words<'a> = SplitWhitespace<'a>;

fn word<'a>(it: &mut Words<'a>, key: &str) -> Result<&'a str, String> {
    it.next()
        .ok_or_else(|| format!("`{key}` wants a value after it"))
}

fn num(it: &mut Words, key: &str, lo: i32, hi: i32) -> Result<i32, String> {
    word(it, key)?
        .parse()
        .ok()
        .filter(|n| (lo..=hi).contains(n))
        .ok_or_else(|| format!("`{key}` wants a whole number from {lo} to {hi}"))
}

fn size_of(s: Option<&str>) -> Option<(i32, i32)> {
    let (w, h) = s?.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

/// `x,y WxH`, all of it inside `(wide, high)`.
fn boxed(it: &mut Words, (wide, high): (i32, i32), want: &str) -> Result<Rect, String> {
    let wants = || format!("wants {want}");
    let (x, y) = it.next().and_then(pair).ok_or_else(wants)?;
    let (w, h) = size_of(it.next()).ok_or_else(wants)?;
    let inside = (0..wide).contains(&x)
        && (0..high).contains(&y)
        && (1..=wide - x).contains(&w)
        && (1..=high - y).contains(&h);
    match inside {
        true => Ok((x, y, w, h)),
        false => Err(format!(
            "{x},{y} {w}x{h} is not inside the {wide} x {high} page"
        )),
    }
}

/// The corner of a piece of a sheet.
pub(crate) fn corner(it: &mut Words, key: &str) -> Result<(i32, i32), String> {
    let p = it.next().and_then(pair);
    p.filter(|p| (0..SIDE).contains(&p.0) && (0..SIDE).contains(&p.1))
        .ok_or_else(|| format!("`{key}` wants a corner of the sheet: `0,64`"))
}

/// `x,y WxH` of a sheet.
pub(crate) fn piece(it: &mut Words, key: &str) -> Result<Rect, String> {
    let (x, y) = corner(it, key)?;
    let (w, h) = size_of(it.next())
        .filter(|s| (1..=SIDE - x).contains(&s.0) && (1..=SIDE - y).contains(&s.1))
        .ok_or_else(|| format!("`{key}` wants a piece of the sheet: `0,0 78x64`"))?;
    Ok((x, y, w, h))
}

fn colour(it: &mut Words) -> Result<Ink, String> {
    it.next()
        // `dim` is the palette's own name for what parts call `sub`.
        .and_then(|v| Ink::any(if v == "dim" { "sub" } else { v }))
        .ok_or_else(|| format!("`colour` wants {}", Ink::WORDS))
}

fn sheet_name(it: &mut Words) -> Result<String, String> {
    let n = word(it, "sheet")?;
    match sheets::name_ok(n) {
        true => Ok(n.to_string()),
        false => Err("`sheet` wants a sheet's name: a-z, 0-9, -, up to 16 letters".into()),
    }
}

fn pic(v: &str, turned: bool) -> Result<Pic, String> {
    const WANT: &str = "`0,44 480x300 sheet NAME`, `... cover` or `... disc colour dim`";
    let mut it = v.split_whitespace();
    let rect = boxed(&mut it, page(turned), WANT)?;
    let (mut src, mut at, mut ink, mut sharp, mut circle) = (None, None, None, false, false);
    let (mut turn, mut back, mut n, mut across, mut every) = (0, false, None, None, None);
    let (mut size, mut when) = (None, None);
    while let Some(k) = it.next() {
        let one = |s: &Option<Src>| match s {
            None => Ok(()),
            Some(_) => Err("comes from one place: `sheet`, `cover` or `disc`".to_string()),
        };
        match k {
            "sheet" => {
                one(&src)?;
                let sheet = sheet_name(&mut it)?;
                src = Some(Src::Sheet(Cut { sheet, at: None }));
            }
            "at" => at = Some(piece(&mut it, "at")?),
            "cover" => {
                one(&src)?;
                src = Some(Src::Cover);
            }
            "disc" => {
                one(&src)?;
                src = Some(Src::Disc(Ink::Ink));
            }
            "colour" => ink = Some(colour(&mut it)?),
            "smooth" => sharp = false,
            "sharp" => sharp = true,
            "circle" => circle = true,
            "turn" => turn = num(&mut it, "turn", 1, 120)?,
            "back" => back = true,
            "frames" => n = Some(num(&mut it, "frames", 2, MOST_FRAMES)? as u32),
            "across" => across = Some(num(&mut it, "across", 1, MOST_FRAMES)? as u32),
            "every" => every = Some(num(&mut it, "every", 40, 1000)? as u32),
            "size" => {
                let wide = rect.2.min(rect.3);
                let a = num(&mut it, "size", 0, wide)?;
                if it.next() != Some("to") {
                    return Err("`size` wants `size 130 to 60`".into());
                }
                size = Some((a, num(&mut it, "size", 0, wide)?));
            }
            "when" => {
                let w = word(&mut it, "when")?;
                let i = WHEN.iter().position(|s| *s == w);
                when = Some(i.ok_or_else(|| format!("`when` wants {}", WHEN.join(" | ")))?);
            }
            _ => return Err(format!("does not know `{k}`")),
        }
    }
    let mut src = src.ok_or_else(|| format!("wants {WANT}"))?;
    match &mut src {
        Src::Sheet(c) => c.at = at,
        _ if at.is_some() => return Err("`at` goes with `sheet`".into()),
        _ => {}
    }
    match &mut src {
        Src::Disc(c) => *c = ink.unwrap_or(Ink::Ink),
        _ if ink.is_some() || size.is_some() => {
            return Err("`colour` and `size` go with `disc`".into())
        }
        _ => {}
    }
    if turn != 0 && matches!(src, Src::Disc(_)) {
        return Err("a disc looks the same turned".into());
    }
    if back && turn == 0 {
        return Err("`back` goes with `turn`".into());
    }
    let frames = match n {
        Some(n) => {
            if !matches!(&src, Src::Sheet(c) if c.at.is_some()) {
                return Err("`frames` wants a piece of a sheet: `sheet NAME at 0,0 40x40`".into());
            }
            if turn != 0 {
                return Err("turns or shows frames, not both".into());
            }
            let across = across.unwrap_or(n).min(n);
            Some(Frames {
                n,
                across,
                every: every.unwrap_or(55),
            })
        }
        None if across.is_some() || every.is_some() => {
            return Err("`across` and `every` go with `frames`".into())
        }
        None => None,
    };
    Ok(Pic {
        rect,
        src,
        sharp,
        circle,
        turn: if back { -turn } else { turn },
        frames,
        size,
        when,
    })
}

fn button(v: &str, turned: bool) -> Result<Button, String> {
    const WANT: &str = "`28,632 78x64 do prev`, with `sheet NAME at x,y WxH` if it has a picture";
    let mut it = v.split_whitespace();
    let rect = boxed(&mut it, page(turned), WANT)?;
    let (mut act, mut sheet, mut at, mut sharp) = (None, None, None, false);
    let mut other = [None; 3];
    while let Some(k) = it.next() {
        match k {
            "do" => {
                let w = word(&mut it, "do")?;
                let d = DOES.iter().find(|d| d.0 == w);
                act = Some(d.map(|d| d.1).ok_or_else(|| {
                    let all: Vec<&str> = DOES.iter().map(|d| d.0).collect();
                    format!("`do` wants {}", all.join(" | "))
                })?);
            }
            "sheet" => sheet = Some(sheet_name(&mut it)?),
            "at" => at = Some(piece(&mut it, "at")?),
            "smooth" => sharp = false,
            "sharp" => sharp = true,
            _ => match FACES.iter().position(|f| *f == k) {
                Some(i) => other[i] = Some(corner(&mut it, FACES[i])?),
                None => return Err(format!("does not know `{k}`")),
            },
        }
    }
    let act = act.ok_or_else(|| format!("wants {WANT}"))?;
    let face = match sheet {
        Some(sheet) => {
            if at.is_none() && other.iter().any(Option::is_some) {
                return Err(
                    "`down` and `on` are corners of the piece `at` gives the size of".into(),
                );
            }
            Some(Face {
                cut: Cut { sheet, at },
                other,
            })
        }
        None if at.is_some() || other.iter().any(Option::is_some) => {
            return Err("`at`, `down` and `on` go with `sheet`".into())
        }
        None => None,
    };
    Ok(Button {
        rect,
        act,
        face,
        sharp,
    })
}

fn slider(v: &str, turned: bool) -> Result<Slider, String> {
    const WANT: &str =
        "`28,126 433x18 do seek`, with `sheet`, `thumb`, `levels` and `colour` if you like";
    let mut it = v.split_whitespace();
    let rect = boxed(&mut it, page(turned), WANT)?;
    let (mut does, mut sheet, mut at, mut sharp) = (None, None, None, false);
    let (mut thumb, mut thumb_down, mut levels, mut ink) = (None, None, None, None);
    while let Some(k) = it.next() {
        match k {
            "do" => {
                let w = word(&mut it, "do")?;
                let i = SLIDES.iter().position(|s| *s == w);
                does = Some(i.ok_or_else(|| format!("`do` wants {}", SLIDES.join(" | ")))?);
            }
            "sheet" => sheet = Some(sheet_name(&mut it)?),
            "at" => at = Some(piece(&mut it, "at")?),
            "thumb" => thumb = Some(piece(&mut it, "thumb")?),
            "thumb-down" => thumb_down = Some(corner(&mut it, "thumb-down")?),
            "levels" => {
                let n = num(&mut it, "levels", 2, MOST_FRAMES)? as u32;
                if it.next() != Some("step") {
                    return Err("`levels` wants `levels 28 step 15`".into());
                }
                levels = Some((n, num(&mut it, "step", 1, SIDE)?));
            }
            "colour" => ink = Some(colour(&mut it)?),
            "smooth" => sharp = false,
            "sharp" => sharp = true,
            _ => return Err(format!("does not know `{k}`")),
        }
    }
    let does = does.ok_or_else(|| format!("wants {WANT}"))?;
    let cut = sheet.map(|sheet| Cut { sheet, at });
    if cut.is_none()
        && (at.is_some() || thumb.is_some() || levels.is_some() || thumb_down.is_some())
    {
        return Err("`at`, `thumb` and `levels` go with `sheet`".into());
    }
    if at.is_none() && (thumb.is_some() || levels.is_some()) {
        return Err("`thumb` and `levels` want `at x,y WxH`, the background's piece".into());
    }
    if thumb_down.is_some() && thumb.is_none() {
        return Err("`thumb-down` goes with `thumb`".into());
    }
    Ok(Slider {
        rect,
        does,
        cut,
        thumb,
        thumb_down,
        levels,
        colour: ink,
        sharp,
    })
}

fn letters(v: &str, turned: bool) -> Result<Letters, String> {
    const WANT: &str = "`84,45 w110 sheet NAME size 23 \"{played}\"`, with `align`, `slide` and `sharp` if you like";
    let (head, words) = v
        .split_once('"')
        .and_then(|(h, r)| Some((h, r.strip_suffix('"')?)))
        .ok_or_else(|| format!("wants its words last, in double quotes: {WANT}"))?;
    let count = words.chars().count();
    if count == 0 || count > LONGEST || words.contains('"') {
        return Err(format!(
            "wants 1 to {LONGEST} characters between the quotes"
        ));
    }
    let (wide, high) = page(turned);
    let mut it = head.split_whitespace();
    let (x, y) = it
        .next()
        .and_then(pair)
        .ok_or_else(|| format!("wants {WANT}"))?;
    let w: i32 = (it.next().and_then(|s| s.strip_prefix('w')))
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("wants {WANT}"))?;
    if !(0..wide).contains(&x) || !(0..high).contains(&y) || !(8..=wide - x).contains(&w) {
        return Err(format!(
            "{x},{y} w{w} is not inside the {wide} x {high} page"
        ));
    }
    let (mut sheet, mut size, mut align, mut slide, mut sharp) = (None, None, 0, false, false);
    while let Some(k) = it.next() {
        match k {
            "sheet" => sheet = Some(sheet_name(&mut it)?),
            "size" => size = Some(num(&mut it, "size", 8, 160.min(high - y))?),
            "align" => {
                let a = word(&mut it, "align")?;
                let i = ALIGN.iter().position(|s| *s == a);
                align = i.ok_or_else(|| format!("`align` wants {}", ALIGN.join(" | ")))?;
            }
            "slide" => slide = true,
            "smooth" => sharp = false,
            "sharp" => sharp = true,
            _ => return Err(format!("does not know `{k}`")),
        }
    }
    Ok(Letters {
        at: (x, y),
        w,
        sheet: sheet.ok_or_else(|| format!("wants {WANT}"))?,
        size: size.ok_or_else(|| format!("wants {WANT}"))?,
        align,
        slide,
        sharp,
        words: words.to_string(),
    })
}

fn viz(v: &str, turned: bool) -> Result<Viz, String> {
    const WANT: &str = "`42,75 133x28`, with `colours #ef3110 #29ce10` if you like";
    let mut it = v.split_whitespace();
    let rect = boxed(&mut it, page(turned), WANT)?;
    // It is drawn into a panel-wide canvas first, so a turned page's is no wider than that.
    if rect.2 < 16 || rect.3 < 8 || rect.2 > crate::canvas::W as i32 {
        return Err("wants a box from 16x8, at most 480 wide".into());
    }
    let mut colours = Vec::new();
    if let Some(k) = it.next() {
        if k != "colours" {
            return Err(format!("does not know `{k}`"));
        }
        for c in it {
            let c = c.strip_prefix('#').and_then(crate::palette::parse_colour);
            colours.push(c.ok_or("`colours` wants #rrggbb colours")?);
        }
        if colours.is_empty() || colours.len() > 16 {
            return Err("`colours` wants 1 to 16 colours".into());
        }
    }
    Ok(Viz { rect, colours })
}

/// A `list`'s colours: the words', the playing song's, that row's and the box's.
pub(crate) const LIST_INKS: [&str; 4] = ["colour", "now", "on", "ground"];

fn list(v: &str, turned: bool) -> Result<List, String> {
    const WANT: &str =
        "`14,237 446x540 row 34 size 18`, with `colour`, `now`, `on` and `ground` if you like";
    let mut it = v.split_whitespace();
    let rect = boxed(&mut it, page(turned), WANT)?;
    let mut l = List {
        rect,
        row: 56,
        size: 22,
        colour: None,
        now: None,
        on: None,
        ground: None,
    };
    while let Some(k) = it.next() {
        match k {
            "row" => l.row = num(&mut it, "row", 20, 200)?,
            "size" => l.size = num(&mut it, "size", 10, 72)?,
            "colour" => l.colour = Some(colour(&mut it)?),
            "now" => l.now = Some(colour(&mut it)?),
            "on" => l.on = Some(colour(&mut it)?),
            "ground" => l.ground = Some(colour(&mut it)?),
            _ => return Err(format!("does not know `{k}`")),
        }
    }
    if l.size > l.row {
        return Err(format!(
            "`size` {} is taller than the `row` {}",
            l.size, l.row
        ));
    }
    Ok(l)
}

fn area((x, y, w, h): Rect) -> String {
    format!("{x},{y} {w}x{h}")
}

fn sharpness(sharp: bool) -> &'static str {
    if sharp {
        " sharp"
    } else {
        ""
    }
}

impl Cut {
    fn line(&self) -> String {
        match self.at {
            Some(a) => format!("sheet {} at {}", self.sheet, area(a)),
            None => format!("sheet {}", self.sheet),
        }
    }
}

impl Pic {
    fn line(&self) -> String {
        let mut s = area(self.rect) + " ";
        s += &match &self.src {
            Src::Sheet(c) => c.line(),
            Src::Cover => "cover".into(),
            Src::Disc(c) => format!("disc colour {}", c.word()),
        };
        s += sharpness(self.sharp);
        if self.circle {
            s += " circle";
        }
        if self.turn != 0 {
            s += &format!(" turn {}", self.turn.abs());
            if self.turn < 0 {
                s += " back";
            }
        }
        if let Some(f) = self.frames {
            s += &format!(" frames {} across {} every {}", f.n, f.across, f.every);
        }
        if let Some((a, b)) = self.size {
            s += &format!(" size {a} to {b}");
        }
        if let Some(w) = self.when {
            s += &format!(" when {}", WHEN[w]);
        }
        s
    }
}

impl Button {
    fn line(&self) -> String {
        let mut s = format!("{} do {}", area(self.rect), self.act.word());
        if let Some(f) = &self.face {
            s += &format!(" {}", f.cut.line());
            for (word, at) in FACES.iter().zip(f.other) {
                if let Some((x, y)) = at {
                    s += &format!(" {word} {x},{y}");
                }
            }
        }
        s + sharpness(self.sharp)
    }
}

impl Slider {
    fn line(&self) -> String {
        let mut s = format!("{} do {}", area(self.rect), SLIDES[self.does]);
        if let Some(c) = &self.cut {
            s += &format!(" {}", c.line());
        }
        if let Some((n, step)) = self.levels {
            s += &format!(" levels {n} step {step}");
        }
        if let Some(t) = self.thumb {
            s += &format!(" thumb {}", area(t));
        }
        if let Some((x, y)) = self.thumb_down {
            s += &format!(" thumb-down {x},{y}");
        }
        if let Some(c) = self.colour {
            s += &format!(" colour {}", c.word());
        }
        s + sharpness(self.sharp)
    }
}

impl Letters {
    fn line(&self) -> String {
        let (x, y) = self.at;
        format!(
            "{x},{y} w{} sheet {} size {} align {}{}{} \"{}\"",
            self.w,
            self.sheet,
            self.size,
            ALIGN[self.align],
            if self.slide { " slide" } else { "" },
            sharpness(self.sharp),
            self.words
        )
    }
}

impl Viz {
    fn line(&self) -> String {
        let mut s = area(self.rect);
        if !self.colours.is_empty() {
            s += " colours";
            for c in &self.colours {
                s += &format!(" #{c:06x}");
            }
        }
        s
    }
}

impl List {
    fn line(&self) -> String {
        let mut s = format!("{} row {} size {}", area(self.rect), self.row, self.size);
        let inks = [self.colour, self.now, self.on, self.ground];
        for (word, ink) in LIST_INKS.iter().zip(inks) {
            if let Some(c) = ink {
                s += &format!(" {word} {}", c.word());
            }
        }
        s
    }
}

impl Scene {
    /// Set `slot` ([`is`]) from its line; `none` takes it away.
    pub fn set(&mut self, slot: &str, v: &str, turned: bool) -> Result<(), String> {
        let v = v.trim();
        macro_rules! put {
            ($field:expr, $read:expr) => {
                $field = match v {
                    "none" => None,
                    _ => Some($read?),
                }
            };
        }
        let at_of = |all: &[&str]| all.iter().position(|s| *s == slot);
        if let Some(i) = at_of(&PIC_SLOTS) {
            put!(self.pics[i], pic(v, turned));
        } else if let Some(i) = at_of(&BUTTON_SLOTS) {
            put!(self.buttons[i], button(v, turned));
        } else if let Some(i) = at_of(&SLIDER_SLOTS) {
            put!(self.sliders[i], slider(v, turned));
        } else if let Some(i) = at_of(&LETTER_SLOTS) {
            put!(self.letters[i], letters(v, turned));
        } else if slot == "viz" {
            put!(self.viz, viz(v, turned));
        } else if slot == "list" {
            put!(self.list, list(v, turned));
        }
        Ok(())
    }

    /// Every part's box on the panel and the line that puts it there, for the editor.
    pub fn spots(&self, turned: bool) -> Vec<Spot> {
        let mut out = Vec::new();
        let mut put = |slot: &'static str, rect: Rect, value: String| {
            out.push(Spot {
                slot,
                rect: phys(turned, rect),
                value,
                ..Default::default()
            })
        };
        for (slot, p) in PIC_SLOTS.iter().zip(&self.pics) {
            if let Some(p) = p {
                put(slot, p.rect, p.line());
            }
        }
        if let Some(v) = &self.viz {
            put("viz", v.rect, v.line());
        }
        if let Some(l) = &self.list {
            put("list", l.rect, l.line());
        }
        for (slot, s) in SLIDER_SLOTS.iter().zip(&self.sliders) {
            if let Some(s) = s {
                put(slot, s.rect, s.line());
            }
        }
        for (slot, l) in LETTER_SLOTS.iter().zip(&self.letters) {
            if let Some(l) = l {
                put(slot, (l.at.0, l.at.1, l.w, l.size), l.line());
            }
        }
        for (slot, b) in BUTTON_SLOTS.iter().zip(&self.buttons) {
            if let Some(b) = b {
                put(slot, b.rect, b.line());
            }
        }
        out
    }
}
