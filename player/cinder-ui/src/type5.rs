//! v0.5's typing screens: Search (the Library's, while its option is on) and naming a playlist.
//! One field in the header's place, v0.4's keyboard under it, and for Search the results between.
//! Dragging the results puts the keyboard away; tapping the field brings it back.

use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::keyboard::{self, Key};
use crate::lib5::{self, LibHit, Playing, SIDE};
use crate::model::Library;
use crate::np5::Size;
use crate::search::Hit;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center, fill_rect, fit, stroke_rect, sty};

/// What is being typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Typed {
    pub text: String,
    pub shift: bool,
    pub page: u8,
    /// The keyboard is up.
    pub keys: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TypeHit {
    Back,
    Field,
    Clear,
    Key(Key),
    Row(usize),
    /// A song result's "…".
    More(usize),
    Return,
    PlayPause,
}

/// Where the keys' panel starts: a little above the first row.
const KEYS: i32 = keyboard::KEYS_TOP + DY - 8;
/// v0.4 kept a bar under the keys; here they reach the foot of the screen.
pub const DY: i32 = 60;

fn list_top(size: Size) -> i32 {
    let g = lib5::geo(size);
    g.top + g.head_h + 8
}

fn list_bottom(size: Size, keys: bool) -> i32 {
    if keys {
        KEYS
    } else {
        lib5::ret_top(size)
    }
}

pub fn max_scroll(size: Size, keys: bool, rows: usize) -> i32 {
    let view = list_bottom(size, keys) - list_top(size);
    (rows as i32 * lib5::geo(size).row_h - view).max(0)
}

/// The results for `q`, in v0.4's order: artists, albums, then songs (title, artist or album).
pub fn results(lib: &Library, q: &str) -> Vec<Hit> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let has = |s: &str| s.to_lowercase().contains(&q);
    let artists = lib.artists.iter().enumerate();
    let mut out: Vec<Hit> = artists
        .filter(|(_, a)| has(&a.name))
        .map(|(i, _)| Hit::Artist(i))
        .collect();
    let albums = lib.albums_flat().into_iter().enumerate();
    out.extend(
        albums
            .filter(|(_, a)| has(&a.name))
            .map(|(i, _)| Hit::Album(i)),
    );
    let songs = lib.songs.iter().enumerate();
    out.extend(
        songs
            .filter(|(_, s)| has(&s.title) || has(&s.artist) || has(&s.art))
            .map(|(i, _)| Hit::Song(i)),
    );
    out
}

pub fn hit(size: Size, w: &Typed, rows: &[Hit], scroll: i32, x: i32, y: i32) -> Option<TypeHit> {
    let g = lib5::geo(size);
    if w.keys && y >= KEYS {
        return keyboard::hit(w.page, x, y - DY).map(TypeHit::Key);
    }
    if !w.keys && y >= g.ret_top() {
        return Some(match lib5::return_hit(size, x) {
            LibHit::PlayPause => TypeHit::PlayPause,
            _ => TypeHit::Return,
        });
    }
    if y < list_top(size) {
        return (y >= g.top).then_some(match x {
            x if x < lib5::BACK_W => TypeHit::Back,
            x if x >= W as i32 - 80 && !w.text.is_empty() => TypeHit::Clear,
            _ => TypeHit::Field,
        });
    }
    let i = ((y - list_top(size) + scroll) / g.row_h) as usize;
    match rows.get(i)? {
        Hit::Song(_) if x >= W as i32 - crate::page5::MORE_W => Some(TypeHit::More(i)),
        _ => Some(TypeHit::Row(i)),
    }
}

