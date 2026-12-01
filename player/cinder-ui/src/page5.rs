//! v0.5's page: a header, a cover with its name, buttons, and what belongs to it, all in one
//! scrolling column (`docs/PLAN_v0.5.md` P3, the playable board's album, artist and Song info
//! screens). The app fills [`Page`]; nothing here knows which of them it is drawing.
//!
//! [`lay`] places everything once; [`render`] and [`hit`] read what it placed.

use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::lib5::{self, LibHit, Playing, Thumbs, SIDE};
use crate::model::SongRow;
use crate::np5::Size;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center, disc, fill_rect, fit, right, stroke_rect, sty};

const BACK_W: i32 = 64;
const SEC_H: i32 = 48;
const CHIP_H: i32 = 60;
/// The "…" at a song row's right end.
pub const MORE_W: i32 = 60;
const STAR: i32 = 44;

/// A button under the cover. The first is filled when `main`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub word: String,
    pub main: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A heading over the rows that follow.
    Sec(&'static str),
    /// A song by id: its number in the album (no cover, no artist then), or cover and artist.
    Song(i64, Option<u32>),
    /// An album: id, name, what is under it.
    Album(i64, String, String),
    /// A fact: its name and its value, wrapped.
    Field(&'static str, String),
}

pub struct Page<'a> {
    pub size: Size,
    pub head: &'a str,
    pub title: &'a str,
    pub sub: &'a str,
    /// The decoded cover at [`hero`] px, once there is one; else the album's thumbnail, else the
    /// gradient from `art`.
    pub cover: Option<&'a crate::art::Image>,
    pub album: i64,
    pub art: &'a str,
    /// Stars to tap, for a song.
    pub stars: Option<u8>,
    pub chips: &'a [Chip],
    pub items: &'a [Item],
    pub scroll: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageHit {
    Back,
    Star(u8),
    Chip(usize),
    Item(usize),
    /// A song item's "…".
    More(usize),
    Return,
    PlayPause,
}

/// Where everything is, in content px.
pub struct Laid {
    title: Vec<String>,
    stars_y: i32,
    chips: Vec<(i32, i32, i32)>,
    items: Vec<(i32, i32)>,
    h: i32,
}

/// The page's cover, px.
pub fn hero(size: Size) -> i32 {
    match size {
        Size::Big => 132,
        Size::Huge => 140,
    }
}

fn title_st(t: &Theme, g: &lib5::Geo) -> text::TextStyle {
    sty(
        Family::Sans,
        Weight::ExtraBold,
        g.title_px + 2.0,
        t.ink,
        0.0,
    )
}

fn field_st(t: &Theme, g: &lib5::Geo) -> text::TextStyle {
    sty(Family::Sans, Weight::Regular, g.sub_px - 1.0, t.ink, 0.0)
}

const FIELD_X: i32 = SIDE + 136;

/// `s` on at most `n` lines, the last one cut.
fn lines(f: &FontSet, s: &str, st: &text::TextStyle, w: f32, n: usize) -> Vec<String> {
    let all = crate::track_info::wrap(f, s, st, w);
    if all.len() <= n {
        return all;
    }
    let mut out = all[..n - 1].to_vec();
    out.push(fit(f, &all[n - 1..].concat(), st, w));
    out
}

pub fn top(size: Size) -> i32 {
    let g = lib5::geo(size);
    g.top + g.head_h
}

pub fn lay(f: &FontSet, t: &Theme, p: &Page) -> Laid {
    let g = lib5::geo(p.size);
    let hero = hero(p.size);
    let tx = SIDE + hero + 16;
    let st = title_st(t, g);
    let title = lines(f, p.title, &st, (W as i32 - SIDE - tx) as f32, 2);
    let lh = (st.size * 1.18) as i32;
    let text_h = title.len() as i32 * lh + g.sub_px as i32 + 10;
    let stars_y = text_h.max(hero - STAR);
    let block = if p.stars.is_some() {
        (stars_y + STAR).max(hero)
    } else {
        hero.max(text_h)
    };
    let word = chip_st(t, g, false);
    let (mut x, mut y) = (SIDE, block + 16);
    let mut chips = Vec::new();
    for c in p.chips {
        let w = 40 + text::measure(f, &c.word, &word).ceil() as i32;
        if x > SIDE && x + w > W as i32 - SIDE {
            (x, y) = (SIDE, y + CHIP_H + 8);
        }
        chips.push((x, y, w));
        x += w + 8;
    }
    y += if chips.is_empty() { 0 } else { CHIP_H + 16 };
    let fst = field_st(t, g);
    let mut items = Vec::new();
    for it in p.items {
        let h = match it {
            Item::Sec(_) => SEC_H,
            Item::Song(..) | Item::Album(..) => g.row_h,
            Item::Field(_, v) => {
                let n = crate::track_info::wrap(f, v, &fst, (W as i32 - SIDE - FIELD_X) as f32);
                n.len() as i32 * (fst.size * 1.25) as i32 + 28
            }
        };
        items.push((y, h));
        y += h;
    }
    Laid {
        title,
        stars_y,
        chips,
        items,
        h: y + 16,
    }
}

impl Laid {
    pub fn max_scroll(&self, size: Size) -> i32 {
        (self.h - (lib5::ret_top(size) - top(size))).max(0)
    }
}

fn chip_st(t: &Theme, g: &lib5::Geo, main: bool) -> text::TextStyle {
    let ink = if main { t.acc_ink } else { t.ink };
    sty(Family::Sans, Weight::SemiBold, g.chip_px, ink, 0.0)
}

pub fn hit(p: &Page, l: &Laid, x: i32, y: i32) -> Option<PageHit> {
    let (tp, rt) = (top(p.size), lib5::ret_top(p.size));
    if y >= rt {
        return Some(match lib5::return_hit(p.size, x) {
            LibHit::PlayPause => PageHit::PlayPause,
            _ => PageHit::Return,
        });
    }
    if y < tp {
        return (y >= lib5::geo(p.size).top && x < BACK_W * 2).then_some(PageHit::Back);
    }
    let cy = y - tp + p.scroll;
    if p.stars.is_some() && (l.stars_y..l.stars_y + STAR).contains(&cy) {
        let x0 = SIDE + hero(p.size) + 16;
        if let Some(n) = crate::kit::star_at(x0, STAR, x) {
            return Some(PageHit::Star(n));
        }
    }
    if let Some(i) = l
        .chips
        .iter()
        .position(|&(cx, t, w)| (cx..cx + w).contains(&x) && (t..t + CHIP_H).contains(&cy))
    {
        return Some(PageHit::Chip(i));
    }
    let i = l
        .items
        .iter()
        .position(|&(t, h)| (t..t + h).contains(&cy))?;
    match p.items[i] {
        Item::Song(..) if x >= W as i32 - MORE_W => Some(PageHit::More(i)),
        Item::Song(..) | Item::Album(..) => Some(PageHit::Item(i)),
        _ => None,
    }
}

/// The three dots of "more about this song", centred on (cx, cy).
pub fn dots(c: &mut Canvas, cx: i32, cy: i32, col: embedded_graphics::pixelcolor::Rgb888) {
    for dx in [-8, 0, 8] {
        disc(c, cx + dx, cy, 5, col);
    }
}

pub fn render<'a>(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    row: &dyn Fn(i64) -> Option<&'a SongRow>,
    p: &Page,
    l: &Laid,
    now: &Playing,
) {
    let g = lib5::geo(p.size);
    fill_rect(c, 0, g.top, W as i32, H as i32 - g.top, t.bg);
    let (tp, rt) = (top(p.size), g.ret_top());
    let sy = |y: i32| tp + y - p.scroll;
    let hero = hero(p.size);
    if p.scroll < hero {
        match p.cover.filter(|i| i.w == hero as usize && i.h == i.w) {
            Some(img) => crate::art::draw_image(c, t, SIDE, sy(0), img, 1.0),
            None => lib5::cover(c, t, thumbs, p.album, p.art, SIDE, sy(0), hero),
        }
    }
    let tx = SIDE + hero + 16;
    let st = title_st(t, g);
    let lh = (st.size * 1.18) as i32;
    for (i, s) in l.title.iter().enumerate() {
        let y = sy(i as i32 * lh) + (st.size * 0.95) as i32;
        text::draw(c, f, tx as f32, y as f32, s.trim_end(), &st);
    }
    let sub = sty(Family::Sans, Weight::Regular, g.sub_px - 1.0, t.dim, 0.0);
    let y = sy(l.title.len() as i32 * lh) + g.sub_px as i32;
    let s = fit(f, p.sub, &sub, (W as i32 - SIDE - tx) as f32);
    text::draw(c, f, tx as f32, y as f32, &s, &sub);
    if let Some(n) = p.stars {
        crate::kit::stars(c, t, tx, sy(l.stars_y + STAR / 2), 30, STAR, n, true);
    }
    for (chip, &(x, y, w)) in p.chips.iter().zip(&l.chips) {
        let y = sy(y);
        if chip.main {
            fill_rect(c, x, y, w, CHIP_H, t.acc);
        } else {
            stroke_rect(c, x, y, w, CHIP_H, t.ctrl(), 1);
        }
        let st = chip_st(t, g, chip.main);
        let base = (y + CHIP_H / 2) as f32 + g.chip_px * 0.35;
        center(c, f, (x + w / 2) as f32, base, &chip.word, &st);
    }
    for (it, &(y, h)) in p.items.iter().zip(&l.items) {
        let y = sy(y);
        if y >= rt {
            break;
        }
        if y + h > tp {
            item(c, t, f, thumbs, row, g, now, it, y, h);
        }
    }

    fill_rect(c, 0, g.top, W as i32, g.head_h, t.bg);
    let mid = g.top + g.head_h / 2;
    icons::back(c, 36.0, mid as f32, 26.0, t.ink);
    let st = sty(Family::Sans, Weight::ExtraBold, g.head_px, t.ink, 0.0);
    let base = (mid as f32 + g.head_px * 0.36).round();
    let w = (W as i32 - BACK_W - SIDE) as f32;
    text::draw(c, f, BACK_W as f32, base, &fit(f, p.head, &st, w), &st);
    lib5::return_bar(c, t, f, thumbs, p.size, now);
}

