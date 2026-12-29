//! v0.5's typing screens: Search (the Library's, while its option is on) and naming a playlist.
//! One field in the header's place, the keyboard under it, and for Search the results between.
//! Dragging the results puts the keyboard away; tapping the field brings it back.

use crate::canvas::{Canvas, H, W};
pub use crate::find5::results;
use crate::icons;
use crate::keyboard::Key;
use crate::keyboard5;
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
    pub secret: Secret,
}

/// Whether the text is a password, which is drawn as dots until Show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Secret {
    #[default]
    No,
    Hidden,
    Shown,
}

/// The ✕'s own room, from here to the right edge.
const CLEAR_X: i32 = W as i32 - 80;
/// Show / Hide, left of the ✕. It is there only for a password with something typed.
const REVEAL_W: i32 = 88;

fn reveals(w: &Typed) -> bool {
    w.secret != Secret::No && !w.text.is_empty()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TypeHit {
    Back,
    Field,
    Clear,
    /// A password's Show / Hide.
    Reveal,
    Key(Key),
    Row(usize),
    /// A song result's "…".
    More(usize),
    Return,
    PlayPause,
}

/// Where the keys' panel starts: a little above the first row.
fn keys_top(size: Size) -> i32 {
    keyboard5::top(size) - 8
}

/// Where the results start: under the return bar when a theme puts it up top, which only shows
/// while the keys are down.
fn list_top(size: Size, keys: bool) -> i32 {
    let g = lib5::geo(size);
    g.top + g.head_h + 8 + if keys { 0 } else { g.gap() }
}

fn list_bottom(size: Size, keys: bool) -> i32 {
    if keys {
        keys_top(size)
    } else {
        lib5::ret_top(size)
    }
}

/// A result row's height.
pub fn row_h(size: Size) -> i32 {
    lib5::geo(size).row_h
}

/// Where result rows show: under the field, above the keys or the return bar.
pub fn list_clip(size: Size, keys: bool) -> (i32, i32) {
    (list_top(size, keys), list_bottom(size, keys))
}

/// A section head's height (the live player's 20 + 8 padding and a 13 px line).
const HEAD: i32 = 44;

fn kind(h: &Hit) -> u8 {
    match h {
        Hit::Artist(_) => 0,
        Hit::Album(_) => 1,
        Hit::Song(_) => 2,
        Hit::Book(_) => 3,
    }
}

/// Each result with its top in the list and whether a head sits above it: one head before the
/// first of each kind, and before the rest of it (`find5` puts the best few of each first).
fn places(rows: &[Hit], row_h: i32) -> impl Iterator<Item = (usize, i32, bool)> + '_ {
    rows.iter().enumerate().scan(0, move |y, (k, h)| {
        let head = k == 0 || kind(h) != kind(&rows[k - 1]);
        if head {
            *y += HEAD;
        }
        let at = *y;
        *y += row_h;
        Some((k, at, head))
    })
}

/// Where result `i` starts on screen at scroll 0.
pub fn row_y(size: Size, keys: bool, rows: &[Hit], i: usize) -> i32 {
    let at = places(rows, lib5::geo(size).row_h)
        .nth(i)
        .map_or(0, |p| p.1);
    list_top(size, keys) + at
}

pub fn max_scroll(size: Size, keys: bool, rows: &[Hit]) -> i32 {
    let view = list_bottom(size, keys) - list_top(size, keys);
    let end = places(rows, lib5::geo(size).row_h)
        .last()
        .map_or(0, |(_, at, _)| at + lib5::geo(size).row_h);
    (end - view).max(0)
}

