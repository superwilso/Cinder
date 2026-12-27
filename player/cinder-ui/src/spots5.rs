//! The parts a theme can click on every preview screen (`preview::SCREENS`): [`parts`] lists them
//! with the boxes they are drawn in, so the editor can select one and change it. Now Playing and the
//! lock are `Sizes::parts` (placed by dragging); the others are edited in words (the return bar,
//! song rows, Places) or by their style key (chips, headers, rows). The contract is FORMAT.md,
//! "parts on every screen".
//!
//! Every box comes from the functions that draw and hit-test (`ret::boxes`, `rows5::lay`,
//! `page5::Laid`, `sheet5::places_rects`, ...) with the theme active, never from copied numbers.
//! A bigger box comes before the small parts on it: the editor puts later boxes on top.
//! Boxes are for the first sample song (a long title wraps and moves an album's buttons).

use crate::canvas::W;
use crate::lib5::arrange::Arrange;
use crate::lib5::{self, Geo, LibHit, SIDE};
use crate::look::{self, DataLook};
use crate::model::Library;
use crate::np5::Size;
use crate::parts5::ret::{self, Edge, Line, Side};
use crate::rows5::{self, Mark, Second, MORE_W};
use crate::sheet5::{
    self,
    grid::{IconAt, TileBox},
    CLOSE_TOP,
};
use crate::slots::{fill, Edit, Field, Rect, Spot};
use crate::text::FontSet;
use crate::{page5, preview, set5};

/// The parts of preview screen `screen` (counted as in `preview::SCREENS`) at Big or
/// Huge, each with its key.
pub fn parts(d: &DataLook, screen: usize, huge: bool) -> Vec<(String, Spot)> {
    if matches!(screen, 0 | 4) {
        return d.sizes.parts(screen == 4, huge);
    }
    let size = if huge { Size::Huge } else { Size::Big };
    let spots = look::with_active(d, || on_screen(&FontSet::load(), screen, size));
    let name = if huge { "huge" } else { "big" };
    let key = |s: &Spot| match s.edit {
        Edit::Style => s.slot.to_string(),
        _ => format!("layout.{name}.{}", s.slot),
    };
    spots.into_iter().map(|s| (key(&s), s)).collect()
}

