//! Library — ported from cinder-proto-screens2.jsx `CLibrary` + `CArtist`.
//! Tabs (Songs / Albums / Artists / Playlists), each with a scope-aware accent
//! shuffle row, then the list. Plus the drill-in Artist page.

use crate::art;
use crate::canvas::{H, W};
use crate::collate;
use crate::icons;
use crate::model::Library;
use crate::text::{self, Family, FontSet, TextStyle, Weight};
use crate::theme::Theme;
use crate::widgets::{fill_rect, hline, right, stroke_rect, sty};
use crate::Canvas;
use embedded_graphics::pixelcolor::Rgb888;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Songs,
    Albums,
    Artists,
    Playlists,
}

/// Bottom y of the scrollable list area — the top of the Now Playing return bar, which is pinned
/// to the bottom of every library screen. Derived, not a literal, so the list and the bar can't
/// overlap if the bar's height changes.
pub(crate) const LIST_BOTTOM: i32 = H as i32 - crate::chrome::NP_BAR_H;

// ── Pixel-scroll geometry ────────────────────────────────────────────────────────────────
// Lists scroll in PIXELS (live drag + fling), not rows: `scroll_px` is the content offset in
// px, rows render at `top - (scroll_px % rh)` under a clip band so partial rows are fine.
// These helpers give nav the shared geometry: list top / row height / total content height.

/// Draw an album thumbnail at `size`: the real decoded cover when the shell has one for this
/// `album_id`, else the generated gradient keyed by `name`.
///
/// One place, so every list row behaves identically while the background art cache fills in —
/// rows switch from gradient to cover the moment a thumbnail lands, with no layout change (the
/// cover occupies exactly the rect the gradient did). A thumbnail of the wrong size falls back
/// rather than scaling: resampling here would run per row per frame, which is what the cache
/// exists to avoid.
/// The ONE thumbnail edge a list row may ask [`thumb`] for, and the one the shell's art cache
/// stores (`cinder-ffi::art_cache::T48`, which static-asserts against this).
///
/// `thumb` falls back to the gradient when the cached image isn't exactly the requested size —
/// correct, but SILENT. The Artists tab asked for 44/36/40 px, so it never matched the cache and
/// drew procedural gradients forever: the covers were fetched, decoded, written to disk, loaded
/// into memory, looked up by the right id, and then thrown away one branch before being drawn.
/// It also cost 1315 us/frame against 224 for the Albums tab, because generating two gradients per
/// row is far more expensive than blitting two cached images.
pub const THUMB_PX: i32 = 48;

/// A list row's cover edge now: [`THUMB_PX`], and 60 in Big view, whose rows grew by the same
/// quarter. Big view's size is not a cache size: [`thumb`] scales the cached 48 up once per album
/// (`art::scaled_cached`). A quarter up stays sharp enough, as a third does for the playlist page.
pub fn list_thumb_px() -> i32 {
    crate::scale::ctl(THUMB_PX)
}

/// How far the text beside a list cover moves right with it: 0, or 12 in Big view.
pub fn thumb_dx() -> i32 {
    list_thumb_px() - THUMB_PX
}

/// The album drill-in's cover edge — the cache's other stored size.
pub const COVER_PX: i32 = 96;

/// Baked gradient swatches for rows that have NO real cover, keyed by what makes one differ:
/// One row's artwork: the real thumbnail if the art cache has decoded it, else the generated
/// gradient — cached and blitted rather than recomputed, via [`art::block_cached`].
///
/// The gradient costs a table lookup and a blend PER PIXEL. A row's 48x48 swatch is 2,304 pixels
/// and a screenful is ~13 rows, so a library with no decoded covers was recomputing ~30,000 pixels
/// of gradient every frame, forever. The cache used to live here; it now lives in `art`, beside
/// the function it memoises, so the album cover and Now Playing's night header can use it too.
pub(crate) fn thumb(
    c: &mut Canvas,
    t: &Theme,
    lib: &Library,
    album_id: i64,
    name: &str,
    x: i32,
    y: i32,
    size: i32,
    op: f32,
) {
    match lib.thumbs.get(&album_id) {
        Some(img) if img.w == size as usize && img.h == size as usize => {
            art::draw_image(c, t, x, y, img, op)
        }
        // Big view's bigger rows: the cached 48, scaled once and kept.
        Some(img) if size == list_thumb_px() && img.w == THUMB_PX as usize && img.h == img.w => {
            art::scaled_cached(c, t, x, y, album_id, img, size, op)
        }
        _ => art::block_cached(c, t, x, y, size, size, name, op),
    }
}

/// Draw a PLAYLIST's cover, falling back to the generated gradient exactly as [`thumb`] does.
///
/// Its own function, and its own map (`Library::playlist_thumbs`), because a playlist id and an
/// album id are different number spaces that happen to overlap — see the field's own note.
pub(crate) fn playlist_thumb(
    c: &mut Canvas,
    t: &Theme,
    lib: &Library,
    pl: &crate::model::PlaylistRow,
    x: i32,
    y: i32,
    size: i32,
    op: f32,
) {
    let fits = |img: &art::Image| img.w == size as usize && img.h == size as usize;
    // A picture chosen for THIS playlist wins; then the album cover it borrows; then the gradient.
    // Three steps rather than two because only the first needs a map of its own — see the fields.
    if let Some(img) = lib.playlist_thumbs.get(&pl.id).filter(|i| fits(i)) {
        return art::draw_image(c, t, x, y, img, op);
    }
    if let Some(img) = lib.thumbs.get(&pl.cover_album_id).filter(|i| fits(i)) {
        return art::draw_image(c, t, x, y, img, op);
    }
    // The playlist page's 64 px cover has no size of its own in the cache, so it drew the gradient
    // always. The grid's 96 px cover scaled down, else the list's 48 px scaled up: a 48 doubled for
    // the grid is too soft (`grid_cover`), a third up is not.
    // ponytail: scaled every frame the page draws (64x64, microseconds); cache it if a bigger
    // cover ever takes this path.
    if size < GRID_TILE {
        let src = lib
            .playlist_thumbs
            .get(&pl.id)
            .or_else(|| lib.covers.get(&pl.cover_album_id))
            .or_else(|| lib.thumbs.get(&pl.cover_album_id))
            .filter(|i| i.w > 0 && i.w == i.h);
        if let Some(img) = src {
            let img = img.scaled_to(size as usize, size as usize);
            return art::draw_image(c, t, x, y, &img, op);
        }
    }
    art::block_cached(c, t, x, y, size, size, &pl.art, op);
}

// ── Views: List, Grid, Compact ─────────────────────────────────────────────────────────────
// A tab's layout is `Library::views[tab]`, switched by the header's view button. Every function
// below that turns an index into a y, or a y into an index, asks `line_h` and `per_line` instead of
// `row_h`, so the render, the hit test, the scroll range and the A-Z jump agree in every view the
// same way they agree in the list. `row_h` stays the LIST row: the tests and the Now Playing return
// bar reason in it, and a list is what every tab opens in until someone presses the button.

pub use crate::model::LibView;

/// The views a tab offers, in the order the header button steps through them. List first
/// everywhere, so the first press always leaves the familiar layout and the last one returns to it.
pub fn views_for(tab: Tab) -> &'static [LibView] {
    match tab {
        // A grid of songs is one cover repeated down every album.
        Tab::Songs => &[LibView::List, LibView::Compact],
        Tab::Albums | Tab::Artists => &[LibView::List, LibView::Grid, LibView::Compact],
        // A playlist row's second line is only its length; a denser row saves nothing.
        Tab::Playlists => &[LibView::List, LibView::Grid],
    }
}

/// The view after `cur` for `tab`, wrapping back to List.
pub fn next_view(tab: Tab, cur: LibView) -> LibView {
    let vs = views_for(tab);
    let i = vs.iter().position(|v| *v == cur).unwrap_or(0);
    vs[(i + 1) % vs.len()]
}

/// The view `tab` is drawn in: the stored one if this tab offers it, otherwise List. A hand-edited
/// settings file that asks for a grid of songs gets the list, not a layout nothing was built for.
pub fn view_of(lib: &Library, tab: Tab) -> LibView {
    let v = lib.views[tab as usize];
    if views_for(tab).contains(&v) {
        v
    } else {
        LibView::List
    }
}

/// Grid columns. Four 96 px covers fill the width between the 22 px margin and the A-Z rail, and
/// 96 is the edge the art cache already stores (`COVER_PX`) — any other size would mean scaling a
/// cover per tile per frame, or a third size on disk for every album.
pub const GRID_COLS: usize = 4;
pub const GRID_TILE: i32 = COVER_PX;
pub const GRID_X0: i32 = 22;
pub const GRID_GAP: i32 = 12;
/// Left edge to left edge. 22 + 4 x 96 + 3 x 12 = 442, which clears the rail at 454.
pub const GRID_PITCH: i32 = GRID_TILE + GRID_GAP;
/// One line of tiles: 8 above the cover, the cover, then the name and a second line under it.
pub const GRID_ROW_H: i32 = 156;
const GRID_TILE_TOP: i32 = 8;
/// How many grid covers the shell keeps in `Library::covers`: three screens of tiles, so a short
/// scroll back up finds them still there. At 27 KB each this is 2.6 MB at most.
pub const GRID_COVERS_MAX: usize = 96;

/// Grid columns now: three in Big view, whose 130 % names cut to "Last Smo…" in a 96 px column.
/// The cover stays the cache's 96 px (scaling one per tile per frame is the cost `GRID_COLS`
/// avoids); the name and its second line get the whole 144 px column. Never more than
/// `GRID_COLS`, which sizes the line arrays.
pub fn grid_cols() -> usize {
    if crate::scale::large() {
        3
    } else {
        GRID_COLS
    }
}

/// Left edge to left edge, now: three columns of 144 in Big view (22 + 2 x 144 + 136 = 446, clear
/// of the rail at 454).
fn grid_pitch() -> i32 {
    if crate::scale::large() {
        144
    } else {
        GRID_PITCH
    }
}

/// How wide a tile's name and second line may run.
fn grid_text_w() -> f32 {
    if crate::scale::large() {
        (grid_pitch() - 8) as f32
    } else {
        GRID_TILE as f32
    }
}

/// A grid cover's edge now: 132 in Big view, so three covers fill the width (22 + 2 x 144 + 132 =
/// 442, clear of the rail at 454). The cache stores 96, so Big view draws it scaled through
/// `art::scaled_cached` — once per cover, not per frame.
pub fn grid_tile_px() -> i32 {
    if crate::scale::large() {
        132
    } else {
        GRID_TILE
    }
}

/// One line of grid tiles now: `GRID_ROW_H`, grown by however much the cover grew.
pub fn grid_row_h() -> i32 {
    GRID_ROW_H + grid_tile_px() - GRID_TILE
}

/// A compact row: one line of text, no art.
pub const COMPACT_ROW_H: i32 = 44;

/// Height of one LINE of `tab` in its current view — a row, or a line of grid tiles. Albums has
/// headers and an accordion on top of this; its lines come from `albums_build`.
pub fn line_h(tab: Tab, lib: &Library) -> i32 {
    match view_of(lib, tab) {
        LibView::List => row_h(tab),
        LibView::Grid => grid_row_h(),
        LibView::Compact => COMPACT_ROW_H,
    }
}

/// Items per line: the grid's columns, or one.
pub fn per_line(tab: Tab, lib: &Library) -> usize {
    if view_of(lib, tab) == LibView::Grid {
        grid_cols()
    } else {
        1
    }
}

/// Which grid column `x` falls in. Every pixel belongs to a column — the gaps are split down the
/// middle, and the margins go to the outer columns — so a tap between two covers is never lost.
pub fn grid_col(x: i32) -> usize {
    let pitch = grid_pitch();
    (((x - GRID_X0 + GRID_GAP / 2).max(0)) / pitch).min(grid_cols() as i32 - 1) as usize
}

/// Left edge of grid column `col`.
pub fn grid_x(col: usize) -> i32 {
    GRID_X0 + col as i32 * grid_pitch()
}

/// The height the cursor-follow keeps on screen for `tab`: one line of it.
pub fn cursor_h(tab: Tab, lib: &Library) -> i32 {
    match (tab, view_of(lib, tab)) {
        (Tab::Albums, LibView::List) => ALBUM_ROW_H(),
        _ => line_h(tab, lib),
    }
}

/// The header's view button: in the search button's place when search is not installed, and just
/// left of it when it is. Fixed x for the same reason search is — the same place on every tab and
/// at every UI scale; the title is fitted to end before it.
///
/// 48 wide, not search's 56: at the largest text size the ORDER caption starts at x 293 and the
/// title ends at 184, and a 56 px button either side of search would clip one or the other.
pub const VIEW_W: i32 = 48;

pub fn view_button_x(search: bool) -> (i32, i32) {
    if search {
        (SEARCH_X0 - VIEW_W, SEARCH_X0)
    } else {
        (SEARCH_X0, SEARCH_X0 + VIEW_W)
    }
}

/// From [`SORT_HIT_TOP`], like the chip: the button sits under the Menu end of the status strip, and
/// a tap a little high opened the Menu instead (reported 2026-10-30).
pub fn hit_view_button(x: i32, y: i32, search: bool) -> bool {
    let (x0, x1) = view_button_x(search);
    (SORT_HIT_TOP..crate::chrome::HEADER_BOTTOM).contains(&y) && (x0..x1).contains(&x)
}

/// The view button's icon: the layout the tab is in NOW, so the button reads as a label of the
/// screen as well as a control. A tap moves to the next one (`next_view`) and the toast names it.
fn view_icon(c: &mut Canvas, cx: f32, cy: f32, v: LibView, col: Rgb888) {
    match v {
        LibView::List => icons::list_view(c, cx, cy, 24.0, col),
        LibView::Grid => icons::library(c, cx, cy, 24.0, col),
        LibView::Compact => icons::compact_view(c, cx, cy, 24.0, col),
    }
}

/// Draw a grid cover: the 96 px cover when the shell has loaded it (scaled to 132 in Big view),
/// else the gradient. The 48 px thumbnail is NOT stretched in the meantime — a doubled 48 is
/// visibly soft, and the 96 arrives within a frame or two of the tile scrolling into view.
fn grid_cover(c: &mut Canvas, t: &Theme, lib: &Library, album_id: i64, name: &str, x: i32, y: i32) {
    let px = grid_tile_px();
    match lib.covers.get(&album_id) {
        // Already at the tile's size: the shell scaled it off the render thread.
        Some(img) if img.w == px as usize && img.h == px as usize => {
            art::draw_image(c, t, x, y, img, artdim(t))
        }
        Some(img) if img.w == GRID_TILE as usize && img.h == GRID_TILE as usize => {
            if px == GRID_TILE {
                art::draw_image(c, t, x, y, img, artdim(t))
            } else {
                art::scaled_cached(c, t, x, y, album_id, img, px, artdim(t))
            }
        }
        // Not loaded yet (a fast scroll outruns the shell's few reads a frame): the list's 48 px
        // thumbnail, always in memory, scaled up and cached. Soft for a moment, then the 96 px
        // cover replaces it; before 2026-11-18 this was the gradient, so a fling showed colour
        // blocks that turned into covers one by one — the "slow album covers" report.
        _ => match lib.thumbs.get(&album_id).filter(|i| i.w > 0 && i.w == i.h) {
            Some(th) => art::scaled_cached_nearest(c, t, x, y, album_id, th, px, artdim(t)),
            None => art::block_cached(c, t, x, y, px, px, name, artdim(t)),
        },
    }
}

/// One grid tile at content line top `y`: the cover, the name, and a second line.
#[allow(clippy::too_many_arguments)]
fn grid_tile(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    lib: &Library,
    col: usize,
    y: i32,
    album_id: i64,
    art_name: &str,
    title: &str,
    sub: &str,
    now: bool,
    sub_acc: bool,
) {
    let x = grid_x(col);
    let tile = grid_tile_px();
    grid_cover(c, t, lib, album_id, art_name, x, y + GRID_TILE_TOP);
    if now {
        stroke_rect(
            c,
            x - 3,
            y + GRID_TILE_TOP - 3,
            tile + 6,
            tile + 6,
            t.acc,
            2,
        );
    }
    let base = y + GRID_TILE_TOP + tile;
    let tst = body_label(
        t,
        Family::Sans,
        Weight::SemiBold,
        14.0,
        if now { t.acc } else { t.ink },
    );
    text::draw(
        c,
        f,
        x as f32,
        (base + 20) as f32,
        &crate::widgets::fit(f, title, &tst, grid_text_w()),
        &tst,
    );
    let sst = body_label(
        t,
        Family::Sans,
        Weight::Regular,
        12.0,
        if sub_acc { t.acc } else { t.dim },
    );
    text::draw(
        c,
        f,
        x as f32,
        (base + 38) as f32,
        &crate::widgets::fit(f, sub, &sst, grid_text_w()),
        &sst,
    );
}

/// One compact row: `title`, then `rest` in the secondary colour after it, and `trail` (mono)
/// right-aligned. Everything is fitted, so a long title squeezes the rest out rather than overlap.
#[allow(clippy::too_many_arguments)]
fn compact_row(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    y: i32,
    title: &str,
    rest: &str,
    trail: &str,
    right_edge: f32,
    now: bool,
) {
    let rh = COMPACT_ROW_H;
    if now {
        fill_rect(c, 0, y, W as i32, rh, t.row_sel);
    }
    let base = (y + rh / 2 + 6) as f32;
    let mst = lib_sty(t, Family::Mono, Weight::Regular, 12.0, t.faint, 0.0);
    let tw = if trail.is_empty() {
        0.0
    } else {
        text::measure(f, trail, &mst) + 14.0
    };
    if !trail.is_empty() {
        right(c, f, right_edge, base, trail, &mst);
    }
    let avail = right_edge - tw - 22.0;
    let tst = body_label(
        t,
        Family::Sans,
        Weight::SemiBold,
        17.0,
        if now { t.acc } else { t.ink },
    );
    let title = crate::widgets::fit(f, title, &tst, avail);
    let end = text::draw(c, f, 22.0, base, &title, &tst);
    if !rest.is_empty() && end + 40.0 < 22.0 + avail {
        let rst = body_label(t, Family::Sans, Weight::Regular, 15.0, t.dim);
        let r = crate::widgets::fit(f, rest, &rst, 22.0 + avail - end - 10.0);
        text::draw(c, f, end + 10.0, base, &r, &rst);
    }
    hline(c, y + rh, t.line);
}

/// The album ids whose 96 px covers a grid at `scroll_px` wants, nearest first: the screen, then a
/// screen below it, then a screen above. Empty when `tab` is not a grid. The shell loads these into
/// `Library::covers` and drops the rest; the order is the order it loads them in, so what is on
/// screen arrives first.
pub fn grid_cover_ids(tab: Tab, lib: &Library, album_sort: usize, scroll_px: i32) -> Vec<i64> {
    if view_of(lib, tab) != LibView::Grid {
        return Vec::new();
    }
    let vh = view_h(tab);
    let mut near: Vec<(i32, i64)> = Vec::new();
    // Distance from the screen, 0 on it: a line above the screen sorts after one below, because
    // lists are read downwards.
    let dist = |vy: i32| -> Option<i32> {
        let top = vy + grid_row_h();
        if top <= scroll_px - vh || vy >= scroll_px + 2 * vh {
            None
        } else if vy + grid_row_h() <= scroll_px {
            Some(2 * vh + (scroll_px - vy))
        } else {
            Some((vy - scroll_px - vh).max(0))
        }
    };
    match tab {
        Tab::Albums => {
            let flat = lib.albums_flat();
            for (vy, row) in albums_build(lib, album_sort, None).rows {
                if let (AlbumsRow::Tiles { flats, n }, Some(d)) = (row, dist(vy)) {
                    near.extend(flats[..n as usize].iter().map(|fi| (d, flat[*fi].album_id)));
                }
            }
        }
        Tab::Artists | Tab::Playlists => {
            let ids: Vec<i64> = if tab == Tab::Artists {
                lib.artists
                    .iter()
                    .map(|a| a.album_ids.first().copied().unwrap_or(i64::MIN))
                    .collect()
            } else {
                lib.playlists.iter().map(|p| p.cover_album_id).collect()
            };
            for (i, id) in ids.into_iter().enumerate() {
                if let Some(d) = dist((i / grid_cols()) as i32 * GRID_ROW_H) {
                    near.push((d, id));
                }
            }
        }
        Tab::Songs => {}
    }
    near.sort_by_key(|(d, _)| *d);
    let mut out: Vec<i64> = Vec::with_capacity(near.len());
    for (_, id) in near {
        if id > 0 && !out.contains(&id) && out.len() < GRID_COVERS_MAX {
            out.push(id);
        }
    }
    out
}

/// Y where the tab bar ends on the Library screen — `chrome::header` returns a fixed 91 and
/// `tabs` adds 34, so this is constant and both the renderer and the hit test can rely on it.
pub const TABS_BOTTOM: i32 = 125;

/// Rect `(x, y, w, h)` of the accent "Shuffle …" band that `shuffle_row` draws when called with
/// `y_below`. SINGLE SOURCE, like [`row_h`]: `shuffle_row` fills exactly this and
/// [`hit_shuffle_band`] tests exactly this, so the biggest touch target on the screen cannot
/// drift out from under the finger.
pub fn shuffle_band_rect(y_below: i32) -> (i32, i32, i32, i32) {
    (22, y_below + 16, W as i32 - 44, 56)
}

/// The LIBRARY band is shorter than the album drill-in's, and deliberately: the filter strip sits
/// directly beneath it, and at 56 the two shared an edge with no gap — so a finger aiming at the
/// strip landed on Shuffle instead. Reported 2026-08-16 as "filter is hard to press under the
/// shuffle by album". The album page has nothing below its band, so it keeps the full 56.
pub const LIB_BAND_H: i32 = 50;

/// The Library-tab shuffle band (all four tabs draw it at the same place).
pub fn library_shuffle_band() -> (i32, i32, i32, i32) {
    let (x, y, w, _) = shuffle_band_rect(TABS_BOTTOM);
    (x, y, w, LIB_BAND_H)
}

/// The album drill-in's "Play album" band sits under the cover/title block.
pub const ALBUM_BAND_Y: i32 = 186;

/// A band that shares its line with a square button at its right end: `(band, button)`. The
/// album page's Shuffle and the artist page's Random album sit there (owner, 10-25: "give me a
/// way to shuffle an album or to randomly play an album from an artist").
pub fn band_and_side(y_below: i32) -> ((i32, i32, i32, i32), (i32, i32, i32, i32)) {
    let (x, y, w, h) = shuffle_band_rect(y_below);
    ((x, y, w - h - 8, h), (x + w - h, y, h, h))
}

type Rect = (i32, i32, i32, i32);

/// [`band_and_side`] with a second square button at the far right: `(band, side, add)`. The add
/// button puts the band's tracks at the end of Up Next (owner, 11-19).
fn band_side_add(y_below: i32) -> (Rect, Rect, Rect) {
    let (x, y, w, h) = shuffle_band_rect(y_below);
    (
        (x, y, w - 2 * (h + 8), h),
        (x + w - 2 * h - 8, y, h, h),
        (x + w - h, y, h, h),
    )
}

fn inside((bx, by, bw, bh): (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y)
}

/// The "Play album" band on the album drill-in.
pub fn album_play_band() -> (i32, i32, i32, i32) {
    band_side_add(ALBUM_BAND_Y).0
}

/// The album page's add button: the whole album to the end of Up Next.
pub fn album_add_button() -> Rect {
    band_side_add(ALBUM_BAND_Y).2
}

/// True if `(x, y)` is on the album page's add button.
pub fn hit_album_add(x: i32, y: i32) -> bool {
    inside(album_add_button(), x, y)
}

/// The album page's Shuffle button, beside "Play album": this album, its tracks shuffled.
pub fn album_shuffle_button() -> (i32, i32, i32, i32) {
    band_side_add(ALBUM_BAND_Y).1
}

/// True if `(x, y)` is on the album page's Shuffle button.
pub fn hit_album_shuffle(x: i32, y: i32) -> bool {
    inside(album_shuffle_button(), x, y)
}

/// True if `(x, y)` is inside the album drill-in's "Play album" band.
pub fn hit_album_play_band(x: i32, y: i32) -> bool {
    let (bx, by, bw, bh) = album_play_band();
    (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y)
}

/// True if `(x, y)` is inside the Library shuffle band.
pub fn hit_shuffle_band(x: i32, y: i32) -> bool {
    hit_shuffle_band_at(x, y, 0)
}

/// [`hit_shuffle_band`] with the band slid `hide` px up. Whatever has gone under the tab strip is
/// not on the glass, so it is not a target: the test stops at `TABS_BOTTOM`.
pub fn hit_shuffle_band_at(x: i32, y: i32, hide: i32) -> bool {
    let (bx, by, bw, bh) = library_shuffle_band();
    let by = by - hide;
    y > TABS_BOTTOM && (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y)
}

/// Top y of each tab's row area — derived from the band it sits under, so moving the band moves
/// the list (and the hit test) with it instead of desyncing.
/// Height of the genre-filter strip. It sits BELOW the shuffle band and above the list, so the
/// band's geometry and hit test are untouched and only `list_top` moves — and everything that
/// positions or hit-tests the list already derives from `list_top`.
pub const FILTER_H: i32 = 44;

/// Dead space between the shuffle band and the filter strip. Not decoration: without it the two
/// targets share an edge, and every near-miss upward fires Shuffle — which starts playing music.
/// An accidental filter change is a visual surprise; an accidental shuffle is an audible one.
pub const FILTER_GAP: i32 = 6;

/// Does this tab carry the filter strip? Songs and Albums are the two lists a genre can scope;
/// Artists and Playlists are not track lists, so filtering them would mean guessing what the user
/// meant by "an artist in this genre".
pub fn has_filter(tab: Tab) -> bool {
    matches!(tab, Tab::Songs | Tab::Albums)
}

/// Screen-y of the filter strip's top, for the render and the hit test to share.
pub fn filter_top() -> i32 {
    let (_, by, _, bh) = library_shuffle_band();
    by + bh + FILTER_GAP
}

/// How far the block under the tabs can slide up on `tab`. Derived, not a constant, so it follows
/// the band if the band ever moves.
///
/// On Songs, Albums and Artists it is exactly far enough for the shuffle band to go fully under the
/// tab strip, which puts the filter strip (or the list) directly beneath the tabs. The filter stays
/// reachable at any scroll depth: it says what the list is showing.
///
/// On Playlists NEW PLAYLIST goes too, all the way to the tab strip — asked for 2026-09-11, once the
/// band had passed on the device. Like the band it is back the moment the list scrolls up.
pub fn band_slide(tab: Tab) -> i32 {
    match tab {
        Tab::Playlists => {
            let (_, y, _, h) = new_playlist_rect();
            y + h - TABS_BOTTOM
        }
        _ => filter_top() - TABS_BOTTOM,
    }
}

/// The offset actually used for drawing and hit-testing: the stored slide, clamped to `tab`'s slide
/// range AND to the scroll position.
///
/// The scroll clamp is what makes this safe to read from anywhere. The band's bottom edge sits
/// `hide` px above the list top and the first row sits `scroll_px` px above it, so a slide larger
/// than the scroll would open a gap of empty background between them. Clamping here means no
/// caller has to keep the two in step — a tab switch that zeroes the scroll brings the band back
/// on the same frame, for free.
pub fn band_offset(tab: Tab, hide: i32, scroll_px: i32) -> i32 {
    hide.clamp(0, band_slide(tab)).min(scroll_px.max(0))
}

/// Is `(x, y)` on the filter strip? x is unused — the whole width is the target, because a 32px
/// strip is already a small one and splitting it would make it smaller.
pub fn filter_hit(tab: Tab, y: i32) -> bool {
    filter_hit_at(tab, y, 0)
}

/// [`filter_hit`] with the band slid `hide` px up — the strip rides up with it.
pub fn filter_hit_at(tab: Tab, y: i32, hide: i32) -> bool {
    let top = filter_top() - hide;
    has_filter(tab) && y > TABS_BOTTOM && (top..top + FILTER_H).contains(&y)
}

pub fn list_top(tab: Tab) -> i32 {
    let below = filter_top() + if has_filter(tab) { FILTER_H } else { 0 };
    match tab {
        Tab::Albums => below + 4,
        // Playlists carries the "NEW PLAYLIST" row between the band and the list. Adding it here
        // rather than as a virtual row 0 keeps every index in this file meaning what it says: the
        // A–Z rail, the selection cursor and `hit_row` all still index `lib.playlists` directly.
        Tab::Playlists => below + 8 + NEW_PLAYLIST_H,
        _ => below + 8,
    }
}