pub fn hit(size: Size, w: &Typed, rows: &[Hit], scroll: i32, x: i32, y: i32) -> Option<TypeHit> {
    let g = lib5::geo(size);
    if w.keys && y >= keys_top(size) {
        return keyboard5::hit(size, w.page, x, y).map(TypeHit::Key);
    }
    if !w.keys && lib5::on_bar(size, list_top(size, false), y) {
        return Some(match lib5::return_hit(size, x) {
            LibHit::PlayPause => TypeHit::PlayPause,
            _ => TypeHit::Return,
        });
    }
    if y < list_top(size, w.keys) {
        return (y >= g.top).then_some(match x {
            x if x < lib5::BACK_W => TypeHit::Back,
            x if x >= CLEAR_X && !w.text.is_empty() => TypeHit::Clear,
            x if (CLEAR_X - REVEAL_W..CLEAR_X).contains(&x) && reveals(w) => TypeHit::Reveal,
            _ => TypeHit::Field,
        });
    }
    let ry = y - list_top(size, w.keys) + scroll;
    let i = places(rows, g.row_h)
        .find(|&(_, at, _)| (at..at + g.row_h).contains(&ry))?
        .0;
    match rows.get(i)? {
        Hit::Song(_) if crate::rows5::more_hit(size, 0, x) => Some(TypeHit::More(i)),
        _ => Some(TypeHit::Row(i)),
    }
}

fn field(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, w: &Typed, hint: &str) {
    let g = lib5::geo(size);
    let strip = lib5::band(c, t, g.top, list_top(size, w.keys) - g.top);
    let mid = g.top + g.head_h / 2;
    icons::back(c, 36.0, mid as f32, 26.0, strip.ink);
    let (x, fw, h) = (lib5::BACK_W, W as i32 - lib5::BACK_W - SIDE, g.head_h - 8);
    fill_rect(c, x, mid - h / 2, fw, h, t.panel);
    let edge = if w.keys { t.acc } else { t.ctrl() };
    stroke_rect(c, x, mid - h / 2, fw, h, edge, 2);
    let base = mid as f32 + g.title_px * 0.35;
    let tx = (x + 16) as f32;
    let room = if reveals(w) {
        (CLEAR_X - REVEAL_W - 8) as f32 - tx
    } else {
        (fw - 32 - 44) as f32
    };
    let end = if w.text.is_empty() {
        let st = sty(Family::Sans, Weight::Regular, g.title_px, t.faint, 0.0);
        text::draw(c, f, tx, base, &fit(f, hint, &st, room), &st);
        tx - 6.0 // the caret stands before the hint, not on its first letter
    } else {
        let st = sty(Family::Sans, Weight::SemiBold, g.title_px, t.ink, 0.0);
        // The end of the text: what was just typed stays in view.
        let mut s = w.text.as_str();
        while !s.is_empty() && text::measure(f, s, &st) > room {
            // Less its first letter (or, joined, its first cluster).
            s = &s[text::cuts(f, s, &st).next().unwrap_or(s.len())..];
        }
        icons::close(c, (W as i32 - SIDE - 28) as f32, mid as f32, 20.0, t.dim);
        if reveals(w) {
            let word = crate::i18n::text(if w.secret == Secret::Shown {
                "Hide"
            } else {
                "Show"
            });
            let (bx, bw, bh) = (CLEAR_X - REVEAL_W + 4, REVEAL_W - 8, (h - 12).min(48));
            let off = crate::parts5::Chip::Off;
            let ink = crate::parts5::chip(c, t, bx, mid - bh / 2, bw, bh, off);
            let st = sty(Family::Sans, Weight::Bold, g.sub_px, ink, 0.0);
            let st = crate::widgets::shrink(f, word, &st, (bw - 12) as f32);
            let base = mid as f32 + st.size * 0.35;
            crate::widgets::center_in(c, f, (bx + 6, bw - 12), base, word, &st);
        }
        if w.secret == Secret::Hidden {
            // Drawn: the font's own bullet is square.
            let step = g.title_px * 0.42;
            let n = w.text.chars().count().min((room / step) as usize);
            for i in 0..n {
                let at = (tx + step * (i as f32 + 0.5), mid as f32);
                crate::smooth::disc(c, t.ink, at, g.title_px * 0.15);
            }
            tx + step * n as f32
        } else {
            text::draw(c, f, tx, base, s, &st)
        }
    };
    if w.keys {
        fill_rect(c, end as i32 + 2, mid - h / 2 + 14, 2, h - 28, t.acc);
    }
}

fn keys(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, w: &Typed) {
    let top = keys_top(size);
    crate::look::clear_page(c, t, top, H as i32 - top);
    fill_rect(c, 0, top, W as i32, 1, t.line);
    keyboard5::draw(c, t, f, size, w.page, w.shift);
}