#[allow(clippy::too_many_arguments)]
fn item<'a>(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    row: &dyn Fn(i64) -> Option<&'a SongRow>,
    g: &lib5::Geo,
    now: &Playing,
    it: &Item,
    y: i32,
    h: i32,
) {
    let line = |c: &mut Canvas| fill_rect(c, 0, y + h - 1, W as i32, 1, t.line);
    let sub_st = sty(Family::Sans, Weight::Regular, g.sub_px, t.dim, 0.0);
    match it {
        Item::Sec(words) => {
            let st = sty(Family::Mono, Weight::Regular, 14.0, t.faint, 0.12);
            let s = crate::i18n::text(words);
            text::draw(c, f, SIDE as f32, (y + 33) as f32, s, &st);
        }
        Item::Song(id, num) => {
            let s = row(*id);
            let on = now.id == Some(*id);
            if on {
                fill_rect(c, 0, y, W as i32, h, t.row_sel);
            }
            let mid = y + h / 2;
            dots(c, W as i32 - MORE_W / 2, mid, t.dim);
            let mut rx = W as i32 - MORE_W;
            let dst = sty(Family::Mono, Weight::Regular, 14.0, t.faint, 0.06);
            if on {
                lib5::playing_bars(c, t, rx - 9, mid);
                rx -= 18 + 12;
            } else if let Some(d) = s.map(|s| s.dur.as_str()).filter(|d| !d.is_empty()) {
                right(c, f, rx as f32, (mid + 5) as f32, d, &dst);
                rx -= text::measure(f, d, &dst).ceil() as i32 + 12;
            }
            let ink = if on { t.acc } else { t.ink };
            let st = sty(Family::Sans, Weight::SemiBold, g.title_px, ink, 0.0);
            let name = s.map_or(crate::i18n::text("Not in the library"), |s| &s.title);
            if let Some(n) = num {
                let nst = sty(Family::Mono, Weight::Regular, 16.0, t.faint, 0.0);
                let n = n.to_string();
                text::draw(c, f, SIDE as f32, (mid + 6) as f32, &n, &nst);
                let x = (SIDE + 40) as f32;
                let base = mid as f32 + g.title_px * 0.35;
                text::draw(c, f, x, base, &fit(f, name, &st, rx as f32 - x), &st);
            } else {
                let (album, art) = s.map_or((0, ""), |s| (s.album_id, &s.art));
                lib5::cover(
                    c,
                    t,
                    thumbs,
                    album,
                    art,
                    SIDE,
                    y + (h - g.cover) / 2,
                    g.cover,
                );
                let x = g.text_x() as f32;
                let w = rx as f32 - x;
                let base = (y + g.title_base) as f32;
                text::draw(c, f, x, base, &fit(f, name, &st, w), &st);
                let artist = s.map_or("", |s| &s.artist);
                let base = (y + g.sub_base) as f32;
                text::draw(c, f, x, base, &fit(f, artist, &sub_st, w), &sub_st);
            }
            line(c);
        }
        Item::Album(id, name, sub) => {
            let cy = y + (h - g.cover) / 2;
            lib5::cover(c, t, thumbs, *id, name, SIDE, cy, g.cover);
            let x = g.text_x() as f32;
            let w = (W as i32 - SIDE) as f32 - x;
            let st = sty(Family::Sans, Weight::SemiBold, g.title_px, t.ink, 0.0);
            let base = (y + g.title_base) as f32;
            text::draw(c, f, x, base, &fit(f, name, &st, w), &st);
            let base = (y + g.sub_base) as f32;
            text::draw(c, f, x, base, &fit(f, sub, &sub_st, w), &sub_st);
            line(c);
        }
        Item::Field(name, value) => {
            let st = field_st(t, g);
            let nst = sty(Family::Sans, Weight::Regular, g.sub_px - 1.0, t.dim, 0.0);
            let lh = (st.size * 1.25) as i32;
            let base = y + 14 + (st.size * 0.95) as i32;
            let name = fit(
                f,
                crate::i18n::text(name),
                &nst,
                (FIELD_X - SIDE - 12) as f32,
            );
            text::draw(c, f, SIDE as f32, base as f32, &name, &nst);
            let w = (W as i32 - SIDE - FIELD_X) as f32;
            for (i, s) in crate::track_info::wrap(f, value, &st, w).iter().enumerate() {
                let y = base + i as i32 * lh;
                text::draw(c, f, FIELD_X as f32, y as f32, s.trim_end(), &st);
            }
            line(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every target answers where it is placed, scrolled or not; chips wrap inside the margins.
    #[test]
    fn taps_land_on_what_is_drawn() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let chip = |w: &str| Chip {
            word: w.into(),
            main: false,
        };
        let chips = ["Like", "Add to playlist", "Album", "Artist"].map(chip);
        let mut items = vec![
            Item::Sec("ALBUMS"),
            Item::Album(1, "A".into(), "2020".into()),
        ];
        items.extend((0..12).map(|i| Item::Song(i, Some(i as u32 + 1))));
        items.push(Item::Field(
            "File",
            "/contents/MUSIC/A very long artist name/A longer album name/01 a song.flac".into(),
        ));
        for size in [Size::Big, Size::Huge] {
            let mut p = Page {
                size,
                head: "Song info",
                title: "A title that takes two lines at this width",
                sub: "Artist",
                cover: None,
                album: 0,
                art: "x",
                stars: Some(3),
                chips: &chips,
                items: &items,
                scroll: 0,
            };
            let l = lay(&f, &t, &p);
            let tp = top(size);
            assert_eq!(hit(&p, &l, 30, tp - 20), Some(PageHit::Back));
            let x0 = SIDE + hero(size) + 16;
            let at = hit(&p, &l, x0 + 3 * STAR + 5, tp + l.stars_y + 10);
            assert_eq!(at, Some(PageHit::Star(4)));
            assert!(x0 + 5 * STAR <= W as i32, "five stars fit");
            for (i, &(x, y, w)) in l.chips.iter().enumerate() {
                assert!(x >= SIDE && x + w <= W as i32 - SIDE);
                assert_eq!(hit(&p, &l, x + 5, tp + y + 5), Some(PageHit::Chip(i)));
            }
            assert!(l.chips[0].1 >= l.stars_y + STAR);
            let last = l.items.len() - 1;
            assert!(l.items[last].1 > 60, "a long path wraps");
            p.scroll = l.max_scroll(size);
            assert!(p.scroll > 0);
            let y = tp + l.items[last - 1].0 - p.scroll + 10;
            assert_eq!(hit(&p, &l, 240, y), Some(PageHit::Item(last - 1)));
            assert_eq!(hit(&p, &l, 470, y), Some(PageHit::More(last - 1)));
            assert_eq!(hit(&p, &l, 470, 795), Some(PageHit::PlayPause));
            assert_eq!(hit(&p, &l, 100, 795), Some(PageHit::Return));
        }
    }
}