/// The "NEW PLAYLIST" row on the Playlists tab: the only way to make one, so it is a full-width
/// row rather than a corner button. It slides away with the band ([`band_slide`]).
pub const NEW_PLAYLIST_H: i32 = 62;

pub fn new_playlist_rect() -> (i32, i32, i32, i32) {
    (0, filter_top() + 8, W as i32, NEW_PLAYLIST_H)
}

/// Is (`x`, `y`) on the New playlist row, with the band slid `hide` px up — the row rides up with it.
pub fn hit_new_playlist_at(tab: Tab, x: i32, y: i32, hide: i32) -> bool {
    hit_new_at(tab, x, y, hide) == Some(NewKind::Playlist)
}

/// Which half of the NEW row a tap is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewKind {
    /// NEW PLAYLIST: name one, then add tracks.
    Playlist,
    /// SMART: a saved view (handoff 5c), made from rules.
    Smart,
}

/// Where the NEW row splits: NEW PLAYLIST keeps the wider left part, SMART the right. The same
/// split, and the same reason, as the playlist page's PLAY | SHUFFLE band: the ordinary action is
/// the wider one, and nothing below the row moves.
pub const NEW_SPLIT_X: i32 = 300;

/// The NEW row's half under `(x, y)`, with the band slid `hide` px up.
pub fn hit_new_at(tab: Tab, x: i32, y: i32, hide: i32) -> Option<NewKind> {
    if tab != Tab::Playlists {
        return None;
    }
    let (rx, ry, rw, rh) = new_playlist_rect();
    let ry = ry - hide;
    (y > TABS_BOTTOM && (rx..rx + rw).contains(&x) && (ry..ry + rh).contains(&y)).then_some(
        if x < NEW_SPLIT_X {
            NewKind::Playlist
        } else {
            NewKind::Smart
        },
    )
}

/// The filter strip: what is filtering the list right now, and a way to change it.
fn filter_strip(c: &mut Canvas, t: &Theme, f: &FontSet, lib: &Library, y: i32) {
    let cy = y + FILTER_H / 2;
    fill_rect(c, 0, y, W as i32, FILTER_H, t.panel);
    let lst = sty(Family::Mono, Weight::Regular, 11.0, t.faint, 0.18);
    text::draw(
        c,
        f,
        22.0,
        (cy + 4) as f32,
        crate::i18n::text("FILTER"),
        &lst,
    );
    // The value carries the accent when something is actually filtering, so an active filter is
    // visible at a glance rather than needing to be read.
    let on = lib.filtered();
    let vs = sty(
        Family::Mono,
        Weight::Regular,
        12.0,
        if on { t.acc } else { t.dim },
        0.1,
    );
    let label = lib
        .filter_name()
        .unwrap_or_else(|| crate::i18n::text("ALL").to_string());
    let label = crate::widgets::fit(f, &label.to_uppercase(), &vs, 300.0);
    let w = text::measure(f, &label, &vs);
    text::draw(c, f, 440.0 - w, (cy + 4) as f32, &label, &vs);
    icons::chevron(c, 452.0, cy as f32, 9.0, t.faint);
    hline(c, y + FILTER_H - 1, t.line);
}

/// Fixed row height per tab (Albums rows are 60 but carry extra 30px artist headers —
/// see `albums_layout`).
/// Single source of truth for fixed-tab row heights — BOTH `render()` and the hit-test
/// (`hit_row`/`content_h`/`row_top_px`) read this, so a tap always resolves to the drawn row.
pub fn row_h(tab: Tab) -> i32 {
    match tab {
        // A track row is a track row: the same 62 as the album, artist, playlist and Up Next
        // lists (`scale::TRACK_ROW_H()`). It was 68 here alone.
        Tab::Songs => crate::scale::TRACK_ROW_H(),
        // A row standing for a GROUP of tracks, which carries stacked art and a count. Albums
        // were 68 and Artists/Playlists 70, for no reason either screen recorded.
        Tab::Albums | Tab::Artists | Tab::Playlists => crate::scale::GROUP_ROW_H(),
    }
}

// ── Swipe-to-queue: the row travels with the finger ───────────────────────────────────────────
// The gesture already existed but acted only on release, so a flick either did nothing visible or
// popped a toast out of nowhere. Spotify moves the whole bar under the finger and reveals the
// action behind it, which makes the gesture self-teaching: you find it by half-doing it, and the
// revealed panel says what letting go will do BEFORE you let go.

/// A list row travelling under the finger. `y` is the SCREEN y the gesture started at — the
/// renderer finds the row by containment, so this works on every list without knowing how that
/// list is sorted, grouped or scrolled. `dx` is how far the row has moved: positive = rightward =
/// "add to queue", negative = leftward = "play next", matching what release does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SwipeRow {
    pub y: i32,
    pub dx: i32,
}

/// Travel at which release commits the queue action. Deliberately the same 60px the SHELL uses to
/// classify a horizontal swipe (`main.cpp`: `adx >= 60`) — the row lighting up and the gesture
/// firing have to be one event, or a row can look armed and then do nothing on release.
pub const SWIPE_COMMIT_PX: i32 = 60;

/// Hard limit on row travel. Past the commit point the row keeps moving so the gesture still feels
/// live, but at 40% of finger speed: it resists, which reads as "this is as far as it goes".
pub const SWIPE_MAX_PX: i32 = 150;

/// Raw finger travel → the row's rubber-banded offset.
pub fn swipe_offset(dx: i32) -> i32 {
    let a = dx.abs();
    let o = if a <= SWIPE_COMMIT_PX {
        a
    } else {
        SWIPE_COMMIT_PX + (a - SWIPE_COMMIT_PX) * 2 / 5
    };
    o.min(SWIPE_MAX_PX) * if dx < 0 { -1 } else { 1 }
}

/// What releasing a swiped row will do — which decides the panel's icon and word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SwipeIntent {
    /// A library/album/artist/playlist row: rightward queues it, leftward plays it next.
    Queue,
    /// A row of the queue itself: either direction removes it.
    Remove,
}

/// True once the row has travelled far enough that releasing will queue the track.
pub fn swipe_armed(dx: i32) -> bool {
    dx.abs() >= SWIPE_COMMIT_PX
}

/// Paint the action panel revealed behind a swiped row, then translate the canvas so the caller's
/// normal row drawing lands on top of it, offset. The caller MUST `clear_offset_x()` afterwards.
///
/// The panel spans the full row width so it shows on whichever side the row uncovered, and it goes
/// accent-coloured only once the swipe is armed. That colour change is the whole point: it is the
/// difference between "I am dragging something" and "letting go does this".
pub fn swipe_reveal(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    y: i32,
    rh: i32,
    dx: i32,
    intent: SwipeIntent,
) {
    let armed = swipe_armed(dx);
    let (bg, ink) = if armed {
        (t.acc, t.acc_ink)
    } else {
        (t.panel, t.dim)
    };
    fill_rect(c, 0, y, W as i32, rh, bg);
    let cy = y + rh / 2;
    let st = sty(Family::Mono, Weight::Bold, 13.0, ink, 0.12);
    // The panel's contents are CENTRED IN THE STRIP THE ROW HAS UNCOVERED, not pinned to the
    // screen edge: the row is drawn over the top of this, so anything placed past `|dx|` is simply
    // covered up — an edge-pinned label reads as "QU" for most of the gesture. The word only
    // appears once the strip is wide enough to hold it; below that the icon carries the meaning.
    let a = dx.abs();
    // On a list, the two directions are two different actions. On the QUEUE itself neither makes
    // sense — the track is already queued — so both directions mean remove, and the label says so
    // rather than leaving the direction to carry a meaning it no longer has.
    let label = match intent {
        SwipeIntent::Remove => crate::i18n::text("REMOVE"),
        SwipeIntent::Queue if dx > 0 => crate::i18n::text("QUEUE"),
        SwipeIntent::Queue => crate::i18n::text("PLAY NEXT"),
    };
    let lw = text::measure(f, label, &st);
    let icon_w = 18.0;
    let gap = 8.0;
    let with_label = a as f32 >= icon_w + gap + lw + 28.0;
    let group = if with_label {
        icon_w + gap + lw
    } else {
        icon_w
    };
    let left = (a as f32 - group) / 2.0;
    let (ix, tx) = if dx > 0 {
        (left + icon_w / 2.0, left + icon_w + gap)
    } else {
        // Leftward: the strip is at the RIGHT edge, so mirror the group into it.
        let l = W as f32 - a as f32 + left;
        (l + icon_w / 2.0, l + icon_w + gap)
    };
    match intent {
        SwipeIntent::Remove => icons::close(c, ix, cy as f32, icon_w, ink),
        SwipeIntent::Queue if dx > 0 => icons::queue(c, ix, cy as f32, icon_w, ink),
        SwipeIntent::Queue => icons::next(c, ix, cy as f32, icon_w, ink),
    }
    if with_label {
        text::draw(c, f, tx, (cy + 5) as f32, label, &st);
    }
    // The row carries no background of its own (the list fills `t.bg` once, up front), so without
    // this the panel would read straight through the moving row instead of from beside it.
    c.set_offset_x(dx);
    fill_rect(c, 0, y, W as i32, rh, t.bg);
}

/// The swipe offset for the row occupying `y..y + rh`, if that is the row being swiped.
fn swipe_for(swipe: Option<SwipeRow>, y: i32, rh: i32) -> Option<i32> {
    swipe
        .filter(|s| (y..y + rh).contains(&s.y) && s.dx != 0)
        .map(|s| s.dx)
}

// ── A–Z jump strip ────────────────────────────────────────────────────────────────────────────
// A 300-album library is ~20 screens of flicking. The stock player has no way to jump, and Wampy
// structurally can't add one (it drives Sony's app and never owns the list). Cinder owns the list,
// so it gets the iPod-style alphabet rail: tap or drag the letters down the right edge to jump.
// Touch-native, which matters on a device with no d-pad.
pub const AZ_W: i32 = 26; // rail width — narrow enough not to eat row taps

/// The rail's touch width at the current control size: wider in Big view, whose users asked for
/// bigger targets.
pub fn az_w() -> i32 {
    crate::scale::ctl(AZ_W)
}
pub const AZ_LETTERS: &[u8] = b"#ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// First letter of `s` as the rail files it: case and accents fold (`bôa` → B, `Édith` → E), and
/// anything that does not start with a Latin letter buckets under '#'. For titles, album names and
/// playlists; artist names go through [`az_letter`], which honours Ignore "The" in artists.
///
/// It is `collate::initial`, the SAME folding every list here is ordered by (`collate::cmp`), so a
/// row can never be filed under one letter and sorted among another.
pub fn az_bucket(s: &str) -> u8 {
    collate::initial(s)
}

/// The rail letter of `s` when it is the field `key` names: artist names skip a leading "The"
/// exactly when the Library sorts them that way (`Library::ignore_the`); everything else is
/// [`az_bucket`]. The one place the rail asks, so its letters and the list's order cannot disagree.
pub fn az_letter(lib: &Library, key: AzKey, s: &str) -> u8 {
    match key {
        AzKey::Artist => collate::artist_initial(s, lib.ignore_the),
        AzKey::Title | AzKey::AlbumName => collate::initial(s),
    }
}

/// Which letter is at screen y on the rail? None when y is outside it.
pub fn az_letter_at(y: i32, tab: Tab) -> Option<u8> {
    let top = list_top(tab);
    let h = LIST_BOTTOM - top;
    if y < top || y >= LIST_BOTTOM {
        return None;
    }
    let n = AZ_LETTERS.len() as i32;
    let i = ((y - top) * n / h).clamp(0, n - 1);
    Some(AZ_LETTERS[i as usize])
}

/// Is screen x inside the rail?
pub fn az_hit_x(x: i32) -> bool {
    x >= W as i32 - az_w()
}

/// Album drill-in track rows: top y and row height.
/// Top of the album drill-in's track list. DERIVED from the band, the way `artist_content_top`
/// already was — never a literal again.
///
/// This was `312`, a number that silently equalled the computed top only while the band sat at
/// `ALBUM_BAND_Y = 234`. Moving the header up to close its dead band shifted the renderer to 264
/// and left this at 312, so every tap resolved a row low while the screen looked right. The
/// renderer and `album_hit_track` now read the same function.
pub fn album_tracks_top() -> i32 {
    let (_, by, _, bh) = shuffle_band_rect(ALBUM_BAND_Y);
    by + bh + 6
}
#[allow(non_snake_case)]
pub fn ALBUM_TRACK_RH() -> i32 {
    crate::scale::TRACK_ROW_H()
} // ── Albums tab: sortable + expandable (accordion) display list ────────────────────────────
  // The Albums tab is a single flat list of variable-height rows: an artist header (grouped sort
  // only), an album row, or the track rows of the one expanded album. `albums_build` produces that
  // list (with content-space y tops) once per render/hit; layout/hit/scroll all read from it so the
  // three can never drift.
pub const ALBUM_HDR_H: i32 = 34; // artist section header (grouped sort)
#[allow(non_snake_case)]
pub fn ALBUM_ROW_H() -> i32 {
    crate::scale::GROUP_ROW_H()
} // an album row
pub const ALBUM_CHILD_H: i32 = 50; // an expanded track row (indented under its album)
/// A tap on an album row left of this x opens the drill-in page (cover art); right of it toggles
/// the inline accordion. Keeps both affordances on one row.
pub const ALBUM_ART_HIT_X: i32 = 72;

/// One row in the Albums tab's flat display list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum AlbumsRow {
    /// Artist section header (grouped sort only). `flat` = the first album under it (for its name).
    Group { flat: usize },
    /// An album row. `flat` = index into `lib.albums_flat()`; `expanded` = its accordion is open.
    Album { flat: usize, expanded: bool },
    /// A track inside the expanded album. `flat` = album index, `track` = track index in it.
    Track { flat: usize, track: usize },
    /// A line of grid tiles (grid view): the first `n` of `flats` are albums, left to right.
    Tiles { flats: [usize; GRID_COLS], n: u8 },
}

/// Height of one Albums display row in `view`. The one place the Albums tab's row heights are
/// written — render, hit test and scroll all read it.
pub fn albums_row_h(row: &AlbumsRow, view: LibView) -> i32 {
    match row {
        AlbumsRow::Group { .. } => ALBUM_HDR_H,
        AlbumsRow::Album { .. } if view == LibView::Compact => COMPACT_ROW_H,
        AlbumsRow::Album { .. } => ALBUM_ROW_H(),
        AlbumsRow::Track { .. } => ALBUM_CHILD_H,
        AlbumsRow::Tiles { .. } => grid_row_h(),
    }
}

/// The built Albums display list: each row with its content-space top y, plus total height.
pub struct AlbumsLayout {
    pub rows: Vec<(i32, AlbumsRow)>,
    pub content_h: i32,
}

/// Display order (indices into `lib.albums_flat()`) for the Albums ORDER chip. Sort 0 keeps the
/// artist-then-name order `albums_flat()` already has; 1-3 are flat re-orders. Ties break on name.
pub fn album_display_order(lib: &Library, sort: usize) -> Vec<usize> {
    let flat = lib.albums_flat();
    // An album survives the filter if ANY of its tracks does. An album whose track list has not
    // been resolved is kept rather than hidden: `track_list` is allowed to be empty (see AlbumRow),
    // and silently dropping those would make the filter look like it had eaten half the library.
    let mut order: Vec<usize> = (0..flat.len())
        .filter(|i| {
            lib.filter_genre.is_none()
                || flat[*i].track_list.is_empty()
                || flat[*i].track_list.iter().any(|t| lib.passes(t))
        })
        .collect();
    let year = |i: usize| flat[i].year.trim().parse::<i32>().unwrap_or(0);
    // Precomputed ranks when the library has them (it always does on the device — see
    // `Library::prepare_order`); the folding comparator otherwise. Same order either way.
    let ranks = lib.ranks();
    let by_name = |a: usize, b: usize| match ranks {
        Some(r) => r.album_name(a).cmp(&r.album_name(b)),
        None => collate::cmp(&flat[a].name, &flat[b].name),
    };
    match sort {
        1 => order.sort_by(|&a, &b| by_name(a, b)),
        2 => order.sort_by(|&a, &b| {
            flat[b]
                .added
                .cmp(&flat[a].added)
                .then_with(|| by_name(a, b))
        }),
        3 => order.sort_by(|&a, &b| year(b).cmp(&year(a)).then_with(|| by_name(a, b))),
        _ => {} // 0 = ARTIST: albums_flat() is already artist-then-name
    }
    order
}

/// Build the Albums display list for the given ORDER + the expanded album (a `albums_flat()`
/// index; None = all collapsed). Group headers appear only in grouped sort (0).
///
/// The view decides the rest: the grid packs albums four to a line and starts a fresh line under
/// each artist header, and only the list has the accordion — in the grid and the compact list a
/// tap opens the album's page, so `expanded` is ignored there.
pub fn albums_build(lib: &Library, sort: usize, expanded: Option<usize>) -> AlbumsLayout {
    let sort = album_sort_now(lib, sort);
    let flat = lib.albums_flat();
    let order = album_display_order(lib, sort);
    let grouped = sort == 0;
    let view = view_of(lib, Tab::Albums);
    let mut rows: Vec<(i32, AlbumsRow)> = Vec::with_capacity(order.len());
    let mut vy = 0;
    let mut prev_artist: Option<&str> = None;
    if view == LibView::Grid {
        let mut line = [0usize; GRID_COLS];
        let mut n = 0usize;
        // PINNED: the band covers the first ALBUM_HDR_H of the list, so the grid starts under it.
        if sort == ALBUM_PINNED {
            vy = ALBUM_HDR_H;
        }
        for &fi in &order {
            let al = flat[fi];
            let new_group = grouped && prev_artist != Some(al.artist.as_str());
            if (new_group && n > 0) || n == grid_cols() {
                rows.push((
                    vy,
                    AlbumsRow::Tiles {
                        flats: line,
                        n: n as u8,
                    },
                ));
                vy += grid_row_h();
                n = 0;
            }
            if new_group {
                rows.push((vy, AlbumsRow::Group { flat: fi }));
                vy += ALBUM_HDR_H;
                prev_artist = Some(al.artist.as_str());
            }
            line[n] = fi;
            n += 1;
        }
        if n > 0 {
            rows.push((
                vy,
                AlbumsRow::Tiles {
                    flats: line,
                    n: n as u8,
                },
            ));
            vy += grid_row_h();
        }
        return AlbumsLayout {
            rows,
            content_h: vy,
        };
    }
    let album_h = albums_row_h(
        &AlbumsRow::Album {
            flat: 0,
            expanded: false,
        },
        view,
    );
    for &fi in &order {
        let al = flat[fi];
        if grouped && prev_artist != Some(al.artist.as_str()) {
            rows.push((vy, AlbumsRow::Group { flat: fi }));
            vy += ALBUM_HDR_H;
            prev_artist = Some(al.artist.as_str());
        }
        let is_exp = view == LibView::List && expanded == Some(fi) && !al.track_list.is_empty();
        rows.push((
            vy,
            AlbumsRow::Album {
                flat: fi,
                expanded: is_exp,
            },
        ));
        vy += album_h;
        if is_exp {
            for track in 0..al.track_list.len() {
                rows.push((vy, AlbumsRow::Track { flat: fi, track }));
                vy += ALBUM_CHILD_H;
            }
        }
    }
    AlbumsLayout {
        rows,
        content_h: vy,
    }
}

/// What a tap on the Albums tab hit (content mapped from screen y at the current scroll).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum AlbumsHit {
    /// Album row body (right of the art) — toggle its accordion. `flat` index.
    AlbumToggle(usize),
    /// Album row art (left) — open the drill-in album page. `flat` index.
    AlbumOpen(usize),
    /// An expanded track row — play it. (`flat` album index, `track` index.)
    Track(usize, usize),
}

/// Which Albums display element sits under touch `(x, y)` at the given pixel scroll? None for the
/// shuffle band / group headers / gaps. Mirrors `render`'s layout exactly (built from the same
/// `albums_build`).
pub fn albums_hit(
    lib: &Library,
    sort: usize,
    expanded: Option<usize>,
    scroll_px: i32,
    x: i32,
    y: i32,
) -> Option<AlbumsHit> {
    albums_hit_at(lib, sort, expanded, scroll_px, x, y, 0)
}

/// [`albums_hit`] with the band slid `hide` px up — see [`hit_row_at`].
pub fn albums_hit_at(
    lib: &Library,
    sort: usize,
    expanded: Option<usize>,
    scroll_px: i32,
    x: i32,
    y: i32,
    hide: i32,
) -> Option<AlbumsHit> {
    let top = list_top(Tab::Albums);
    if y < top - hide || y >= LIST_BOTTOM {
        return None;
    }
    if album_sort_now(lib, sort) == ALBUM_PINNED && y < top - hide + ALBUM_HDR_H {
        return None;
    }
    let cy = y - top + scroll_px.max(0);
    let layout = albums_build(lib, sort, expanded);
    let view = view_of(lib, Tab::Albums);
    for (vy, row) in &layout.rows {
        let h = albums_row_h(row, view);
        if cy >= *vy && cy < *vy + h {
            return match *row {
                AlbumsRow::Group { .. } => None,
                // No accordion outside the list: the whole row opens the album.
                AlbumsRow::Album { flat, .. } if view != LibView::List => {
                    Some(AlbumsHit::AlbumOpen(flat))
                }
                AlbumsRow::Album { flat, .. } => Some(if x < ALBUM_ART_HIT_X {
                    AlbumsHit::AlbumOpen(flat)
                } else {
                    AlbumsHit::AlbumToggle(flat)
                }),
                AlbumsRow::Track { flat, track } => Some(AlbumsHit::Track(flat, track)),
                AlbumsRow::Tiles { flats, n } => {
                    let col = grid_col(x);
                    (col < n as usize).then(|| AlbumsHit::AlbumOpen(flats[col]))
                }
            };
        }
    }
    None
}

/// Total scrollable content height (px) of a tab's list. Albums depends on its ORDER + which
/// album is expanded (variable-height accordion); the fixed tabs are `rows * row_h`.
pub fn content_h(tab: Tab, lib: &Library, album_sort: usize, album_expanded: Option<usize>) -> i32 {
    match tab {
        Tab::Albums => albums_build(lib, album_sort, album_expanded).content_h,
        _ => row_count(tab, lib).div_ceil(per_line(tab, lib)) as i32 * line_h(tab, lib),
    }
}

/// Scroll offset that puts the first row of bucket `letter` at the top of the list, clamped to the
/// tab's scroll range. None when the tab has no row in that bucket (the rail greys those out, so a
/// tap on one is a no-op rather than a confusing jump to the nearest neighbour).
///
/// Reads the SAME layout the render and hit test use (`albums_build` for Albums, `row_h` elsewhere),
/// so a jump can't land somewhere the drawn list disagrees with.
pub fn az_scroll_for(
    tab: Tab,
    lib: &Library,
    letter: u8,
    sort: usize,
    album_sort: usize,
    album_expanded: Option<usize>,
) -> Option<i32> {
    let max = max_scroll_px(tab, lib, album_sort, album_expanded);
    az_row_px(tab, lib, letter, sort, album_sort, album_expanded).map(|px| px.clamp(0, max))
}

/// Where the first row of `letter` sits in the list, NOT clamped to the scroll range — the letter
/// box needs the real position, or every letter near the end would read as the last one.
fn az_row_px(
    tab: Tab,
    lib: &Library,
    letter: u8,
    sort: usize,
    album_sort: usize,
    album_expanded: Option<usize>,
) -> Option<i32> {
    let key = az_key_for(tab, sort, album_sort)?;
    let top_px = match tab {
        Tab::Albums => {
            let flat = lib.albums_flat();
            let layout = albums_build(lib, album_sort, album_expanded);
            let pin = if album_sort_now(lib, album_sort) == ALBUM_PINNED {
                ALBUM_HDR_H
            } else {
                0
            };
            // Grouped sort indexes by ARTIST (that's the visible ordering); A-Z indexes by album
            // name. `az_key_for` already rejected the orderings that are neither.
            layout.rows.iter().find_map(|(vy, row)| match row {
                AlbumsRow::Group { flat: fi } if key == AzKey::Artist => {
                    (az_letter(lib, key, &flat[*fi].artist) == letter).then_some(*vy)
                }
                // The packed looks have no headers: the line holding the artist's first cover.
                // PINNED's band covers the list top, so the line lands just under it.
                AlbumsRow::Tiles { flats, n } if key == AzKey::Artist => flats[..*n as usize]
                    .iter()
                    .any(|fi| az_letter(lib, key, &flat[*fi].artist) == letter)
                    .then_some(*vy - pin),
                AlbumsRow::Album { flat: fi, .. } if key == AzKey::AlbumName => {
                    (az_letter(lib, key, &flat[*fi].name) == letter).then_some(*vy)
                }
                AlbumsRow::Tiles { flats, n } if key == AzKey::AlbumName => flats[..*n as usize]
                    .iter()
                    .any(|fi| az_letter(lib, key, &flat[*fi].name) == letter)
                    .then_some(*vy),
                _ => None,
            })?
        }
        // VISUAL RANK, not the index in `lib.songs`. The list draws in `song_order(lib, sort)`, so
        // a position in DB order scrolls to an unrelated row on every sort but the one that
        // happens to match. This is the half of the bug you can see from the couch.
        Tab::Songs => {
            let order = song_order(lib, sort);
            let rank = order
                .iter()
                .position(|&i| az_letter(lib, key, song_az_field(&lib.songs[i], key)) == letter)?;
            row_top_px(tab, lib, rank, album_sort, album_expanded)
        }
        Tab::Artists => {
            let i = lib
                .artists
                .iter()
                .position(|r| az_letter(lib, key, &r.name) == letter)?;
            row_top_px(tab, lib, i, album_sort, album_expanded)
        }
        Tab::Playlists => {
            let i = lib
                .playlists
                .iter()
                .position(|r| az_bucket(&r.name) == letter)?;
            row_top_px(tab, lib, i, album_sort, album_expanded)
        }
    };
    Some(top_px)
}

/// Every rail letter's jump offset, for the scrollbar drag's letter box. Costs 27 library scans,
/// so it is taken ONCE when the bar is grabbed (`App::sbar_begin`), never per frame.
pub fn az_offsets(
    tab: Tab,
    lib: &Library,
    sort: usize,
    album_sort: usize,
    album_expanded: Option<usize>,
) -> [Option<i32>; 27] {
    let mut out = [None; 27];
    for (o, &l) in out.iter_mut().zip(AZ_LETTERS) {
        *o = az_row_px(tab, lib, l, sort, album_sort, album_expanded);
    }
    out
}

/// The letter at the top of the list at `scroll`: the one whose first row is the furthest one at or
/// above it. Works on a descending sort too, since it compares offsets, not letter order.
pub fn az_letter_at_scroll(offsets: &[Option<i32>; 27], scroll: i32) -> Option<u8> {
    let mut best: Option<(i32, usize)> = None;
    for (i, o) in offsets.iter().enumerate() {
        if let Some(px) = *o {
            if px <= scroll && best.is_none_or(|(b, _)| px >= b) {
                best = Some((px, i));
            }
        }
    }
    best.map(|(_, i)| AZ_LETTERS[i])
}

/// The big letter shown while the scrollbar is held, as Sony's list does: a square in the
/// accent, centred on the list.
pub fn az_bubble(c: &mut Canvas, t: &Theme, f: &FontSet, tab: Tab, letter: u8) {
    const S: i32 = 96;
    let top = list_top(tab);
    let x = (W as i32 - AZ_W - S) / 2;
    let y = top + (LIST_BOTTOM - top - S) / 2;
    c.begin_layer(); // drawn over the list on purpose (see `Canvas::begin_layer`)
    fill_rect(c, x, y, S, S, t.acc);
    let label = (letter as char).to_string();
    let st = lib_sty(t, Family::Sans, Weight::Bold, 60.0, t.acc_ink, 0.0);
    let w = text::measure(f, &label, &st) as i32;
    text::draw(
        c,
        f,
        (x + (S - w) / 2) as f32,
        (y + S / 2 + 21) as f32,
        &label,
        &st,
    );
}

