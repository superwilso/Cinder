//! Track information — Sony's "Detailed Information", reached by tapping the title/artist/codec
//! block on Now Playing.
//!
//! The rows are a plain `(label, value)` list handed over by the shell rather than a typed struct.
//! Everything on this screen comes from the library DB, cinder-ui has no DB, and the fields worth
//! showing differ per file (a FLAC has a bit depth, a lossless-less MP3 does not). A typed view
//! would mean a wide struct of `Option<&str>` here, a matching builder there, and a new field in
//! three crates every time the DB learns one more thing. A list says exactly as much as is known.
//!
//! Values that do not fit — a long path, most of all — WRAP rather than being truncated. A path is
//! the one value on this screen you might actually need to read character by character, and
//! `widgets::fit` would end it in an ellipsis precisely where the useful part lives.

use crate::library::{scrollbar, LIST_BOTTOM};
use crate::text::{self, Family, FontSet, TextStyle, Weight};
use crate::theme::Theme;
use crate::widgets::{center, fill_rect, hline, sty};
use crate::Canvas;

/// Screen-y of the first row (under the header).
pub const TOP: i32 = crate::chrome::HEADER_BOTTOM;
/// Height of the action band pinned under the list.
pub const ACTION_H: i32 = 56;
/// Bottom of the scrollable area. The SAME bound `scrollbar` uses for its track, so the thumb
/// describes the window the rows are actually clipped to.
///
/// The action band sits BELOW this, outside the scroll. "Add to playlist" is the only thing you
/// can DO from this screen, and a control that has to be scrolled to is a control most people
/// never find — which is how the whole picker ended up shipped and unreachable.
pub const BOTTOM: i32 = LIST_BOTTOM - ACTION_H;

/// Is this point on the "Add to playlist" band? Full width, or its left third while the album
/// and song controls share the band (`album_sound` is Some in [`render`]).
pub fn hit_add_to_playlist(y: i32) -> bool {
    (BOTTOM..BOTTOM + ACTION_H).contains(&y)
}

/// Is this point on the album control, the band's middle third? Only drawn once a preset is saved.
pub fn hit_album_sound(x: i32, y: i32) -> bool {
    let w = crate::canvas::W as i32;
    hit_add_to_playlist(y) && (w / 3..w * 2 / 3).contains(&x)
}

/// Is this point on the song control, the band's right third?
pub fn hit_song_sound(x: i32, y: i32) -> bool {
    hit_add_to_playlist(y) && x >= crate::canvas::W as i32 * 2 / 3
}
/// Label column x, value column x, and the right edge values wrap against.
const LABEL_X: f32 = 22.0;
const VALUE_X: f32 = 176.0;
const RIGHT: f32 = 458.0;
/// Vertical rhythm: a one-line row, and how much each extra wrapped line adds.
const ROW_H: i32 = 44;
const WRAP_H: i32 = 20;

// Fallback CJK glyphs grow with UI scale; row spacing must follow the measured text.
fn wrap_h() -> i32 {
    (text::scaled(WRAP_H as f32).ceil() as i32).max(WRAP_H)
}

fn label_style(t: &Theme) -> TextStyle {
    sty(Family::Mono, Weight::Regular, 11.0, t.faint, 0.18)
}
fn value_style(t: &Theme) -> TextStyle {
    sty(Family::Sans, Weight::Regular, 17.0, t.ink, 0.0)
}