fn field(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, w: &Typed, hint: &str) {
    let g = lib5::geo(size);
    fill_rect(c, 0, g.top, W as i32, list_top(size) - g.top, t.bg);
    let mid = g.top + g.head_h / 2;
    icons::back(c, 36.0, mid as f32, 26.0, t.ink);
    let (x, fw, h) = (lib5::BACK_W, W as i32 - lib5::BACK_W - SIDE, g.head_h - 8);
    fill_rect(c, x, mid - h / 2, fw, h, t.panel);
    let edge = if w.keys { t.acc } else { t.ctrl() };
    stroke_rect(c, x, mid - h / 2, fw, h, edge, 2);
    let base = mid as f32 + g.title_px * 0.35;
    let tx = (x + 16) as f32;
    let room = (fw - 32 - 44) as f32;
    let end = if w.text.is_empty() {
        let st = sty(Family::Sans, Weight::Regular, g.title_px, t.faint, 0.0);
        text::draw(c, f, tx, base, &fit(f, hint, &st, room), &st);
        tx - 6.0 // the caret stands before the hint, not on its first letter
    } else {
        let st = sty(Family::Sans, Weight::SemiBold, g.title_px, t.ink, 0.0);
        // The end of the text: what was just typed stays in view.
        let mut s = w.text.as_str();
        while text::measure(f, s, &st) > room {
            let mut it = s.chars();
            it.next();
            s = it.as_str();
        }
        icons::close(c, (W as i32 - SIDE - 28) as f32, mid as f32, 20.0, t.dim);
        text::draw(c, f, tx, base, s, &st)
    };
    if w.keys {
        fill_rect(c, end as i32 + 2, mid - h / 2 + 14, 2, h - 28, t.acc);
    }
}

fn keys(c: &mut Canvas, t: &Theme, f: &FontSet, w: &Typed) {
    fill_rect(c, 0, KEYS, W as i32, H as i32 - KEYS, t.bg);
    fill_rect(c, 0, KEYS, W as i32, 1, t.line);
    keyboard::keys(c, t, f, w.page, w.shift, DY);
}

/// Naming something: a field, what it is for, and the keyboard.
pub fn name(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    w: &Typed,
    title: &str,
    hint: &str,
) {
    let g = lib5::geo(size);
    fill_rect(c, 0, g.top, W as i32, H as i32 - g.top, t.bg);
    field(c, t, f, size, w, hint);
    let st = sty(Family::Sans, Weight::ExtraBold, g.head_px, t.ink, 0.0);
    let y = (list_top(size) + 70) as f32;
    text::draw(
        c,
        f,
        SIDE as f32,
        y,
        &fit(f, title, &st, (W as i32 - 2 * SIDE) as f32),
        &st,
    );
    let st = sty(Family::Sans, Weight::Regular, g.sub_px, t.dim, 0.0);
    let s = crate::i18n::text("Done saves it. Back leaves it as it was.");
    text::draw(c, f, SIDE as f32, y + 40.0, s, &st);
    keys(c, t, f, w);
}