/// Which field the A–Z rail indexes for a tab under its ACTIVE ordering — or `None` when that
/// ordering is not alphabetical at all, in which case the rail is hidden.
///
/// The rail used to bucket Songs by TITLE whatever the SORT chip said, so with any other sort
/// selected it was wrong twice over: it lit the wrong letters, and it jumped to a position in
/// `lib.songs` (DB order) instead of a visual rank. Under LENGTH / ADDED / ALBUM / YEAR there is no
/// letter ordering to index at all — "M" would land at whatever scroll offset the first M-titled
/// song happens to occupy — so showing the rail there is worse than not showing it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AzKey {
    Title,
    Artist,
    AlbumName,
}

pub fn az_key_for(tab: Tab, sort: usize, album_sort: usize) -> Option<AzKey> {
    match tab {
        // Indexes into SORTS. ARTIST Z-A still indexes by artist: the rail letters stay A→Z down
        // the screen, so on a descending list "A" jumps near the bottom. That reads oddly but it
        // lands on the right row, which is the part that matters.
        Tab::Songs => match sort {
            0 => Some(AzKey::Title),
            1 | 2 => Some(AzKey::Artist),
            _ => None,
        },
        // Indexes into ALBUM_SORTS: ARTIST groups by artist, A-Z is by album name, ADDED and YEAR
        // are not alphabetical.
        Tab::Albums => match album_sort {
            0 | ALBUM_PACKED | ALBUM_PINNED | ALBUM_EDGE => Some(AzKey::Artist),
            1 => Some(AzKey::AlbumName),
            _ => None,
        },
        // These two have no sort chip; both lists are always built in name order.
        Tab::Artists => Some(AzKey::Artist),
        Tab::Playlists => Some(AzKey::Title),
    }
}

/// The field of a song row that `key` names. Shared by the rail's presence pass and its jump, so
/// the two cannot drift apart. `AlbumName` never reaches here (no Songs sort maps to it); it falls
/// back to the title rather than panicking if that ever changes.
fn song_az_field(r: &crate::model::SongRow, key: AzKey) -> &str {
    match key {
        AzKey::Artist => &r.artist,
        AzKey::Title | AzKey::AlbumName => &r.title,
    }
}

/// Index of a bucket letter in [`AZ_LETTERS`] ('#' first, then A–Z).
fn az_index(b: u8) -> Option<usize> {
    match b {
        b'#' => Some(0),
        b'A'..=b'Z' => Some((b - b'A') as usize + 1),
        _ => None,
    }
}

/// Which of the 27 rail letters have rows, in ONE pass over the library.
///
/// The rail used to answer this per letter, by asking `az_scroll_for` 27 times — so drawing it
/// scanned the whole library 27 times EVERY FRAME. On the real library (3349 songs) that measured
/// 1529 us/frame on the host, more than rendering the list it decorates, and on the Albums tab it
/// also rebuilt the accordion layout 27 times per frame. It is a per-frame cost on every Library
/// screen, which is most of what "the list feels heavy" was.
///
/// Must agree with `az_scroll_for` letter for letter — a bright letter that doesn't jump, or a
/// faint one that does, is worse than either. `az_rail_agrees_with_the_jump` pins that.
pub fn az_present(tab: Tab, lib: &Library, sort: usize, album_sort: usize) -> [bool; 27] {
    let mut out = [false; 27];
    // No alphabetical ordering under this sort chip -> no rail. Every letter reads as absent, so
    // `az_render` draws nothing and `az_hit_x` stops claiming taps (see `az_key_for`).
    let Some(key) = az_key_for(tab, sort, album_sort) else {
        return out;
    };
    let mut mark = |s: &str| {
        if let Some(i) = az_index(az_letter(lib, key, s)) {
            out[i] = true;
        }
    };
    match tab {
        Tab::Songs => lib
            .songs
            .iter()
            .filter(|r| lib.passes(r))
            .for_each(|r| mark(song_az_field(r, key))),
        Tab::Artists => lib.artists.iter().for_each(|r| mark(&r.name)),
        Tab::Playlists => lib.playlists.iter().for_each(|r| mark(&r.name)),
        // ARTIST groups by artist — that's the visible ordering, and the only rows the jump can
        // land on are the group headers. A-Z is by album name.
        // Albums honour the filter through album_display_order, so the rail must too — a faint
        // letter that does jump, or a lit one that does not, is worse than either alone.
        Tab::Albums if key == AzKey::Artist => {
            let flat = lib.albums_flat();
            album_display_order(lib, 0)
                .into_iter()
                .for_each(|i| mark(&flat[i].artist))
        }
        Tab::Albums => {
            let flat = lib.albums_flat();
            album_display_order(lib, 0)
                .into_iter()
                .for_each(|i| mark(&flat[i].name))
        }
    }
    out
}

/// Largest useful `scroll_px` for a tab (0 when everything fits).
pub fn max_scroll_px(
    tab: Tab,
    lib: &Library,
    album_sort: usize,
    album_expanded: Option<usize>,
) -> i32 {
    (content_h(tab, lib, album_sort, album_expanded) - (LIST_BOTTOM - list_top(tab))).max(0)
}

/// Largest useful `scroll_px` for the album drill-in track list.
pub fn album_max_scroll_px(album: &crate::model::AlbumRow) -> i32 {
    (album.rows() as i32 * ALBUM_TRACK_RH() - (LIST_BOTTOM - album_tracks_top())).max(0)
}

/// Virtual y (content px) of selectable row `idx` — for the cursor-follow used by button nav. For
/// Albums, `idx` is the ALBUM display rank (0-based over albums, ignoring headers/tracks).
pub fn row_top_px(
    tab: Tab,
    lib: &Library,
    idx: usize,
    album_sort: usize,
    album_expanded: Option<usize>,
) -> i32 {
    match tab {
        Tab::Albums => {
            let layout = albums_build(lib, album_sort, album_expanded);
            let mut rank = 0;
            for (vy, row) in &layout.rows {
                match row {
                    AlbumsRow::Album { .. } => {
                        if rank == idx {
                            return *vy;
                        }
                        rank += 1;
                    }
                    AlbumsRow::Tiles { n, .. } => {
                        if idx < rank + *n as usize {
                            return *vy;
                        }
                        rank += *n as usize;
                    }
                    _ => {}
                }
            }
            0
        }
        _ => (idx / per_line(tab, lib)) as i32 * line_h(tab, lib),
    }
}

/// Visible list height for a tab (px).
pub fn view_h(tab: Tab) -> i32 {
    LIST_BOTTOM - list_top(tab)
}

/// The `albums_flat()` index of the album at ALBUM display rank `idx` under the given ORDER
/// (button nav / drill-in resolution). None if out of range.
pub fn album_flat_at_rank(lib: &Library, sort: usize, idx: usize) -> Option<usize> {
    album_display_order(lib, sort).get(idx).copied()
}

const TABS: [(Tab, &str); 4] = [
    (Tab::Songs, "SONGS"),
    (Tab::Albums, "ALBUMS"),
    (Tab::Artists, "ARTISTS"),
    (Tab::Playlists, "PLAYLISTS"),
];

fn count_caption(tab: Tab, lib: &Library) -> String {
    match tab {
        Tab::Songs => crate::ui_format!("{} TRACKS", group_thousands(lib.songs.len())),
        Tab::Albums => crate::ui_format!("{} ALBUMS", lib.album_count()),
        Tab::Artists => crate::ui_format!("{} ARTISTS", lib.artists.len()),
        Tab::Playlists => crate::ui_format!("{} PLAYLISTS", lib.playlists.len()),
    }
}