fn on_screen(f: &FontSet, screen: usize, size: Size) -> Vec<Spot> {
    let g = lib5::geo(size);
    let header = |g: &Geo| {
        style(
            "header",
            look::active().header.token(),
            vec![(0, g.top, W as i32, g.head_h)],
        )
    };
    let mut out = vec![header(g)];
    match screen {
        1 => {
            let mut st = lib5::State::default();
            st.set_view(lib5::View::Songs);
            // As the preview draws it: Search there, and both words beside Music.
            (st.search, st.folders_on, st.books_on) = (true, true, true);
            let (lt, rt) = (lib5::list_top(size, &st), lib5::foot_now(size, &st));
            let h = lib5::line(size, &st).h;
            let n = Library::sample().songs.len();
            let rows: Vec<RowAt> = (0..n as i32)
                .map(|k| RowAt {
                    y: lt + k * h,
                    h,
                    on: k == 0,
                })
                .take_while(|r| r.y < rt)
                .collect();
            let how = lib5::drawn_as(&st);
            if how == Arrange::Name {
                let cells = lib5::top_cells(true)
                    .into_iter()
                    .map(|(x, w, _)| (x, g.chips_top(), w, g.chip_h));
                let shuffle = (SIDE, lib5::shuffle_y(g), W as i32 - 2 * SIDE, g.chip_h);
                out.push(style(
                    "chip",
                    look::active().chip.token(),
                    cells.chain([shuffle]).collect(),
                ));
            } else {
                let lists = |h| matches!(h, LibHit::Word(_) | LibHit::Tab(_));
                let boxes = lib5::chrome_boxes(f, size, &st, lists);
                out.push(style("library.layout", how.token(), boxes));
                let sh = st.choice.now().shuffle_at(how);
                let shuffle = |h| h == LibHit::Shuffle;
                let boxes = lib5::chrome_boxes(f, size, &st, shuffle);
                out.push(style("library.shuffle", sh.token(), boxes));
            }
            out.extend(row_spots(size, &rows, (lt, rt), false));
            out.extend(return_spots(size, lt));
        }
        2 => {
            let mut lib = Library::sample();
            lib.prepare_order();
            let a = lib.albums_flat()[0];
            let data = preview::AlbumData::new(a);
            let np = preview::now(0);
            let p = data.page(size, np.album, &a.artist, &a.art);
            let mut t = crate::theme::Theme::day();
            t.style = crate::style::Style::Data;
            let l = page5::lay(f, &t, &p);
            let (tp, rt) = (page5::top(size), g.foot_now());
            let (chips, items) = l.rects(size);
            let on = lib.songs[0].object_id;
            let rows: Vec<RowAt> = p
                .items
                .iter()
                .zip(items)
                .map(|(it, (_, y, _, h))| RowAt {
                    y,
                    h,
                    on: matches!(it, page5::Item::Song(id, _) if *id == on),
                })
                .collect();
            let chips = chips.into_iter().filter_map(|r| clip(r, (tp, rt)));
            out.push(style("chip", look::active().chip.token(), chips.collect()));
            out.extend(row_spots(size, &rows, (tp, rt), true));
            out.extend(return_spots(size, tp));
        }
        3 => {
            out.clear();
            out.extend(places_spots(size));
        }
        // The Shelf has its sizes (`size.shelf.*`) and no parts of its own; the volume is one part.
        7 => out.clear(),
        8 => {
            let [full, minimal] = crate::overlay::volume_rects();
            let small = look::active().np[4];
            let (word, at) = if small {
                ("minimal", minimal)
            } else {
                ("full", full)
            };
            out = vec![style("hud", word, vec![at])];
        }
        _ => {
            let settings = screen == 6;
            let rows = if settings {
                preview::settings_rows()
            } else {
                preview::eq_rows()
            };
            let mut t = crate::theme::Theme::day();
            t.style = crate::style::Style::Data;
            let l = set5::lay(f, &t, size, &rows);
            let (tp, rt) = (set5::top(size), g.foot_now());
            let at = |(x, y, w, h): Rect| clip((x, tp + y, w, h), (tp, rt));
            // On the Equalizer only the preset row is a plain row; the bands are columns.
            let plain = if settings { rows.len() } else { 1 };
            let row = |i| l.row_y(i).and_then(|(y, h)| at((0, y, W as i32, h)));
            out.push(style(
                "row",
                look::active().row.token(),
                (0..plain).filter_map(row).collect(),
            ));
            let switch = |i: usize| match rows[i].kind {
                set5::Kind::Toggle(_) => row(i).map(|(_, y, _, h)| set5::switch_rect(y, h)),
                _ => None,
            };
            let switches: Vec<Rect> = (0..plain).filter_map(switch).collect();
            if !switches.is_empty() {
                out.push(style("switch", look::active().switch.token(), switches));
            }
            let chips = l.opt_rects(0).into_iter().filter_map(at);
            out.push(style("chip", look::active().chip.token(), chips.collect()));
            out.extend(return_spots(size, tp));
        }
    }
    out
}

// ── Song rows ───────────────────────────────────────────────────────────────────────────────

/// One song row on screen: its top and height, and whether it is the song playing.
struct RowAt {
    y: i32,
    h: i32,
    on: bool,
}

fn side_word(s: Side) -> &'static str {
    match s {
        Side::Left => "left",
        Side::Right => "right",
        Side::Hidden => "none",
    }
}