#[allow(clippy::too_many_arguments)]
pub fn search(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    lib: &Library,
    thumbs: &lib5::Thumbs,
    size: Size,
    w: &Typed,
    rows: &[Hit],
    scroll: i32,
    now: &Playing,
) {
    let g = lib5::geo(size);
    fill_rect(c, 0, g.top, W as i32, H as i32 - g.top, t.bg);
    let (lt, bot) = (list_top(size), list_bottom(size, w.keys));
    let flat = lib.albums_flat();
    let sub_st = sty(Family::Sans, Weight::Regular, g.sub_px, t.dim, 0.0);
    let first = (scroll / g.row_h).max(0) as usize;
    for (k, hit) in rows.iter().enumerate().skip(first) {
        let y = lt + k as i32 * g.row_h - scroll;
        if y >= bot {
            break;
        }
        let (name, sub, album, art, opens): (&str, String, i64, &str, bool) = match *hit {
            Hit::Artist(i) => {
                let a = &lib.artists[i];
                let id = a.album_ids.first().copied().unwrap_or(0);
                let art = a.arts.first().map_or("", |s| s);
                let sub = crate::i18n::text("Artist").to_string();
                (&a.name, sub, id, art, true)
            }
            Hit::Album(i) => {
                let a = flat[i];
                let sub = crate::ui_format!("Album by {}", a.artist);
                (&a.name, sub, a.album_id, &a.art, true)
            }
            Hit::Song(i) => {
                let s = &lib.songs[i];
                (&s.title, s.artist.clone(), s.album_id, &s.art, false)
            }
            // ponytail: audiobooks join with their screen (P5); `results` finds none.
            Hit::Book(_) => continue,
        };
        let on = matches!(*hit, Hit::Song(i) if now.id == Some(lib.songs[i].object_id));
        if on {
            crate::parts5::chosen_row(c, t, 0, y, W as i32, g.row_h);
        }
        let cy = y + (g.row_h - g.cover) / 2;
        lib5::cover(c, t, thumbs, album, art, SIDE, cy, g.cover);
        let rx = W as i32 - crate::page5::MORE_W;
        let mid = y + g.row_h / 2;
        if opens {
            icons::chevron(c, (rx + 30) as f32, mid as f32, 20.0, t.dim);
        } else {
            crate::page5::dots(c, rx + 30, mid, t.dim);
        }
        let x = g.text_x() as f32;
        let room = rx as f32 - x;
        let ink = if on { t.acc } else { t.ink };
        let st = sty(Family::Sans, Weight::SemiBold, g.title_px, ink, 0.0);
        let base = (y + g.title_base) as f32;
        text::draw(c, f, x, base, &fit(f, name, &st, room), &st);
        let base = (y + g.sub_base) as f32;
        text::draw(c, f, x, base, &fit(f, &sub, &sub_st, room), &sub_st);
        crate::parts5::row_rule(c, t, 0, y + g.row_h - 1, W as i32);
    }
    if rows.is_empty() {
        let s = if w.text.trim().is_empty() {
            crate::i18n::text("Songs, albums and artists").to_string()
        } else {
            crate::ui_format!("Nothing has \"{q}\" in it", q = w.text.trim())
        };
        let st = sty(Family::Sans, Weight::Regular, g.sub_px + 1.0, t.dim, 0.0);
        center(c, f, 240.0, (lt + 70) as f32, &s, &st);
    }
    field(c, t, f, size, w, crate::i18n::text("Search"));
    fill_rect(c, 0, lt - 1, W as i32, 1, t.line);
    if w.keys {
        keys(c, t, f, w);
    } else {
        crate::parts5::return_bar(c, t, f, thumbs, size, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_and_answers_where_it_draws() {
        let lib = Library::sample();
        assert!(results(&lib, "  ").is_empty());
        let name = lib.artists[0].name.clone();
        let rows = results(&lib, &name.to_uppercase());
        assert_eq!(rows[0], Hit::Artist(0));
        assert!(rows.iter().any(|h| matches!(h, Hit::Song(_))));
        for size in [Size::Big, Size::Huge] {
            let g = lib5::geo(size);
            let mut w = Typed {
                text: name.clone(),
                keys: true,
                ..Default::default()
            };
            let at = |w: &Typed, x, y| hit(size, w, &rows, 0, x, y);
            let top = list_top(size);
            assert_eq!(at(&w, 20, g.top + 20), Some(TypeHit::Back));
            assert_eq!(at(&w, 200, g.top + 20), Some(TypeHit::Field));
            assert_eq!(at(&w, 440, g.top + 20), Some(TypeHit::Clear));
            assert_eq!(at(&w, 200, top + 5), Some(TypeHit::Row(0)));
            let (x, y, kw, kh) = keyboard::key_rect(0, 0, 0).unwrap();
            let q = Some(TypeHit::Key(Key::Char('q')));
            assert_eq!(at(&w, x + kw / 2, y + kh / 2 + DY), q);
            let song = rows.iter().position(|h| matches!(h, Hit::Song(_))).unwrap();
            let y = top + song as i32 * g.row_h + 5;
            if y < KEYS {
                assert_eq!(at(&w, 470, y), Some(TypeHit::More(song)));
            }
            w.keys = false;
            assert_eq!(at(&w, 470, 790), Some(TypeHit::PlayPause));
            assert!(max_scroll(size, true, 40) > max_scroll(size, false, 40));
        }
    }
}