/// 1842 -> "1,842".
pub fn group_thousands(n: usize) -> String {
    let s = n.to_string();
    let b = s.as_bytes();
    let mut out = String::new();
    for (i, ch) in b.iter().enumerate() {
        if i > 0 && (b.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(*ch as char);
    }
    out
}

/// Number of selectable rows in a tab (for nav cursor clamping).
pub fn row_count(tab: Tab, lib: &Library) -> usize {
    match tab {
        Tab::Songs => lib.visible_songs(),
        Tab::Albums => album_display_order(lib, 0).len(),
        Tab::Artists => lib.artists.len(),
        Tab::Playlists => lib.playlists.len(),
    }
}

/// The Songs tab's DRAW order (indices into `lib.songs`) for the given sort chip. Shared by
/// `render()` and every selection path (tap + button Select), so the row you act on is always
/// the row that was drawn — indexing `lib.songs` directly with a visual rank selects the wrong
/// song whenever the sort differs from DB order. Secondary key = title, so ties are stable.
pub fn song_order(lib: &Library, sort: usize) -> Vec<usize> {
    let s = &lib.songs;
    // FILTER FIRST, then sort. The returned values stay ABSOLUTE indices into `lib.songs`, so
    // `song_at` and every other consumer keeps working unchanged — only the set shrinks. This is
    // the one place the visible Songs list is defined, which is why the filter belongs here rather
    // than at each call site.
    let mut order: Vec<usize> = (0..s.len()).filter(|i| lib.passes(&s[*i])).collect();
    // The Library's collation, not `str::cmp`: byte order sorted every lowercase or accented name
    // below "Z" (127 titles on the reference library, 2026-09-15). This runs every frame the Songs
    // tab is drawn, so it compares the ranks `Library::prepare_order` computed once; the folding
    // comparator is the fallback for a library that has none, and gives the same order.
    let ranks = lib.ranks();
    let by_title = |a: usize, b: usize| match ranks {
        Some(r) => r.title(a).cmp(&r.title(b)),
        None => collate::cmp(&s[a].title, &s[b].title),
    };
    let by_artist = |a: usize, b: usize| match ranks {
        Some(r) => r.artist(a).cmp(&r.artist(b)),
        None => collate::cmp_artist(&s[a].artist, &s[b].artist, lib.ignore_the),
    };
    match sort {
        0 => order.sort_by(|&a, &b| by_title(a, b)),
        1 => order.sort_by(|&a, &b| by_artist(a, b).then_with(|| by_title(a, b))),
        2 => order.sort_by(|&a, &b| by_artist(b, a).then_with(|| by_title(a, b))),
        3 => order.sort_by(|&a, &b| {
            dur_secs(&s[a].dur)
                .unwrap_or(0)
                .cmp(&dur_secs(&s[b].dur).unwrap_or(0))
                .then_with(|| by_title(a, b))
        }),
        // Recently added: newest addedtime first.
        4 => order.sort_by(|&a, &b| s[b].added.cmp(&s[a].added).then_with(|| by_title(a, b))),
        // Album order: album, then disc/track within it.
        5 => order.sort_by(|&a, &b| {
            (s[a].album_id, s[a].disc, s[a].track).cmp(&(s[b].album_id, s[b].disc, s[b].track))
        }),
        // Release year: newest first (0 = unresolved years sink to the bottom).
        6 => order.sort_by(|&a, &b| s[b].year.cmp(&s[a].year).then_with(|| by_title(a, b))),
        _ => {}
    }
    order
}

/// The song actually SHOWN at `rank` in the sorted Songs list (rank = the `scroll`/`current`
/// index space the render uses).
pub fn song_at(lib: &Library, sort: usize, rank: usize) -> Option<&crate::model::SongRow> {
    song_order(lib, sort)
        .get(rank)
        .and_then(|&i| lib.songs.get(i))
}

/// Which list row sits under touch-`y`, given the current pixel scroll? Mirrors `render()`'s
/// per-tab layout EXACTLY: the tap's screen y is mapped into content space
/// (`y - top + scroll_px`) and resolved against the same geometry the renderer used —
/// including partially visible edge rows. None = chrome/gap/header/off-list.
pub fn hit_row(tab: Tab, lib: &Library, scroll_px: i32, y: i32) -> Option<usize> {
    hit_row_at(tab, lib, scroll_px, y, 0)
}

/// [`hit_row`] with the band slid `hide` px up. Rows are where they always were for a given
/// `scroll_px` — only the top of the visible window rises, into the space the band gave up — so the
/// content-space mapping below is unchanged and just accepts taps from that higher top.
///
/// Knows no x, so in a grid it answers for the FIRST column; a tap goes through [`hit_item_at`].
pub fn hit_row_at(tab: Tab, lib: &Library, scroll_px: i32, y: i32, hide: i32) -> Option<usize> {
    hit_item_at(tab, lib, scroll_px, GRID_X0, y, hide)
}

/// [`hit_row_at`] with the tap's x, which picks the column when the tab is a grid.
pub fn hit_item_at(
    tab: Tab,
    lib: &Library,
    scroll_px: i32,
    x: i32,
    y: i32,
    hide: i32,
) -> Option<usize> {
    let top = list_top(tab);
    if y < top - hide || y >= LIST_BOTTOM {
        return None;
    }
    let cy = y - top + scroll_px.max(0); // content-space y
    match tab {
        Tab::Songs | Tab::Artists | Tab::Playlists => {
            let per = per_line(tab, lib);
            let line = (cy / line_h(tab, lib)) as usize;
            let r = line * per + if per > 1 { grid_col(x) } else { 0 };
            (r < row_count(tab, lib)).then_some(r)
        }
        // Albums is a variable-height accordion — its taps go through `albums_hit`, not here.
        Tab::Albums => None,
    }
}

/// Which track row of the album drill-in sits under touch-`y`? Rows from `album_tracks_top`
/// @56px in content space — mirrors `album_view()` at the given pixel scroll.
pub fn album_hit_track(album: &crate::model::AlbumRow, scroll_px: i32, y: i32) -> Option<usize> {
    if y < album_tracks_top() || y >= LIST_BOTTOM {
        return None;
    }
    let cy = y - album_tracks_top() + scroll_px.max(0);
    let r = (cy / ALBUM_TRACK_RH()) as usize;
    (r < album.rows()).then_some(r)
}

/// Thin scrollbar on the right edge: window position in PIXEL space (scroll_px over content_h).
/// Bottom of every scrolling list on the library screens.
pub fn list_bottom() -> i32 {
    LIST_BOTTOM
}

/// Right-edge strip in which a vertical drag grabs the scrollbar, as the Sony UI does.
///
/// It is the SAME strip as the A–Z rail, and the two coexist by gesture rather than by geometry: a
/// TAP there is a letter jump, a DRAG is a scrollbar drag. That falls straight out of the shell's
/// existing tap-vs-drag classification and costs no screen width — and on the sorts where the rail
/// is hidden ([`az_key_for`] returns `None`) the strip does nothing else anyway. The drawn bar
/// stays 3 px; only the target is wide, because a 3 px target is not a target.
pub const SBAR_GRAB_W: i32 = AZ_W;

pub fn sbar_hit_x(x: i32) -> bool {
    x >= W as i32 - SBAR_GRAB_W
}

/// Thumb height for a `track_h`-tall bar showing `content_h` of content. Floored at 18 px so a
/// very long list still has something grabbable.
pub fn sbar_thumb_h(track_h: i32, content_h: i32) -> i32 {
    if content_h <= 0 {
        return track_h;
    }
    ((track_h as f32 / content_h as f32) * track_h as f32).max(18.0) as i32
}

/// How far the thumb can travel — the denominator that converts finger px into content px.
///
/// TAKES THE WINDOW'S OWN BOTTOM. It used to assume `LIST_BOTTOM`, i.e. that every scrollable
/// screen ends where the library's list ends. `up_next.rs` already carried a comment pinning its
/// own bottom to this one so "two independent literals cannot quietly stop agreeing" — and the two
/// pickers (`playlist_pick::BOTTOM`, 24 px lower, to make room for their footer note) had already
/// stopped agreeing. Their scrollbar drag was therefore scaled against a window 24 px shorter than
/// the one the rows are drawn in, so dragging the thumb to the bottom did not reach the end of the
/// list. Passing the bottom removes the assumption rather than adding a third literal to keep in
/// step. Found by the 2026-09-06 UI audit.
pub fn sbar_span(top: i32, bottom: i32, content_h: i32) -> i32 {
    let track_h = bottom - top;
    (track_h - sbar_thumb_h(track_h, content_h)).max(0)
}

pub(crate) fn scrollbar(
    c: &mut Canvas,
    t: &Theme,
    top: i32,
    bottom: i32,
    scroll_px: i32,
    content_h: i32,
    active: bool,
) {
    let track_h = bottom - top;
    if track_h <= 0 || content_h <= track_h {
        return;
    }
    let thumb_h = sbar_thumb_h(track_h, content_h);
    let max_off = (content_h - track_h) as f32;
    let pos = if max_off > 0.0 {
        (scroll_px as f32 / max_off).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let thumb_y = top + ((track_h - thumb_h) as f32 * pos) as i32;
    // faint full-height track + a brighter thumb so position is readable at a glance. While a
    // finger is on it the thumb goes wide and accent-coloured: the grab zone is much wider than
    // the drawn bar, so without that there is no way to tell the drag was picked up.
    let (w, col) = if active { (7, t.acc) } else { (3, t.faint) };
    fill_rect(c, W as i32 - 4, top, 3, track_h, t.line);
    fill_rect(c, W as i32 - 1 - w, thumb_y, w, thumb_h, col);
}

fn artdim(t: &Theme) -> f32 {
    if t.night {
        0.30
    } else {
        1.0
    }
}

/// The 4 now-playing indicator bars (FBars n=4).
pub(crate) fn tiny_bars(c: &mut Canvas, x: i32, cy: i32, acc: Rgb888) {
    let hs = [10, 14, 7, 12];
    for (i, h) in hs.iter().enumerate() {
        fill_rect(c, x + i as i32 * 5, cy + 7 - h, 3, *h, acc);
    }
}

/// Overlapping album-art stack (artist identity): one or two swatches.
/// The Artists-tab cover stack: up to two album covers, back one offset behind the front.
///
/// Takes the LIBRARY so it can draw the real decoded covers. It used to take only the gradient
/// seeds, which is why Artists looked wrong beside Albums — the covers were sitting in
/// `lib.thumbs` the whole time with no id here to fetch them by. `thumb` falls back to the
/// gradient per-cover, so a half-built art cache degrades one square at a time rather than
/// dropping the whole stack.
/// How far the back cover of the stack peeks out from behind the front one.
const ART_STACK_OFFSET: i32 = 18;

/// Total width of the Artists-tab cover stack, so the row's text can be placed off it rather than
/// at a literal that stops clearing it the moment the squares change size.
pub const ART_STACK_W: i32 = THUMB_PX + ART_STACK_OFFSET;

/// "1 album" / "2 albums" — a count and a noun that disagree reads as a bug in everything near it.
/// "1 track" / "12 tracks", in the UI's language.
pub(crate) fn n_tracks(n: u32) -> String {
    if n == 1 {
        crate::ui_format!("{} track", n)
    } else {
        crate::ui_format!("{} tracks", n)
    }
}

/// "1 album" / "3 albums", in the UI's language.
pub fn n_albums(n: u32) -> String {
    if n == 1 {
        crate::ui_format!("{} album", n)
    } else {
        crate::ui_format!("{} albums", n)
    }
}

fn art_stack(
    c: &mut Canvas,
    t: &Theme,
    lib: &Library,
    x: i32,
    cy: i32,
    arts: &[&str],
    ids: &[i64],
) {
    let op = artdim(t);
    let id_at = |i: usize| ids.get(i).copied().unwrap_or(i64::MIN);
    // Both squares at THUMB_PX — see the constant. The stack reads as two covers through the
    // OFFSET and the dimming of the one behind, not through drawing them at different sizes,
    // because any size but this one silently loses the real artwork.
    let s = list_thumb_px();
    let top = cy - s / 2;
    if arts.len() == 1 {
        thumb(c, t, lib, id_at(0), arts[0], x, top, s, op);
    } else {
        thumb(
            c,
            t,
            lib,
            id_at(1),
            arts[1],
            x + ART_STACK_OFFSET,
            top - 4,
            s,
            0.55 * op,
        );
        thumb(c, t, lib, id_at(0), arts[0], x, top + 4, s, op);
    }
}

/// Tab bar; returns the y where the shuffle row begins.
/// Y band of the tab strip (screen coords) — the header ends at 91 and the strip is 35px tall.
pub const TAB_TOP: i32 = 91;
pub const TAB_BOT: i32 = 126;

/// Bottom of the tab strip's TARGET with the band block slid `hide` px. The strip draws 35 px,
/// under the 44 px a thumb needs; while the shuffle band sits in place there are 15 empty px under
/// the hairline, and the tabs take them (stopping 4 px short of the band). Once the band has slid
/// away, rows scroll up under the strip and the gap is theirs, so the target shrinks back.
pub fn tab_hit_bottom(hide: i32) -> i32 {
    if hide == 0 {
        library_shuffle_band().1 - 4
    } else {
        TAB_BOT
    }
}

/// Where each tab label is DRAWN: (tab, x, width) in screen coords. Both `tabs()` (render) and
/// the navigator's hit test (`lib_tab_zones`) read this, so the two can't disagree.
///
/// They used to. `tabs()` laid the labels out from their MEASURED widths starting at x=22, while
/// the navigator hit-tested against hardcoded thresholds (x<120 → Songs, <220 → Albums, <330 →
/// Artists, else Playlists). At the default size "ALBUMS" is drawn at x≈94..154, so tapping its
/// left half selected SONGS; "ARTISTS" (≈176..247) and "PLAYLISTS" (≈269..360) were off in the
/// same direction. Deriving both from one function fixes that — and keeps it fixed at any UI
/// text scale, where fixed thresholds would drift much further.
/// The tab strip's labels: the four tabs, then FOLDERS (`None`) when Settings ▸ Folders tab is on.
/// FOLDERS is a link, not a tab: it opens the folder browser instead of switching the list.
fn strip_labels(folders: bool) -> Vec<(Option<Tab>, &'static str)> {
    let mut v: Vec<_> = TABS
        .iter()
        .map(|&(t, l)| (Some(t), crate::i18n::text(l)))
        .collect();
    if folders {
        v.push((None, crate::i18n::text("FOLDERS")));
    }
    v
}

/// The strip's text size and `(slot, x, width)` per label. Four labels fit at 14 px with 22 px
/// gaps; five may not (Big view, long translations), so the gaps close to 12 and then the text
/// shrinks until the strip fits between the 22 px margins.
fn strip_fit(f: &FontSet, folders: bool) -> (f32, Vec<(Option<Tab>, f32, f32)>) {
    let labels = strip_labels(folders);
    let st = |size| {
        sty(
            Family::Mono,
            Weight::Regular,
            size,
            Rgb888::new(0, 0, 0),
            0.12,
        )
    };
    let widths: Vec<f32> = labels
        .iter()
        .map(|(_, l)| text::measure(f, l, &st(14.0)))
        .collect();
    let sum: f32 = widths.iter().sum();
    let gaps = (labels.len() - 1) as f32;
    let room = W as f32 - 44.0;
    let (size, gap, scale) = if sum + 22.0 * gaps <= room {
        (14.0, 22.0, 1.0)
    } else if sum + 12.0 * gaps <= room {
        (14.0, (room - sum) / gaps, 1.0)
    } else {
        let k = (room - 12.0 * gaps) / sum;
        (14.0 * k, 12.0, k)
    };
    let mut x = 22.0;
    let mut out = Vec::with_capacity(labels.len());
    for ((slot, _), w) in labels.iter().zip(&widths) {
        let w = w * scale;
        out.push((*slot, x, w));
        x += w + gap;
    }
    (size, out)
}

pub fn tab_layout(f: &FontSet, folders: bool) -> Vec<(Option<Tab>, f32, f32)> {
    strip_fit(f, folders).1
}

fn tabs(c: &mut Canvas, t: &Theme, f: &FontSet, y0: i32, active: Tab, folders: bool) -> i32 {
    let (size, layout) = strip_fit(f, folders);
    let mut items: [(f32, f32, &str, bool); 5] = [(0.0, 0.0, "", false); 5];
    let mut n = 0;
    for ((tab, x, w), (_, label)) in layout.into_iter().zip(strip_labels(folders)) {
        items[n] = (x, w, label, tab == Some(active));
        n += 1;
    }
    t.style.look().lib_tabs(c, t, f, y0, &items[..n], size)
}

/// Cinder's tab strip ([`crate::style::Look::lib_tabs`]): mono labels, the active one in the
/// accent over a 2 px bar, a hairline under the strip.
pub(crate) fn cinder_tabs(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    y0: i32,
    tabs: &[(f32, f32, &str, bool)],
    size: f32,
) -> i32 {
    for &(x, w, label, on) in tabs {
        let st = sty(
            Family::Mono,
            Weight::Regular,
            size,
            if on { t.acc } else { t.faint },
            0.12,
        );
        text::draw(c, f, x, (y0 + 20) as f32, label, &st);
        if on {
            fill_rect(c, x as i32, y0 + 32, w as i32, 2, t.acc);
        }
    }
    hline(c, y0 + 34, t.line);
    y0 + 34
}

/// The block between the tab strip and the list — the shuffle band, and the filter strip or the
/// NEW PLAYLIST row under it — drawn `hide` px up the screen.
///
/// It moves as ONE piece, so nothing in it can open a gap against its neighbour, and it goes UNDER
/// the tab strip (clipped just below the strip's hairline) rather than over it. Its bottom edge is
/// `list_top - hide`, which is exactly where the rows' clip begins: the two regions never overlap,
/// so draw order between them does not matter, and at `hide == 0` the screen is pixel-identical to
/// how it was before any of this existed.
fn band_block(c: &mut Canvas, t: &Theme, f: &FontSet, tab: Tab, lib: &Library, yt: i32, hide: i32) {
    c.set_clip_y(TABS_BOTTOM + 1, list_top(tab) - hide);
    let y = yt - hide;
    match tab {
        Tab::Songs => {
            // The band's caption follows the FILTER: shuffling a filtered list shuffles what is
            // on screen, so promising "3,463 tracks" while showing 429 would be a lie about the
            // next hour of listening.
            let scope = lib
                .filter_name()
                .map(|g| crate::ui_format!("Shuffle {g}", g = g))
                .unwrap_or_else(|| crate::i18n::text("Shuffle all songs").to_string());
            shuffle_row(
                c,
                t,
                f,
                y,
                &scope,
                &crate::ui_format!(
                    "{} tracks · random order",
                    group_thousands(lib.visible_songs())
                ),
            );
        }
        Tab::Albums => {
            shuffle_row(
                c,
                t,
                f,
                y,
                crate::i18n::text("Shuffle by album"),
                crate::i18n::text("Random albums · tracks in order"),
            );
        }
        Tab::Artists => {
            shuffle_row(
                c,
                t,
                f,
                y,
                crate::i18n::text("Shuffle by artist"),
                crate::i18n::text("Random artist · songs shuffled"),
            );
        }
        Tab::Playlists => {
            shuffle_row(
                c,
                t,
                f,
                y,
                crate::i18n::text("Shuffle a playlist"),
                crate::i18n::text("Random playlist · shuffled"),
            );
            new_playlist_row(c, t, f, hide);
        }
    }
    if has_filter(tab) {
        filter_strip(c, t, f, lib, filter_top() - hide);
    }
    c.clear_clip();
}

/// Accent shuffle row (scope-aware). Returns the y below it.
fn shuffle_row(c: &mut Canvas, t: &Theme, f: &FontSet, y: i32, label: &str, sub: &str) -> i32 {
    band_in(c, t, f, shuffle_band_rect(y), icons::shuffle, label, sub)
}

/// [`shuffle_row`] in the rect it is given, so a band can share its line with a side button.
/// An accent band: `glyph` on the left, label and caption, a play arrow on the right.
fn band_in(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    rect: (i32, i32, i32, i32),
    glyph: Glyph,
    label: &str,
    sub: &str,
) -> i32 {
    t.style.look().lib_band(c, t, f, rect, glyph, label, sub)
}

/// A drawing of an icon: `(canvas, cx, cy, size, colour)`, as in `icons`.
pub type Glyph = fn(&mut Canvas, f32, f32, f32, Rgb888);

/// Cinder's band ([`crate::style::Look::lib_band`]): filled in the accent.
pub(crate) fn cinder_band(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    (bx, top, bw, h): (i32, i32, i32, i32),
    glyph: Glyph,
    label: &str,
    sub: &str,
) -> i32 {
    fill_rect(c, bx, top, bw, h, t.acc);
    let cy = top + h / 2;
    glyph(c, 42.0, cy as f32, 20.0, t.acc_ink);
    // Fit inside the accent band (64 → 10 px short of the play glyph), or the caption spills past
    // it.
    let room = (bw - 72) as f32;
    let lst = sty(Family::Sans, Weight::Bold, 18.0, t.acc_ink, 0.0);
    let sst = sty(
        Family::Sans,
        Weight::Regular,
        crate::scale::CAPTION,
        t.acc_ink,
        0.0,
    );
    text::draw(
        c,
        f,
        64.0,
        (cy - 4) as f32,
        &crate::widgets::fit(f, label, &lst, room),
        &lst,
    );
    text::draw(
        c,
        f,
        64.0,
        (cy + 14) as f32,
        &crate::widgets::fit(f, sub, &sst, room),
        &sst,
    );
    icons::play(c, (bx + bw - 20) as f32, cy as f32, 18.0, t.acc_ink);
    top + h
}

/// The square button beside a band: outlined in the accent, `glyph` in its middle.
fn side_button(c: &mut Canvas, t: &Theme, rect: (i32, i32, i32, i32), glyph: Glyph) {
    t.style.look().lib_side_button(c, t, rect, glyph)
}

/// Cinder's side button ([`crate::style::Look::lib_side_button`]).
pub(crate) fn cinder_side_button(
    c: &mut Canvas,
    t: &Theme,
    (x, y, w, h): (i32, i32, i32, i32),
    glyph: Glyph,
) {
    crate::widgets::stroke_rect(c, x, y, w, h, t.acc, 2);
    glyph(c, (x + w / 2) as f32, (y + h / 2) as f32, 22.0, t.acc);
}

/// A list's text in the style's type ([`crate::style::Look::lib_type`]).
fn body_label(t: &Theme, fam: Family, w: Weight, size: f32, col: Rgb888) -> TextStyle {
    let (fam, w) = t.style.look().lib_type(fam, w);
    sty(fam, w, size, col, 0.0)
}

/// Songs-tab SORT chip labels (ASCII only — the mono font has no arrow glyphs). The chip cycles
/// through these; `song_order` implements each index. Kept in lock-step with `song_order`.
pub const SORTS: [&str; 7] = [
    "TITLE",
    "ARTIST A-Z",
    "ARTIST Z-A",
    "LENGTH",
    "ADDED",
    "ALBUM",
    "YEAR",
];

/// Albums-tab ORDER chip labels. Index 0 = the classic artist-grouped view (with section
/// headers); 1-3 are flat lists in the named order. `album_display_order` implements each.
///
/// 4-6 are artist order too, for the GRID only (owner, 2026-10-30): the covers packed with no
/// header lines, so it reads like A-Z. PACKED leaves the artist to each tile's second line, PINNED
/// keeps the top line's artist in a band over the grid, EDGE marks each artist's first cover with
/// an accent bar and its name in accent. Appended rather than inserted so a saved index keeps its
/// meaning; `next_album_sort` puts them after ARTIST on the chip.
pub const ALBUM_SORTS: [&str; 7] = ["ARTIST", "A-Z", "ADDED", "YEAR", "PACKED", "PINNED", "EDGE"];
pub const ALBUM_PACKED: usize = 4;
pub const ALBUM_PINNED: usize = 5;
pub const ALBUM_EDGE: usize = 6;

/// The ORDER `sort` draws as now. The packed looks are grid layouts: in the list and the compact
/// list they are plain ARTIST, headers and all.
pub fn album_sort_now(lib: &Library, sort: usize) -> usize {
    if sort >= ALBUM_PACKED && view_of(lib, Tab::Albums) != LibView::Grid {
        0
    } else {
        sort.min(ALBUM_SORTS.len() - 1)
    }
}

/// The ORDER chip's next step. The grid offers the packed looks straight after ARTIST.
pub fn next_album_sort(lib: &Library, sort: usize) -> usize {
    const GRID: [usize; 7] = [0, ALBUM_PACKED, ALBUM_PINNED, ALBUM_EDGE, 1, 2, 3];
    const LIST: [usize; 4] = [0, 1, 2, 3];
    let cycle: &[usize] = if view_of(lib, Tab::Albums) == LibView::Grid {
        &GRID
    } else {
        &LIST
    };
    let cur = album_sort_now(lib, sort);
    let i = cycle.iter().position(|v| *v == cur).unwrap_or(0);
    cycle[(i + 1) % cycle.len()]
}

/// A row's length in seconds: "3:05", "1:02:03", or a remaining time's "-2:31". `None` for an
/// empty or malformed length — an unknown, not a zero.
pub fn dur_secs(d: &str) -> Option<u32> {
    let d = d.trim().trim_start_matches('-');
    if d.is_empty() {
        return None;
    }
    d.split(':').try_fold(0u32, |acc, p| {
        Some(acc * 60 + p.trim().parse::<u32>().ok()?)
    })
}

/// The sum of some lengths, or `None` if any one is unknown: a total that quietly skips a track
/// is a wrong number, and nothing is better than a wrong number.
pub fn total_secs<'a>(durs: impl IntoIterator<Item = &'a str>) -> Option<u32> {
    durs.into_iter()
        .try_fold(0u32, |acc, d| Some(acc + dur_secs(d)?))
}

/// "48 min" / "1 h 12 min", to the nearest minute, in the UI's language.
pub fn fmt_total(secs: u32) -> String {
    let m = ((secs + 30) / 60).max(1);
    if m < 60 {
        crate::ui_format!("{} min", m)
    } else {
        crate::ui_format!("{} h {} min", m / 60, m % 60)
    }
}

#[allow(clippy::too_many_arguments)]
/// Draw the A–Z rail down the right edge of the list. Letters with no rows are drawn faint, so the
/// rail also reads as a map of what the library actually contains.
/// `present` comes from the caller rather than being computed here, because computing it walks
/// EVERY row in the library — 3,600-odd titles to fill 27 booleans — and this runs on every painted
/// frame. It changes only when the library or the sort chip does, so `App` memoises it (see
/// `App::az_present_memo`) and the answer is handed in.
pub fn az_render(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    tab: Tab,
    present: &[bool; 27],
    sort: usize,
    album_sort: usize,
) {
    // Nothing to index under this ordering (LENGTH / ADDED / ALBUM / YEAR) — draw no rail at all
    // rather than 27 letters that jump to arbitrary scroll offsets.
    if az_key_for(tab, sort, album_sort).is_none() {
        return;
    }
    let top = list_top(tab);
    let h = LIST_BOTTOM - top;
    let n = AZ_LETTERS.len() as i32;
    // Letters stay where they were; Big view widens only the strip that answers (`az_hit_x`), so
    // they do not crowd the rows' chevrons.
    let x = W as i32 - AZ_W / 2;
    for (i, &ch) in AZ_LETTERS.iter().enumerate() {
        let cy = top + (i as i32 * h) / n + h / (2 * n);
        let col = if present[i] { t.dim } else { t.faint };
        let label = (ch as char).to_string();
        let st = lib_sty(t, Family::Mono, Weight::Regular, 11.0, col, 0.0);
        let w = text::measure(f, &label, &st) as i32;
        text::draw(c, f, (x - w / 2) as f32, (cy + 4) as f32, &label, &st);
    }
}

/// What an EMPTY library tab should say, or `None` when it has rows to draw.
///
/// The four Library tabs were the only lists in the app with no empty state at all: Folders, the
/// playlist page, Up Next, Pairing, Track information and the Shelf all have one, and these — the
/// screens the device opens into — drew the tab strip, the accent Shuffle band and then nothing.
///
/// That is not a hypothetical state. `App` substitutes an EMPTY library when `cinder_db_open`
/// fails, and `/contents` is vfat and "periodically absent" — so the case where the user most
/// needs to be told something was the case where the screen said nothing at all, under a
/// full-width accent band still promising to shuffle it.
///
/// The FILTER case is separate and was indistinguishable from it: the two axes AND together, so
/// "Rock · Hi-Res" can easily match nothing, and a filtered-to-nothing list looked exactly like a
/// library that had failed to load. Different cause, different sentence, different way out.
///
/// Pure, so both messages are testable without a framebuffer. Found by the 2026-09-06 UI audit.
pub fn empty_note(tab: Tab, lib: &Library) -> Option<(String, String)> {
    if row_count(tab, lib) > 0 {
        return None;
    }
    // A filter that hides everything is the user's own doing and is undone from this screen.
    if matches!(tab, Tab::Songs | Tab::Albums) && lib.filtered() && !lib.songs.is_empty() {
        let name = lib
            .filter_name()
            .unwrap_or_else(|| crate::i18n::text("this filter").to_string());
        return Some((
            crate::ui_format!("Nothing matches {name}.", name = name),
            crate::i18n::text("Tap the filter row above to change it.").to_string(),
        ));
    }
    Some(match tab {
        // Playlists is the one tab that is legitimately empty on a working device.
        Tab::Playlists => (
            crate::i18n::text("No playlists yet.").to_string(),
            crate::i18n::text("Use NEW PLAYLIST above, or drop .m3u8 files in /contents.")
                .to_string(),
        ),
        _ if lib.only_books() => (
            crate::i18n::text("No music found.").to_string(),
            crate::i18n::text("Tap Music above to see your audiobooks.").to_string(),
        ),
        _ => (
            crate::i18n::text("No music found.").to_string(),
            crate::i18n::text("Connect the player to a PC and copy music to it.").to_string(),
        ),
    })
}

/// Draw whichever of the above applies, in the list area.
fn draw_empty_note(c: &mut Canvas, t: &Theme, f: &FontSet, top: i32, tab: Tab, lib: &Library) {
    let Some((line, hint)) = empty_note(tab, lib) else {
        return;
    };
    let ls = lib_sty(
        t,
        Family::Sans,
        Weight::SemiBold,
        crate::scale::ROW,
        t.ink,
        0.0,
    );
    text::draw(
        c,
        f,
        22.0,
        (top + 44) as f32,
        &crate::widgets::fit(f, &line, &ls, 436.0),
        &ls,
    );
    let hs = lib_sty(t, Family::Sans, Weight::Regular, 16.0, t.dim, 0.0);
    text::draw(
        c,
        f,
        22.0,
        (top + 70) as f32,
        &crate::widgets::fit(f, &hint, &hs, 436.0),
        &hs,
    );
}

/// The search button's tap zone in the Library header, drawn only when the `search` component is
/// installed. Fixed, between the title and the SORT/ORDER chip (whose zone starts at x 300), so it
/// is in the same place on every tab and at every UI scale.
///
/// 240..292 since the view button arrived beside it: at the largest text size the ORDER caption
/// starts at x 293, and at 244..300 it was clipped to "ORDER · ARTI…" whenever search was installed.
pub const SEARCH_X0: i32 = 240;
pub const SEARCH_X1: i32 = 292;

/// Does `tab` draw the SORT/ORDER chip? Songs and Albums; the other two show a count, which is a
/// readout and not a control.
pub fn has_sort_chip(tab: Tab) -> bool {
    matches!(tab, Tab::Songs | Tab::Albums)
}

/// Top of the SORT/ORDER chip's target. ABOVE the status strip's bottom edge on purpose: the chip
/// sits directly under the Menu and Shelf glyphs, and a finger aiming at it and landing a little
/// high used to open one of them (reported 2026-09-30). The strip keeps everything above this —
/// its glyphs are centred at y 22, so the Menu and Shelf targets still run 10 px past the bottom
/// of what they draw — and on every other screen, and every other tab, it keeps its full height.
pub const SORT_HIT_TOP: i32 = 32;

/// Is `(x, y)` on the SORT/ORDER chip's target? Everything right of the header controls, from
/// [`SORT_HIT_TOP`] to the header rule. `chrome::header_chip` never starts the box left of that x.
/// Checked by the navigator BEFORE the status strip, because it claims the strip's bottom edge.
pub fn hit_sort_chip(tab: Tab, x: i32, y: i32, search: bool) -> bool {
    let x1 = controls_x1(search);
    has_sort_chip(tab) && (SORT_HIT_TOP..crate::chrome::HEADER_BOTTOM).contains(&y) && x >= x1
}

/// Where the header's controls end and the caption may begin.
pub fn controls_x1(search: bool) -> i32 {
    if search {
        SEARCH_X1
    } else {
        view_button_x(false).1
    }
}

pub fn hit_search(x: i32, y: i32) -> bool {
    (SORT_HIT_TOP..crate::chrome::HEADER_BOTTOM).contains(&y) && (SEARCH_X0..SEARCH_X1).contains(&x)
}

/// [`sty`] in the style's type ([`crate::style::Look::lib_type`]): every list text goes through
/// this or [`body_label`], so a style's type reaches the whole Library.
fn lib_sty(t: &Theme, fam: Family, w: Weight, size: f32, col: Rgb888, track: f32) -> TextStyle {
    let (fam, w) = t.style.look().lib_type(fam, w);
    sty(fam, w, size, col, track)
}

/// The chosen row's mark ([`crate::style::Look::lib_sel`]).
fn sel_mark(c: &mut Canvas, t: &Theme, f: &FontSet, y: i32, h: i32) {
    t.style.look().lib_sel(c, t, f, y, h)
}

/// The rule under a row ([`crate::style::Look::lib_rule`]).
fn row_rule(c: &mut Canvas, t: &Theme, y: i32) {
    t.style.look().lib_rule(c, t, y)
}

/// The playing row's mark at `(x, cy)` ([`crate::style::Look::lib_playing`]).
fn playing_mark(c: &mut Canvas, t: &Theme, x: i32, cy: i32) {
    t.style.look().lib_playing(c, t, x, cy)
}

pub fn render(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    tab: Tab,
    current: usize,
    scroll_px: i32,
    sort: usize,
    album_sort: usize,
    album_expanded: Option<usize>,
    lib: &Library,
    swipe: Option<SwipeRow>,
    sbar_active: bool,
    band_hide: i32,
    search: bool,
) {
    let scroll_px = scroll_px.clamp(0, max_scroll_px(tab, lib, album_sort, album_expanded));
    let hide = band_offset(tab, band_hide, scroll_px);
    c.fill(t.bg);
    // Songs shows a tappable SORT chip; Albums an ORDER chip; the others show their count.
    let short = match tab {
        Tab::Songs => crate::i18n::text(SORTS[sort.min(SORTS.len() - 1)]),
        Tab::Albums => crate::i18n::text(ALBUM_SORTS[album_sort_now(lib, album_sort)]),
        _ => "",
    };
    let rc = match tab {
        Tab::Songs => format!("SORT \u{00b7} {short}"),
        Tab::Albums => format!("ORDER \u{00b7} {short}"),
        _ => count_caption(tab, lib),
    };
    // The view button, and the search button right of it when search is installed. The title ends
    // before the first and the caption starts after the last.
    let (vx0, vx1) = view_button_x(search);
    let x1 = controls_x1(search);
    // With audiobooks the title gives way to the Music/Books switch.
    let books = !lib.books.is_empty();
    let title = if books {
        ""
    } else {
        crate::i18n::text("Library")
    };
    // The title may come to 8 px short of the button's zone: its icon is centred in it, so that
    // still leaves a 20 px gap to the drawn glyph.
    let y0 = if has_sort_chip(tab) {
        crate::chrome::header_chip(c, t, f, title, &rc, short, (vx0 + 8) as f32, x1 as f32)
    } else {
        crate::chrome::header_around(c, t, f, title, Some(&rc), (vx0 + 8) as f32, x1 as f32)
    };
    if search {
        crate::icons::search(c, ((SEARCH_X0 + SEARCH_X1) / 2) as f32, 62.0, 24.0, t.dim);
    }
    if books {
        crate::chrome::mode_switch(c, t, f, false);
    }
    view_icon(c, ((vx0 + vx1) / 2) as f32, 62.0, view_of(lib, tab), t.dim);
    let yt = tabs(c, t, f, y0, tab, lib.folders_tab);
    let total = row_count(tab, lib);
    band_block(c, t, f, tab, lib, yt, hide);

    match tab {
        Tab::Songs => {
            let top = list_top(Tab::Songs);
            let rh = line_h(Tab::Songs, lib);
            let compact = view_of(lib, Tab::Songs) == LibView::Compact;
            let order = song_order(lib, sort); // shared with hit_row/selection — keep in sync
                                               // While the band is slid away the rows show from `hide` px higher. Every row sits where
                                               // it always did for this scroll_px; only the clip and the first row drawn move up.
            let first = ((scroll_px - hide) / rh) as usize;
            let mut y = top - hide - ((scroll_px - hide) % rh);
            c.set_clip_y(top - hide, LIST_BOTTOM);
            for (rank, &i) in order.iter().enumerate().skip(first) {
                if y >= LIST_BOTTOM {
                    break;
                }
                let sgn = &lib.songs[i];
                let cy = y + rh / 2;
                let now = rank == current;
                let sw = swipe_for(swipe, y, rh);
                if let Some(dx) = sw {
                    swipe_reveal(c, t, f, y, rh, dx, SwipeIntent::Queue);
                }
                if compact {
                    compact_row(c, t, f, y, &sgn.title, &sgn.artist, &sgn.dur, 452.0, now);
                    if sw.is_some() {
                        c.clear_offset_x();
                    }
                    y += rh;
                    continue;
                }
                if now {
                    sel_mark(c, t, f, y, rh);
                }
                thumb(
                    c,
                    t,
                    lib,
                    sgn.album_id,
                    &sgn.art,
                    22,
                    y + (rh - list_thumb_px()) / 2,
                    list_thumb_px(),
                    artdim(t),
                );
                let tcol = if now { t.acc } else { t.ink };
                let tst = body_label(t, Family::Sans, Weight::SemiBold, crate::scale::ROW, tcol);
                text::draw(
                    c,
                    f,
                    78.0 + thumb_dx() as f32,
                    (cy - 2) as f32,
                    &crate::widgets::fit(f, &sgn.title, &tst, 300.0 - thumb_dx() as f32),
                    &tst,
                );
                let ast = body_label(t, Family::Sans, Weight::Regular, 15.0, t.dim);
                text::draw(
                    c,
                    f,
                    78.0 + thumb_dx() as f32,
                    (cy + 16) as f32 + (crate::text::scaled(20.0) - 20.0).max(0.0).ceil(),
                    &crate::widgets::fit(f, &sgn.artist, &ast, 320.0 - thumb_dx() as f32),
                    &ast,
                );
                if now {
                    playing_mark(c, t, 386, cy);
                }
                right(
                    c,
                    f,
                    452.0,
                    (cy + 4) as f32,
                    &sgn.dur,
                    &lib_sty(t, Family::Mono, Weight::Regular, 13.0, t.faint, 0.0),
                );
                row_rule(c, t, y + rh);
                if sw.is_some() {
                    c.clear_offset_x();
                }
                y += rh;
            }
            c.clear_clip();
            draw_empty_note(c, t, f, top, tab, lib);
            scrollbar(
                c,
                t,
                top,
                LIST_BOTTOM,
                scroll_px,
                total as i32 * rh,
                sbar_active,
            );
        }
        Tab::Albums => {
            let top = list_top(Tab::Albums);
            let flat = lib.albums_flat();
            let layout = albums_build(lib, album_sort, album_expanded);
            let view = view_of(lib, Tab::Albums);
            let sort_now = album_sort_now(lib, album_sort);
            c.set_clip_y(top - hide, LIST_BOTTOM);
            let mut rank = 0; // album display rank (skips headers/tracks) — matches the button cursor
                              // EDGE marks the first cover of each artist, so it carries the artist of the cover
                              // before, through the lines above the window as well.
            let mut prev_artist: Option<&str> = None;
            for (vy, row) in &layout.rows {
                let h = albums_row_h(row, view);
                let y = top + *vy - scroll_px;
                if y + h <= top - hide {
                    match row {
                        AlbumsRow::Album { .. } => rank += 1,
                        AlbumsRow::Tiles { flats, n } => {
                            rank += *n as usize;
                            prev_artist = Some(flat[flats[*n as usize - 1]].artist.as_str());
                        }
                        _ => {}
                    }
                    continue; // fully above the window
                }
                if y >= LIST_BOTTOM {
                    break;
                }
                match *row {
                    AlbumsRow::Group { flat: fi } => {
                        let label = flat[fi].artist.to_uppercase();
                        let gst = lib_sty(t, Family::Mono, Weight::Regular, 13.0, t.dim, 0.16);
                        text::draw(
                            c,
                            f,
                            22.0,
                            (y + 20) as f32,
                            &crate::widgets::fit(f, &label, &gst, 436.0),
                            &gst,
                        );
                    }
                    AlbumsRow::Tiles { flats, n } => {
                        for (col, &fi) in flats[..n as usize].iter().enumerate() {
                            let al = flat[fi];
                            let edge =
                                sort_now == ALBUM_EDGE && prev_artist != Some(al.artist.as_str());
                            prev_artist = Some(al.artist.as_str());
                            if edge {
                                fill_rect(
                                    c,
                                    grid_x(col) - 7,
                                    y + GRID_TILE_TOP,
                                    3,
                                    grid_tile_px(),
                                    t.acc,
                                );
                            }
                            let sub = if edge || al.year.is_empty() {
                                al.artist.clone()
                            } else {
                                format!("{} · {}", al.year, al.artist)
                            };
                            grid_tile(
                                c,
                                t,
                                f,
                                lib,
                                col,
                                y,
                                al.album_id,
                                &al.art,
                                &al.name,
                                &sub,
                                rank == current,
                                edge,
                            );
                            rank += 1;
                        }
                    }
                    AlbumsRow::Album { flat: fi, .. } if view == LibView::Compact => {
                        let al = flat[fi];
                        let now = rank == current;
                        rank += 1;
                        let sw = swipe_for(swipe, y, COMPACT_ROW_H);
                        if let Some(dx) = sw {
                            swipe_reveal(c, t, f, y, COMPACT_ROW_H, dx, SwipeIntent::Queue);
                        }
                        // Grouped by artist, the header already names them; the other orders need it.
                        let rest = if album_sort_now(lib, album_sort) == 0 {
                            ""
                        } else {
                            al.artist.as_str()
                        };
                        compact_row(c, t, f, y, &al.name, rest, &al.year, 452.0, now);
                        if sw.is_some() {
                            c.clear_offset_x();
                        }
                    }
                    AlbumsRow::Album { flat: fi, expanded } => {
                        let al = flat[fi];
                        let now = rank == current;
                        rank += 1;
                        let cy = y + ALBUM_ROW_H() / 2;
                        let sw = swipe_for(swipe, y, ALBUM_ROW_H());
                        if let Some(dx) = sw {
                            swipe_reveal(c, t, f, y, ALBUM_ROW_H(), dx, SwipeIntent::Queue);
                        }
                        if now {
                            sel_mark(c, t, f, y, ALBUM_ROW_H());
                        }
                        thumb(
                            c,
                            t,
                            lib,
                            al.album_id,
                            &al.art,
                            22,
                            y + (ALBUM_ROW_H() - list_thumb_px()) / 2,
                            list_thumb_px(),
                            artdim(t),
                        );
                        let tcol = if now { t.acc } else { t.ink };
                        // Truncate against the space actually available (art at 80 → caret at 444).
                        // These two were drawn untruncated, so a long album name simply ran off the
                        // right edge of the panel.
                        let tst =
                            body_label(t, Family::Sans, Weight::SemiBold, crate::scale::ROW, tcol);
                        text::draw(
                            c,
                            f,
                            80.0 + thumb_dx() as f32,
                            (cy - 2) as f32,
                            &crate::widgets::fit(f, &al.name, &tst, 356.0 - thumb_dx() as f32),
                            &tst,
                        );
                        let sub = if al.year.is_empty() {
                            n_tracks(al.tracks)
                        } else {
                            format!("{} · {}", al.year, n_tracks(al.tracks))
                        };
                        let sst = body_label(t, Family::Sans, Weight::Regular, 15.0, t.dim);
                        text::draw(
                            c,
                            f,
                            80.0 + thumb_dx() as f32,
                            (cy + 16) as f32 + (crate::text::scaled(20.0) - 20.0).max(0.0).ceil(),
                            &crate::widgets::fit(f, &sub, &sst, 356.0 - thumb_dx() as f32),
                            &sst,
                        );
                        // Accordion caret (right): points down when open, right when closed.
                        let caret = if expanded { t.acc } else { t.faint };
                        icons::chevron(c, 452.0, cy as f32, 13.0, caret);
                        row_rule(c, t, y + ALBUM_ROW_H());
                        if sw.is_some() {
                            c.clear_offset_x();
                        }
                    }
                    AlbumsRow::Track { flat: fi, track } => {
                        let al = flat[fi];
                        if let Some(sgn) = al.track_list.get(track) {
                            let cy = y + ALBUM_CHILD_H / 2;
                            let sw = swipe_for(swipe, y, ALBUM_CHILD_H);
                            if let Some(dx) = sw {
                                swipe_reveal(c, t, f, y, ALBUM_CHILD_H, dx, SwipeIntent::Queue);
                            }
                            // subtle inset band so tracks read as children of the album above
                            fill_rect(c, 0, y, W as i32, ALBUM_CHILD_H, t.panel);
                            let num = format!("{}", track + 1);
                            text::draw(
                                c,
                                f,
                                84.0,
                                (cy + 4) as f32,
                                &num,
                                &lib_sty(t, Family::Mono, Weight::Regular, 12.0, t.faint, 0.0),
                            );
                            let cst = body_label(t, Family::Sans, Weight::Regular, 17.0, t.ink);
                            text::draw(
                                c,
                                f,
                                112.0,
                                (cy + 4) as f32,
                                &crate::widgets::fit(f, &sgn.title, &cst, 296.0),
                                &cst,
                            );
                            right(
                                c,
                                f,
                                452.0,
                                (cy + 4) as f32,
                                &sgn.dur,
                                &lib_sty(t, Family::Mono, Weight::Regular, 12.0, t.faint, 0.0),
                            );
                            row_rule(c, t, y + ALBUM_CHILD_H);
                            if sw.is_some() {
                                c.clear_offset_x();
                            }
                        }
                    }
                }
            }
            // PINNED: the artist of the top line of covers, in a band the grid scrolls under.
            if sort_now == ALBUM_PINNED {
                let band_y = top - hide;
                let under = layout.rows.iter().find_map(|(vy, row)| match row {
                    AlbumsRow::Tiles { flats, .. }
                        if top + vy - scroll_px + grid_row_h() > band_y + ALBUM_HDR_H + 40 =>
                    {
                        Some(flats[0])
                    }
                    _ => None,
                });
                if let Some(fi) = under {
                    fill_rect(c, 0, band_y, W as i32 - az_w(), ALBUM_HDR_H, t.bg);
                    let label = flat[fi].artist.to_uppercase();
                    let gst = lib_sty(t, Family::Mono, Weight::Regular, 13.0, t.dim, 0.16);
                    text::draw(
                        c,
                        f,
                        22.0,
                        (band_y + 20) as f32,
                        &crate::widgets::fit(f, &label, &gst, 436.0),
                        &gst,
                    );
                    row_rule(c, t, band_y + ALBUM_HDR_H - 1);
                }
            }
            c.clear_clip();
            draw_empty_note(c, t, f, top, tab, lib);
            scrollbar(
                c,
                t,
                top,
                LIST_BOTTOM,
                scroll_px,
                layout.content_h,
                sbar_active,
            );
        }
        Tab::Artists => {
            // From `list_top`, like every other tab: the hit test reads the same function. (This
            // was the band's return value + 8, which is the same number — until the band moves.)
            let top = list_top(Tab::Artists);
            let rh = line_h(Tab::Artists, lib);
            let per = per_line(Tab::Artists, lib);
            let view = view_of(lib, Tab::Artists);
            let first = ((scroll_px - hide) / rh) as usize;
            let mut y = top - hide - ((scroll_px - hide) % rh);
            c.set_clip_y(top - hide, LIST_BOTTOM);
            if view == LibView::Grid {
                let mut line = first;
                while y < LIST_BOTTOM && line * per < lib.artists.len() {
                    for col in 0..per {
                        let idx = line * per + col;
                        let Some(ar) = lib.artists.get(idx) else {
                            break;
                        };
                        let id = ar.album_ids.first().copied().unwrap_or(i64::MIN);
                        let art = ar.arts.first().map(String::as_str).unwrap_or(&ar.name);
                        grid_tile(
                            c,
                            t,
                            f,
                            lib,
                            col,
                            y,
                            id,
                            art,
                            &ar.name,
                            &n_albums(ar.albums),
                            idx == current,
                            false,
                        );
                    }
                    line += 1;
                    y += rh;
                }
            }
            for idx in first..lib.artists.len() {
                if y >= LIST_BOTTOM || view == LibView::Grid {
                    break;
                }
                let ar = &lib.artists[idx];
                let now = idx == current;
                let cy = y + rh / 2;
                if view == LibView::Compact {
                    compact_row(c, t, f, y, &ar.name, &n_albums(ar.albums), "", 400.0, now);
                    icons::shuffle(c, 434.0, cy as f32, 15.0, t.dim);
                    y += rh;
                    continue;
                }
                if now {
                    sel_mark(c, t, f, y, rh);
                }
                if let Some(photo) = lib.artist_photos.get(&ar.name) {
                    // A photo stands where the front cover would, in the same column as every
                    // other row's (centred in the stack's width it read as out of line, 11-23).
                    let s = list_thumb_px();
                    let x = 22;
                    if photo.w == s as usize {
                        art::draw_image(c, t, x, cy - s / 2, photo, artdim(t));
                    } else {
                        // Big view. Negative ids are never album ids.
                        let id = -1 - i64::from(art::name_key(&ar.name));
                        art::scaled_cached(c, t, x, cy - s / 2, id, photo, s, artdim(t));
                    }
                } else {
                    let arts: Vec<&str> = ar.arts.iter().map(|s| s.as_str()).collect();
                    art_stack(c, t, lib, 22, cy, &arts, &ar.album_ids);
                }
                let tcol = if now { t.acc } else { t.ink };
                // Text clears the cover stack: it is 22 + STACK_OFFSET + THUMB_PX wide.
                let tx = (22 + ART_STACK_W + thumb_dx() + 10) as f32;
                let tst = body_label(t, Family::Sans, Weight::SemiBold, crate::scale::ROW, tcol);
                text::draw(
                    c,
                    f,
                    tx,
                    (cy - 2) as f32,
                    &crate::widgets::fit(f, &ar.name, &tst, 402.0 - tx),
                    &tst,
                );
                let sub = format!("{} · {}", n_albums(ar.albums), n_tracks(ar.tracks));
                text::draw(
                    c,
                    f,
                    tx,
                    (cy + 16) as f32 + (crate::text::scaled(20.0) - 20.0).max(0.0).ceil(),
                    &sub,
                    &body_label(t, Family::Sans, Weight::Regular, 15.0, t.dim),
                );
                stroke_rect(c, 414, cy - 20, 40, 40, t.line, 1);
                icons::shuffle(c, 434.0, cy as f32, 15.0, t.dim);
                row_rule(c, t, y + rh);
                y += rh;
            }
            c.clear_clip();
            draw_empty_note(c, t, f, top, tab, lib);
            scrollbar(
                c,
                t,
                top,
                LIST_BOTTOM,
                scroll_px,
                content_h(tab, lib, album_sort, album_expanded),
                sbar_active,
            );
        }
        Tab::Playlists => {
            // From `list_top`, not from the band: the hit test reads the same function, so the
            // row you press is always the row that was drawn.
            let top = list_top(Tab::Playlists);
            let rh = line_h(Tab::Playlists, lib);
            let per = per_line(Tab::Playlists, lib);
            let first = ((scroll_px - hide) / rh) as usize;
            let mut y = top - hide - ((scroll_px - hide) % rh);
            c.set_clip_y(top - hide, LIST_BOTTOM);
            if per > 1 {
                let mut line = first;
                while y < LIST_BOTTOM && line * per < lib.playlists.len() {
                    for col in 0..per {
                        let idx = line * per + col;
                        let Some(pl) = lib.playlists.get(idx) else {
                            break;
                        };
                        grid_tile(
                            c,
                            t,
                            f,
                            lib,
                            col,
                            y,
                            pl.cover_album_id,
                            &pl.art,
                            &pl.name,
                            &n_tracks(pl.tracks),
                            idx == current,
                            false,
                        );
                        // A picture chosen for the playlist covers the album art the tile drew
                        // (11-17: the grid showed the first song's cover after a picture was picked).
                        if let Some(img) = lib.playlist_thumbs.get(&pl.id).filter(|i| i.w > 0) {
                            let tile = grid_tile_px() as usize;
                            let img = if img.w == tile && img.h == tile {
                                std::borrow::Cow::Borrowed(img)
                            } else {
                                std::borrow::Cow::Owned(img.scaled_to(tile, tile))
                            };
                            art::draw_image(c, t, grid_x(col), y + GRID_TILE_TOP, &img, 1.0);
                        }
                    }
                    line += 1;
                    y += rh;
                }
            }
            for idx in first..lib.playlists.len() {
                if y >= LIST_BOTTOM || per > 1 {
                    break;
                }
                let pl = &lib.playlists[idx];
                let now = idx == current;
                let cy = y + rh / 2;
                if now {
                    sel_mark(c, t, f, y, rh);
                }
                if pl.smart {
                    // SMART rows lead with the diamond in the accent (handoff 5g) instead of a
                    // cover: what they hold changes with the rules, and the mark is what says so.
                    fill_rect(c, 22, y + (rh - 48) / 2, 48, 48, t.panel);
                    icons::diamond(c, 46.0, cy as f32, 22.0, t.acc);
                } else {
                    playlist_thumb(
                        c,
                        t,
                        lib,
                        pl,
                        22,
                        y + (rh - list_thumb_px()) / 2,
                        list_thumb_px(),
                        artdim(t),
                    );
                }
                let tcol = if now { t.acc } else { t.ink };
                // An EDITED tag (handoff 5g) sits before the chevron on a list changed on the
                // player, and the name gives way to it.
                let tag_w = if pl.edited {
                    let tst = lib_sty(
                        t,
                        Family::Mono,
                        Weight::Regular,
                        crate::scale::CAPTION,
                        t.acc,
                        0.1,
                    );
                    right(
                        c,
                        f,
                        436.0,
                        (cy + 5) as f32,
                        crate::i18n::text("EDITED"),
                        &tst,
                    );
                    text::measure(f, crate::i18n::text("EDITED"), &tst) + 14.0
                } else {
                    0.0
                };
                let nst = body_label(t, Family::Sans, Weight::SemiBold, crate::scale::ROW, tcol);
                text::draw(
                    c,
                    f,
                    80.0 + thumb_dx() as f32,
                    (cy - 2) as f32,
                    &crate::widgets::fit(f, &pl.name, &nst, 356.0 - tag_w - thumb_dx() as f32),
                    &nst,
                );
                // No "· YOURS" suffix. It used to mark Cinder's own playlists so the edit bar's
                // absence on a Sony one did not read as a bug — but on a device where nearly every
                // playlist IS the owner's, it was a word repeated down the whole list to say
                // "normal". The distinction still lands where it matters: the page draws the edit
                // bar for `pl.user` and not otherwise, and a custom cover is Cinder-only.
                let sub = if pl.smart {
                    format!("{} \u{b7} {}", n_tracks(pl.tracks), pl.rules)
                } else {
                    n_tracks(pl.tracks)
                };
                let sst = body_label(t, Family::Sans, Weight::Regular, 15.0, t.dim);
                text::draw(
                    c,
                    f,
                    80.0 + thumb_dx() as f32,
                    (cy + 16) as f32 + (crate::text::scaled(20.0) - 20.0).max(0.0).ceil(),
                    &crate::widgets::fit(f, &sub, &sst, 356.0 - tag_w - thumb_dx() as f32),
                    &sst,
                );
                icons::chevron(c, 456.0, cy as f32, 14.0, t.faint);
                row_rule(c, t, y + rh);
                y += rh;
            }
            c.clear_clip();
            draw_empty_note(c, t, f, top, tab, lib);
            scrollbar(
                c,
                t,
                top,
                LIST_BOTTOM,
                scroll_px,
                content_h(tab, lib, album_sort, album_expanded),
                sbar_active,
            );
        }
    }
}

/// Album drill-in: art + title/artist header, a shuffle row, then the pixel-scrolled track
/// list. `track_idx` is the row playing, if one of this album's is; `scroll_px` the content
/// offset in px.
/// `cover` is the album's decoded art at exactly 96x96, or None to draw the gradient. The shell
/// loads it from the art cache when the drill-in opens — one image, not a map, because only one
/// album is ever open.
pub fn album_view(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    album: &crate::model::AlbumRow,
    track_idx: Option<usize>,
    scroll_px: i32,
    cover: Option<&crate::art::Image>,
    swipe: Option<SwipeRow>,
    sbar_active: bool,
    // The album's rating (`Library::album_rating`), drawn in the header's right slot (handoff 5h).
    rating: Option<u8>,
    // Settings ▸ Delete music: DELETE in the header's right slot, the rating moved left of it.
    delete: bool,
) {
    let scroll_px = scroll_px.clamp(0, album_max_scroll_px(album));
    c.fill(t.bg);
    // back chevron + ALBUM eyebrow
    icons::back(c, 30.0, 62.0, 20.0, t.dim);
    text::draw(
        c,
        f,
        50.0,
        66.0,
        crate::i18n::text("ALBUM"),
        &lib_sty(t, Family::Mono, Weight::Regular, 11.0, t.faint, 0.2),
    );
    // THE RIGHT SLOT: the album's rating, when any of its tracks is rated. A readout, not a
    // control — it is the mean of the track ratings, which are set on Track information — so it
    // is drawn in `dim`, not the accent. An unrated album shows nothing rather than five hollow
    // stars claiming a verdict nobody gave.
    let mut rating_x = RATING_SLOT_X;
    if delete {
        // The same words and style as `chrome::header_action`, so `header_action_hit` is its target.
        let st = lib_sty(
            t,
            Family::Mono,
            Weight::Regular,
            crate::scale::CAPTION,
            t.acc,
            0.14,
        );
        let label = crate::i18n::text("DELETE");
        let w = text::measure(f, label, &st);
        text::draw(c, f, 458.0 - w, 65.0, label, &st);
        rating_x = crate::chrome::HEADER_ACTION_X - 16 - 5 * 17;
    }
    if let Some(r) = rating {
        crate::kit::stars(c, t, rating_x, 62, 14, 17, r, false);
    }
    // art block + title/artist/meta
    match cover {
        Some(img) if img.w == COVER_PX as usize && img.h == COVER_PX as usize => {
            art::draw_image(c, t, 22, 82, img, artdim(t))
        }
        _ => art::block_cached(c, t, 22, 82, COVER_PX, COVER_PX, &album.art, artdim(t)),
    }
    // A title too long for one line gets two, a size smaller, and the lines under it move down
    // (it was cut after about 20 characters, and Big view made that most album names).
    let room = (W as f32) - 150.0;
    let tst = lib_sty(t, Family::Sans, Weight::ExtraBold, 24.0, t.ink, -0.01);
    let st2 = lib_sty(t, Family::Sans, Weight::ExtraBold, 20.0, t.ink, -0.01);
    let artist_y = if text::measure(f, &album.name, &tst) <= room {
        text::draw(c, f, 132.0, 110.0, &album.name, &tst);
        134.0
    } else if text::measure(f, &album.name, &st2) <= room {
        text::draw(c, f, 132.0, 110.0, &album.name, &st2);
        134.0
    } else {
        crate::widgets::draw_wrap2(c, f, 132.0, 102.0, &album.name, &st2, 132.0 + room, 24.0);
        102.0 + text::scaled(24.0) + text::scaled(22.0)
    };
    // Fitted like the title above it. It was drawn raw, and a long artist credit (an orchestra and
    // its conductor, a "feat." list) ran off the panel (`tests/ui_overflow.rs`, hostile library).
    let ast = lib_sty(t, Family::Sans, Weight::Regular, 15.0, t.dim, 0.0);
    text::draw(
        c,
        f,
        132.0,
        artist_y,
        &crate::widgets::fit(f, &album.artist, &ast, (W as f32) - 150.0),
        &ast,
    );
    // A CUE album counts the sheet's tracks, which is what it lists, not its one file.
    let n = if album.cue.is_empty() {
        album.tracks
    } else {
        album.cue.len() as u32
    };
    // The album's length, when every track's is known (and every track is loaded).
    let total = if album.cue.is_empty() {
        (album.track_list.len() == n as usize)
            .then(|| total_secs(album.track_list.iter().map(|s| s.dur.as_str())))
            .flatten()
    } else {
        total_secs(album.cue.iter().map(|c| c.dur.as_str()))
    };
    let mut meta = n_tracks(n).to_uppercase();
    if !album.year.is_empty() {
        meta = format!("{} · {}", album.year, meta);
    }
    if let Some(secs) = total {
        meta = format!("{} · {}", meta, fmt_total(secs).to_uppercase());
    }
    let mst = lib_sty(t, Family::Mono, Weight::Regular, 12.0, t.faint, 0.1);
    text::draw(
        c,
        f,
        132.0,
        artist_y + 22.0_f32.max(text::scaled(20.0)),
        &crate::widgets::fit(f, &meta, &mst, (W as f32) - 150.0),
        &mst,
    );

    band_in(
        c,
        t,
        f,
        album_play_band(),
        icons::note, // not shuffle: the Shuffle button is right beside it
        crate::i18n::text("Play album"),
        crate::i18n::text("In order · then shuffle"),
    );
    side_button(c, t, album_shuffle_button(), icons::shuffle);
    side_button(c, t, album_add_button(), icons::plus);
    let top = album_tracks_top();
    let rh = ALBUM_TRACK_RH();
    let total = album.rows();
    let first = (scroll_px / rh) as usize;
    let mut y = top - (scroll_px % rh);
    c.set_clip_y(top, LIST_BOTTOM);
    for idx in first..total {
        if y >= LIST_BOTTOM {
            break;
        }
        // A CUE track is drawn as a track: its own title and length, from the sheet.
        let (title, dur) = match album.cue.get(idx) {
            Some(cr) => (cr.title.as_str(), cr.dur.as_str()),
            None => {
                let s = &album.track_list[idx];
                (s.title.as_str(), s.dur.as_str())
            }
        };
        let now = Some(idx) == track_idx;
        let cy = y + rh / 2;
        let sw = swipe_for(swipe, y, rh);
        if let Some(dx) = sw {
            swipe_reveal(c, t, f, y, rh, dx, SwipeIntent::Queue);
        }
        if now {
            sel_mark(c, t, f, y, rh);
        }
        // track number
        let num = format!("{}", idx + 1);
        text::draw(
            c,
            f,
            28.0,
            (cy + 4) as f32,
            &num,
            &lib_sty(
                t,
                Family::Mono,
                Weight::Regular,
                13.0,
                if now { t.acc } else { t.faint },
                0.0,
            ),
        );
        let tcol = if now { t.acc } else { t.ink };
        let tst = body_label(t, Family::Sans, Weight::SemiBold, crate::scale::ROW, tcol);
        text::draw(
            c,
            f,
            56.0,
            (cy - 2) as f32,
            &crate::widgets::fit(f, title, &tst, 320.0),
            &tst,
        );
        if now {
            playing_mark(c, t, 386, cy);
        }
        right(
            c,
            f,
            452.0,
            (cy + 4) as f32,
            dur,
            &lib_sty(t, Family::Mono, Weight::Regular, 13.0, t.faint, 0.0),
        );
        row_rule(c, t, y + rh);
        if sw.is_some() {
            c.clear_offset_x();
        }
        y += rh;
    }
    c.clear_clip();
    scrollbar(
        c,
        t,
        top,
        LIST_BOTTOM,
        scroll_px,
        total as i32 * rh,
        sbar_active,
    );
}

/// Where the header's rating starts: five 17 px steps ending at the 458 px right margin.
pub const RATING_SLOT_X: i32 = 458 - 5 * 17;

// ── Artist drill-in ───────────────────────────────────────────────────────────────────────────
// Every artist gets a real page: their albums (with the same decoded covers the Albums tab draws)
// then every one of their tracks, over one scroll. This used to be a static mock wired to
// `data::ARTIST_*` — three hard-coded albums and five hard-coded songs, the same ones whichever
// artist you were looking at — and nothing pushed it, so it was only ever reachable from the host
// preview.

/// The "Shuffle artist" band sits under the name/stats block.
pub const ARTIST_BAND_Y: i32 = 134;

/// Top of the artist page's scrolling content — derived from the band, like `list_top`.
pub fn artist_content_top() -> i32 {
    let (_, by, _, bh) = shuffle_band_rect(ARTIST_BAND_Y);
    by + bh + 8
}

/// The artist page's "Shuffle artist" band, and beside it the Random album button (one of their
/// albums, picked at random, played in order). With one album there is nothing to pick from, so
/// there is no button and the band takes the whole line instead of leaving a gap.
/// The artist page's band line: `(band, random album, add)`. Random album only with two or more
/// albums; the add button (all the artist's tracks to the end of Up Next) always.
pub fn artist_band(albums: usize) -> (Rect, Option<Rect>, Rect) {
    if albums > 1 {
        let (band, side, add) = band_side_add(ARTIST_BAND_Y);
        (band, Some(side), add)
    } else {
        let (band, add) = band_and_side(ARTIST_BAND_Y);
        (band, None, add)
    }
}

/// True if `(x, y)` is on the artist page's add button.
pub fn hit_artist_add(x: i32, y: i32, albums: usize) -> bool {
    inside(artist_band(albums).2, x, y)
}

/// True if `(x, y)` is inside the artist page's "Shuffle artist" band.
pub fn hit_artist_shuffle_band(x: i32, y: i32, albums: usize) -> bool {
    inside(artist_band(albums).0, x, y)
}

/// True if `(x, y)` is on the artist page's Random album button.
pub fn hit_artist_random_album(x: i32, y: i32, albums: usize) -> bool {
    artist_band(albums).1.is_some_and(|r| inside(r, x, y))
}

pub const ARTIST_SEC_H: i32 = 36; // "ALBUMS · n" / "MOST PLAYED" section header
/// The "SONGS · n" header is a control since 2026-10-04 (it shows and hides the full list), so it
/// gets a touch target rather than a caption's height.
pub const ARTIST_SONGS_H: i32 = 48;
/// How many most-played tracks the artist page lists (handoff 5m: "then the 3 most played").
pub const ARTIST_TOP_N: usize = 3;
#[allow(non_snake_case)]
pub fn ARTIST_ALBUM_RH() -> i32 {
    crate::scale::GROUP_ROW_H()
}

#[allow(non_snake_case)]
pub fn ARTIST_TRACK_RH() -> i32 {
    crate::scale::TRACK_ROW_H()
}

/// One row of the artist page's scrolling content.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ArtistRowKind {
    AlbumsSection,
    /// Index into [`ArtistPage::albums`].
    Album(usize),
    TopSection,
    /// One of the most played, as an index into [`ArtistPage::tracks`] — so tapping it plays the
    /// artist's list from that track, exactly as tapping the same song in SONGS does.
    Top(usize),
    SongsSection,
    /// Index into [`ArtistPage::tracks`].
    Song(usize),
}