/// `row`, `row.sel` and the row parts. `num` rows are an album's: a number in place of the cover and
/// one line, so `cover` and `second` are not drawn there. Boxes are cut to `band`.
fn row_spots(size: Size, rows: &[RowAt], band: (i32, i32), num: bool) -> Vec<Spot> {
    let (g, s) = (lib5::geo(size), rows5::slots(size));
    let l = rows5::lay(g, s, (SIDE, 0), true, num);
    let boxes = |one: &dyn Fn(&RowAt) -> Option<Rect>| -> Vec<Rect> {
        rows.iter().filter_map(|r| clip(one(r)?, band)).collect()
    };
    let look = look::active();
    let mut out = vec![style(
        "row",
        look.row.token(),
        boxes(&|r| Some((0, r.y, W as i32, r.h))),
    )];
    if s.playing == Mark::Bars {
        out.push(style(
            "row.sel",
            look.sel.token(),
            boxes(&|r| r.on.then_some((0, r.y, W as i32, r.h))),
        ));
    }
    let off = |r: &RowAt| (r.h - g.row_h).max(0) / 2;
    let mid = |r: &RowAt| r.y + r.h / 2;
    if !num {
        let cover = |r: &RowAt| {
            l.cover
                .map(|x| (x, r.y + (r.h - g.cover) / 2, g.cover, g.cover))
        };
        let px = g.cover.clamp(32, g.row_h.min(160));
        out.push(words(
            "row.cover",
            "{side} {px}",
            vec![
                or_none(
                    "side",
                    "Side",
                    &["left", "right", "none"],
                    side_word(s.cover),
                ),
                Field::Whole {
                    id: "px",
                    label: "Size",
                    lo: 32,
                    hi: g.row_h.min(160),
                    value: px,
                },
            ],
            boxes(&cover),
        ));
        let sub_px = g.sub_px;
        let line = |r: &RowAt| {
            let top = r.y + off(r) + g.sub_base - (sub_px * 0.8) as i32;
            Some((l.text, top, l.end - l.text, (sub_px * 1.05) as i32))
        };
        let word = match s.second {
            Second::Artist => "artist",
            Second::Album => "album",
            Second::ArtistAlbum => "artist · album",
            Second::Year => "year",
            Second::Hidden => "none",
        };
        let shown = s.second != Second::Hidden;
        out.push(words(
            "row.second",
            "{second}",
            vec![or_none(
                "second",
                "Second line",
                &["artist", "album", "artist · album", "year", "none"],
                word,
            )],
            if shown { boxes(&line) } else { Vec::new() },
        ));
    }
    // The playing row shows bars where the time goes, so it has no time to click.
    let time = |r: &RowAt| {
        let bars = r.on && s.playing == Mark::Bars;
        (s.time && !bars).then(|| (l.end - 56, mid(r) - 12, 56, 24))
    };
    out.push(words(
        "row.time",
        "{time}",
        vec![or_none(
            "time",
            "Time",
            &["right", "none"],
            if s.time { "right" } else { "none" },
        )],
        boxes(&time),
    ));
    let more = |r: &RowAt| l.more.map(|m| (m, r.y, MORE_W, r.h));
    out.push(words(
        "row.more",
        "{more}",
        vec![or_none(
            "more",
            "Menu dots",
            &["right", "left", "none"],
            side_word(s.more),
        )],
        boxes(&more),
    ));
    let title_px = g.title_px;
    let mark = |r: &RowAt| {
        r.on.then(|| match s.playing {
            Mark::Bars => (l.end - 22, mid(r) - 10, 22, 20),
            Mark::Bar => (0, r.y, 4, r.h),
            Mark::Colour => {
                let base = if num {
                    mid(r) + (title_px * 0.35) as i32
                } else {
                    r.y + off(r) + g.title_base
                };
                (
                    l.text,
                    base - (title_px * 0.8) as i32,
                    l.end - l.text,
                    (title_px * 1.05) as i32,
                )
            }
        })
    };
    let word = match s.playing {
        Mark::Bars => "bars",
        Mark::Bar => "bar",
        Mark::Colour => "colour",
    };
    out.push(words(
        "row.playing",
        "{playing}",
        vec![Field::Choice {
            id: "playing",
            label: "Playing row",
            options: &["bars", "bar", "colour"],
            value: word,
            alone: &[],
        }],
        boxes(&mark),
    ));
    out
}

