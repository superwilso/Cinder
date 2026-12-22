//! "Show on Now Playing" (owner's canvas, 12-08): a grid of tiles, the cover first and then the 13
//! styles, each a small live drawing of its style, and under them "Over the cover" and "Analyser".
//! Opened by a hold on the visualiser and by Look ▸ Visualiser ▸ Choose a style.

use super::*;
use crate::viz as styles;

/// Tile 0 is the cover; 1..=13 are the styles in `viz::from_index` order.
pub const TILES: usize = 1 + styles::COUNT as usize;
/// What `SheetHit::Item` is past the tiles.
pub const OVER: usize = TILES;
pub const ANALYSER: usize = TILES + 1;

const COLS: usize = 3;
const TILE_W: i32 = 138;
const TILE_H: i32 = 104;
const GAP: i32 = 9;
const ROW_GAP: i32 = 8;
const ROWS: i32 = TILES.div_ceil(COLS) as i32;
const TILES_H: i32 = ROWS * TILE_H + (ROWS - 1) * ROW_GAP;
/// The name's strip at a tile's foot.
const NAME_H: i32 = 36;

/// The sheet takes the screen under the status bar, and its list scrolls: the tiles, then the two
/// rows, the first of them half in view so it is plain that there is more.
const TOP: i32 = crate::chrome::STATUS_H;
/// Where the list starts: under the title, which has no kicker over it.
const LIST: i32 = TOP + 20 + HEAD - 16;

/// Tile `i`'s corner down the list.
fn tile_at(i: usize) -> (i32, i32) {
    let (col, row) = ((i % COLS) as i32, (i / COLS) as i32);
    (SIDE + col * (TILE_W + GAP), row * (TILE_H + ROW_GAP))
}

/// The first row's top down the list.
const ROWS_Y: i32 = TILES_H + 8;

pub fn max_scroll() -> i32 {
    ROWS_Y + 2 * FILT_H - (CLOSE_TOP - LIST)
}

/// A made-up but plausible signal for the tiles to draw, moving with `seed`: the tiles are a
/// picture of the style, not of the music.
pub struct Demo {
    levels: Vec<f32>,
    peaks: Vec<f32>,
    wave: Vec<f32>,
    left: Vec<f32>,
    right: Vec<f32>,
    hist: Vec<f32>,
}

const DEMO_COLS: usize = 12;
const DEMO_ROWS: usize = 16;

impl Demo {
    pub fn at(seed: f32) -> Demo {
        let level = |i: usize, s: f32| {
            let fall = 0.82 - 0.045 * i as f32;
            let wob = (i as f32 * 1.7 + s * 2.3).sin().abs() * 0.6 + 0.4;
            (fall * wob).clamp(0.04, 1.0)
        };
        let levels: Vec<f32> = (0..DEMO_COLS).map(|i| level(i, seed)).collect();
        let peaks = levels.iter().map(|l| (l + 0.12).min(1.0)).collect();
        let wave = (0..240)
            .map(|i| {
                let t = i as f32 / 40.0 * std::f32::consts::TAU;
                0.55 * (t + seed).sin() + 0.25 * (t * 3.1).sin()
            })
            .collect();
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for i in 0..128 {
            let t = i as f32 / 128.0 * std::f32::consts::TAU;
            left.push(0.6 * (t * 2.0 + seed).sin());
            right.push(0.6 * (t * 3.0).sin());
        }
        let hist = (0..DEMO_ROWS)
            .flat_map(|r| (0..DEMO_COLS).map(move |i| level(i, seed - r as f32 * 0.35)))
            .collect();
        Demo {
            levels,
            peaks,
            wave,
            left,
            right,
            hist,
        }
    }

    pub fn levels(&self) -> &[f32] {
        &self.levels
    }

    pub fn peaks(&self) -> &[f32] {
        &self.peaks
    }

    pub fn signal(&self) -> styles::Signal<'_> {
        styles::Signal {
            wave: &self.wave,
            left: &self.left,
            right: &self.right,
            meter: [0.72, 0.66, 0.5, 0.46],
            hold: [0.86, 0.78],
            hist: &self.hist,
            hist_cols: DEMO_COLS,
            hist_rows: DEMO_ROWS,
            hist_head: 0,
        }
    }
}