/// Naming something: a field, what it is for, a line on what Done does, and the keyboard.
pub fn name(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    w: &Typed,
    title: &str,
    hint: &str,
    note: &str,
) {
    let g = lib5::geo(size);
    crate::look::clear_page(c, t, g.top, H as i32 - g.top);
    field(c, t, f, size, w, hint);
    let st = sty(Family::Sans, Weight::ExtraBold, g.head_px, t.ink, 0.0);
    let y = (list_top(size, true) + 70) as f32;
    text::draw(
        c,
        f,
        SIDE as f32,
        y,
        &fit(f, title, &st, (W as i32 - 2 * SIDE) as f32),
        &st,
    );
    let st = sty(Family::Sans, Weight::Regular, g.sub_px, t.dim, 0.0);
    let lines = crate::widgets::wrap(f, note, &st, (W as i32 - 2 * SIDE) as f32);
    for (i, l) in lines.iter().enumerate() {
        let y = y + 40.0 + i as f32 * (st.size * 1.3).round();
        text::draw(c, f, SIDE as f32, y, l, &st);
    }
    keys(c, t, f, size, w);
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
    crate::look::clear_page(c, t, g.top, H as i32 - g.top);
    let (lt, bot) = (list_top(size, w.keys), list_bottom(size, w.keys));
    let flat = lib.albums_flat();
    let mut seen = [false; 4];
    for (k, at, head) in places(rows, g.row_h) {
        let (y, hit) = (lt + at - scroll, &rows[k]);
        let more = head && std::mem::replace(&mut seen[kind(hit) as usize], true);
        if y >= bot {
            break;
        }
        if y + g.row_h <= lt {
            continue;
        }
        if head {
            use crate::i18n::text;
            let words = match (hit, more) {
                (Hit::Artist(_), false) => text("ARTISTS"),
                (Hit::Artist(_), true) => text("MORE ARTISTS"),
                (Hit::Album(_), false) => text("ALBUMS"),
                (Hit::Album(_), true) => text("MORE ALBUMS"),
                (_, false) => text("SONGS"),
                (_, true) => text("MORE SONGS"),
            };
            let st = sty(Family::Mono, Weight::Regular, 16.0, t.faint, 0.12);
            text::draw(c, f, SIDE as f32, (y - 12) as f32, words, &st);
        }
        let (name, sub, album, art, opens): (&str, Option<String>, i64, &str, bool) = match *hit {
            Hit::Artist(i) => {
                let a = &lib.artists[i];
                let id = lib5::artist_cover_id(thumbs, a);
                let art = a.arts.first().map_or("", |s| s);
                (
                    &a.name,
                    Some(crate::song_lists::n_albums(a.albums)),
                    id,
                    art,
                    true,
                )
            }
            Hit::Album(i) => {
                let a = flat[i];
                (&a.name, Some(a.artist.clone()), a.album_id, &a.art, true)
            }
            Hit::Song(i) => {
                let s = &lib.songs[i];
                let sub = crate::rows5::second(size, &s.artist, &s.art, s.year);
                (&s.title, sub, s.album_id, &s.art, false)
            }
            // ponytail: audiobooks join with their screen (P5); `results` finds none.
            Hit::Book(_) => continue,
        };
        let r = crate::rows5::Row {
            y,
            h: g.row_h,
            x: (SIDE, 0),
            title: name,
            second: sub.as_deref(),
            time: "",
            album,
            art,
            num: None,
            // The live player's search rows have no chevron: an artist or album row just opens.
            end: if opens {
                crate::rows5::End::None
            } else {
                crate::rows5::End::Dots
            },
            on: matches!(*hit, Hit::Song(i) if now.id == Some(lib.songs[i].object_id)),
            past: false,
            bars: false,
            gap: 12,
            // Over a picture the row rounds its own cover, keeping what lay under it.
            round: matches!(hit, Hit::Artist(_)) && crate::look::skin::textured(),
        };
        crate::rows5::song_row(c, t, f, thumbs, size, &r);
        if matches!(hit, Hit::Artist(_)) && !r.round {
            let cy = y + (g.row_h - g.cover) / 2;
            lib5::round_corners(c, crate::parts5::row_ground(t), SIDE, cy, g.cover);
        }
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
    fill_rect(c, 0, list_top(size, true) - 1, W as i32, 1, t.line);
    if w.keys {
        keys(c, t, f, size, w);
    } else {
        crate::parts5::return_bar(c, t, f, thumbs, size, lt, now);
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
            let top = list_top(size, true);
            assert_eq!(at(&w, 20, g.top + 20), Some(TypeHit::Back));
            assert_eq!(at(&w, 200, g.top + 20), Some(TypeHit::Field));
            assert_eq!(at(&w, 440, g.top + 20), Some(TypeHit::Clear));
            assert_eq!(at(&w, 200, top + HEAD + 5), Some(TypeHit::Row(0)));
            let (x, y, kw, kh) = keyboard5::key_rect(size, 0, 0, 0).unwrap();
            let q = Some(TypeHit::Key(Key::Char('q')));
            assert_eq!(at(&w, x + kw / 2, y + kh / 2), q);
            let song = rows.iter().position(|h| matches!(h, Hit::Song(_))).unwrap();
            let y = row_y(size, true, &rows, song) + 5;
            if y < keys_top(size) {
                assert_eq!(at(&w, 470, y), Some(TypeHit::More(song)));
            }
            w.keys = false;
            assert_eq!(at(&w, 470, 790), Some(TypeHit::PlayPause));
            assert!(
                max_scroll(size, true, &[Hit::Song(0); 40])
                    > max_scroll(size, false, &[Hit::Song(0); 40])
            );
        }
    }

    #[test]
    fn a_passwords_button_has_its_own_room_and_only_a_password_has_it() {
        for size in [Size::Big, Size::Huge] {
            let g = lib5::geo(size);
            let mut w = Typed {
                text: "horse".into(),
                keys: true,
                secret: Secret::Hidden,
                ..Default::default()
            };
            let at = |w: &Typed, x| hit(size, w, &[], 0, x, g.top + 1);
            for secret in [Secret::Hidden, Secret::Shown] {
                w.secret = secret;
                assert_eq!(at(&w, CLEAR_X - REVEAL_W - 1), Some(TypeHit::Field));
                assert_eq!(at(&w, CLEAR_X - REVEAL_W), Some(TypeHit::Reveal));
                assert_eq!(at(&w, CLEAR_X - 1), Some(TypeHit::Reveal));
                assert_eq!(at(&w, CLEAR_X), Some(TypeHit::Clear));
                let foot = list_top(size, true) - 1;
                let low = hit(size, &w, &[], 0, CLEAR_X - 1, foot);
                assert_eq!(low, Some(TypeHit::Reveal), "the field's full height");
            }
            w.secret = Secret::No;
            assert_eq!(at(&w, CLEAR_X - 1), Some(TypeHit::Field), "another name");
            w.secret = Secret::Hidden;
            w.text.clear();
            assert_eq!(at(&w, CLEAR_X - 1), Some(TypeHit::Field), "nothing typed");
        }
    }

    #[test]
    fn a_hidden_password_is_only_its_length() {
        let _turn = crate::text::scale_guard();
        let f = FontSet::load();
        let t = Theme::day();
        let draw = |size, text: &str, secret| {
            let w = Typed {
                text: text.into(),
                secret,
                keys: true,
                ..Default::default()
            };
            let mut c = Canvas::new();
            field(&mut c, &t, &f, size, &w, "Its password");
            assert_eq!(w.text, text);
            c.buf
        };
        for size in [Size::Big, Size::Huge] {
            let hidden = draw(size, "horse", Secret::Hidden);
            assert!(hidden == draw(size, "mules", Secret::Hidden));
            assert!(hidden != draw(size, "horses", Secret::Hidden));
            assert!(hidden != draw(size, "horse", Secret::Shown));
            assert!(draw(size, "horse", Secret::Shown) != draw(size, "mules", Secret::Shown));
            // A long one keeps its end and the caret clear of the button.
            let long = draw(size, &"w".repeat(63), Secret::Shown);
            let more = draw(size, &"w".repeat(64), Secret::Shown);
            assert!(long == more);
        }
    }
}