impl ArtistRowKind {
    fn h(self) -> i32 {
        match self {
            ArtistRowKind::TopSection => ARTIST_SEC_H,
            // Both headers are controls (sort, show/hide), so both get a touch target.
            ArtistRowKind::AlbumsSection | ArtistRowKind::SongsSection => ARTIST_SONGS_H,
            ArtistRowKind::Album(_) => ARTIST_ALBUM_RH(),
            ArtistRowKind::Song(_) | ArtistRowKind::Top(_) => ARTIST_TRACK_RH(),
        }
    }
}

/// Everything one artist's page shows, resolved from the library once when the page opens.
/// Borrows the library — this is a view, not a copy: an artist with 300 tracks would otherwise
/// clone 300 rows on every frame.
/// One track on an artist page, with the album it came from. The album name is carried separately
/// rather than read off `SongRow::art`: that field is an ART SEED, which equals the album name on
/// device but is a gradient key in the sample data — a subtitle that is right only on hardware is
/// a subtitle nobody can check.
pub struct ArtistTrack<'a> {
    pub song: &'a crate::model::SongRow,
    pub album: &'a str,
}

pub struct ArtistPage<'a> {
    pub name: &'a str,
    /// `(index into `Library::albums_flat()`, the album)` — the flat index is what the Album
    /// drill-in screen takes, so tapping an album here opens the same page the Albums tab does.
    pub albums: Vec<(usize, &'a crate::model::AlbumRow)>,
    pub tracks: Vec<ArtistTrack<'a>>,
    /// The most played of `tracks` (indices into it), most first, at most [`ARTIST_TOP_N`]. Empty
    /// until something by this artist has been played — a "most played" of unplayed songs would be
    /// a list in title order wearing the wrong heading.
    pub top: Vec<usize>,
    /// `(content-space y, row)` in draw order. ONE list, shared by the renderer and the hit test.
    pub rows: Vec<(i32, ArtistRowKind)>,
    pub content_h: i32,
    /// Whether the full SONGS list is drawn under its header. Closed when the page opens (owner's
    /// call, 2026-10-04: an artist with 300 tracks was 300 rows under three albums), and always
    /// open for an artist with no album rows, where the songs are the whole page.
    pub songs_open: bool,
    /// Index into [`ARTIST_SORTS`].
    pub sort: usize,
}

/// The artist page's album orders, as its ALBUMS header shows them (tap to cycle). Saved as the
/// index (`lib_place=`'s fourth field).
pub const ARTIST_SORTS: [&str; 3] = ["A–Z", "NEWEST", "OLDEST"];

/// Resolve an artist's page out of the library, by name.
///
/// Albums come from `album_groups`, which cinder-ffi groups by ALBUM ARTIST — the same key the
/// Artists tab is built from, so the two always agree. They are in the `sort` order of
/// [`ARTIST_SORTS`] (A–Z by default). Tracks are the albums' track lists in that order; if the artist has no albums at all
/// (tracks with no album row behind them), it falls back to matching the Songs list on artist
/// name, so a page is never empty when the tab said it has tracks.
pub fn artist_page<'a>(
    lib: &'a Library,
    name: &'a str,
    songs_open: bool,
    sort: usize,
) -> ArtistPage<'a> {
    let mut albums: Vec<(usize, &crate::model::AlbumRow)> = Vec::new();
    let mut flat = 0usize;
    for g in &lib.album_groups {
        for al in &g.albums {
            if g.artist == name {
                albums.push((flat, al));
            }
            flat += 1;
        }
    }
    // ARTIST_SORTS: A–Z by title (the default, issue #61), or by year either way. Ties and
    // undated albums go by title, and an undated album sorts after every dated one.
    let year = |a: &crate::model::AlbumRow| a.year.trim().parse::<i32>().ok();
    let by_name = |a: &crate::model::AlbumRow, b: &crate::model::AlbumRow| {
        crate::collate::cmp(&a.name, &b.name)
    };
    albums.sort_by(|(_, a), (_, b)| {
        let (ya, yb) = (year(a), year(b));
        let dated = ya.is_none().cmp(&yb.is_none());
        match sort {
            1 => dated.then(yb.cmp(&ya)),
            2 => dated.then(ya.cmp(&yb)),
            _ => std::cmp::Ordering::Equal,
        }
        .then_with(|| by_name(a, b))
    });
    let mut tracks: Vec<ArtistTrack> = albums
        .iter()
        .flat_map(|(_, al)| {
            al.track_list.iter().map(|s| ArtistTrack {
                song: s,
                album: &al.name,
            })
        })
        .collect();
    if tracks.is_empty() {
        tracks = lib
            .songs
            .iter()
            .filter(|s| s.artist == name)
            .map(|s| ArtistTrack { song: s, album: "" })
            .collect();
    }

    // The most played: by count, then the more recent, then the page's own order. Only tracks with
    // a play count are candidates.
    let mut top: Vec<usize> = (0..tracks.len())
        .filter(|&i| lib.stat(tracks[i].song.object_id).plays > 0)
        .collect();
    top.sort_by(|&a, &b| {
        let (sa, sb) = (
            lib.stat(tracks[a].song.object_id),
            lib.stat(tracks[b].song.object_id),
        );
        sb.plays
            .cmp(&sa.plays)
            .then_with(|| sb.last_played.cmp(&sa.last_played))
            .then_with(|| a.cmp(&b))
    });
    top.truncate(ARTIST_TOP_N);

    let mut rows: Vec<(i32, ArtistRowKind)> = Vec::new();
    let mut y = 0;
    if !albums.is_empty() {
        rows.push((y, ArtistRowKind::AlbumsSection));
        y += ArtistRowKind::AlbumsSection.h();
        for i in 0..albums.len() {
            rows.push((y, ArtistRowKind::Album(i)));
            y += ARTIST_ALBUM_RH();
        }
    }
    if !top.is_empty() {
        rows.push((y, ArtistRowKind::TopSection));
        y += ARTIST_SEC_H;
        for &i in &top {
            rows.push((y, ArtistRowKind::Top(i)));
            y += ARTIST_TRACK_RH();
        }
    }
    let songs_open = songs_open || albums.is_empty();
    if !tracks.is_empty() {
        rows.push((y, ArtistRowKind::SongsSection));
        y += ARTIST_SONGS_H;
        if songs_open {
            for i in 0..tracks.len() {
                rows.push((y, ArtistRowKind::Song(i)));
                y += ARTIST_TRACK_RH();
            }
        }
    }
    ArtistPage {
        name,
        albums,
        tracks,
        top,
        rows,
        content_h: y + 8,
        songs_open,
        sort: sort.min(ARTIST_SORTS.len() - 1),
    }
}

/// Visible height of the artist page's scrolling content.
pub fn artist_view_h() -> i32 {
    LIST_BOTTOM - artist_content_top()
}

/// Largest useful scroll offset for an artist page.
pub fn artist_max_scroll_px(page: &ArtistPage) -> i32 {
    (page.content_h - artist_view_h()).max(0)
}

/// What sits under a tap on the artist page's scrolling content.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ArtistHit {
    /// Open this album's drill-in (index into `Library::albums_flat()`).
    Album(usize),
    /// Play this track (index into [`ArtistPage::tracks`]).
    Track(usize),
    /// The "SONGS · n" header: show or hide the full list.
    ToggleSongs,
    /// The "ALBUMS · n" header: the next album order.
    CycleSort,
}

/// Which artist-page row is under touch-`y`? Reads the SAME `page.rows` the renderer draws, so a
/// tap cannot land on a row other than the one under the finger.
pub fn artist_hit(page: &ArtistPage, scroll_px: i32, y: i32) -> Option<ArtistHit> {
    let top = artist_content_top();
    if y < top || y >= LIST_BOTTOM {
        return None;
    }
    let cy = y - top + scroll_px.max(0);
    page.rows
        .iter()
        .find(|(vy, r)| (*vy..*vy + r.h()).contains(&cy))
        .and_then(|(_, r)| match *r {
            ArtistRowKind::Album(i) => page.albums.get(i).map(|(flat, _)| ArtistHit::Album(*flat)),
            ArtistRowKind::Song(i) | ArtistRowKind::Top(i) => Some(ArtistHit::Track(i)),
            // Not a control where there is nothing to fold away (see `ArtistPage::songs_open`).
            ArtistRowKind::SongsSection if !page.albums.is_empty() => Some(ArtistHit::ToggleSongs),
            ArtistRowKind::AlbumsSection if page.albums.len() > 1 => Some(ArtistHit::CycleSort),
            _ => None,
        })
}