/// The sheet. `sel` is the tile showing now (0 = the cover), `over` the switch; the list is
/// `scroll` px down, and `seed` is the tiles' motion.
pub fn draw(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    sel: usize,
    over: bool,
    (scroll, seed): (i32, f32),
) {
    let y0 = panel_with(c, t, f, TOP, "Done");
    let demo = Demo::at(seed);
    let sig = demo.signal();
    let label_px = match size {
        Size::Big => 18.0,
        Size::Huge => 20.0,
    };
    kicker_head(
        c,
        t,
        f,
        size,
        y0 - 16,
        "",
        crate::i18n::text("Show on Now Playing"),
    );
    let seen = |y: i32, h: i32| y + h > LIST && y < CLOSE_TOP;
    c.set_clip_y(LIST, CLOSE_TOP);
    for i in 0..TILES {
        let (x, y) = tile_at(i);
        let y = y + LIST - scroll;
        if !seen(y, TILE_H) {
            continue;
        }
        let on = i == sel;
        fill_rect(c, x, y, TILE_W, TILE_H, t.bg);
        let (ax, ay, aw, ah) = (x + 8, y + 10, TILE_W - 16, TILE_H - NAME_H - 12);
        if i == 0 {
            // The cover: the whole of the tile's picture.
            c.veil_rect(x, y, TILE_W, TILE_H - NAME_H, t.acc, 140);
        } else {
            styles::draw_any(
                c,
                ax,
                ay,
                aw,
                ah,
                seed,
                styles::from_index(i as u8 - 1),
                t.acc,
                t.line,
                Some(demo.levels()),
                Some(demo.peaks()),
                Some(&sig),
                255,
                255,
            );
        }
        let (edge, px) = if on { (t.acc, 2) } else { (t.line, 1) };
        stroke_rect(c, x, y, TILE_W, TILE_H, edge, px);
        let ink = if on { t.acc } else { t.ink };
        let word = sty(Family::Sans, Weight::SemiBold, label_px, ink, 0.0);
        let name = if i == 0 {
            crate::i18n::text("Cover")
        } else {
            styles::name(i as u8 - 1)
        };
        let room = (TILE_W - 20) as f32;
        let word = shrink(f, name, &word, room);
        let name = fit(f, name, &word, room);
        let base = (y + TILE_H - 12) as f32;
        text::draw(c, f, (x + 10) as f32, base, &name, &word);
    }
    let rows = [
        Switch {
            label: "Over the cover",
            sub: "The cover stays, dimmed, behind it",
            on: Some(over),
        },
        Switch {
            label: "Analyser",
            sub: "Scale, range, response, bands",
            on: None,
        },
    ];
    for (k, r) in rows.iter().enumerate() {
        let y = LIST + ROWS_Y + k as i32 * FILT_H - scroll;
        if seen(y, FILT_H) {
            switch_row(c, t, f, size, y, r);
        }
    }
    c.clear_clip();
}

/// What a tap at `(x, y)` landed on: a tile, `OVER`, `ANALYSER`, or the sheet's own space.
pub fn hit(scroll: i32, x: i32, y: i32) -> SheetHit {
    if let Some(h) = common_hit(TOP, y) {
        return h;
    }
    if y < LIST {
        return SheetHit::Panel;
    }
    let y = y - LIST + scroll;
    for i in 0..TILES {
        let (tx, ty) = tile_at(i);
        if (tx..tx + TILE_W).contains(&x) && (ty..ty + TILE_H).contains(&y) {
            return SheetHit::Item(i);
        }
    }
    if (ROWS_Y..ROWS_Y + 2 * FILT_H).contains(&y) {
        return SheetHit::Item(OVER + ((y - ROWS_Y) / FILT_H) as usize);
    }
    SheetHit::Panel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tile_and_row_answers_where_it_is_drawn_at_each_end() {
        for i in 0..TILES {
            let (x, y) = tile_at(i);
            assert!(x + TILE_W <= W as i32 - SIDE + 1);
            // Tiles are all in view before it scrolls.
            let at = LIST + y + TILE_H / 2;
            assert_eq!(hit(0, x + TILE_W / 2, at), SheetHit::Item(i), "tile {i}");
        }
        let end = max_scroll();
        assert!(end > 0);
        let row = |k| LIST + ROWS_Y + k * FILT_H + 10;
        assert!(row(0) < CLOSE_TOP, "the first row shows that there is more");
        assert_eq!(hit(end, 240, row(0) - end), SheetHit::Item(OVER));
        assert_eq!(hit(end, 240, row(1) - end), SheetHit::Item(ANALYSER));
        assert_eq!(row(2) - 10 - end, CLOSE_TOP, "the last one ends at Done");
        assert_eq!(hit(end, 240, LIST - 2), SheetHit::Panel, "under the title");
        assert_eq!(hit(0, 240, TOP - 1), SheetHit::Close);
        assert_eq!(hit(0, 240, CLOSE_TOP + 5), SheetHit::Close);
    }
}