// ── The return bar ──────────────────────────────────────────────────────────────────────────

/// `return` and its parts, for a screen whose list starts at `list`.
fn return_spots(size: Size, list: i32) -> Vec<Spot> {
    let (g, s) = (lib5::geo(size), ret::slots(size));
    let b = ret::boxes(size, list);
    let one = |r: Option<Rect>| r.into_iter().collect::<Vec<_>>();
    let sides = |slot, label, v: Side, r| {
        let f = or_none("side", label, &["left", "right", "none"], side_word(v));
        words(slot, "{side}", vec![f], one(r))
    };
    // The lines as drawn: a slim bar shows the title alone unless the theme chose its own.
    let shown = ret::Frame::of(size).s.lines;
    let lines = shown.iter().flatten().map(|l| match l {
        Line::Title => "title",
        Line::Artist => "artist",
        Line::Time => "time",
    });
    let edge = if g.ret_edge == 1 { "top" } else { "bottom" };
    vec![
        words(
            "return",
            "h{h} at {at}",
            vec![
                Field::Whole {
                    id: "h",
                    label: "Height",
                    lo: 56,
                    hi: 160,
                    value: g.ret_h,
                },
                Field::Choice {
                    id: "at",
                    label: "Edge",
                    options: &["bottom", "top"],
                    value: edge,
                    alone: &[],
                },
            ],
            vec![b.bar],
        ),
        sides("return.up", "Up chevron", s.up, b.up),
        sides("return.cover", "Cover", s.cover, b.cover),
        sides("return.play", "Play", s.play, b.play),
        words(
            "return.lines",
            "{lines}",
            vec![Field::List {
                id: "lines",
                label: "Lines",
                options: &["title", "artist", "time"],
                lo: 1,
                hi: 3,
                value: lines.collect(),
            }],
            vec![b.lines],
        ),
        words(
            "return.progress",
            "{progress}",
            vec![or_none(
                "progress",
                "Progress line",
                &["top", "bottom", "none"],
                match s.progress {
                    Edge::Top => "top",
                    Edge::Bottom => "bottom",
                    Edge::Hidden => "none",
                },
            )],
            one(b.progress),
        ),
    ]
}

// ── Places ──────────────────────────────────────────────────────────────────────────────────

fn places_spots(size: Size) -> Vec<Spot> {
    let g = sheet5::grid::grid(size);
    let (tiles, list, lh) = sheet5::places_rects(size, preview::places_tiles().len());
    let top = sheet5::tile_top(g);
    let cut = |v: Vec<Rect>| {
        v.into_iter()
            .filter_map(|r| clip(r, (top, CLOSE_TOP)))
            .collect()
    };
    let whole = |id, label, lo, hi, value| Field::Whole {
        id,
        label,
        lo,
        hi,
        value,
    };
    let icon = match g.icon {
        IconAt::Top => "top",
        IconAt::Left => "left",
        IconAt::Hidden => "none",
    };
    let pick = |id, label, options, value| Field::Choice {
        id,
        label,
        options,
        value,
        alone: &[],
    };
    let side = |center| if center { "center" } else { "left" };
    let on = |yes| if yes { "on" } else { "none" };
    const SIDES: &[&str] = &["left", "center"];
    const ON: &[&str] = &["on", "none"];
    let under = match g.under {
        TileBox::Outline => "outline",
        TileBox::Filled => "filled",
        TileBox::Bare => "none",
    };
    let (title_px, title_center) = g.title.unwrap_or((31, false));
    let title = g
        .title
        .map(|(px, _)| (SIDE, top - px - 12, W as i32 - 2 * SIDE, px + 8));
    vec![
        words(
            "places.title",
            "size {size} align {align}",
            vec![
                whole("size", "Size", 16, 56, title_px),
                or_none(
                    "align",
                    "Align",
                    &["left", "center", "none"],
                    match g.title {
                        Some(_) => side(title_center),
                        None => "none",
                    },
                ),
            ],
            title.into_iter().collect(),
        ),
        words(
            "places.tiles",
            "{n} cols {cols} h{h} gap {gap} icon {icon} iconsize {iconsize} size {size} \
             sub {sub} subsize {subsize} align {align} box {box}",
            vec![
                whole("n", "Tiles", 0, 9, g.tiles as i32),
                whole("cols", "Columns", 1, 3, g.tile_cols),
                whole("h", "Height", 72, 200, g.tile_h),
                whole("gap", "Space between", 0, 24, g.gap),
                pick("icon", "Icon", &["top", "left", "none"], icon),
                whole("iconsize", "Icon size", 16, 80, g.icon_px),
                whole("size", "Name size", 16, 44, g.name_px()),
                pick("sub", "Second line", ON, on(g.sub)),
                whole("subsize", "Second line size", 14, 32, g.sub_px),
                pick("align", "Align", SIDES, side(g.center)),
                pick("box", "Box", &["outline", "filled", "none"], under),
            ],
            cut(tiles),
        ),
        words(
            "places.list",
            "cols {cols} h{h} size {size} icon {icon} iconsize {iconsize}",
            vec![
                whole("cols", "Columns", 1, 2, g.list_cols),
                // Left to share the room, the height is what the rows got.
                whole("h", "Height", 56, 120, lh),
                whole("size", "Size", 16, 44, g.list_px),
                pick("icon", "Icon", ON, on(g.list_icons())),
                whole("iconsize", "Icon size", 16, 56, g.list_icon_px),
            ],
            cut(list),
        ),
    ]
}