/// Artist drill-in page: fixed header (name, stats, shuffle band), then a scrolling list of the
/// artist's albums and all of their tracks.
///
/// The albums are LIST ROWS with 48px covers rather than a poster grid on purpose: the on-device
/// art cache holds one pre-scaled size (48px, because decoding a 1425x1425 embedded JPEG costs
/// 365 ms), so a grid of big tiles would be a grid of gradient fallbacks — exactly the thing that
/// made the Artists tab look wrong in the first place.
#[allow(clippy::too_many_arguments)]
pub fn artist_view(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    lib: &Library,
    page: &ArtistPage,
    scroll_px: i32,
    sel: usize,
    swipe: Option<SwipeRow>,
    sbar_active: bool,
) {
    let scroll_px = scroll_px.clamp(0, artist_max_scroll_px(page));
    c.fill(t.bg);
    icons::back(c, 30.0, 62.0, 20.0, t.dim);
    text::draw(
        c,
        f,
        50.0,
        66.0,
        crate::i18n::text("ARTIST"),
        &lib_sty(t, Family::Mono, Weight::Regular, 11.0, t.faint, 0.2),
    );

    let nst = lib_sty(t, Family::Sans, Weight::ExtraBold, 28.0, t.ink, -0.01);
    let name = crate::widgets::fit(f, page.name, &nst, W as f32 - 44.0);
    text::draw(c, f, 22.0, 104.0, &name, &nst);
    let stats = format!(
        "{} · {}",
        n_albums(page.albums.len() as u32),
        n_tracks(page.tracks.len() as u32)
    )
    .to_uppercase();
    text::draw(
        c,
        f,
        22.0,
        126.0,
        &stats,
        &lib_sty(t, Family::Mono, Weight::Regular, 12.0, t.dim, 0.1),
    );
    band_in(
        c,
        t,
        f,
        artist_band(page.albums.len()).0,
        icons::shuffle,
        crate::i18n::text("Shuffle artist"),
        &crate::ui_format!("All {} tracks · random order", page.tracks.len()),
    );
    let (_, dice, add) = artist_band(page.albums.len());
    if let Some(r) = dice {
        side_button(c, t, r, icons::dice);
    }
    side_button(c, t, add, icons::plus);

    let top = artist_content_top();
    c.set_clip_y(top, LIST_BOTTOM);
    for (vy, row) in &page.rows {
        let y = top + *vy - scroll_px;
        let h = row.h();
        if y + h <= top {
            continue;
        }
        if y >= LIST_BOTTOM {
            break;
        }
        match *row {
            ArtistRowKind::AlbumsSection => {
                text::draw(
                    c,
                    f,
                    22.0,
                    (y + 30) as f32,
                    &crate::ui_format!("ALBUMS · {}", page.albums.len()),
                    &lib_sty(t, Family::Mono, Weight::Regular, 11.0, t.faint, 0.18),
                );
                // The order, in words, where SONGS says SHOW ALL: a tap moves to the next one.
                if page.albums.len() > 1 {
                    let word = crate::i18n::text(ARTIST_SORTS[page.sort]);
                    let act = lib_sty(t, Family::Mono, Weight::Regular, 11.0, t.acc, 0.18);
                    let w = text::measure(f, word, &act);
                    text::draw(c, f, W as f32 - 22.0 - w, (y + 30) as f32, word, &act);
                }
            }
            ArtistRowKind::SongsSection => {
                let cap = lib_sty(t, Family::Mono, Weight::Regular, 11.0, t.faint, 0.18);
                text::draw(
                    c,
                    f,
                    22.0,
                    (y + 30) as f32,
                    &crate::ui_format!("SONGS · {}", page.tracks.len()),
                    &cap,
                );
                if !page.albums.is_empty() {
                    // Words, not a chevron glyph: the label says what a tap will do.
                    let word = if page.songs_open {
                        crate::i18n::text("HIDE")
                    } else {
                        crate::i18n::text("SHOW ALL")
                    };
                    let act = lib_sty(t, Family::Mono, Weight::Regular, 11.0, t.acc, 0.18);
                    let w = text::measure(f, word, &act);
                    text::draw(c, f, W as f32 - 22.0 - w, (y + 30) as f32, word, &act);
                }
            }
            ArtistRowKind::TopSection => {
                text::draw(
                    c,
                    f,
                    22.0,
                    (y + 24) as f32,
                    crate::i18n::text("MOST PLAYED"),
                    &lib_sty(t, Family::Mono, Weight::Regular, 11.0, t.faint, 0.18),
                );
            }
            ArtistRowKind::Top(i) => {
                let Some(tr) = page.tracks.get(i) else {
                    continue;
                };
                let cy = y + ARTIST_TRACK_RH() / 2;
                let sw = swipe_for(swipe, y, ARTIST_TRACK_RH());
                if let Some(dx) = sw {
                    swipe_reveal(c, t, f, y, ARTIST_TRACK_RH(), dx, SwipeIntent::Queue);
                }
                let tst = body_label(t, Family::Sans, Weight::SemiBold, crate::scale::ROW, t.ink);
                text::draw(
                    c,
                    f,
                    58.0,
                    (cy - 2) as f32,
                    &crate::widgets::fit(f, &tr.song.title, &tst, 300.0),
                    &tst,
                );
                let ast = body_label(t, Family::Sans, Weight::Regular, 14.0, t.dim);
                text::draw(
                    c,
                    f,
                    58.0,
                    (cy + 16) as f32 + (crate::text::scaled(20.0) - 20.0).max(0.0).ceil(),
                    &crate::widgets::fit(f, tr.album, &ast, 300.0),
                    &ast,
                );
                // The count is the reason the row is here, so it takes the place of the duration.
                let plays = lib.stat(tr.song.object_id).plays;
                let n = if plays == 1 {
                    crate::i18n::text("1 PLAY").to_string()
                } else {
                    crate::ui_format!("{plays} PLAYS", plays = plays)
                };
                right(
                    c,
                    f,
                    452.0,
                    (cy + 4) as f32,
                    &n,
                    &lib_sty(t, Family::Mono, Weight::Regular, 12.0, t.faint, 0.06),
                );
                row_rule(c, t, y + ARTIST_TRACK_RH());
                if sw.is_some() {
                    c.clear_offset_x();
                }
            }
            ArtistRowKind::Album(i) => {
                let Some((_, al)) = page.albums.get(i) else {
                    continue;
                };
                let cy = y + ARTIST_ALBUM_RH() / 2;
                let sw = swipe_for(swipe, y, ARTIST_ALBUM_RH());
                if let Some(dx) = sw {
                    swipe_reveal(c, t, f, y, ARTIST_ALBUM_RH(), dx, SwipeIntent::Queue);
                }
                thumb(
                    c,
                    t,
                    lib,
                    al.album_id,
                    &al.art,
                    22,
                    y + (ARTIST_ALBUM_RH() - list_thumb_px()) / 2,
                    list_thumb_px(),
                    artdim(t),
                );
                let tst = body_label(t, Family::Sans, Weight::SemiBold, crate::scale::ROW, t.ink);
                text::draw(
                    c,
                    f,
                    80.0 + thumb_dx() as f32,
                    (cy - 2) as f32,
                    &crate::widgets::fit(f, &al.name, &tst, 340.0 - thumb_dx() as f32),
                    &tst,
                );
                let sub = if al.year.is_empty() {
                    n_tracks(al.tracks)
                } else {
                    format!("{} · {}", al.year, n_tracks(al.tracks))
                };
                // The album's rating (handoff 5m: "albums … with their ratings") on the second
                // line, right-aligned before the chevron, so the name keeps the whole first line.
                let rating = lib.album_rating(al);
                let sub_w = if rating.is_some() { 250.0 } else { 340.0 };
                let sst = body_label(t, Family::Sans, Weight::Regular, 15.0, t.dim);
                text::draw(
                    c,
                    f,
                    80.0 + thumb_dx() as f32,
                    (cy + 16) as f32 + (crate::text::scaled(20.0) - 20.0).max(0.0).ceil(),
                    &crate::widgets::fit(f, &sub, &sst, sub_w - thumb_dx() as f32),
                    &sst,
                );
                if let Some(r) = rating {
                    crate::kit::stars(c, t, 436 - 5 * 14, cy + 11, 12, 14, r, false);
                }
                icons::chevron(c, 452.0, cy as f32, 13.0, t.faint);
                row_rule(c, t, y + ARTIST_ALBUM_RH());
                if sw.is_some() {
                    c.clear_offset_x();
                }
            }
            ArtistRowKind::Song(i) => {
                let Some(tr) = page.tracks.get(i) else {
                    continue;
                };
                let sgn = tr.song;
                let now = i == sel;
                let cy = y + ARTIST_TRACK_RH() / 2;
                let sw = swipe_for(swipe, y, ARTIST_TRACK_RH());
                if let Some(dx) = sw {
                    swipe_reveal(c, t, f, y, ARTIST_TRACK_RH(), dx, SwipeIntent::Queue);
                }
                if now {
                    sel_mark(c, t, f, y, ARTIST_TRACK_RH());
                }
                text::draw(
                    c,
                    f,
                    26.0,
                    (cy + 4) as f32,
                    &format!("{}", i + 1),
                    &lib_sty(
                        t,
                        Family::Mono,
                        Weight::Regular,
                        12.0,
                        if now { t.acc } else { t.faint },
                        0.0,
                    ),
                );
                let tcol = if now { t.acc } else { t.ink };
                let tst = body_label(t, Family::Sans, Weight::SemiBold, crate::scale::ROW, tcol);
                text::draw(
                    c,
                    f,
                    58.0,
                    (cy - 2) as f32,
                    &crate::widgets::fit(f, &sgn.title, &tst, 300.0),
                    &tst,
                );
                let ast = body_label(t, Family::Sans, Weight::Regular, 14.0, t.dim);
                text::draw(
                    c,
                    f,
                    58.0,
                    (cy + 16) as f32 + (crate::text::scaled(20.0) - 20.0).max(0.0).ceil(),
                    &crate::widgets::fit(f, tr.album, &ast, 300.0),
                    &ast,
                );
                right(
                    c,
                    f,
                    452.0,
                    (cy + 4) as f32,
                    &sgn.dur,
                    &lib_sty(t, Family::Mono, Weight::Regular, 12.0, t.faint, 0.0),
                );
                row_rule(c, t, y + ARTIST_TRACK_RH());
                if sw.is_some() {
                    c.clear_offset_x();
                }
            }
        }
    }
    c.clear_clip();
    scrollbar(
        c,
        t,
        top,
        LIST_BOTTOM,
        scroll_px,
        page.content_h,
        sbar_active,
    );
}

// ── Playlist drill-in ────────────────────────────────────────────────────────────────────────
// The same shape as the artist page, minus the albums section: a playlist is one ordered list of
// tracks, so there is nothing to group. It reads `PlaylistRow::track_list`, resolved once at
// library build, so no frame here touches the DB.

/// The "Shuffle playlist" band. Sits higher than the artist page's because there is no
/// albums/tracks stat pair above it, just the one count.
pub const PLAYLIST_BAND_Y: i32 = 134;

/// The playlist page's COVER: `(x, y, w, h)`.
///
/// 64 px, not the album page's 96. The album page has nothing between its cover and the list, so a
/// 96 px block at y=82 has room to breathe; this page's band starts at y=150, and `PLAYLIST_BAND_Y`
/// is the one number the edit bar, `playlist_content_top` and the whole panel-overflow matrix all
/// derive from. A cover that pushed the band down would move every one of them to buy 32 px.
///
/// TAPPING IT is how a cover gets chosen, on a user playlist. There is no file browser on this
/// device and no room for a fourth button in the edit bar (three at 140 px already fill the width),
/// and tapping the artwork to change it is what every phone does.
pub const PLAYLIST_COVER: (i32, i32, i32, i32) = (22, 74, 64, 64);

/// Is `(x, y)` on the playlist page's cover? Only a playlist Cinder OWNS can carry one — Sony's
/// live in a database this app must not write — so the tap is refused on the others rather than
/// opening a picker whose result could not be saved.
pub fn hit_playlist_cover(pl: &crate::model::PlaylistRow, x: i32, y: i32) -> bool {
    let (cx, cy, cw, ch) = PLAYLIST_COVER;
    pl.user && (cx..cx + cw).contains(&x) && (cy..cy + ch).contains(&y)
}
#[allow(non_snake_case)]
pub fn PLAYLIST_TRACK_RH() -> i32 {
    ARTIST_TRACK_RH()
}

/// Top of the member list. A user playlist gives up 56 px of it to the edit bar; a Sony one has
/// no bar and keeps the space. Both the renderer and the hit test read this, so they cannot drift.
pub fn playlist_content_top(pl: &crate::model::PlaylistRow) -> i32 {
    let (_, by, _, bh) = shuffle_band_rect(PLAYLIST_BAND_Y);
    by + bh + 8 + if pl.user { PLAYLIST_ACTIONS_H } else { 0 }
}

/// The playlist page's band is SPLIT: PLAY on the left, SHUFFLE on the right.
///
/// It used to be a single "Shuffle playlist" band, which left the page with no way to play a
/// curated list in the order it was curated in — the one thing a playlist is for. Reported
/// 2026-08-23: "no way to press normal non shuffled play on a playlist". Split rather than
/// stacked so nothing below the band moves: `playlist_content_top`, the edit bar and the whole
/// overflow test matrix all derive from this one rect.
///
/// The play half is the wider one. It is the ordinary action, and shuffle already has a band of
/// its own on the Playlists tab.
const PLAYLIST_PLAY_FRAC: i32 = 62; // percent of the band width given to PLAY

pub fn playlist_play_band() -> (i32, i32, i32, i32) {
    let (bx, by, bw, bh) = shuffle_band_rect(PLAYLIST_BAND_Y);
    (bx, by, bw * PLAYLIST_PLAY_FRAC / 100, bh)
}

pub fn playlist_shuffle_band() -> (i32, i32, i32, i32) {
    let (bx, by, bw, bh) = shuffle_band_rect(PLAYLIST_BAND_Y);
    let pw = bw * PLAYLIST_PLAY_FRAC / 100;
    (bx + pw, by, bw - pw, bh)
}

/// True if `(x, y)` is on the PLAY half of the playlist band.
pub fn hit_playlist_play_band(x: i32, y: i32) -> bool {
    let (bx, by, bw, bh) = playlist_play_band();
    (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y)
}

/// True if `(x, y)` is on the SHUFFLE half of the playlist band.
pub fn hit_playlist_shuffle_band(x: i32, y: i32) -> bool {
    let (bx, by, bw, bh) = playlist_shuffle_band();
    (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y)
}

/// Draw the split PLAY | SHUFFLE band. One accent rect, a divider, and two labelled halves —
/// so the control reads as one band with two verbs rather than two stacked accent blocks (the
/// same reason `new_playlist_row` is outlined rather than filled).
fn playlist_band(c: &mut Canvas, t: &Theme, f: &FontSet, tracks: usize) {
    let (px, py, pw, ph) = playlist_play_band();
    let (sx, _, sw, _) = playlist_shuffle_band();
    fill_rect(c, px, py, pw + sw, ph, t.acc);
    // Divider: the two halves are one filled rect, so without this there is nothing telling the
    // finger where one verb ends and the other begins.
    fill_rect(c, sx, py + 10, 1, ph - 20, t.acc_ink);

    let cy = py + ph / 2;
    let lst = lib_sty(t, Family::Sans, Weight::Bold, 18.0, t.acc_ink, 0.0);
    let sst = lib_sty(t, Family::Mono, Weight::Regular, 11.0, t.acc_ink, 0.06);
    // PLAY half: the play glyph leads, the way the album page's band does.
    icons::play(c, (px + 20) as f32, cy as f32, 18.0, t.acc_ink);
    let lw = (pw - 52) as f32;
    text::draw(
        c,
        f,
        (px + 42) as f32,
        (cy - 4) as f32,
        &crate::widgets::fit(f, crate::i18n::text("Play"), &lst, lw),
        &lst,
    );
    text::draw(
        c,
        f,
        (px + 42) as f32,
        (cy + 14) as f32,
        &crate::widgets::fit(
            f,
            &if tracks == 1 {
                crate::ui_format!("{} TRACK · IN ORDER", tracks)
            } else {
                crate::ui_format!("{} TRACKS · IN ORDER", tracks)
            },
            &sst,
            lw,
        ),
        &sst,
    );
    // SHUFFLE half.
    icons::shuffle(c, (sx + 20) as f32, cy as f32, 18.0, t.acc_ink);
    let sw_txt = (sw - 46) as f32;
    text::draw(
        c,
        f,
        (sx + 38) as f32,
        (cy - 4) as f32,
        &crate::widgets::fit(f, crate::i18n::text("Shuffle"), &lst, sw_txt),
        &lst,
    );
    text::draw(
        c,
        f,
        (sx + 38) as f32,
        (cy + 14) as f32,
        &crate::widgets::fit(f, crate::i18n::text("RANDOM"), &sst, sw_txt),
        &sst,
    );
}

pub fn playlist_view_h(pl: &crate::model::PlaylistRow) -> i32 {
    LIST_BOTTOM - playlist_content_top(pl)
}

pub fn playlist_content_h(pl: &crate::model::PlaylistRow) -> i32 {
    pl.track_list.len() as i32 * PLAYLIST_TRACK_RH() + 8
}

pub fn playlist_max_scroll_px(pl: &crate::model::PlaylistRow) -> i32 {
    (playlist_content_h(pl) - playlist_view_h(pl)).max(0)
}

/// Which track is under touch-`y`. Mirrors the renderer's geometry exactly.
pub fn playlist_hit_track(pl: &crate::model::PlaylistRow, scroll_px: i32, y: i32) -> Option<usize> {
    let top = playlist_content_top(pl);
    if y < top || y >= LIST_BOTTOM {
        return None;
    }
    let i = ((y - top + scroll_px.max(0)) / PLAYLIST_TRACK_RH()) as usize;
    (i < pl.track_list.len()).then_some(i)
}

/// The "NEW PLAYLIST" row. Outlined rather than filled: the accent band directly above it is
/// filled, and two solid accent blocks stacked read as one control.
fn new_playlist_row(c: &mut Canvas, t: &Theme, f: &FontSet, hide: i32) {
    let (x, y, w, h) = new_playlist_rect();
    let y = y - hide;
    let cy = y + h / 2;
    stroke_rect(c, x + 22, y + 4, w - 44, h - 8, t.acc, 2);
    // The divider between the two halves, inside the outline — one control with two verbs, the
    // way the playlist page's band reads.
    fill_rect(c, NEW_SPLIT_X, y + 14, 1, h - 28, t.acc);
    // A `+` drawn from two bars — `icons` has no plus.
    fill_rect(c, 44, cy - 1, 22, 2, t.acc);
    fill_rect(c, 54, cy - 11, 2, 22, t.acc);
    let lst = lib_sty(t, Family::Sans, Weight::ExtraBold, 19.0, t.acc, 0.04);
    let sst = lib_sty(t, Family::Mono, Weight::Regular, 11.0, t.faint, 0.14);
    let lw = (NEW_SPLIT_X - 92) as f32;
    text::draw(
        c,
        f,
        80.0,
        (cy - 2) as f32,
        &crate::widgets::fit(f, crate::i18n::text("NEW PLAYLIST"), &lst, lw),
        &lst,
    );
    text::draw(
        c,
        f,
        80.0,
        (cy + 16) as f32 + (crate::text::scaled(20.0) - 20.0).max(0.0).ceil(),
        &crate::widgets::fit(f, crate::i18n::text("NAME IT, ADD TRACKS"), &sst, lw),
        &sst,
    );
    // SMART: a playlist made of rules. The diamond is the mark smart rows carry in the list.
    icons::diamond(c, (NEW_SPLIT_X + 22) as f32, cy as f32, 18.0, t.acc);
    let rw = (x + w - 22 - 8 - (NEW_SPLIT_X + 40)) as f32;
    text::draw(
        c,
        f,
        (NEW_SPLIT_X + 40) as f32,
        (cy - 2) as f32,
        &crate::widgets::fit(f, crate::i18n::text("SMART"), &lst, rw),
        &lst,
    );
    text::draw(
        c,
        f,
        (NEW_SPLIT_X + 40) as f32,
        (cy + 16) as f32 + (crate::text::scaled(20.0) - 20.0).max(0.0).ceil(),
        &crate::widgets::fit(f, crate::i18n::text("BY RULES"), &sst, rw),
        &sst,
    );
}

// ── The playlist page's edit controls (Cinder's own playlists only) ─────────────────────────────
//
// Sony's playlists are containers in a database this app does not write, so the bar is drawn only
// for `pl.user`. Everything below keys off the same flag, including the geometry — which is why
// `playlist_content_top` takes the row rather than being a constant.

/// Does the playlist page offer EDIT? For a list Cinder can write (the member editor, 5b) and for a
/// smart one (its rules, 5c); never for Sony's, which live in a database this app must not write.
pub fn playlist_editable(pl: &crate::model::PlaylistRow) -> bool {
    pl.user || pl.smart
}

/// Is `(x, y)` on the playlist page's EDIT?
pub fn hit_playlist_edit(pl: &crate::model::PlaylistRow, x: i32, y: i32) -> bool {
    playlist_editable(pl) && crate::chrome::header_action_hit(x, y)
}

/// Height of the strip holding ADD TRACKS / RENAME / DELETE.
pub const PLAYLIST_ACTIONS_H: i32 = 56;
pub const PLAYLIST_ACTIONS: [&str; 3] = ["+ TRACKS", "RENAME", "DELETE"];

/// Rect of action button `i` (0..3) on a user playlist's page.
pub fn playlist_action_rect(i: usize) -> (i32, i32, i32, i32) {
    let (_, by, _, bh) = shuffle_band_rect(PLAYLIST_BAND_Y);
    let y = by + bh + 10;
    let w = 140;
    let x = 22 + i as i32 * (w + 8);
    (x, y, w, PLAYLIST_ACTIONS_H - 12)
}

pub fn hit_playlist_action(pl: &crate::model::PlaylistRow, x: i32, y: i32) -> Option<usize> {
    if !pl.user {
        return None;
    }
    (0..PLAYLIST_ACTIONS.len()).find(|&i| {
        let (bx, by, bw, bh) = playlist_action_rect(i);
        (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y)
    })
}

/// Playlist drill-in: fixed header (name, count, shuffle band) then the members in saved order.
#[allow(clippy::too_many_arguments)]
pub fn playlist_view(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    lib: &Library,
    pl: &crate::model::PlaylistRow,
    scroll_px: i32,
    // The row playing, if one of this playlist's is (as on the album page).
    sel: Option<usize>,
    swipe: Option<SwipeRow>,
    sbar_active: bool,
) {
    let scroll_px = scroll_px.clamp(0, playlist_max_scroll_px(pl));
    c.fill(t.bg);
    icons::back(c, 30.0, 62.0, 20.0, t.dim);
    let eyebrow = if pl.smart {
        crate::i18n::text("SMART PLAYLIST")
    } else {
        crate::i18n::text("PLAYLIST")
    };
    text::draw(
        c,
        f,
        50.0,
        66.0,
        eyebrow,
        &lib_sty(t, Family::Mono, Weight::Regular, 11.0, t.faint, 0.2),
    );
    // EDIT in the right slot, in the accent because it is an action (spec 2.1). On a list Cinder
    // owns it opens the member editor (5b); on a smart one, its rules (5c). Sony's get none.
    if playlist_editable(pl) {
        right(
            c,
            f,
            458.0,
            66.0,
            crate::i18n::text("EDIT"),
            &lib_sty(
                t,
                Family::Mono,
                Weight::Regular,
                crate::scale::CAPTION,
                t.acc,
                0.14,
            ),
        );
    }

    // The cover, then the name and stats beside it. Both text runs move in to clear the block.
    {
        let (cx, cy, cw, _) = PLAYLIST_COVER;
        playlist_thumb(c, t, lib, pl, cx, cy, cw, artdim(t));
        // A hairline on a user playlist's cover: it is a control, and the only thing that would
        // otherwise say so is a tap that does something. Not on Sony's, which cannot carry one.
        if pl.user {
            stroke_rect(c, cx, cy, cw, cw, t.line, 1);
        }
    }
    let text_x = (PLAYLIST_COVER.0 + PLAYLIST_COVER.2 + 14) as f32;
    let nst = lib_sty(t, Family::Sans, Weight::ExtraBold, 28.0, t.ink, -0.01);
    let name = crate::widgets::fit(f, &pl.name, &nst, W as f32 - text_x - 22.0);
    text::draw(c, f, text_x, 104.0, &name, &nst);
    // The DB's own count, not the resolved length: a member whose file is gone still counts in
    // Sony's container, and silently showing a smaller number would hide that.
    // A smart playlist says what its rules are instead: its count is always what resolved.
    let stats = if pl.smart {
        format!(
            "{} \u{b7} {}",
            n_tracks(pl.tracks).to_uppercase(),
            pl.rules.to_uppercase()
        )
    } else if pl.track_list.len() as u32 == pl.tracks {
        n_tracks(pl.tracks).to_uppercase()
    } else {
        crate::ui_format!("{} OF {} TRACKS AVAILABLE", pl.track_list.len(), pl.tracks)
    };
    let stst = lib_sty(t, Family::Mono, Weight::Regular, 12.0, t.dim, 0.1);
    text::draw(
        c,
        f,
        text_x,
        126.0,
        &crate::widgets::fit(f, &stats, &stst, W as f32 - text_x - 22.0),
        &stst,
    );
    playlist_band(c, t, f, pl.track_list.len());

    if pl.user {
        for (i, label) in PLAYLIST_ACTIONS.iter().enumerate() {
            let (bx, by, bw, bh) = playlist_action_rect(i);
            stroke_rect(c, bx, by, bw, bh, t.line, 1);
            crate::widgets::center(
                c,
                f,
                (bx + bw / 2) as f32,
                (by + bh / 2 + 6) as f32,
                label,
                &lib_sty(t, Family::Sans, Weight::SemiBold, 15.0, t.acc, 0.04),
            );
        }
    }

    let top = playlist_content_top(pl);
    c.set_clip_y(top, LIST_BOTTOM);
    if pl.track_list.is_empty() {
        let st = lib_sty(t, Family::Sans, Weight::Regular, 16.0, t.dim, 0.0);
        text::draw(
            c,
            f,
            22.0,
            (top + 40) as f32,
            crate::i18n::text("Nothing in this playlist."),
            &lib_sty(
                t,
                Family::Sans,
                Weight::SemiBold,
                crate::scale::ROW,
                t.ink,
                0.0,
            ),
        );
        // Two different empty states, and saying the wrong one is worse than saying nothing: a
        // playlist you just made is empty because you have not added anything yet, while a Sony
        // one that renders empty has members whose files no longer resolve.
        let why = if pl.user {
            crate::i18n::text("Use + TRACKS above to put something in it.")
        } else if pl.smart {
            crate::i18n::text("No song matches its rules yet. EDIT changes them.")
        } else {
            crate::i18n::text("Its tracks are missing from the library.")
        };
        text::draw(c, f, 22.0, (top + 66) as f32, why, &st);
        c.clear_clip();
        return;
    }
    let first = (scroll_px / PLAYLIST_TRACK_RH()) as usize;
    let mut y = top - (scroll_px % PLAYLIST_TRACK_RH());
    for (i, sgn) in pl.track_list.iter().enumerate().skip(first) {
        if y >= LIST_BOTTOM {
            break;
        }
        let now = Some(i) == sel;
        let cy = y + PLAYLIST_TRACK_RH() / 2;
        let sw = swipe_for(swipe, y, PLAYLIST_TRACK_RH());
        if let Some(dx) = sw {
            swipe_reveal(c, t, f, y, PLAYLIST_TRACK_RH(), dx, SwipeIntent::Queue);
        }
        if now {
            sel_mark(c, t, f, y, PLAYLIST_TRACK_RH());
        }
        if i > 0 && sw.is_none() && pl.glued.get(i).copied().unwrap_or(false) {
            crate::playlist_edit::glue_bracket(c, t, y, PLAYLIST_TRACK_RH());
        }
        text::draw(
            c,
            f,
            26.0,
            (cy + 4) as f32,
            &format!("{}", i + 1),
            &lib_sty(
                t,
                Family::Mono,
                Weight::Regular,
                12.0,
                if now { t.acc } else { t.faint },
                0.0,
            ),
        );
        thumb(
            c,
            t,
            lib,
            sgn.album_id,
            &sgn.art,
            52,
            y + (PLAYLIST_TRACK_RH() - list_thumb_px()) / 2,
            list_thumb_px(),
            artdim(t),
        );
        let tcol = if now { t.acc } else { t.ink };
        let tst = body_label(t, Family::Sans, Weight::SemiBold, crate::scale::ROW, tcol);
        text::draw(
            c,
            f,
            110.0 + thumb_dx() as f32,
            (cy - 2) as f32,
            &crate::widgets::fit(f, &sgn.title, &tst, 268.0 - thumb_dx() as f32),
            &tst,
        );
        let ast = body_label(t, Family::Sans, Weight::Regular, 14.0, t.dim);
        text::draw(
            c,
            f,
            110.0 + thumb_dx() as f32,
            (cy + 16) as f32 + (crate::text::scaled(20.0) - 20.0).max(0.0).ceil(),
            &crate::widgets::fit(f, &sgn.artist, &ast, 268.0 - thumb_dx() as f32),
            &ast,
        );
        // Removing a member is the editor's job (EDIT), so the row keeps its whole width here.
        right(
            c,
            f,
            452.0,
            (cy + 4) as f32,
            &sgn.dur,
            &lib_sty(t, Family::Mono, Weight::Regular, 12.0, t.faint, 0.0),
        );
        row_rule(c, t, y + PLAYLIST_TRACK_RH());
        if sw.is_some() {
            c.clear_offset_x();
        }
        y += PLAYLIST_TRACK_RH();
    }
    c.clear_clip();
    scrollbar(
        c,
        t,
        top,
        LIST_BOTTOM,
        scroll_px,
        playlist_content_h(pl),
        sbar_active,
    );
}

