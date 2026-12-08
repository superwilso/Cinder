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
const TILE_H: i32 = 74;
const GAP: i32 = 9;
const ROWS: i32 = TILES.div_ceil(COLS) as i32;
const TILES_H: i32 = ROWS * TILE_H + (ROWS - 1) * 8;

fn top() -> i32 {
    CLOSE_TOP - (20 + HEAD + TILES_H + 8 + 2 * FILT_H + 16)
}

fn tile_at(i: usize) -> (i32, i32) {
    let (col, row) = ((i % COLS) as i32, (i / COLS) as i32);
    let y0 = top() + 20 + HEAD;
    (SIDE + col * (TILE_W + GAP), y0 + row * (TILE_H + 8))
}

fn rows_y() -> i32 {
    top() + 20 + HEAD + TILES_H + 8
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

/// The sheet. `sel` is the tile showing now (0 = the cover), `over` the switch, `seed` the tiles'
/// motion.
pub fn draw(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, sel: usize, over: bool, seed: f32) {
    let y0 = panel_with(c, t, f, top(), "Done");
    kicker_head(
        c,
        t,
        f,
        size,
        y0,
        "",
        crate::i18n::text("Show on Now Playing"),
    );
    let demo = Demo::at(seed);
    let sig = demo.signal();
    let label_px = match size {
        Size::Big => 15.0,
        Size::Huge => 17.0,
    };
    for i in 0..TILES {
        let (x, y) = tile_at(i);
        let on = i == sel;
        fill_rect(c, x, y, TILE_W, TILE_H, t.bg);
        stroke_rect(
            c,
            x,
            y,
            TILE_W,
            TILE_H,
            if on { t.acc } else { t.line },
            if on { 2 } else { 1 },
        );
        let (ax, ay, aw, ah) = (x + 10, y + 8, TILE_W - 20, TILE_H - 8 - 26);
        if i == 0 {
            // The cover: a plain picture.
            fill_rect(c, ax + aw / 2 - 20, ay, 40, ah, t.line);
            crate::widgets::disc(c, ax + aw / 2 - 8, ay + 12, 8, t.faint);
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
        let word = sty(
            Family::Sans,
            Weight::SemiBold,
            label_px,
            if on { t.acc } else { t.ink },
            0.0,
        );
        let name = if i == 0 {
            crate::i18n::text("Cover")
        } else {
            styles::name(i as u8 - 1)
        };
        let s = fit(f, name, &word, (TILE_W - 12) as f32);
        center(
            c,
            f,
            (x + TILE_W / 2) as f32,
            (y + TILE_H - 9) as f32,
            &s,
            &word,
        );
    }
    let y = rows_y();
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
        switch_row(c, t, f, size, y + k as i32 * FILT_H, r);
    }
}

/// What a tap at `(x, y)` landed on: a tile, `OVER`, `ANALYSER`, or the sheet's own space.
pub fn hit(x: i32, y: i32) -> SheetHit {
    if let Some(h) = common_hit(top(), y) {
        return h;
    }
    for i in 0..TILES {
        let (tx, ty) = tile_at(i);
        if (tx..tx + TILE_W).contains(&x) && (ty..ty + TILE_H).contains(&y) {
            return SheetHit::Item(i);
        }
    }
    let first = rows_y();
    if y >= first && y < first + 2 * FILT_H {
        return SheetHit::Item(OVER + ((y - first) / FILT_H) as usize);
    }
    SheetHit::Panel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_fits_under_the_status_bar_and_every_tile_answers_where_it_is_drawn() {
        assert!(
            top() >= crate::chrome::STATUS_H,
            "the panel starts at {}",
            top()
        );
        assert!(rows_y() + 2 * FILT_H <= CLOSE_TOP);
        for i in 0..TILES {
            let (x, y) = tile_at(i);
            assert_eq!(
                hit(x + TILE_W / 2, y + TILE_H / 2),
                SheetHit::Item(i),
                "tile {i}"
            );
            assert!(x + TILE_W <= W as i32 - SIDE + 1);
        }
        let y = rows_y();
        assert_eq!(hit(240, y + 10), SheetHit::Item(OVER));
        assert_eq!(hit(240, y + FILT_H + 10), SheetHit::Item(ANALYSER));
        assert_eq!(hit(240, top() - 1), SheetHit::Close);
        assert_eq!(hit(240, CLOSE_TOP + 5), SheetHit::Close);
    }
}