// ── Building ────────────────────────────────────────────────────────────────────────────────

/// `r` cut to the rows `(top, bottom)` the screen shows and to the panel's width.
fn clip((x, y, w, h): Rect, (top, bottom): (i32, i32)) -> Option<Rect> {
    let (x0, x1) = (x.max(0), (x + w).min(W as i32));
    let (y0, y1) = (y.max(top), (y + h).min(bottom));
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
}

/// A choice that may also be `none`, which alone is the whole line.
fn or_none(
    id: &'static str,
    label: &'static str,
    options: &'static [&'static str],
    value: &'static str,
) -> Field {
    Field::Choice {
        id,
        label,
        options,
        value,
        alone: &["none"],
    }
}

fn first_and_rest(boxes: Vec<Rect>) -> (Rect, Vec<Rect>) {
    let mut it = boxes.into_iter();
    (it.next().unwrap_or_default(), it.collect())
}

/// A part edited in words: its `form`, `fields`, the line they make, and its boxes (the first is
/// the part, the rest are its repeats; none when the part is not shown).
fn words(slot: &'static str, form: &str, fields: Vec<Field>, boxes: Vec<Rect>) -> Spot {
    let (rect, also) = first_and_rest(boxes);
    Spot {
        slot,
        rect,
        value: fill(form, &fields),
        edit: Edit::Words,
        also,
        form: form.into(),
        fields,
    }
}