#[cfg(test)]
mod tests {
    /// The playlist page's 64 px cover is drawn from the 48 px list thumbnail when that is all the
    /// cache has, instead of the gradient it always was on the player (seen 10-24).
    #[test]
    fn the_playlist_page_cover_scales_the_art_it_has() {
        let mut lib = Library::default();
        lib.thumbs.insert(
            5,
            art::Image {
                w: THUMB_PX as usize,
                h: THUMB_PX as usize,
                rgb: [200, 10, 10].repeat((THUMB_PX * THUMB_PX) as usize),
            },
        );
        let pl = crate::model::PlaylistRow {
            id: -1,
            name: "Mix".into(),
            art: "Mix".into(),
            cover_album_id: 5,
            ..Default::default()
        };
        let t = crate::theme::Theme::day();
        let mut c = Canvas::new();
        playlist_thumb(&mut c, &t, &lib, &pl, 22, 74, 64, 1.0);
        let px = c.buf[106 * crate::canvas::W + 54];
        assert_eq!(
            px, 0x00c8_0a0a,
            "the thumbnail's red, not a gradient: {px:06x}"
        );
    }

    /// Big view's list covers are 60 px, a size the art cache does not hold: the cached 48 is
    /// scaled up and drawn, not the gradient, and with Big view off the 48 is drawn as it was.
    #[test]
    fn big_view_list_covers_scale_the_cached_thumbnail() {
        let mut lib = Library::default();
        lib.thumbs.insert(
            5,
            art::Image {
                w: THUMB_PX as usize,
                h: THUMB_PX as usize,
                rgb: [200, 10, 10].repeat((THUMB_PX * THUMB_PX) as usize),
            },
        );
        let t = crate::theme::Theme::day();
        let red_at = |size: i32, x: usize, y: usize| {
            let mut c = Canvas::new();
            thumb(&mut c, &t, &lib, 5, "Mix", 22, 74, size, 1.0);
            c.buf[y * crate::canvas::W + x]
        };
        assert_eq!(
            list_thumb_px(),
            THUMB_PX,
            "Big view off: the cache's own size"
        );
        crate::scale::set_large(true);
        assert_eq!(list_thumb_px(), 60);
        assert_eq!(thumb_dx(), 12, "the text beside it moves by what it grew");
        // 22 + 59 is the cover's last column, 74 + 59 its last row: both inside a 60 px cover only.
        assert_eq!(
            red_at(60, 22 + 59, 74 + 59),
            0x00c8_0a0a,
            "the thumbnail's red at 60 px"
        );
        assert_eq!(
            red_at(60, 22 + 59, 74 + 59),
            0x00c8_0a0a,
            "…and again from the memo"
        );
        // Grid covers: 132 in Big view, three across and clear of the rail.
        assert_eq!(grid_tile_px(), 132);
        assert!(grid_x(grid_cols() - 1) + grid_tile_px() < W as i32 - AZ_W);
        assert_eq!(grid_row_h(), GRID_ROW_H + 36);
        crate::scale::set_large(false);
    }

    /// One of anything is singular (a Bookmark List of one song read "1 tracks"), and Chinese
    /// gets no English "s" (it read "2 曲目s").
    #[test]
    fn counts_are_singular_for_one() {
        assert_eq!(super::n_tracks(1), "1 track");
        assert_eq!(super::n_tracks(12), "12 tracks");
        assert_eq!(super::n_albums(1), "1 album");
        assert_eq!(super::n_albums(3), "3 albums");
    }

    /// EVERY list in this file says something when it is empty, and says the RIGHT thing.
    ///
    /// The four Library tabs used to say nothing at all — tab strip, accent Shuffle band, blank.
    /// That is the state a failed `cinder_db_open` produces (App substitutes an empty library), so
    /// the screen the device opens into on a bad boot looked like a working screen with no music
    /// in it, under a band still offering to shuffle it.
    #[test]
    fn an_empty_library_tab_says_why_it_is_empty() {
        let empty = Library::default();
        for tab in [Tab::Songs, Tab::Albums, Tab::Artists, Tab::Playlists] {
            let (line, hint) = empty_note(tab, &empty)
                .unwrap_or_else(|| panic!("{tab:?} said nothing when empty"));
            assert!(!line.is_empty() && !hint.is_empty());
        }
        // Playlists is the one tab that is legitimately empty on a healthy device, so it must not
        // claim the music is missing.
        let (pl_line, _) = empty_note(Tab::Playlists, &empty).unwrap();
        assert!(pl_line.contains("playlist"), "{pl_line:?}");
        let (songs_line, _) = empty_note(Tab::Songs, &empty).unwrap();
        assert!(songs_line.contains("music"), "{songs_line:?}");

        // A populated library says nothing anywhere.
        let full = Library::sample();
        for tab in [Tab::Songs, Tab::Albums, Tab::Artists, Tab::Playlists] {
            assert!(
                empty_note(tab, &full).is_none(),
                "{tab:?} drew an empty note over real rows"
            );
        }
    }

    /// A filter that hides everything is a DIFFERENT situation from a library that failed to load,
    /// and it used to be indistinguishable: both drew a blank list. The two filter axes AND
    /// together, so "a genre · Hi-Res" matching nothing is an ordinary thing to do by accident.
    #[test]
    fn a_filter_that_matches_nothing_says_so_rather_than_looking_broken() {
        let mut lib = Library::sample();
        assert!(!lib.songs.is_empty());
        // A genre id no track carries.
        lib.filter_genre = Some(9_999);
        assert_eq!(
            row_count(Tab::Songs, &lib),
            0,
            "the fixture must filter to nothing"
        );
        let (line, hint) = empty_note(Tab::Songs, &lib).expect("a filtered-empty list must speak");
        assert!(line.contains("Nothing matches"), "{line:?}");
        assert!(
            hint.to_lowercase().contains("filter"),
            "{hint:?}: say how to get out of it"
        );
        // …and it is NOT the "no music found" message, which would send the user to look for a
        // fault that is not there.
        assert!(!line.contains("No music"), "{line:?}");
        // Clearing the filter clears the note.
        lib.filter_genre = None;
        assert!(empty_note(Tab::Songs, &lib).is_none());
    }
    use super::*;
    use crate::model::{AlbumRow, ArtistGroup, Library, SongRow};

    fn song(title: &str, artist: &str, dur: &str, id: i64) -> SongRow {
        SongRow {
            title: title.into(),
            artist: artist.into(),
            dur: dur.into(),
            object_id: id,
            ..Default::default()
        }
    }
    fn album(name: &str, artist: &str, n_tracks: usize) -> AlbumRow {
        AlbumRow {
            name: name.into(),
            artist: artist.into(),
            year: "2020".into(),
            tracks: n_tracks as u32,
            track_list: (0..n_tracks)
                .map(|i| song(&format!("t{i}"), artist, "3:00", 100 + i as i64))
                .collect(),
            ..Default::default()
        }
    }
    fn lib() -> Library {
        Library {
            songs: vec![
                song("Charlie", "Zed", "9:00", 1),
                song("Alpha", "Mid", "1:00", 2),
                song("Bravo", "Aa", "5:00", 3),
            ],
            album_groups: vec![
                ArtistGroup {
                    artist: "One".into(),
                    albums: vec![album("A1", "One", 3), album("A2", "One", 2)],
                },
                ArtistGroup {
                    artist: "Two".into(),
                    albums: vec![album("B1", "Two", 4)],
                },
            ],
            artists: Vec::new(),
            playlists: Vec::new(),
            thumbs: Default::default(),
            genres: Vec::new(),
            ..Default::default()
        }
    }

    #[test]
    fn song_at_follows_the_drawn_sort_order() {
        let l = lib();
        // sort 0 = TITLE: Alpha, Bravo, Charlie — rank 0 must be Alpha (id 2), NOT DB row 0.
        assert_eq!(song_at(&l, 0, 0).unwrap().object_id, 2);
        assert_eq!(song_at(&l, 0, 2).unwrap().object_id, 1);
        // sort 1 = ARTIST A-Z: Aa, Mid, Zed → Bravo (id 3) first.
        assert_eq!(song_at(&l, 1, 0).unwrap().object_id, 3);
        // sort 2 = ARTIST Z-A: Zed, Mid, Aa → Charlie (id 1) first.
        assert_eq!(song_at(&l, 2, 0).unwrap().object_id, 1);
        // sort 3 = LENGTH: 1:00, 5:00, 9:00 → Alpha (id 2) first.
        assert_eq!(song_at(&l, 3, 0).unwrap().object_id, 2);
        assert!(song_at(&l, 0, 3).is_none());
    }

    /// The reported bug (2026-09-15): byte order sorted every lowercase or accented name below "Z",
    /// so on the device library `alt‐J`, `bôa` and `the north` sat under `Zola Jesus` while the rail
    /// filed them under A, B and N. Titles and artists both sort in the one collation now; a title
    /// keeps its "The", an artist loses it only with the setting; and under either setting the rail
    /// letters never go backwards down the list.
    #[test]
    fn names_sort_case_and_accent_blind_and_the_rail_agrees() {
        let mut l = Library {
            songs: vec![
                song("zebra", "widowdusk", "1:00", 1),
                song("Apple", "The North", "1:00", 2),
                song("bôa", "alt‐J", "1:00", 3),
                song("The Beatles Song", "The Beatles", "1:00", 4),
                song("Édith", "bôa", "1:00", 5),
            ],
            ..Default::default()
        };
        let field = |l: &Library, sort: usize| -> Vec<String> {
            song_order(l, sort)
                .iter()
                .map(|&i| {
                    if sort == 0 {
                        l.songs[i].title.clone()
                    } else {
                        l.songs[i].artist.clone()
                    }
                })
                .collect()
        };
        assert_eq!(
            field(&l, 0),
            ["Apple", "bôa", "Édith", "The Beatles Song", "zebra"]
        );
        assert_eq!(
            field(&l, 1),
            ["alt‐J", "bôa", "The Beatles", "The North", "widowdusk"]
        );

        l.ignore_the = true;
        assert_eq!(
            field(&l, 0),
            ["Apple", "bôa", "Édith", "The Beatles Song", "zebra"],
            "titles keep The"
        );
        assert_eq!(
            field(&l, 1),
            ["alt‐J", "The Beatles", "bôa", "The North", "widowdusk"]
        );

        for ignore in [false, true] {
            l.ignore_the = ignore;
            for (sort, key) in [(0, AzKey::Title), (1, AzKey::Artist)] {
                let letters: Vec<u8> = field(&l, sort)
                    .iter()
                    .map(|s| az_letter(&l, key, s))
                    .collect();
                assert!(
                    letters.windows(2).all(|w| w[0] <= w[1]),
                    "ignore_the={ignore} sort {sort}: rail letters {letters:?}"
                );
            }
        }
    }

    /// The precomputed ranks must give EXACTLY the comparator's order — every song sort, every
    /// album sort, both settings — including identical names, which is where dense ranks and a
    /// stable sort have to agree about ties.
    #[test]
    fn ranked_orders_match_the_comparator() {
        let mk = || Library {
            songs: vec![
                song("zebra", "widowdusk", "3:00", 1),
                song("Apple", "The North", "1:00", 2),
                song("apple", "alt‐J", "2:00", 3),
                song("The Beatles Song", "The Beatles", "1:00", 4),
                song("Édith", "bôa", "4:00", 5),
                song("Apple", "The North", "1:00", 6),
                song("édith", "Bôa", "4:00", 7),
            ],
            album_groups: vec![
                ArtistGroup {
                    artist: "Two".into(),
                    albums: vec![album("b1", "Two", 4), album("The End", "Two", 1)],
                },
                ArtistGroup {
                    artist: "One".into(),
                    albums: vec![album("A1", "One", 3), album("a1", "One", 2)],
                },
            ],
            ..Default::default()
        };
        for ignore in [false, true] {
            let mut plain = mk();
            plain.ignore_the = ignore;
            let mut ranked = plain.clone();
            ranked.prepare_order();
            // Same artist-group order on both sides, so album indices mean the same albums.
            plain.sort_artists();
            assert!(plain.ranks().is_none() && ranked.ranks().is_some());
            for sort in 0..SORTS.len() {
                assert_eq!(
                    song_order(&plain, sort),
                    song_order(&ranked, sort),
                    "ignore_the={ignore} song sort {sort}"
                );
            }
            for sort in 0..ALBUM_SORTS.len() {
                assert_eq!(
                    album_display_order(&plain, sort),
                    album_display_order(&ranked, sort),
                    "ignore_the={ignore} album sort {sort}"
                );
            }
            // A library changed after its ranks were built must not use them.
            ranked.songs.push(song("new", "new", "1:00", 99));
            assert!(ranked.ranks().is_none(), "stale ranks are ignored");
        }
    }

    #[test]
    fn albums_grouped_hit_accounts_for_headers_and_art_split() {
        let l = lib();
        // Grouped (sort 0), nothing expanded. Content (px, 0 = list top 201):
        // header(One) 0..30, A1 30..90, A2 90..150 (same artist, no header),
        // header(Two) 150..180, B1 180..240.
        // Content-y (0 = list top): header(One) 0..HDR, A1 HDR.., A2 (same artist, no header)..,
        // header(Two).., B1.. — all derived from the shared row-height constants.
        let top = list_top(Tab::Albums);
        let (hdr, row) = (ALBUM_HDR_H, ALBUM_ROW_H());
        let a1 = hdr + row / 2; // A1 body centre
        let a2 = hdr + row + row / 2; // A2 (no second header)
        let hdr_two = hdr + 2 * row + hdr / 2; // header(Two)
        let b1 = 2 * hdr + 2 * row + row / 2; // B1
        let hit = |x, cy| albums_hit(&l, 0, None, 0, x, top + cy);
        assert_eq!(hit(200, hdr / 2), None); // artist header — not a row
        assert_eq!(hit(200, a1), Some(AlbumsHit::AlbumToggle(0))); // A1 body → toggle
        assert_eq!(hit(10, a1), Some(AlbumsHit::AlbumOpen(0))); // A1 art → drill-in
        assert_eq!(hit(200, a2), Some(AlbumsHit::AlbumToggle(1))); // A2 — no second header
        assert_eq!(hit(200, hdr_two), None); // header(Two)
        assert_eq!(hit(200, b1), Some(AlbumsHit::AlbumToggle(2))); // B1
        assert_eq!(hit(200, 3 * hdr + 3 * row), None); // below the content
                                                       // Scrolled one album row (A1 off screen): the same screen y now lands on A2.
        assert_eq!(
            albums_hit(&l, 0, None, row, 200, top + a1),
            Some(AlbumsHit::AlbumToggle(1))
        );
    }

    #[test]
    fn albums_accordion_inserts_track_rows() {
        let l = lib();
        // Expand A1 (flat 0, 3 tracks). Content-y layout (from the shared constants):
        //   header(One) 0, A1 HDR, t0 HDR+ROW, t1 +CH, t2 +2CH, A2 HDR+ROW+3CH, ...
        let exp = Some(0);
        let top = list_top(Tab::Albums);
        let (hdr, row, ch) = (ALBUM_HDR_H, ALBUM_ROW_H(), ALBUM_CHILD_H);
        let hit = |cy| albums_hit(&l, 0, exp, 0, 200, top + cy);
        assert_eq!(hit(hdr + row / 2), Some(AlbumsHit::AlbumToggle(0))); // A1 row
        assert_eq!(hit(hdr + row + ch / 2), Some(AlbumsHit::Track(0, 0))); // t0
        assert_eq!(hit(hdr + row + ch + ch / 2), Some(AlbumsHit::Track(0, 1))); // t1
        assert_eq!(
            hit(hdr + row + 2 * ch + ch / 2),
            Some(AlbumsHit::Track(0, 2))
        ); // t2
        assert_eq!(
            hit(hdr + row + 3 * ch + row / 2),
            Some(AlbumsHit::AlbumToggle(1))
        ); // A2, pushed down
           // Content height grew by 3 track rows vs collapsed.
        let collapsed = albums_build(&l, 0, None).content_h;
        let opened = albums_build(&l, 0, exp).content_h;
        assert_eq!(opened - collapsed, 3 * ALBUM_CHILD_H);
    }

    #[test]
    fn album_order_flat_sorts_drop_headers() {
        let l = lib();
        // Sort 1 (A-Z): no group headers, albums by name: A1, A2, B1 → flat order [0,1,2].
        assert_eq!(album_display_order(&l, 1), vec![0, 1, 2]);
        let layout = albums_build(&l, 1, None);
        assert!(layout
            .rows
            .iter()
            .all(|(_, r)| !matches!(r, AlbumsRow::Group { .. })));
        // First row sits at content y 0 (no leading header) and is an album.
        assert!(matches!(
            layout.rows[0],
            (0, AlbumsRow::Album { flat: 0, .. })
        ));
    }

    #[test]
    fn song_sorts_added_album_year() {
        // Three songs with distinct sort keys.
        let mut l = Library {
            songs: vec![
                song("Cee", "x", "3:00", 1),
                song("Aay", "x", "3:00", 2),
                song("Bee", "x", "3:00", 3),
            ],
            album_groups: Vec::new(),
            artists: Vec::new(),
            playlists: Vec::new(),
            thumbs: Default::default(),
            genres: Vec::new(),
            ..Default::default()
        };
        // added: song 1 newest, 3 oldest. album order: song 2 first. year: song 3 newest.
        l.songs[0] = SongRow {
            added: 300,
            album_id: 5,
            disc: 1,
            track: 9,
            year: 2000,
            ..l.songs[0].clone()
        };
        l.songs[1] = SongRow {
            added: 200,
            album_id: 1,
            disc: 1,
            track: 1,
            year: 2010,
            ..l.songs[1].clone()
        };
        l.songs[2] = SongRow {
            added: 100,
            album_id: 5,
            disc: 1,
            track: 1,
            year: 2020,
            ..l.songs[2].clone()
        };
        // ARTIST Z-A (sort 2): all same artist → tie-break by title: Aay, Bee, Cee.
        assert_eq!(song_at(&l, 2, 0).unwrap().object_id, 2);
        // ADDED (sort 4): newest first → 1, 2, 3.
        assert_eq!(song_at(&l, 4, 0).unwrap().object_id, 1);
        assert_eq!(song_at(&l, 4, 2).unwrap().object_id, 3);
        // ALBUM (sort 5): (album_id, disc, track) → song2(1,1,1), song3(5,1,1), song1(5,1,9).
        assert_eq!(song_at(&l, 5, 0).unwrap().object_id, 2);
        assert_eq!(song_at(&l, 5, 1).unwrap().object_id, 3);
        assert_eq!(song_at(&l, 5, 2).unwrap().object_id, 1);
        // YEAR (sort 6): newest first → 2020(3), 2010(2), 2000(1).
        assert_eq!(song_at(&l, 6, 0).unwrap().object_id, 3);
        assert_eq!(song_at(&l, 6, 2).unwrap().object_id, 1);
    }

    #[test]
    fn fixed_tabs_only_hit_drawn_rows() {
        let l = lib();
        let top = list_top(Tab::Songs);
        let rh = row_h(Tab::Songs); // same height render draws — row 0 = top..top+rh
        assert_eq!(hit_row(Tab::Songs, &l, 0, top - 1), None); // shuffle band
        assert_eq!(hit_row(Tab::Songs, &l, 0, top + 1), Some(0));
        assert_eq!(hit_row(Tab::Songs, &l, 0, top + rh - 1), Some(0));
        assert_eq!(hit_row(Tab::Songs, &l, 0, top + rh + 1), Some(1));
        assert_eq!(hit_row(Tab::Songs, &l, 0, 700), None); // past the 3-song list
                                                           // Pixel scroll: partially visible bottom rows ARE live (they're drawn under the clip),
                                                           // but nothing >= LIST_BOTTOM hits.
        let m = lib_many();
        assert_eq!(
            hit_row(Tab::Songs, &m, 0, LIST_BOTTOM - 1),
            Some(((LIST_BOTTOM - 1 - top) / rh) as usize)
        );
        assert_eq!(hit_row(Tab::Songs, &m, 0, LIST_BOTTOM), None); // >= LIST_BOTTOM
                                                                   // Scrolling by exactly one row height advances the hit by one row at the same screen y.
        assert_eq!(hit_row(Tab::Songs, &m, rh / 2, top + 1), Some(0));
        assert_eq!(hit_row(Tab::Songs, &m, rh, top + 1), Some(1));
    }

    fn lib_many() -> Library {
        Library {
            songs: (0..40)
                .map(|i| song(&format!("s{i:02}"), "x", "3:00", i))
                .collect(),
            album_groups: Vec::new(),
            artists: Vec::new(),
            playlists: Vec::new(),
            thumbs: Default::default(),
            genres: Vec::new(),
            ..Default::default()
        }
    }

    // ── Views ─────────────────────────────────────────────────────────────────────────────────

    /// Nine albums by three artists, with real ids, so the grid has a full line and a short one.
    fn lib_grid() -> Library {
        let mut id = 0;
        let mut al = |name: &str, artist: &str| {
            id += 1;
            AlbumRow {
                album_id: id,
                ..album(name, artist, 2)
            }
        };
        let groups = vec![
            ArtistGroup {
                artist: "Aa".into(),
                albums: vec![
                    al("a1", "Aa"),
                    al("a2", "Aa"),
                    al("a3", "Aa"),
                    al("a4", "Aa"),
                    al("a5", "Aa"),
                ],
            },
            ArtistGroup {
                artist: "Bb".into(),
                albums: vec![al("b1", "Bb"), al("b2", "Bb")],
            },
            ArtistGroup {
                artist: "Cc".into(),
                albums: vec![al("c1", "Cc"), al("c2", "Cc")],
            },
        ];
        Library {
            album_groups: groups,
            ..Default::default()
        }
    }

    fn viewed(mut l: Library, tab: Tab, v: LibView) -> Library {
        l.views[tab as usize] = v;
        l
    }

    #[test]
    fn each_tab_cycles_through_its_own_views_and_back_to_the_list() {
        assert_eq!(next_view(Tab::Songs, LibView::List), LibView::Compact);
        assert_eq!(next_view(Tab::Songs, LibView::Compact), LibView::List);
        assert_eq!(next_view(Tab::Albums, LibView::List), LibView::Grid);
        assert_eq!(next_view(Tab::Albums, LibView::Grid), LibView::Compact);
        assert_eq!(next_view(Tab::Albums, LibView::Compact), LibView::List);
        assert_eq!(next_view(Tab::Playlists, LibView::Grid), LibView::List);
        // A settings file asking for a grid of songs gets the list.
        let l = viewed(lib(), Tab::Songs, LibView::Grid);
        assert_eq!(view_of(&l, Tab::Songs), LibView::List);
        for v in [LibView::List, LibView::Grid, LibView::Compact] {
            assert_eq!(LibView::from_token(v.token()), Some(v));
        }
        assert_eq!(LibView::from_token("tiles"), None);
    }

    #[test]
    fn the_grid_fits_between_the_margin_and_the_rail_and_every_x_has_a_column() {
        assert!(
            grid_x(GRID_COLS - 1) + GRID_TILE <= W as i32 - AZ_W,
            "the last tile runs under the A-Z rail"
        );
        assert_eq!(grid_col(0), 0);
        assert_eq!(grid_col(W as i32 - 1), GRID_COLS - 1);
        for col in 0..GRID_COLS {
            // Both edges of a tile and its centre are that tile's.
            for x in [
                grid_x(col),
                grid_x(col) + GRID_TILE / 2,
                grid_x(col) + GRID_TILE - 1,
            ] {
                assert_eq!(grid_col(x), col, "x {x}");
            }
        }
    }

    /// The packed looks (owner, 2026-10-30): artist order with no header lines, so 9 albums by 3
    /// artists fill 4 + 4 + 1. They are grid layouts — the list draws them as ARTIST — and the
    /// chip offers them after ARTIST only in the grid.
    #[test]
    fn packed_orders_fill_every_line_and_exist_only_in_the_grid() {
        let g = viewed(lib_grid(), Tab::Albums, LibView::Grid);
        for sort in [ALBUM_PACKED, ALBUM_PINNED, ALBUM_EDGE] {
            let shape: Vec<u8> = albums_build(&g, sort, None)
                .rows
                .iter()
                .map(|(_, r)| match r {
                    AlbumsRow::Tiles { n, .. } => *n,
                    _ => 0,
                })
                .collect();
            assert_eq!(shape, [4, 4, 1], "{}", ALBUM_SORTS[sort]);
        }
        let first_vy = |sort| albums_build(&g, sort, None).rows[0].0;
        assert_eq!(first_vy(ALBUM_PACKED), 0);
        assert_eq!(
            first_vy(ALBUM_PINNED),
            ALBUM_HDR_H,
            "the grid starts under the band"
        );
        // A tap on the band is not the cover scrolled under it.
        let top = list_top(Tab::Albums);
        assert_eq!(
            albums_hit_at(&g, ALBUM_PINNED, None, 40, 40, top + 5, 0),
            None
        );
        assert!(albums_hit_at(&g, ALBUM_PACKED, None, 40, 40, top + 5, 0).is_some());
        // The rail still jumps by artist: B's first cover is on the second line.
        let b = az_scroll_for(Tab::Albums, &g, b'B', 0, ALBUM_PACKED, None);
        assert_eq!(
            b,
            Some(grid_row_h().min(max_scroll_px(Tab::Albums, &g, ALBUM_PACKED, None)))
        );
        // PINNED lands that line under the band, not behind it.
        let p = az_scroll_for(Tab::Albums, &g, b'B', 0, ALBUM_PINNED, None);
        assert_eq!(
            p,
            Some(grid_row_h().min(max_scroll_px(Tab::Albums, &g, ALBUM_PINNED, None)))
        );

        let l = viewed(lib_grid(), Tab::Albums, LibView::List);
        assert_eq!(
            album_sort_now(&l, ALBUM_PINNED),
            0,
            "the list draws it as ARTIST"
        );
        let walk = |lib: &Library| {
            let mut s = 0;
            let mut seen = vec![s];
            for _ in 0..7 {
                s = next_album_sort(lib, s);
                seen.push(s);
            }
            seen
        };
        assert_eq!(walk(&g), [0, 4, 5, 6, 1, 2, 3, 0]);
        assert_eq!(walk(&l), [0, 1, 2, 3, 0, 1, 2, 3]);
        assert_eq!(
            next_album_sort(&l, ALBUM_EDGE),
            1,
            "a saved grid look steps on from ARTIST"
        );
    }

    /// The grid under ARTIST order: a header per artist, a fresh line under each, four to a line.
    #[test]
    fn the_album_grid_packs_four_to_a_line_and_breaks_at_each_artist() {
        let l = viewed(lib_grid(), Tab::Albums, LibView::Grid);
        let rows: Vec<AlbumsRow> = albums_build(&l, 0, None)
            .rows
            .into_iter()
            .map(|(_, r)| r)
            .collect();
        let shape: Vec<String> = rows
            .iter()
            .map(|r| match r {
                AlbumsRow::Group { .. } => "H".to_string(),
                AlbumsRow::Tiles { n, .. } => n.to_string(),
                _ => "?".to_string(),
            })
            .collect();
        assert_eq!(shape, ["H", "4", "1", "H", "2", "H", "2"]);
        // A-Z has no headers: nine albums are 4 + 4 + 1.
        let rows = albums_build(&l, 1, None).rows;
        assert_eq!(rows.len(), 3);
        assert_eq!(content_h(Tab::Albums, &l, 1, None), 3 * GRID_ROW_H);
        // No accordion in the grid, whatever `expanded` says.
        assert_eq!(albums_build(&l, 1, Some(0)).content_h, 3 * GRID_ROW_H);
    }

    /// Every tile the renderer draws is the one a tap on it opens — the grid's version of the rule
    /// every list in this file is held to.
    #[test]
    fn a_tap_on_a_grid_tile_opens_that_album() {
        let l = viewed(lib_grid(), Tab::Albums, LibView::Grid);
        let order = album_display_order(&l, 1);
        let top = list_top(Tab::Albums);
        for (rank, &fi) in order.iter().enumerate() {
            let line = (rank / GRID_COLS) as i32;
            let col = rank % GRID_COLS;
            let y = top + line * GRID_ROW_H + GRID_TILE_TOP + GRID_TILE / 2;
            if y >= LIST_BOTTOM {
                continue;
            }
            let x = grid_x(col) + GRID_TILE / 2;
            assert_eq!(
                albums_hit(&l, 1, None, 0, x, y),
                Some(AlbumsHit::AlbumOpen(fi)),
                "rank {rank}"
            );
            // The name under the cover is the same target.
            let y_name = top + line * GRID_ROW_H + GRID_TILE_TOP + GRID_TILE + 14;
            assert_eq!(
                albums_hit(&l, 1, None, 0, x, y_name),
                Some(AlbumsHit::AlbumOpen(fi)),
                "rank {rank} name"
            );
        }
        // The empty end of the short last line opens nothing.
        let y = top + 2 * GRID_ROW_H + 40;
        assert_eq!(
            albums_hit(
                &l,
                1,
                None,
                2 * GRID_ROW_H - 200,
                grid_x(3) + 10,
                y - 2 * GRID_ROW_H + 200
            ),
            None
        );
        // And row_top_px puts each rank on its own line.
        for rank in 0..order.len() {
            assert_eq!(
                row_top_px(Tab::Albums, &l, rank, 1, None),
                (rank / GRID_COLS) as i32 * GRID_ROW_H
            );
        }
    }

