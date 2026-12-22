//! v0.5's typing screens: Search (the Library's, while its option is on) and naming a playlist.
//! One field in the header's place, the keyboard under it, and for Search the results between.
//! Dragging the results puts the keyboard away; tapping the field brings it back.

use crate::canvas::{Canvas, H, W};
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
/// first of each kind.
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
            x if x >= W as i32 - 80 && !w.text.is_empty() => TypeHit::Clear,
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
    crate::look::clear_page(c, t, g.top, list_top(size, w.keys) - g.top);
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
    let lines = crate::track_info::wrap(f, note, &st, (W as i32 - 2 * SIDE) as f32);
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
    for (k, at, head) in places(rows, g.row_h) {
        let (y, hit) = (lt + at - scroll, &rows[k]);
        if y >= bot {
            break;
        }
        if y + g.row_h <= lt {
            continue;
        }
        if head {
            let words = match hit {
                Hit::Artist(_) => "ARTISTS",
                Hit::Album(_) => "ALBUMS",
                _ => "SONGS",
            };
            let st = sty(Family::Mono, Weight::Regular, 16.0, t.faint, 0.12);
            let words = crate::i18n::text(words);
            text::draw(c, f, SIDE as f32, (y - 12) as f32, words, &st);
        }
        let (name, sub, album, art, opens): (&str, Option<String>, i64, &str, bool) = match *hit {
            Hit::Artist(i) => {
                let a = &lib.artists[i];
                let id = lib5::artist_cover_id(thumbs, a);
                let art = a.arts.first().map_or("", |s| s);
                (
                    &a.name,
                    Some(crate::library::n_albums(a.albums)),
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
        };
        crate::rows5::song_row(c, t, f, thumbs, size, &r);
        if matches!(hit, Hit::Artist(_)) {
            lib5::round_corners(c, t, SIDE, y + (g.row_h - g.cover) / 2, g.cover);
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
}
