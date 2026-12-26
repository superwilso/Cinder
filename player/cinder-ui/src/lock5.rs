//! v0.5's lock screen, while Hold is on: the time, the song, and how to unlock. Nothing on it is a
//! target; the side buttons still play, pause and skip.

use crate::art::Image;
use crate::canvas::{Canvas, H, W};
use crate::lib5::{self, Thumbs};
use crate::now_playing::NowPlaying;
use crate::np5::Size;
use crate::text::{self, Family, FontSet, TextStyle, Weight};
use crate::theme::Theme;
use crate::widgets::{center, fit, sty};
use embedded_graphics::pixelcolor::Rgb888;

pub(crate) mod slots;
pub use slots::Slots;
use slots::{Align, Placed};

const EDGE: i32 = W as i32;

/// The song on it, and what a theme's own words there may say. `cover` is the decoded cover and an
/// id for it, kept scaled once. `now.date` is [`date`]'s.
pub struct Song<'a> {
    pub now: &'a NowPlaying<'a>,
    pub place: crate::np5::Place<'a>,
    pub album: i64,
    pub cover: Option<(i64, &'a Image)>,
}

/// Today as "Saturday 6 December", in the player's language. `wday` counts from Sunday, `mon`
/// from January.
pub fn date(wday: usize, mday: i32, mon: usize) -> String {
    use crate::i18n::text;
    let day = [
        text("Sunday"),
        text("Monday"),
        text("Tuesday"),
        text("Wednesday"),
        text("Thursday"),
        text("Friday"),
        text("Saturday"),
    ];
    let month = [
        text("January"),
        text("February"),
        text("March"),
        text("April"),
        text("May"),
        text("June"),
        text("July"),
        text("August"),
        text("September"),
        text("October"),
        text("November"),
        text("December"),
    ];
    // The order is the language's own: Chinese says month, day, weekday, the month as a number.
    let order = crate::i18n::text_with_key("{day} {n} {month}", "Date, in its order");
    let (n, m) = (mday.to_string(), (mon % 12 + 1).to_string());
    let (day, month) = (day[wday % 7], month[mon % 12]);
    let args = [("day", day), ("n", &n), ("month", month), ("m", &m)];
    crate::i18n::format_template(order, &args)
}

/// "9 Nov", "9 Nov 2025" with a year, in the player's language. `mon` counts from January.
pub fn short_date(mday: i32, mon: usize, year: Option<i32>) -> String {
    use crate::i18n::{text, text_with_key};
    let month = [
        text("Jan"),
        text("Feb"),
        text("Mar"),
        text("Apr"),
        text("May"),
        text("Jun"),
        text("Jul"),
        text("Aug"),
        text("Sep"),
        text("Oct"),
        text("Nov"),
        text("Dec"),
    ];
    let order = match year {
        None => text_with_key("{n} {month}", "Short date, in its order"),
        Some(_) => text_with_key(
            "{n} {month} {year}",
            "Short date with its year, in its order",
        ),
    };
    let (n, m) = (mday.to_string(), (mon % 12 + 1).to_string());
    let year = year.map_or_else(String::new, |y| y.to_string());
    let month = month[mon % 12];
    let args = [("n", &*n), ("m", &m), ("month", month), ("year", &year)];
    crate::i18n::format_template(order, &args)
}

/// `words` in `st`, fitted to `p.w` and set about its anchor.
fn put(c: &mut Canvas, f: &FontSet, p: &Placed, words: &str, st: &TextStyle) {
    let words = fit(f, words, st, p.w as f32);
    let m = text::measure(f, &words, st);
    let x = match p.align {
        Align::Left => p.x as f32,
        Align::Center => p.x as f32 - m / 2.0,
        Align::Right => p.x as f32 - m,
    };
    text::draw(c, f, x, p.y as f32, &words, st);
}

/// The cover at `x,y`, `w` × `h`: a square as the library draws it, or the middle `h` rows of a
/// `w` square for a band.
fn band(c: &mut Canvas, t: &Theme, thumbs: &Thumbs, s: &Song, (x, y, w, h): (i32, i32, i32, i32)) {
    let op = t.art_op();
    let img = s
        .cover
        .map(|(_, i)| i)
        .or_else(|| thumbs.get(&s.album).map(|a| &**a));
    crate::art::rounded(c, (x, y, w, h), |c| {
        match (s.cover, img) {
            (Some((id, img)), _) if w == h => crate::art::scaled_cached(c, t, x, y, id, img, w, op),
            (None, _) if w == h => lib5::cover(c, t, thumbs, s.album, s.now.art, x, y, w),
            (_, Some(img)) if img.w == img.h => {
                // ponytail: scaled each frame it is drawn; the lock redraws about once a minute.
                let sq = img.scaled_to(w as usize, w as usize);
                let skip = ((w - h) / 2) as usize;
                crate::art::draw_image_rows(c, t, x, y, &sq, op, skip..skip + h as usize);
            }
            _ => crate::art::block_cached(c, t, x, y, w, h, s.now.art, op),
        }
        crate::np5::filter::apply(c, t, crate::look::active().filter, (x, y, w, h));
    })
}