/// Split `v` into lines that each fit the value column. Greedy by word, then by character for a
/// single "word" longer than the column — which is the normal case for a file path.
pub(crate) fn wrap(f: &FontSet, v: &str, st: &TextStyle, w: f32) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    let fits = |s: &str| text::measure(f, s, st) <= w;
    for word in v.split_inclusive(['/', ' ']) {
        let mut word = word;
        // A single fragment wider than the column: break it at the last character that fits,
        // repeatedly. Without this the loop would emit one over-wide line and draw past the edge.
        while !fits(word) && word.chars().count() > 1 {
            let mut cut = 0;
            let mut acc = String::new();
            for (i, ch) in word.char_indices() {
                acc.push(ch);
                if !fits(&acc) {
                    break;
                }
                cut = i + ch.len_utf8();
            }
            if cut == 0 {
                break; // one character does not fit — draw it anyway rather than loop forever
            }
            // "Rat-Tat-Tat-Tat": at a hyphen that fits, before a cut inside a syllable.
            let cut = word[..cut].rfind('-').map_or(cut, |i| i + 1);
            let (head, tail) = word.split_at(cut);
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            out.push(head.to_string());
            word = tail;
        }
        let candidate = format!("{line}{word}");
        if line.is_empty() || fits(&candidate) {
            line = candidate;
        } else {
            out.push(std::mem::take(&mut line));
            line = word.to_string();
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Height of one row, given how many lines its value wrapped to.
fn row_h(lines: usize) -> i32 {
    ROW_H + (lines.saturating_sub(1) as i32) * wrap_h()
}

/// Total scrollable height. Shares `wrap` with the render, so the scrollbar and the last row agree
/// about where the content ends — the two used to be independent guesses on the album screen and
/// that is exactly how a list ends up scrolling past its own bottom.
/// Rows whose VALUE is a place in the library rather than a fact about the file.
///
/// This screen answers "what is this?", and half the answer is "part of what?" — but until now
/// the album and artist here were dead text, and getting to either meant leaving, opening
/// Library, and finding it by hand. These become links.
///
/// Matched on the label because that is what the shell already sends; see the `put("Album", ..)`
/// calls in cinder-ffi. A label that stops matching costs a link, not a crash.
///
/// "Lyrics" is the one link that goes to a page rather than a place in the library. The shell only
/// sends that row when the song has a `.lrc`, so the link never opens an empty page.
pub fn is_link(label: &str) -> bool {
    matches!(label, "Artist" | "Album" | "Album artist" | "Lyrics")
}

/// The row that is a CONTROL: five stars, tapped to rate the playing song (`Action::RateTrack`).
/// The shell sends it as an ordinary row so it scrolls and measures like the rest; its value text
/// is not drawn — the stars are, from the rating the navigator passes to [`render`].
pub fn is_rating(label: &str) -> bool {
    label == "Rating"
}

/// The stars start at the value column and step a full touch target each.
pub const STAR_PITCH: i32 = 44;

/// Which star (1..=5) is under `x` on the Rating row.
pub fn star_at(x: i32) -> Option<u8> {
    crate::kit::star_at(VALUE_X as i32, STAR_PITCH, x)
}

/// The chevron drawn on a link row, and the gap kept clear for it.
const LINK_MARK: &str = "\u{203a}";
const LINK_MARK_W: f32 = 14.0;

/// Each row's height, in the order `render` draws them.
///
/// Heights VARY — a value that wraps to three lines is a taller row — so a hit test cannot assume
/// a constant pitch, and computing one needs font metrics that `App::tap` does not have. The
/// renderer measures this once per frame and the navigator keeps it, exactly as it already keeps
/// `content_h`. Same source, so the hit test cannot disagree with what was drawn.
pub fn row_heights(f: &FontSet, t: &Theme, rows: &[(String, String)]) -> Vec<i32> {
    let st = value_style(t);
    rows.iter()
        .map(|(_, v)| row_h(wrap(f, v, &st, RIGHT - VALUE_X).len()))
        .collect()
}

/// Which row is at screen-`y`, from the heights `render` last measured.
pub fn hit_row(heights: &[i32], scroll_px: i32, y: i32) -> Option<usize> {
    if !(TOP..BOTTOM).contains(&y) {
        return None;
    }
    let mut top = TOP - scroll_px.max(0);
    for (i, h) in heights.iter().enumerate() {
        if y >= top && y < top + h {
            return Some(i);
        }
        top += h;
    }
    None
}

pub fn content_h(f: &FontSet, t: &Theme, rows: &[(String, String)]) -> i32 {
    let st = value_style(t);
    rows.iter()
        .map(|(_, v)| row_h(wrap(f, v, &st, RIGHT - VALUE_X).len()))
        .sum()
}

pub fn max_scroll_px(f: &FontSet, t: &Theme, rows: &[(String, String)]) -> i32 {
    (content_h(f, t, rows) - (BOTTOM - TOP)).max(0)
}

pub fn render(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    rows: &[(String, String)],
    scroll_px: i32,
    sbar_active: bool,
    // The playing song's rating, 0..=5, for the Rating row's stars.
    rating: u8,
    // Sound ▸ Presets kept for the playing album (0 = none); None while no preset is saved.
    album_sound: Option<(u8, u8)>,
    // Settings ▸ Delete music: a DELETE action in the header's right slot.
    delete: bool,
) {
    let scroll = scroll_px.clamp(0, max_scroll_px(f, t, rows));
    c.fill(t.bg);
    let title = crate::i18n::text("Track information");
    let y0 = if delete && !rows.is_empty() {
        crate::chrome::header_action(c, t, f, title, crate::i18n::text("DELETE"))
    } else {
        crate::chrome::header(c, t, f, title, None)
    };
    c.set_clip_y(y0, BOTTOM);

    if rows.is_empty() {
        // Nothing playing, or a URI the library does not know. Say so rather than drawing an
        // empty frame that reads as a failed load.
        let st = sty(Family::Sans, Weight::Regular, 17.0, t.dim, 0.0);
        text::draw(
            c,
            f,
            LABEL_X,
            (TOP + 40) as f32,
            crate::i18n::text("Nothing is playing."),
            &st,
        );
        c.clear_clip();
        return; // and NO action band: there is no track to add.
    }

    let (ls, vs) = (label_style(t), value_style(t));
    // A link differs only in COLOUR and the chevron, never in metrics — the wrap below is measured
    // with the plain style on purpose, so a row is the same height whether or not it is a link.
    let link_vs = TextStyle {
        color: t.acc,
        ..value_style(t)
    };
    let mut y = TOP - scroll;
    for (label, value) in rows {
        let lines = wrap(f, value, &vs, RIGHT - VALUE_X);
        let h = row_h(lines.len());
        let link = is_link(label) && !value.is_empty();
        // Skip rows entirely above the window; stop once past the bottom. Cheap, and it keeps a
        // long path list from measuring text it will never draw.
        if y + h > y0 {
            if y >= BOTTOM {
                break;
            }
            text::draw(
                c,
                f,
                LABEL_X,
                (y + 27) as f32,
                &crate::i18n::text(label).to_uppercase(),
                &ls,
            );
            if is_rating(label) {
                crate::kit::stars(
                    c,
                    t,
                    VALUE_X as i32,
                    y + ROW_H / 2,
                    24,
                    STAR_PITCH,
                    rating,
                    true,
                );
            }
            let st = if link { &link_vs } else { &vs };
            for (i, line) in lines.iter().enumerate().filter(|_| !is_rating(label)) {
                text::draw(
                    c,
                    f,
                    VALUE_X,
                    (y + 27 + i as i32 * wrap_h()) as f32,
                    line,
                    st,
                );
            }
            if link {
                // Right-aligned against the same edge the values wrap to, so it never lands on one.
                crate::widgets::right(
                    c,
                    f,
                    RIGHT + LINK_MARK_W,
                    (y + 27) as f32,
                    LINK_MARK,
                    &link_vs,
                );
            }
            hline(c, y + h - 1, t.line);
        }
        y += h;
    }
    c.clear_clip();
    scrollbar(
        c,
        t,
        TOP,
        BOTTOM,
        scroll,
        content_h(f, t, rows),
        sbar_active,
    );
    action_band(c, t, f, album_sound);
}

/// The actions this screen offers, pinned under the list: Add to playlist, and once a preset is
/// saved, the album's and the song's sound (Wampy's per-song sound) in the other two thirds. A tap
/// on either steps Off, Preset 1, Preset 2 … for the album or song that is playing.
fn action_band(c: &mut Canvas, t: &Theme, f: &FontSet, album_sound: Option<(u8, u8)>) {
    let w = crate::canvas::W as i32;
    fill_rect(c, 0, BOTTOM, w, ACTION_H, t.panel);
    hline(c, BOTTOM, t.line);
    let st = sty(Family::Mono, Weight::Bold, 13.0, t.acc, 0.14);
    let y = (BOTTOM + ACTION_H / 2 + 6) as f32;
    let add = crate::i18n::text("+  ADD TO PLAYLIST");
    match album_sound {
        None => center(c, f, (w / 2) as f32, y, add, &st),
        Some((album, song)) => {
            let third = w / 3;
            let words: Vec<(String, bool)> = [
                (album, "ALBUM \u{b7} OFF", "ALBUM \u{b7} P{}"),
                (song, "SONG \u{b7} OFF", "SONG \u{b7} P{}"),
            ]
            .into_iter()
            .map(|(n, off, on)| match n {
                0 => (crate::i18n::text(off).to_string(), false),
                _ => (crate::i18n::text(on).replace("{}", &n.to_string()), true),
            })
            .collect();
            // An end third's word can only spread to the gutter, 58 px each side of its centre: a
            // size down and tighter, all three together, when one would not fit ("+  PLAYLI…" at
            // 120 %).
            let add = crate::i18n::text("+  PLAYLIST");
            let (size, track) = if [add, &words[0].0, &words[1].0]
                .iter()
                .any(|s| text::measure(f, s, &st) > (third / 2 - 22) as f32 * 2.0)
            {
                (11.0, 0.06)
            } else {
                (13.0, 0.14)
            };
            center(
                c,
                f,
                (third / 2) as f32,
                y,
                add,
                &sty(Family::Mono, Weight::Bold, size, t.acc, track),
            );
            for (i, (v, on)) in words.iter().enumerate() {
                let x0 = third * (i as i32 + 1);
                fill_rect(c, x0, BOTTOM + 12, 1, ACTION_H - 24, t.line);
                let col = if *on { t.acc } else { t.dim };
                let st = sty(Family::Mono, Weight::Bold, size, col, track);
                center(c, f, (x0 + third / 2) as f32, y, v, &st);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fonts() -> FontSet {
        FontSet::load()
    }

    /// A path is the one value here you might have to read character by character, so it wraps
    /// instead of being cut — and every produced line has to actually fit the column, including
    /// the ones split mid-word.
    #[test]
    fn long_values_wrap_inside_the_value_column() {
        // Measures text, so it shares the crate-wide UI-scale lock — see text::scale_guard. Without
        // it this passes alone and fails in a full run, because another test's 140% is still live.
        let _scale = crate::text::scale_guard();
        let f = fonts();
        let t = Theme::day();
        let vs = value_style(&t);
        let w = RIGHT - VALUE_X;
        let path = "/contents/Music/Some Very Long Artist Name/An Album With A Long Title/\
                    01 - A Track Whose Filename Nobody Would Choose.flac";
        let lines = wrap(&f, path, &vs, w);
        assert!(lines.len() > 1, "a full path does not fit one line");
        for l in &lines {
            assert!(
                text::measure(&f, l, &vs) <= w,
                "line ran past the column: {l:?}"
            );
        }
        // Nothing is lost: the pieces still spell the path.
        assert_eq!(lines.concat(), path);
    }

    /// A single unbreakable run longer than the column still has to terminate, and still has to
    /// stay inside it. This is the case the greedy word loop cannot handle on its own.
    #[test]
    fn an_unbreakable_run_is_split_by_character() {
        let _scale = crate::text::scale_guard();
        let f = fonts();
        let t = Theme::day();
        let vs = value_style(&t);
        let w = RIGHT - VALUE_X;
        let run = "A".repeat(200);
        let lines = wrap(&f, &run, &vs, w);
        assert!(lines.len() > 1);
        for l in &lines {
            assert!(text::measure(&f, l, &vs) <= w);
        }
        assert_eq!(lines.concat(), run);
    }

    /// The scrollbar's total and the last row's bottom come from the same measurement, so the
    /// screen cannot scroll past its own content.
    #[test]
    fn content_height_matches_the_rows_actually_drawn() {
        let _scale = crate::text::scale_guard();
        let f = fonts();
        let t = Theme::day();
        let rows: Vec<(String, String)> = vec![
            ("Title".into(), "Short".into()),
            (
                "Path".into(),
                "/contents/".to_string() + &"deep/".repeat(20) + "file.flac",
            ),
        ];
        let vs = value_style(&t);
        let by_hand: i32 = rows
            .iter()
            .map(|(_, v)| row_h(wrap(&f, v, &vs, RIGHT - VALUE_X).len()))
            .sum();
        assert_eq!(content_h(&f, &t, &rows), by_hand);
        assert!(max_scroll_px(&f, &t, &rows) >= 0);
    }
}