/// A part edited by its own key (`chip`, `header`, `row`, `row.sel`): the key is the slot.
fn style(key: &'static str, value: &str, boxes: Vec<Rect>) -> Spot {
    let (rect, also) = first_and_rest(boxes);
    Spot {
        slot: key,
        rect,
        value: value.into(),
        edit: Edit::Style,
        also,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::H;
    use crate::preview::Shot;

    /// Drawing sets the process-wide look: tests that draw with one take turns.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Cinder's, every built-in, and themes that move the parts the built-ins leave alone.
    fn themes() -> Vec<DataLook> {
        let mut all = vec![DataLook::default()];
        all.extend(look::builtins());
        for (i, body) in [
            "layout.big.row.cover = right 56\nlayout.big.row.more = left\nlayout.big.row.second = year\n\
             layout.big.row.playing = bar\nlayout.big.row.time = none",
            "layout.big.return = h100 at top\nlayout.big.return.lines = time, title\n\
             layout.big.return.up = right\nlayout.big.return.progress = bottom\n\
             layout.huge.return.play = left\nlayout.huge.return.cover = none",
            "layout.big.places.tiles = 9 cols 3 h104 icon left sub none\nlayout.big.places.list = cols 1 h64\n\
             layout.huge.places.tiles = 0\nlayout.huge.row.playing = colour",
            "return = slim\nlayout.big.return.cover = right",
            "library.layout = tabs",
            "library.layout = tabs-below\nlibrary.covers = round",
            "library.layout = slim",
        ]
        .into_iter()
        .enumerate()
        {
            let d = DataLook::parse(&format!("t{i}"), &format!("format = 2\n{body}\n"));
            all.push(d.unwrap_or_else(|e| panic!("{body}: {e:?}")));
        }
        all
    }

    /// The themes whose pictures are drawn: Cinder's and the custom ones (drawing sets the
    /// process-wide look, so the built-ins, which only the other tests check, are left out).
    fn drawn() -> Vec<DataLook> {
        let n = look::builtins().len();
        let mut all = themes();
        all.drain(1..=n);
        all
    }

    fn picture(d: &DataLook, screen: usize, huge: bool) -> Vec<u32> {
        // The scale guard is the lock the other drawing tests hold: take turns with them.
        let _scale = crate::text::scale_guard();
        let tokens = d.own_tokens(&[]).0;
        let shot = Shot {
            screen,
            huge,
            crop: false,
            night: false,
            sample: 0,
        };
        // `preview::draw` also sets the status bar's style for good: put it back.
        let bare = crate::chrome::is_v5();
        let buf = look::with_active(d, || preview::draw(&FontSet::load(), d, &tokens, shot).buf);
        crate::chrome::set_bare_bar(bare);
        buf
    }

    /// The two draw alike.
    fn same_picture(a: &DataLook, b: &DataLook, screen: usize, huge: bool) -> bool {
        picture(a, screen, huge) == picture(b, screen, huge)
    }

    /// `d` with `key`'s line set to `line`.
    fn with_line(d: &DataLook, key: &str, line: &str) -> Result<DataLook, String> {
        let mut d = d.clone();
        let rest = key.strip_prefix("layout.").unwrap();
        d.sizes.set_layout(rest, line).map(|_| d)
    }

    #[test]
    fn an_arranged_librarys_parts_are_marked() {
        let d = DataLook::parse("t", "format = 2\nlibrary.layout = tabs\n").unwrap();
        let spots = parts(&d, 1, false);
        for key in ["library.layout", "library.shuffle"] {
            let s = spots.iter().find(|s| s.0 == key).expect(key);
            assert!(s.1.rect.2 > 0 && s.1.rect.3 > 0, "{key}");
        }
        assert!(!spots.iter().any(|s| s.0 == "chip"));
    }

    fn words_parts(d: &DataLook) -> Vec<(usize, bool, String, Spot)> {
        let mut all = Vec::new();
        for screen in [1, 2, 3, 5] {
            for huge in [false, true] {
                for (k, s) in parts(d, screen, huge) {
                    if s.edit == Edit::Words {
                        all.push((screen, huge, k, s));
                    }
                }
            }
        }
        all
    }

    #[test]
    fn a_form_filled_with_its_own_values_is_the_same_theme() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        for d in drawn() {
            assert!(words_parts(&d).len() > 20, "{}", d.id);
            for (screen, huge, key, s) in words_parts(&d) {
                let same = with_line(&d, &key, &fill(&s.form, &s.fields)).unwrap();
                let again = parts(&same, screen, huge);
                let me = again.iter().find(|(k, _)| *k == key).unwrap();
                assert_eq!(me.1, s, "{}: {key} = {}", d.id, s.value);
                assert!(same_picture(&same, &d, screen, huge), "{}: {key}", d.id);
            }
        }
    }

    /// Every limit a field states is one the line takes, and one past it is refused.
    #[test]
    fn the_fields_limits_are_the_lines() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        for d in themes() {
            for (_, _, key, s) in words_parts(&d) {
                for (i, f) in s.fields.iter().enumerate() {
                    let with = |v: Field| {
                        let mut fields = s.fields.clone();
                        fields[i] = v;
                        with_line(&d, &key, &fill(&s.form, &fields)).map(|_| ())
                    };
                    match f.clone() {
                        Field::Choice {
                            id,
                            label,
                            options,
                            alone,
                            ..
                        } => {
                            for value in options {
                                let f = Field::Choice {
                                    id,
                                    label,
                                    options,
                                    value,
                                    alone,
                                };
                                assert_eq!(with(f), Ok(()), "{}: {key} {value}", d.id);
                            }
                        }
                        Field::Whole {
                            id, label, lo, hi, ..
                        } => {
                            for value in [lo, hi] {
                                let f = Field::Whole {
                                    id,
                                    label,
                                    lo,
                                    hi,
                                    value,
                                };
                                assert_eq!(with(f), Ok(()), "{}: {key} {id} {value}", d.id);
                            }
                            for value in [lo - 1, hi + 1] {
                                let f = Field::Whole {
                                    id,
                                    label,
                                    lo,
                                    hi,
                                    value,
                                };
                                assert!(with(f).is_err(), "{}: {key} {id} {value}", d.id);
                            }
                        }
                        Field::List {
                            id,
                            label,
                            options,
                            lo,
                            hi,
                            ..
                        } => {
                            for n in [lo, hi] {
                                let value = options[..n].to_vec();
                                let f = Field::List {
                                    id,
                                    label,
                                    options,
                                    lo,
                                    hi,
                                    value,
                                };
                                assert_eq!(with(f), Ok(()), "{}: {key} {n}", d.id);
                            }
                        }
                    }
                }
            }
        }
    }

    /// A part that can be `none` draws something inside its box. It cannot be demanded that every
    /// changed pixel is there: deleting a cover or the chevron moves the words beside it.
    #[test]
    fn a_part_s_box_holds_what_none_takes_away() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        for d in drawn() {
            for (screen, huge, key, s) in words_parts(&d) {
                let takes_none = matches!(s.fields.first(), Some(Field::Choice { alone, .. }) if alone.contains(&"none"));
                if !takes_none || s.value == "none" {
                    continue;
                }
                let gone = with_line(&d, &key, "none").unwrap();
                let (a, b) = (picture(&d, screen, huge), picture(&gone, screen, huge));
                let boxes: Vec<Rect> = [s.rect].into_iter().chain(s.also.clone()).collect();
                let inside = |i: usize| {
                    let (x, y) = ((i % W) as i32, (i / W) as i32);
                    boxes.iter().any(|&(bx, by, w, h)| {
                        (bx..bx + w).contains(&x) && (by..by + h).contains(&y)
                    })
                };
                let hit = (0..a.len()).any(|i| a[i] != b[i] && inside(i));
                assert!(
                    hit,
                    "{}: {key} (screen {screen}, huge {huge}) draws nothing in {boxes:?}",
                    d.id
                );
            }
        }
    }

    #[test]
    fn every_box_is_on_the_panel_and_every_key_exists() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let keys: Vec<String> = crate::keys::all().into_iter().map(|k| k.key).collect();
        for d in themes() {
            for screen in 0..preview::SCREENS.len() {
                for huge in [false, true] {
                    let all = parts(&d, screen, huge);
                    assert!(screen == 7 || !all.is_empty(), "{}: screen {screen}", d.id);
                    for (key, s) in all {
                        assert!(keys.contains(&key), "{}: {key} is no key", d.id);
                        for (x, y, w, h) in [s.rect].into_iter().chain(s.also) {
                            let on = x >= 0 && y >= 0 && x + w <= W as i32 && y + h <= H as i32;
                            assert!(on, "{}: {key} {x},{y} {w}x{h} (screen {screen})", d.id);
                        }
                    }
                }
            }
        }
    }
}