    #[test]
    fn a_compact_album_row_opens_the_album_instead_of_the_accordion() {
        let l = viewed(lib_grid(), Tab::Albums, LibView::Compact);
        let top = list_top(Tab::Albums);
        let order = album_display_order(&l, 1);
        assert_eq!(
            content_h(Tab::Albums, &l, 1, None),
            order.len() as i32 * COMPACT_ROW_H
        );
        for (rank, &fi) in order.iter().enumerate().take(6) {
            let y = top + rank as i32 * COMPACT_ROW_H + COMPACT_ROW_H / 2;
            assert_eq!(
                albums_hit(&l, 1, None, 0, 300, y),
                Some(AlbumsHit::AlbumOpen(fi))
            );
        }
    }

    #[test]
    fn the_fixed_tabs_resolve_grid_taps_by_column_and_compact_taps_by_row() {
        let artists = |n: usize| {
            (0..n)
                .map(|i| crate::model::ArtistRow {
                    name: format!("r{i:02}"),
                    albums: 1,
                    tracks: 1,
                    arts: Vec::new(),
                    album_ids: Vec::new(),
                })
                .collect::<Vec<_>>()
        };
        let l = viewed(
            Library {
                artists: artists(10),
                ..Default::default()
            },
            Tab::Artists,
            LibView::Grid,
        );
        let top = list_top(Tab::Artists);
        assert_eq!(content_h(Tab::Artists, &l, 0, None), 3 * GRID_ROW_H);
        let y1 = top + GRID_ROW_H + 50; // second line
        assert_eq!(
            hit_item_at(Tab::Artists, &l, 0, grid_x(2) + 5, y1, 0),
            Some(6)
        );
        let y2 = top + 2 * GRID_ROW_H + 50; // third line holds 8 and 9 only
        assert_eq!(
            hit_item_at(
                Tab::Artists,
                &l,
                GRID_ROW_H,
                grid_x(1) + 5,
                y2 - GRID_ROW_H,
                0
            ),
            Some(9)
        );
        assert_eq!(
            hit_item_at(
                Tab::Artists,
                &l,
                GRID_ROW_H,
                grid_x(2) + 5,
                y2 - GRID_ROW_H,
                0
            ),
            None
        );
        assert_eq!(row_top_px(Tab::Artists, &l, 9, 0, None), 2 * GRID_ROW_H);

        let l = viewed(l, Tab::Artists, LibView::Compact);
        assert_eq!(
            hit_item_at(Tab::Artists, &l, 0, 300, top + 3 * COMPACT_ROW_H + 5, 0),
            Some(3)
        );
        assert_eq!(content_h(Tab::Artists, &l, 0, None), 10 * COMPACT_ROW_H);
    }

    /// The A-Z rail lands where the grid draws the letter, not where the list would have.
    #[test]
    fn the_rail_jumps_to_the_grid_line_that_holds_the_letter() {
        let l = viewed(lib_grid(), Tab::Albums, LibView::Grid);
        // A-Z order: a1..a5 b1 b2 c1 c2 → "C" is on the third line.
        let max = max_scroll_px(Tab::Albums, &l, 1, None);
        assert_eq!(
            az_scroll_for(Tab::Albums, &l, b'C', 0, 1, None),
            Some((2 * GRID_ROW_H).min(max))
        );
        assert_eq!(
            az_scroll_for(Tab::Albums, &l, b'B', 0, 1, None),
            Some(GRID_ROW_H.min(max))
        );
    }

    #[test]
    fn the_grid_asks_for_the_covers_on_screen_first_and_the_list_for_none() {
        let l = lib_grid();
        assert!(
            grid_cover_ids(Tab::Albums, &l, 1, 0).is_empty(),
            "a list wants no 96 px covers"
        );
        let l = viewed(l, Tab::Albums, LibView::Grid);
        let ids = grid_cover_ids(Tab::Albums, &l, 1, 0);
        let flat = l.albums_flat();
        let first: Vec<i64> = album_display_order(&l, 1)
            .iter()
            .take(4)
            .map(|&i| flat[i].album_id)
            .collect();
        assert_eq!(
            &ids[..4],
            &first[..],
            "the first line on screen comes first"
        );
        assert_eq!(ids.len(), 9);
        assert!(ids.len() <= GRID_COVERS_MAX);
    }

    /// A picture chosen as a playlist's cover is what its grid tile shows, not the first song's
    /// album (11-17 on the player: the page had it, the Playlists grid did not).
    #[test]
    fn a_playlists_picture_is_its_grid_tile() {
        let _g = crate::text::scale_guard();
        let f = FontSet::load();
        let t = crate::theme::Theme::day();
        let mut l = viewed(Library::default(), Tab::Playlists, LibView::Grid);
        l.playlists.push(crate::model::PlaylistRow {
            id: -1,
            user: true,
            name: "piano".into(),
            ..Default::default()
        });
        l.playlist_thumbs.insert(
            -1,
            art::Image {
                w: 96,
                h: 96,
                rgb: [250u8, 10, 10].repeat(96 * 96),
            },
        );
        let mut c = Canvas::new();
        render(
            &mut c,
            &t,
            &f,
            Tab::Playlists,
            99,
            0,
            0,
            0,
            None,
            &l,
            None,
            false,
            0,
            false,
        );
        let x = grid_x(0) + grid_tile_px() / 2;
        let y = list_top(Tab::Playlists) + GRID_TILE_TOP + grid_tile_px() / 2;
        let px = c.buf[y as usize * W + x as usize];
        assert!(
            px >> 16 & 0xff > 200 && px >> 8 & 0xff < 60,
            "tile centre is {px:06x}"
        );
    }

    /// At every text size, with search installed or not, "Library" fits before the controls and
    /// the caption is whole beside them.
    #[test]
    fn the_header_buttons_leave_the_title_and_the_caption_whole_at_every_size() {
        let _g = crate::text::scale_guard();
        let f = FontSet::load();
        let rs = sty(
            Family::Mono,
            Weight::Regular,
            12.0,
            Rgb888::new(0, 0, 0),
            0.1,
        );
        for idx in 0..crate::text::SCALE_STEPS.len() {
            crate::text::set_scale_idx(idx);
            for search in [false, true] {
                let (x0, _) = view_button_x(search);
                let x1 = controls_x1(search);
                let title_end =
                    crate::chrome::header_title_end(&crate::theme::Theme::day(), &f, "Library");
                assert!(
                    title_end <= (x0 + 8 - 16) as f32,
                    "{}%: title ends at {title_end} (search {search})",
                    crate::text::scale_pct()
                );
                let cap = text::measure(&f, "ORDER \u{00b7} ARTIST", &rs);
                assert!(
                    458.0 - cap >= x1 as f32,
                    "{}%: caption starts at {} (search {search})",
                    crate::text::scale_pct(),
                    458.0 - cap
                );
            }
        }
    }

    #[test]
    fn album_track_hit_matches_album_view_geometry() {
        let l = lib();
        let flat = l.albums_flat();
        let a = flat[2]; // B1, 4 tracks
        let t = album_tracks_top();
        let rh = ALBUM_TRACK_RH(); // rows from t @rh
        assert_eq!(album_hit_track(a, 0, t - 1), None); // Play-album band / gap
        assert_eq!(album_hit_track(a, 0, t + 1), Some(0));
        assert_eq!(album_hit_track(a, 0, t + rh + 1), Some(1));
        assert_eq!(album_hit_track(a, 0, t + 3 * rh + 1), Some(3)); // row 3
        assert_eq!(album_hit_track(a, 0, t + 4 * rh + 1), None); // past the 4-track list
        assert_eq!(album_hit_track(a, 2 * rh, t + 1), Some(2)); // scrolled 2 rows
    }

    #[test]
    fn pixel_scroll_geometry_helpers() {
        let l = lib();
        let (hdr, row) = (ALBUM_HDR_H, ALBUM_ROW_H());
        // Albums content (grouped, collapsed): 2 headers + 3 rows; fits → no scroll.
        assert_eq!(content_h(Tab::Albums, &l, 0, None), 2 * hdr + 3 * row);
        assert_eq!(max_scroll_px(Tab::Albums, &l, 0, None), 0);
        // Songs: 3 rows, fits.
        assert_eq!(content_h(Tab::Songs, &l, 0, None), 3 * row_h(Tab::Songs));
        // 40 songs don't fit: max scroll = content - view, positive.
        let many = lib_many();
        let max = max_scroll_px(Tab::Songs, &many, 0, None);
        assert_eq!(
            max,
            40 * row_h(Tab::Songs) - (LIST_BOTTOM - list_top(Tab::Songs))
        );
        assert!(max > 0);
        // Row-top helper (grouped albums, by album display rank): A1, A2, B1.
        assert_eq!(row_top_px(Tab::Albums, &l, 0, 0, None), hdr);
        assert_eq!(row_top_px(Tab::Albums, &l, 1, 0, None), hdr + row);
        assert_eq!(row_top_px(Tab::Albums, &l, 2, 0, None), 2 * hdr + 2 * row);
    }

    /// The rail's brightness and the jump must never disagree: a bright letter that goes nowhere,
    /// or a faint one that does jump, is worse than either being wrong on its own. `az_present`
    /// (one pass, drawn) and `az_scroll_for` (per letter, tapped) are separate code, so pin them.
    #[test]
    fn the_held_scrollbar_names_the_letter_at_the_top() {
        let mut o = [None; 27];
        o[1] = Some(0); // A
        o[3] = Some(400); // C
        o[5] = Some(900); // E
        o[6] = Some(1300); // F, below the last scroll position
        assert_eq!(az_letter_at_scroll(&o, 0), Some(b'A'));
        assert_eq!(az_letter_at_scroll(&o, 399), Some(b'A'));
        assert_eq!(az_letter_at_scroll(&o, 400), Some(b'C'));
        // At the bottom of the list the top row is an E, even though F's rows are still on screen.
        assert_eq!(az_letter_at_scroll(&o, 1000), Some(b'E'));
        assert_eq!(az_letter_at_scroll(&[None; 27], 50), None);
        // A descending list (ARTIST Z-A): Z first, A last — still the row at the top.
        let mut d = [None; 27];
        d[26] = Some(0);
        d[1] = Some(700);
        assert_eq!(az_letter_at_scroll(&d, 300), Some(b'Z'));
        assert_eq!(az_letter_at_scroll(&d, 700), Some(b'A'));
    }

    #[test]
    fn az_rail_agrees_with_the_jump() {
        let l = lib();
        for tab in [Tab::Songs, Tab::Albums, Tab::Artists, Tab::Playlists] {
            for sort in 0..SORTS.len() {
                for album_sort in 0..ALBUM_SORTS.len() {
                    let present = az_present(tab, &l, sort, album_sort);
                    for (i, &ch) in AZ_LETTERS.iter().enumerate() {
                        assert_eq!(
                            present[i],
                            az_scroll_for(tab, &l, ch, sort, album_sort, None).is_some(),
                            "{tab:?} sort={sort} album_sort={album_sort} letter {:?}",
                            ch as char
                        );
                    }
                }
            }
        }
    }

    /// The rail jumps to a VISUAL RANK. It used to jump to a position in `lib.songs` (DB order),
    /// so with any sort but TITLE the tap scrolled to an unrelated row — and it bucketed by title
    /// even when the list was ordered by artist, so it lit the wrong letters too. Walk every
    /// alphabetical sort and check the row the jump actually lands on.
    #[test]
    fn az_jump_uses_the_active_sorts_key_and_visual_rank() {
        let l = lib();
        for (sort, &sort_name) in SORTS.iter().enumerate() {
            let Some(key) = az_key_for(Tab::Songs, sort, 0) else {
                continue;
            };
            let order = song_order(&l, sort);
            for &ch in AZ_LETTERS {
                let Some(px) = az_scroll_for(Tab::Songs, &l, ch, sort, 0, None) else {
                    continue;
                };
                // Un-clamped rank: a jump near the end of the list clamps to max_scroll, so only
                // check the row when the offset still maps back exactly.
                if px % row_h(Tab::Songs) != 0 {
                    continue;
                }
                let rank = (px / row_h(Tab::Songs)) as usize;
                let hit = &l.songs[order[rank]];
                let landed = az_letter(&l, key, song_az_field(hit, key)) == ch;
                let clamped = px == max_scroll_px(Tab::Songs, &l, 0, None);
                assert!(
                    landed || clamped,
                    "SORT={} letter {:?} landed on {:?}",
                    sort_name,
                    ch as char,
                    hit.title
                );
            }
        }
    }

    /// LENGTH / ADDED / ALBUM / YEAR have no letter ordering, so the rail is hidden rather than
    /// shown pointing at arbitrary scroll offsets — and with it hidden, nothing may claim a jump.
    #[test]
    fn az_rail_is_absent_for_non_alphabetical_sorts() {
        let l = lib();
        for (sort, name) in SORTS.iter().enumerate() {
            let alphabetical = matches!(*name, "TITLE" | "ARTIST A-Z" | "ARTIST Z-A");
            assert_eq!(
                az_key_for(Tab::Songs, sort, 0).is_some(),
                alphabetical,
                "SORT {name}"
            );
            if !alphabetical {
                assert_eq!(
                    az_present(Tab::Songs, &l, sort, 0),
                    [false; 27],
                    "SORT {name}"
                );
                assert!(AZ_LETTERS.iter().all(|&ch| az_scroll_for(
                    Tab::Songs,
                    &l,
                    ch,
                    sort,
                    0,
                    None
                )
                .is_none()));
            }
        }
        for (album_sort, name) in ALBUM_SORTS.iter().enumerate() {
            let alphabetical = matches!(*name, "ARTIST" | "A-Z" | "PACKED" | "PINNED" | "EDGE");
            assert_eq!(
                az_key_for(Tab::Albums, 0, album_sort).is_some(),
                alphabetical,
                "ORDER {name}"
            );
        }
    }

    /// The row must ARM at exactly the travel the shell commits at. If the two ever drift, a row
    /// goes accent-coloured — promising "letting go queues this" — and then release does nothing,
    /// or the reverse: it queues silently with the row still looking un-armed.
    #[test]
    fn swipe_arms_at_the_same_travel_the_shell_commits_at() {
        // cinder-home/src/main.cpp classifies a horizontal swipe at `adx >= 60` on RAW travel, and
        // `swipe_offset` is the identity up to that point — so raw and offset agree at the edge.
        assert_eq!(swipe_offset(SWIPE_COMMIT_PX), SWIPE_COMMIT_PX);
        assert!(swipe_armed(swipe_offset(SWIPE_COMMIT_PX)));
        assert!(!swipe_armed(swipe_offset(SWIPE_COMMIT_PX - 1)));
        assert!(!swipe_armed(swipe_offset(-(SWIPE_COMMIT_PX - 1))));
        assert!(swipe_armed(swipe_offset(-SWIPE_COMMIT_PX)));
    }

    #[test]
    fn swipe_tracks_the_finger_then_resists_and_clamps() {
        assert_eq!(swipe_offset(0), 0);
        assert_eq!(swipe_offset(40), 40); // 1:1 below the commit point
        assert_eq!(swipe_offset(-40), -40); // symmetric
                                            // Past it, 40% of finger travel — still moving, visibly harder.
        assert_eq!(swipe_offset(160), SWIPE_COMMIT_PX + 40);
        // And never off the screen, however far the finger goes.
        assert_eq!(swipe_offset(100_000), SWIPE_MAX_PX);
        assert_eq!(swipe_offset(-100_000), -SWIPE_MAX_PX);
    }

    fn artist_lib() -> Library {
        let mut l = lib();
        l.songs.push(song("orphan", "Solo", "2:00", 900));
        l
    }

    #[test]
    fn an_artists_albums_are_in_title_order_whatever_their_year() {
        // Issue #61: arrival order read as random; then newest year first. Now title only.
        let mut l = artist_lib();
        let g = &mut l.album_groups[0].albums;
        g.reverse(); // A2 arrived first
        for a in g.iter_mut() {
            a.year = String::new();
            a.added = 0;
        }
        g[0].added = 9; // and most recently
        g[0].year = "2024".into(); // and is newer than A1
        g[1].year = "1999".into();
        let p = artist_page(&l, "One", true, 0);
        let names: Vec<&str> = p.albums.iter().map(|(_, a)| a.name.as_str()).collect();
        assert_eq!(names, ["A1", "A2"]);
    }

    /// The ALBUMS header cycles A–Z, newest, oldest; undated albums go last in both year orders.
    #[test]
    fn an_artists_albums_follow_the_chosen_order() {
        let mut l = artist_lib();
        let g = &mut l.album_groups[0].albums;
        g[0].year = "2001".into(); // A1
        g[1].year = String::new(); // A2: no year
        let order = |l: &Library, sort| {
            let p = artist_page(l, "One", true, sort);
            p.albums
                .iter()
                .map(|(_, a)| a.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(order(&l, 0), ["A1", "A2"]);
        assert_eq!(order(&l, 1), ["A1", "A2"], "undated after dated");
        assert_eq!(order(&l, 2), ["A1", "A2"], "undated after dated");
        l.album_groups[0].albums[1].year = "2010".into();
        assert_eq!(order(&l, 1), ["A2", "A1"]);
        assert_eq!(order(&l, 2), ["A1", "A2"]);
        // The header is the control, with two or more albums.
        let p = artist_page(&l, "One", true, 0);
        let top = artist_content_top();
        assert_eq!(artist_hit(&p, 0, top + 10), Some(ArtistHit::CycleSort));
    }

    #[test]
    fn artist_page_collects_that_artists_albums_and_tracks() {
        let l = artist_lib();
        let p = artist_page(&l, "One", true, 0);
        // Both of One's albums, and NOT Two's — with the flat indices the Album screen takes.
        assert_eq!(
            p.albums
                .iter()
                .map(|(f, a)| (*f, a.name.as_str()))
                .collect::<Vec<_>>(),
            vec![(0, "A1"), (1, "A2")]
        );
        // Every track of both albums, in album order, each labelled with its own album.
        assert_eq!(p.tracks.len(), 5); // A1 has 3, A2 has 2
        assert_eq!(p.tracks[0].album, "A1");
        assert_eq!(p.tracks[4].album, "A2");
        // An artist with tracks but no album rows still gets a page (the Songs fallback) rather
        // than an empty one, which is what the Artists tab's track count promised.
        let solo = artist_page(&l, "Solo", false, 0);
        assert!(solo.albums.is_empty());
        assert_eq!(solo.tracks.len(), 1);
        assert_eq!(solo.tracks[0].song.object_id, 900);
    }

    /// An artist with no album rows has nothing but its songs: they are never folded away, and
    /// their header is a caption there, not a control.
    #[test]
    fn an_artist_without_albums_always_shows_its_songs() {
        let mut l = artist_lib();
        l.album_groups.clear();
        let name = l
            .songs
            .first()
            .map(|s| s.artist.clone())
            .expect("the sample has songs");
        let p = artist_page(&l, &name, false, 0);
        assert!(p.songs_open);
        assert!(p
            .rows
            .iter()
            .any(|(_, r)| matches!(r, ArtistRowKind::Song(_))));
        assert_eq!(artist_hit(&p, 0, artist_content_top() + 4), None);
    }

    #[test]
    fn artist_hit_mirrors_the_rows_the_page_draws() {
        // Renders text; shares the crate-wide UI-scale lock. See text::scale_guard.
        let _scale = crate::text::scale_guard();
        let l = artist_lib();
        let p = artist_page(&l, "One", true, 0);
        let top = artist_content_top();
        // The ALBUMS header is the order control (two albums here).
        assert_eq!(
            artist_hit(&p, 0, top + ARTIST_SONGS_H / 2),
            Some(ArtistHit::CycleSort)
        );
        // First album row → its FLAT index, which is what opens the Album drill-in.
        let a0 = top + ARTIST_SONGS_H + ARTIST_ALBUM_RH() / 2;
        assert_eq!(artist_hit(&p, 0, a0), Some(ArtistHit::Album(0)));
        assert_eq!(
            artist_hit(&p, 0, a0 + ARTIST_ALBUM_RH()),
            Some(ArtistHit::Album(1))
        );
        // First track row, past both album rows and the SONGS header.
        let s0 = top + ARTIST_SEC_H + 2 * ARTIST_ALBUM_RH() + ARTIST_SEC_H + ARTIST_TRACK_RH() / 2;
        assert_eq!(artist_hit(&p, 0, s0), Some(ArtistHit::Track(0)));
        assert_eq!(
            artist_hit(&p, 0, s0 + ARTIST_TRACK_RH()),
            Some(ArtistHit::Track(1))
        );
        // Scrolling shifts what is under the same y by exactly the scroll.
        assert_eq!(
            artist_hit(&p, ARTIST_TRACK_RH(), s0),
            Some(ArtistHit::Track(1))
        );
        // Above the content and below the list are both misses.
        assert_eq!(artist_hit(&p, 0, top - 1), None);
        assert_eq!(artist_hit(&p, 0, LIST_BOTTOM), None);
    }
}

// ── Genre filter picker ─────────────────────────────────────────────────────────────────────────
// A picker, not a browse tab. 95 genres on the reference device is far too many for a chip cycle
// and far too few to earn a place in a four-tab strip — and a genre is a way of narrowing the
// library you already have, not a separate library.
//
// Row 0 is always "All genres", so clearing the filter is the same gesture as setting one and needs
// no second control.

/// Row height in the picker.
#[allow(non_snake_case)]
pub fn GENRE_RH() -> i32 {
    crate::scale::PICKER_ROW_H()
}

/// Screen-y of the first picker row.
pub const GENRE_TOP: i32 = crate::chrome::HEADER_BOTTOM;

/// Rows above the genre list: 0 = the "Hi-Res only" toggle, 1 = "All genres".
///
/// Hi-Res lives IN the sheet rather than as a second control on the 32px strip. Splitting that
/// strip would have made two small targets out of one already-small one, on a device whose only
/// input is a finger — and the two axes AND together, so a sheet that shows both at once is also
/// the honest picture of what is filtering.
pub const GENRE_HEAD_ROWS: usize = 2;
pub const GENRE_ROW_HIRES: usize = 0;
pub const GENRE_ROW_ALL: usize = 1;

/// Total scrollable height: the two header rows plus one per genre.
pub fn genre_content_h(lib: &Library) -> i32 {
    (lib.genres.len() + GENRE_HEAD_ROWS) as i32 * GENRE_RH()
}

pub fn genre_max_scroll_px(lib: &Library) -> i32 {
    (genre_content_h(lib) - (LIST_BOTTOM - GENRE_TOP)).max(0)
}

/// Which picker row is under `y` at this scroll? `GENRE_ROW_HIRES` and `GENRE_ROW_ALL` are the two
/// header rows; `Some(n)` beyond them is `lib.genres[n - GENRE_HEAD_ROWS]`. Shares its arithmetic
/// with `genre_render`, so the two cannot disagree.
pub fn genre_row_at(lib: &Library, y: i32, scroll_px: i32) -> Option<usize> {
    if !(GENRE_TOP..LIST_BOTTOM).contains(&y) {
        return None;
    }
    let r = ((y - GENRE_TOP + scroll_px.max(0)) / GENRE_RH()) as usize;
    (r < lib.genres.len() + GENRE_HEAD_ROWS).then_some(r)
}

pub fn genre_render(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    lib: &Library,
    scroll_px: i32,
    sbar_active: bool,
) {
    let scroll = scroll_px.clamp(0, genre_max_scroll_px(lib));
    c.fill(t.bg);
    let cap = format!("{} GENRES", lib.genres.len());
    let y0 = crate::chrome::header(c, t, f, "Filter", Some(&cap));
    c.set_clip_y(y0, LIST_BOTTOM);

    // Only the visible window, like every other long list here — 95 rows is more than a screen.
    let first = ((scroll / GENRE_RH()).max(0)) as usize;
    for r in first..lib.genres.len() + GENRE_HEAD_ROWS {
        let y = GENRE_TOP + r as i32 * GENRE_RH() - scroll;
        if y >= LIST_BOTTOM {
            break;
        }
        // The Hi-Res row is a TOGGLE, so it shows its own on-state; the genre rows are a
        // single-choice list, so exactly one of them is lit.
        let (name, count, on) = match r {
            GENRE_ROW_HIRES => (
                "Hi-Res only".to_string(),
                lib.hires_tracks,
                lib.filter_hires,
            ),
            GENRE_ROW_ALL => (
                "All genres".to_string(),
                lib.songs.len() as u32,
                lib.filter_genre.is_none(),
            ),
            _ => {
                let g = &lib.genres[r - GENRE_HEAD_ROWS];
                (g.name.clone(), g.tracks, lib.filter_genre == Some(g.id))
            }
        };
        if on {
            sel_mark(c, t, f, y, GENRE_RH());
            fill_rect(c, 0, y, 4, GENRE_RH(), t.acc);
        }
        let cy = y + GENRE_RH() / 2;
        let ns = body_label(
            t,
            Family::Sans,
            Weight::SemiBold,
            crate::scale::ROW,
            if on { t.acc } else { t.ink },
        );
        text::draw(
            c,
            f,
            22.0,
            (cy + 5) as f32,
            &crate::widgets::fit(f, &name, &ns, 320.0),
            &ns,
        );
        let cs = lib_sty(t, Family::Mono, Weight::Regular, 12.0, t.faint, 0.06);
        let cl = format!("{count}");
        let w = text::measure(f, &cl, &cs);
        text::draw(c, f, 452.0 - w, (cy + 5) as f32, &cl, &cs);
        // The two axes are independent, so the sheet says so: a rule under the Hi-Res row that is
        // heavier than the row separators, rather than letting it read as the first genre.
        hline(
            c,
            y + GENRE_RH(),
            if r == GENRE_ROW_HIRES { t.dim } else { t.line },
        );
    }
    c.clear_clip();
    scrollbar(
        c,
        t,
        GENRE_TOP,
        LIST_BOTTOM,
        scroll,
        genre_content_h(lib),
        sbar_active,
    );
}

#[cfg(test)]
mod grad_cache_tests {
    use super::*;
    use crate::theme::Theme;

    /// The cached fallback must draw EXACTLY what the uncached one did.
    ///
    /// This is the whole risk of the optimisation: a swatch that is one shade off is invisible in
    /// review and permanent in the product. `art` already pins `gradient_image` to `block` at a
    /// given opacity; this pins the call site, including the decision to bake the opacity in and
    /// blit at 1.0 rather than blend a second time on the way out.
    #[test]
    fn cached_gradient_matches_an_uncached_block_exactly() {
        for t in [Theme::day(), Theme::night()] {
            for (name, size, op) in [
                ("Rumours", THUMB_PX, 1.0_f32),
                ("Kind Of Blue", THUMB_PX, 0.62),
                ("Selected Ambient Works 85-92", COVER_PX, 0.44),
                ("", THUMB_PX, 0.5),
            ] {
                let lib = Library::sample();

                let mut want = Canvas::new();
                art::block(&mut want, &t, 10, 20, size, size, name, op);

                // twice: the second call must come from the cache and be identical
                let mut got = Canvas::new();
                thumb(&mut got, &t, &lib, -1, name, 10, 20, size, op);
                let mut got2 = Canvas::new();
                thumb(&mut got2, &t, &lib, -1, name, 10, 20, size, op);

                assert_eq!(want.buf, got.buf, "first draw differs for {name:?} @{op}");
                assert_eq!(want.buf, got2.buf, "cached draw differs for {name:?} @{op}");
            }
        }
    }

    /// A long scroll through a coverless library must not grow the cache without bound — this
    /// device has aborted an allocator over render-path churn before.
    #[test]
    fn cache_is_capped() {
        let t = Theme::day();
        let lib = Library::sample();
        let mut c = Canvas::new();
        for i in 0..(art::grad_cache_max() * 3) {
            thumb(
                &mut c,
                &t,
                &lib,
                -1,
                &format!("album {i}"),
                0,
                0,
                THUMB_PX,
                1.0,
            );
        }
        let n = art::grad_cache_len();
        assert!(
            n <= art::grad_cache_max(),
            "cache grew to {n}, cap is {}",
            art::grad_cache_max()
        );
    }
}
