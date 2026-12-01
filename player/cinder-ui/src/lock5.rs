//! v0.5's lock screen, while Hold is on: the time, the song, and how to unlock. Nothing on it is a
//! target; the side buttons still play, pause and skip.

use crate::art::Image;
use crate::canvas::{Canvas, H, W};
use crate::lib5::{self, Thumbs};
use crate::np5::Size;
use crate::text::{Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center, fill_rect, fit, sty};

const EDGE: i32 = 240;

/// The song on it. `cover` is the decoded cover and an id for it, kept scaled once.
pub struct Song<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub art: &'a str,
    pub album: i64,
    pub cover: Option<(i64, &'a Image)>,
}

pub fn render(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    thumbs: &Thumbs,
    size: Size,
    clock: &str,
    s: &Song,
) {
    let g = lib5::geo(size);
    fill_rect(c, 0, g.top, W as i32, H as i32 - g.top, t.bg);
    let w = (W - 48) as f32;
    let st = sty(Family::Mono, Weight::Light, 100.0, t.ink, -0.02);
    center(c, f, 240.0, 214.0, clock, &st);
    let (x, y) = ((W as i32 - EDGE) / 2, 270);
    if s.title.is_empty() {
        // Nothing playing: the time alone.
    } else {
        match s.cover {
            Some((id, img)) => crate::art::scaled_cached(c, t, x, y, id, img, EDGE, 1.0),
            None => lib5::cover(c, t, thumbs, s.album, s.art, x, y, EDGE),
        }
        let st = sty(Family::Sans, Weight::Bold, g.title_px + 2.0, t.ink, 0.0);
        let base = (y + EDGE + 48) as f32;
        center(c, f, 240.0, base, &fit(f, s.title, &st, w), &st);
        let st = sty(Family::Sans, Weight::Regular, g.sub_px, t.dim, 0.0);
        center(c, f, 240.0, base + 34.0, &fit(f, s.artist, &st, w), &st);
    }
    let st = sty(Family::Sans, Weight::Regular, g.sub_px - 2.0, t.dim, 0.0);
    let words = crate::i18n::text("Locked. Slide Hold to unlock");
    center(c, f, 240.0, 752.0, words, &st);
}
