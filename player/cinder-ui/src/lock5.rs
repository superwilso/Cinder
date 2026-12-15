//! v0.5's lock screen, while Hold is on: the time, the song, and how to unlock. Nothing on it is a
//! target; the side buttons still play, pause and skip.

use crate::art::Image;
use crate::canvas::{Canvas, H, W};
use crate::lib5::{self, Thumbs};
use crate::np5::Size;
use crate::text::{self, Family, FontSet, TextStyle, Weight};
use crate::theme::Theme;
use crate::widgets::{center, fit, sty};

pub(crate) mod slots;
pub use slots::Slots;
use slots::{Align, Placed};

const EDGE: i32 = W as i32;

/// The song on it. `cover` is the decoded cover and an id for it, kept scaled once.
pub struct Song<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub art: &'a str,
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
    crate::ui_format!("{} {} {}", day[wday % 7], mday, month[mon % 12])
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
    match (s.cover, img) {
        (Some((id, img)), _) if w == h => crate::art::scaled_cached(c, t, x, y, id, img, w, op),
        (None, _) if w == h => lib5::cover(c, t, thumbs, s.album, s.art, x, y, w),
        (_, Some(img)) if img.w == img.h => {
            // ponytail: scaled each frame it is drawn; the lock redraws about once a minute.
            let sq = img.scaled_to(w as usize, w as usize);
            let skip = ((w - h) / 2) as usize;
            crate::art::draw_image_rows(c, t, x, y, &sq, op, skip..skip + h as usize);
        }
        _ => crate::art::block_cached(c, t, x, y, w, h, s.art, op),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    size: Size,
    clock: &str,
    date: &str,
    s: &Song,
) {
    let g = lib5::geo(size);
    let top = crate::chrome::BAR5_H;
    crate::look::clear_page(c, t, top, H as i32 - top);
    let l = slots::layout(slots::slots(size), g.title_px, g.sub_px);
    let px = |p: &Placed| p.size;
    if let Some(p) = &l.time {
        put(
            c,
            f,
            p,
            clock,
            &sty(Family::Mono, Weight::Light, px(p), t.ink, -0.02),
        );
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
    if !s.title.is_empty() {
        if let Some((x, y, w, h)) = l.cover {
            band(c, t, thumbs, s, (x, y, w, h));
        }
        let words = |p: &Placed, w, st: &TextStyle| fit(f, w, st, p.w as f32);
        let mut title_foot = None;
        if let Some(p) = &l.title {
            let st = sty(Family::Sans, Weight::Bold, px(p), t.ink, 0.0);
            let w = words(p, s.title, &st);
            title_foot = Some(p.y + f.ink_reach(&w, &st).1);
            put(c, f, p, &w, &st);
        }
        if let Some(p) = &l.artist {
            let st = sty(Family::Sans, Weight::Regular, px(p), t.dim, 0.0);
            let w = words(p, s.artist, &st);
            let mut p = *p;
            if let (true, Some(foot)) = (l.artist_own, title_foot) {
                // Under the title's real ink, whatever the face or script, not a guessed 32 px.
                p.y = p.y.max(foot + f.ink_reach(&w, &st).0 + 2);
            }
            put(c, f, &p, &w, &st);
        }
    }
    let st = sty(Family::Sans, Weight::Regular, 19.0, t.faint, 0.0);
    let words = crate::i18n::text("Locked. Slide Hold to unlock");
    center(c, f, l.hint.0 as f32, l.hint.1 as f32, words, &st);
}