/// The clock's letters: the size it was given, or what fits. Cut to "14:…" it would say nothing.
fn clock_style(f: &FontSet, p: &Placed, clock: &str, ink: Rgb888) -> TextStyle {
    let mut st = sty(Family::Mono, Weight::Light, p.size, ink, -0.02);
    st.size *= ((p.w - 1) as f32 / text::measure(f, clock, &st).max(1.0)).min(1.0);
    st
}

pub fn render(c: &mut Canvas, t: &Theme, f: &FontSet, thumbs: &Thumbs, size: Size, s: &Song) {
    let (np, clock, date) = (s.now, s.now.clock, s.now.date);
    let g = lib5::geo(size);
    let top = crate::chrome::BAR5_H;
    crate::look::clear_page(c, t, top, H as i32 - top);
    let l = slots::layout(slots::slots(size), g.title_px, g.sub_px);
    let px = |p: &Placed| p.size;
    let own = &crate::look::active().sizes.lock_decor[usize::from(size == Size::Huge)];
    own.boxes(c, t, false);
    if let Some(p) = &l.time {
        put(c, f, p, clock, &clock_style(f, p, clock, t.ink));
    }
    if let Some(p) = &l.date {
        put(
            c,
            f,
            p,
            date,
            &sty(Family::Sans, Weight::Regular, px(p), t.dim, 0.0),
        );
    }
    // Nothing playing: the time, the date and the hint alone.
    if !np.title.is_empty() {
        if let Some((x, y, w, h)) = l.cover {
            band(c, t, thumbs, s, (x, y, w, h));
        }
        let words = |p: &Placed, w, st: &TextStyle| fit(f, w, st, p.w as f32);
        let mut title_foot = None;
        if let Some(p) = &l.title {
            let st = sty(Family::Sans, Weight::Bold, px(p), t.ink, 0.0);
            let w = words(p, np.title, &st);
            title_foot = Some(p.y + f.ink_reach(&w, &st).1);
            put(c, f, p, &w, &st);
        }
        if let Some(p) = &l.artist {
            let st = sty(Family::Sans, Weight::Regular, px(p), t.dim, 0.0);
            let w = words(p, np.artist, &st);
            let mut p = *p;
            if let (true, Some(foot)) = (l.artist_own, title_foot) {
                // Under the title's real ink, whatever the face or script, not a guessed 32 px.
                p.y = p.y.max(foot + f.ink_reach(&w, &st).0 + 2);
            }
            put(c, f, &p, &w, &st);
        }
    }
    own.boxes(c, t, true);
    crate::np5::draw_own(c, t, f, own, np, s.place, false);
    let st = sty(Family::Sans, Weight::Regular, 19.0, t.faint, 0.0);
    let words = crate::i18n::text("Locked. Slide Hold to unlock");
    center(c, f, l.hint.0 as f32, l.hint.1 as f32, words, &st);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_date_is_in_the_languages_own_order() {
        use crate::i18n::{enter, Language};
        assert_eq!(date(5, 25, 11), "Friday 25 December");
        let _zh = enter(Language::SimplifiedChinese);
        assert_eq!(date(5, 25, 11), "12月25日 星期五");
    }

    /// A clock too large for its place is drawn smaller, never cut to "14:…".
    #[test]
    fn an_oversized_clock_shrinks_to_its_place() {
        let f = FontSet::load();
        let p = slots::layout(&Slots::default(), 25.0, 21.0).time.unwrap();
        let whole = clock_style(&f, &p, "14:32", Theme::day().ink);
        assert_eq!(whole.size, p.size);
        let big = Placed {
            size: 160.0,
            w: 300,
            ..p
        };
        let st = clock_style(&f, &big, "14:32", Theme::day().ink);
        assert_eq!(fit(&f, "14:32", &st, 300.0), "14:32");
        assert!(st.size < 160.0);
    }
}
