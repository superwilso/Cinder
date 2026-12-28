//! The files a theme brings in its own folder (`docs/PLAN_v0.5.md` Themes v2): a background
//! picture (`picture.background`, and `.night`), a frame over the cover (`picture.frame`), stickers
//! (`picture.sticker.1`..`4`), button icons (`picture.icon.<button>`) and a
//! font (`type.font.file`). The keys are read with the rest of `theme.conf` (the name only, so the
//! editor's module can take them as text); [`attach`] reads the files, checks them and holds them
//! in the smallest form the canvas draws from: the background as RGB565, 768 KB each; the frame
//! as it came, at most 480 x 480 x 4 bytes; the font as the parsed face.
//!
//! cinder-ui has no image decoder: the loader (cinder-core's PNG reader, in the player and the host)
//! is handed in as a [`Decode`].

use super::DataLook;
use crate::canvas::{Canvas, H, W};
use crate::palette::{self, Palette};
use crate::scene::sheets;
use crate::text::Font;
use crate::theme::{Accent, Theme, Tokens};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// The keys, in the order `Files::names` holds them.
pub const KEYS: [&str; N_KEYS] = [
    "picture.background",
    "picture.background.night",
    "picture.frame",
    "type.font.file",
    "picture.sticker.1",
    "picture.sticker.2",
    "picture.sticker.3",
    "picture.sticker.4",
    "picture.icon.play",
    "picture.icon.pause",
    "picture.icon.next",
    "picture.icon.prev",
    "picture.icon.shuffle",
    "picture.icon.repeat",
];
const N_KEYS: usize = 14;
/// Where the stickers and the icons start in `KEYS`.
const STICKER: usize = 4;
const ICON: usize = 8;
/// A sticker's and an icon's longest side.
pub const MAX_STICKER: usize = 192;
pub const MAX_ICON: usize = 96;
/// What each key's file may end in.
fn exts(i: usize) -> &'static [&'static str] {
    if i == 3 {
        &["ttf", "otf"]
    } else {
        &["png"]
    }
}
/// Whether `picture.background` is read. OFF: a full-screen picture is drawn two or three times a
/// frame and the host measure came to +66 % at best over Cinder's frame (budget 10 %), so the keys
/// are refused as not supported yet. Everything else here is built and tested; flip this to use it.
pub const BACKGROUNDS: bool = false;
/// The whole folder, one picture, the font.
pub const MAX_FOLDER: u64 = 4 << 20;
pub const MAX_PICTURE: u64 = 1 << 20;
pub const MAX_FONT: u64 = 1 << 20;
/// The frame's longest side.
pub const MAX_FRAME: usize = 480;

/// A PNG as width, height and RGBA bytes, or why it cannot be read.
pub type Decode = fn(&[u8]) -> Result<(usize, usize, Vec<u8>), String>;

/// The cover frame: straight-alpha `0xAARRGGBB`.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
    /// Each row's runs of columns that are not fully transparent, so a border costs its ink.
    pub runs: Vec<Vec<(usize, usize)>>,
}

impl Frame {
    #[cfg(test)]
    pub(crate) fn plain(w: usize, h: usize, argb: u32) -> Frame {
        Frame::new(w, h, vec![argb; w * h])
    }

    fn new(w: usize, h: usize, px: Vec<u32>) -> Frame {
        let runs = px
            .chunks(w)
            .map(|row| {
                let mut runs: Vec<(usize, usize)> = Vec::new();
                for x in (0..row.len()).filter(|&x| row[x] >> 24 != 0) {
                    match runs.last_mut() {
                        Some(r) if r.1 == x => r.1 = x + 1,
                        _ => runs.push((x, x + 1)),
                    }
                }
                runs
            })
            .collect();
        Frame { w, h, px, runs }
    }
}

/// The font a theme brings, compared by identity.
#[derive(Clone)]
pub struct FontRef(pub Arc<Font>);

impl PartialEq for FontRef {
    fn eq(&self, o: &FontRef) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

impl std::ops::Deref for FontRef {
    type Target = Font;
    fn deref(&self) -> &Font {
        &self.0
    }
}

/// What a theme names (`names`, by `KEYS`) and, once [`attach`]ed, what it holds.
#[derive(Clone, Default, PartialEq)]
pub struct Files {
    pub names: [Option<String>; N_KEYS],
    /// Where each sticker's top-left corner sits on the panel.
    pub sticker_at: [(i32, i32); 4],
    pub stickers: [Option<Arc<Frame>>; 4],
    /// Play, pause, next, previous, shuffle, repeat: drawn as they are in place of Cinder's icon.
    pub icons: [Option<Arc<Frame>>; 6],
    /// 480 x 800 RGB565.
    pub bg: Option<Arc<[u16]>>,
    pub bg_night: Option<Arc<[u16]>>,
    pub frame: Option<Arc<Frame>>,
    pub font: Option<FontRef>,
    /// Set in `look::active`, which does not hold `font`: the theme has one, and `look::worn` it.
    pub own_font: bool,
}

impl std::fmt::Debug for Files {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Files")
            .field("names", &self.names)
            .field("bytes", &self.bytes())
            .finish()
    }
}

impl Files {
    /// Bytes of pixels held (the font is parsed in place: its file's size is what it costs).
    pub fn bytes(&self) -> usize {
        let bg = |p: &Option<Arc<[u16]>>| p.as_ref().map_or(0, |p| p.len() * 2);
        let fr = |f: &Option<Arc<Frame>>| f.as_ref().map_or(0, |f| f.px.len() * 4);
        bg(&self.bg)
            + bg(&self.bg_night)
            + fr(&self.frame)
            + self
                .stickers
                .iter()
                .chain(&self.icons)
                .map(fr)
                .sum::<usize>()
    }
}

/// Take `key = v` (from `parse_lenient`): the name must be a plain file name of the right kind.
pub(super) fn set(d: &mut DataLook, key: &str, v: &str) -> Result<(), String> {
    let i = KEYS.iter().position(|k| *k == key).unwrap_or(0);
    // A sticker is `file.png @ x,y`.
    let (v, pos) = match v.split_once('@') {
        Some((n, p)) if (STICKER..ICON).contains(&i) => (n.trim(), Some(p.trim())),
        _ if (STICKER..ICON).contains(&i) => {
            return Err(
                "a file in the theme's own folder and where it goes: `sticker.png @ 56,50`".into(),
            )
        }
        _ => (v, None),
    };
    if !plain_name(v, exts(i)) {
        let (a, w) = (exts(i).join(" or ."), "a file in the theme's own folder");
        return Err(format!(
            "{w}, a plain name (letters, digits, . - _) ending .{a}"
        ));
    }
    if let Some(p) = pos {
        d.files.sticker_at[i - STICKER] = crate::slots::at(Some(p), "`sticker.png @ 56,50`")?;
    }
    d.files.names[i] = Some(v.to_string());
    Ok(())
}

/// Whether `v` names a file of the theme's own folder, ending in one of `exts`.
pub(crate) fn plain_name(v: &str, exts: &[&str]) -> bool {
    let ext = v.rsplit_once('.').map_or("", |(_, e)| e);
    !v.is_empty()
        && v.len() <= 64
        && !v.starts_with('.')
        && !v.contains("..")
        // The characters Flint and the shared list (one line, split at spaces) take.
        && v.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        && exts.iter().any(|e| e.eq_ignore_ascii_case(ext))
}

/// The file `key` names: not a link, at most `max` bytes.
fn read(dir: &Path, key: &str, name: &str, max: u64) -> Result<Vec<u8>, String> {
    let path = dir.join(name);
    super::guard(&path, max).map_err(|e| format!("`{key}`: {name}: {e}"))?;
    std::fs::read(&path).map_err(|e| format!("`{key}`: {name}: {e}"))
}

/// Where a variation's files are when its own folder lacks them: its base's folder, or the
/// bundle's copy of it. Nothing for any other theme.
enum Under {
    Folder(std::path::PathBuf),
    Held(BTreeMap<String, Vec<u8>>),
}

fn under(d: &DataLook, dir: &Path) -> Under {
    let Some(of) = d.of.as_deref().filter(|_| !d.whole) else {
        return Under::Held(BTreeMap::new());
    };
    // A built-in has no files, and no folder of its name is a theme.
    let folder = (dir.parent().unwrap_or(Path::new(""))).join(of);
    match folder.is_dir() && !super::BUILTIN.iter().any(|b| b.0 == of) {
        true => Under::Folder(folder),
        false => Under::Held(super::bundle::files_of(of)),
    }
}

/// Each file of `dir` and its size.
fn sizes(dir: &Path) -> impl Iterator<Item = (std::ffi::OsString, u64)> {
    (std::fs::read_dir(dir).into_iter().flatten().flatten())
        .filter_map(|e| Some((e.file_name(), e.metadata().ok()?.len())))
}

/// Read and check the files `d` names, which sit in `dir` (or, for a variation, in its base's); holds
/// them in `d.files`. Every problem comes back; with any, `d` is not to be used. `palettes` resolve
/// the colours the text is held to.
pub fn attach(d: &mut DataLook, dir: &Path, decode: Decode, palettes: &[Palette]) -> Vec<String> {
    if d.files.names.iter().all(Option::is_none) && d.sheets.is_empty() {
        return Vec::new();
    }
    let under = under(d, dir);
    // By name, its own over the base's: the limit is on what the theme is drawn from.
    let mut held: BTreeMap<_, _> = match &under {
        Under::Folder(b) => sizes(b).collect(),
        Under::Held(h) => (h.iter())
            .map(|(n, b)| (n.into(), b.len() as u64))
            .collect(),
    };
    held.extend(sizes(dir));
    let there = |dir: &Path, name: &str| std::fs::symlink_metadata(dir.join(name)).is_ok();
    let take = |key: &str, name: &str, max: u64| {
        match &under {
            _ if there(dir, name) => {}
            Under::Folder(b) if there(b, name) => return read(b, key, name, max),
            Under::Folder(_) => {}
            Under::Held(h) => {
                if let Some(b) = h.get(name) {
                    super::size_ok(b.len() as u64, max)
                        .map_err(|e| format!("`{key}`: {name}: {e}"))?;
                    return Ok(b.clone());
                }
            }
        }
        read(dir, key, name, max)
    };
    let mut errs = load(d, held.values().sum(), &take, decode);
    errs.extend(settle(d, palettes));
    errs
}

/// The files `d` names, out of `held` (name → bytes) instead of a folder: what the editor has been
/// given so far. The problems, and the names `held` lacks: those are left out of the drawing.
/// [`settle`] comes after, as `attach` does it.
pub fn attach_held(
    d: &mut DataLook,
    held: &BTreeMap<String, Vec<u8>>,
    decode: Decode,
) -> (Vec<String>, Vec<String>) {
    let names = d.files.names.clone();
    let mut missing: Vec<String> = Vec::new();
    for n in d.files.names.iter_mut() {
        if let Some(name) = n.take_if(|n| !held.contains_key(n.as_str())) {
            if !missing.contains(&name) {
                missing.push(name);
            }
        }
    }
    // A sheet not given yet is left out of the drawing too.
    let sheets = d.sheets.clone();
    for s in d.sheets.iter_mut() {
        if let Some(name) = s.file.take_if(|n| !held.contains_key(n.as_str())) {
            if !missing.contains(&name) {
                missing.push(name);
            }
        }
    }
    let used: std::collections::BTreeSet<&String> = (d.files.names.iter().flatten())
        .chain(d.sheets.iter().filter_map(|s| s.file.as_ref()))
        .collect();
    let folder = used.iter().map(|n| held[*n].len() as u64).sum();
    let take = |key: &str, name: &str, max: u64| {
        let b = &held[name];
        super::size_ok(b.len() as u64, max).map_err(|e| format!("`{key}`: {name}: {e}"))?;
        Ok(b.clone())
    };
    let errs = load(d, folder, &take, decode);
    d.files.names = names;
    for (s, was) in d.sheets.iter_mut().zip(sheets) {
        s.file = was.file;
    }
    (errs, missing)
}

/// Read and check the files `d` names: `take(key, name, max)` gives the file `key` names, `folder`
/// is what they all weigh.
fn load(
    d: &mut DataLook,
    folder: u64,
    take: &dyn Fn(&str, &str, u64) -> Result<Vec<u8>, String>,
    decode: Decode,
) -> Vec<String> {
    let names = d.files.names.clone();
    let mut errs = Vec::new();
    if folder > MAX_FOLDER {
        errs.push(format!(
            "the folder holds {folder} bytes, at most {MAX_FOLDER} (4 MB): make the pictures smaller"
        ));
    }
    let named = |i: usize| names[i].is_some();
    let file = |i: usize, max: u64| take(KEYS[i], names[i].as_deref().unwrap_or_default(), max);
    let pic = |i: usize, errs: &mut Vec<String>| -> Option<(usize, usize, Vec<u8>)> {
        let bytes = file(i, MAX_PICTURE).map_err(|e| errs.push(e)).ok()?;
        let name = names[i].as_deref().unwrap_or_default();
        // The largest any of these may be is the background: nothing wider is decoded at all.
        if let Some((w, h)) = sheets::png_size(&bytes).filter(|s| s.0 > H || s.1 > H) {
            errs.push(format!(
                "`{}`: {name} is {w} x {h}, far larger than a theme needs",
                KEYS[i]
            ));
            return None;
        }
        decode(&bytes)
            .map_err(|e| errs.push(format!("`{}`: {name}: {e}", KEYS[i])))
            .ok()
            .and_then(|p| {
                let (w, h) = (p.0, p.1);
                let most = |m: usize| w.max(h) > m || w == 0 || h == 0;
                let wrong = match i {
                    0 | 1 => (w, h) != (W, H),
                    2 => w != h || w > MAX_FRAME || w == 0,
                    STICKER..ICON => most(MAX_STICKER),
                    _ => most(MAX_ICON),
                };
                if wrong {
                    let want = match i {
                        0 | 1 => "exactly 480 x 800".to_string(),
                        2 => format!("square, at most {MAX_FRAME} x {MAX_FRAME}"),
                        STICKER..ICON => format!("at most {MAX_STICKER} x {MAX_STICKER}"),
                        _ => format!("at most {MAX_ICON} x {MAX_ICON}"),
                    };
                    errs.push(format!(
                        "`{}`: {name} is {w} x {h}, it must be {want}",
                        KEYS[i]
                    ));
                }
                (!wrong).then_some(p)
            })
    };
    let rgb565 = |p: (usize, usize, Vec<u8>)| -> Arc<[u16]> {
        p.2.as_chunks::<4>()
            .0
            .iter()
            .map(|c| ((c[0] as u16 >> 3) << 11) | ((c[1] as u16 >> 2) << 5) | (c[2] as u16 >> 3))
            .collect()
    };
    for i in 0..2 {
        if named(i) {
            let p = pic(i, &mut errs).map(rgb565);
            *if i == 0 {
                &mut d.files.bg
            } else {
                &mut d.files.bg_night
            } = p;
        }
    }
    let argb = |(w, h, p): (usize, usize, Vec<u8>)| {
        let px = (p.as_chunks::<4>().0.iter())
            .map(|c| u32::from_be_bytes([c[3], c[0], c[1], c[2]]))
            .collect();
        Arc::new(Frame::new(w, h, px))
    };
    if named(2) {
        d.files.frame = pic(2, &mut errs).map(argb);
    }
    for (i, slot) in d.files.stickers.iter_mut().enumerate() {
        if named(STICKER + i) {
            *slot = pic(STICKER + i, &mut errs).map(argb);
        }
    }
    for (i, slot) in d.files.icons.iter_mut().enumerate() {
        if named(ICON + i) {
            *slot = pic(ICON + i, &mut errs).map(argb);
        }
    }
    if named(3) {
        match file(3, MAX_FONT) {
            Err(e) => errs.push(e),
            Ok(b) => match crate::text::parse_font(b) {
                Some(f) => d.files.font = Some(FontRef(Arc::new(f))),
                None => errs.push(format!(
                    "`type.font.file`: {} is not a font Cinder can read (use a .ttf or .otf)",
                    names[3].as_deref().unwrap_or_default()
                )),
            },
        }
    }
    let sheet = |key: &str, name: &str| take(key, name, MAX_PICTURE);
    sheets::load(&mut d.sheets, &sheet, decode, &mut errs);
    errs
}

/// The checks that hang on the rest of the theme, once its files are in: a sticker that runs off the
/// panel (it is let go) and text a background hides.
pub fn settle(d: &mut DataLook, palettes: &[Palette]) -> Vec<String> {
    let mut errs = Vec::new();
    for i in 0..4 {
        let at = d.files.sticker_at[i];
        let name = d.files.names[STICKER + i].as_deref().unwrap_or_default();
        if let Some(f) = d.files.stickers[i]
            .take_if(|f| at.0 + f.w as i32 > W as i32 || at.1 + f.h as i32 > H as i32)
        {
            errs.push(format!(
                "`{}`: {name} is {} x {} and at {},{} it runs off the screen",
                KEYS[STICKER + i],
                f.w,
                f.h,
                at.0,
                at.1
            ));
        }
    }
    // Here, not where the sheets are read: the editor keeps what it has read while the lines move.
    errs.extend(sheets::check(&d.sheets, &d.sizes.scene));
    let tokens = d.own_tokens(palettes).0;
    errs.extend(d.files.unreadable(&tokens).into_iter().flatten());
    let skins = super::skin::check(&d.skins, &d.sheets);
    errs.extend(match skins.is_empty() {
        true => super::skin::unreadable(d, &tokens)
            .into_iter()
            .map(|e| e.1)
            .collect(),
        false => skins,
    });
    errs
}

/// The luminance 2 % of the picture is darker than, and 2 % lighter than, as the panel shows it
/// at night's dim `dim` per cent. Over the whole picture, a stray pixel apart.
pub(super) fn spread(p: &[u16], dim: u32) -> (f32, f32) {
    let lin = |v: u32| {
        let s = (v * dim.min(100) / 100) as f32 / 255.0;
        if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    let tab = |n: u32| -> Vec<f32> { (0..n).map(|v| lin((v * 255 + n / 2) / (n - 1))).collect() };
    let (lr, lg, lb) = (tab(32), tab(64), tab(32));
    // Bins of the square root of the luminance, so the dark end keeps its resolution.
    let mut hist = [0u32; 1024];
    for &v in p {
        let l = 0.2126 * lr[(v >> 11) as usize]
            + 0.7152 * lg[((v >> 5) & 63) as usize]
            + 0.0722 * lb[(v & 31) as usize];
        hist[((l.sqrt() * 1023.0) as usize).min(1023)] += 1;
    }
    let at = |n: usize| {
        let (mut seen, mut bin) = (0, 0);
        while bin < 1023 && seen + hist[bin] as usize <= n {
            seen += hist[bin] as usize;
            bin += 1;
        }
        let l = bin as f32 / 1023.0;
        l * l
    };
    (at(p.len() / 50), at(p.len() - p.len() / 50 - 1))
}

/// The contrast `c` keeps against a ground between the two luminances of [`spread`].
pub(super) fn against(c: embedded_graphics::pixelcolor::Rgb888, (lo, hi): (f32, f32)) -> f32 {
    let l = palette::luminance(c);
    if (lo..=hi).contains(&l) {
        1.0
    } else {
        palette::contrast_l(l, lo).min(palette::contrast_l(l, hi))
    }
}

impl Files {
    /// Why each of the day and the night picture cannot sit behind `tokens`' text: its ink and dim
    /// colours must keep the contrast palettes are held to against the picture's lightest and its
    /// darkest part (or the picture holds them in its range, where the text would vanish).
    pub fn unreadable(&self, tokens: &Tokens) -> [Vec<String>; 2] {
        let one = |pic: &Option<Arc<[u16]>>, night: bool, key: &str| {
            let (mode, f) = if night {
                ("night", palette::NIGHT)
            } else {
                ("day", palette::DAY)
            };
            let mut out = Vec::new();
            let Some(p) = pic else { return out };
            let th = tokens.theme(night, Accent::Amber);
            let (lo, hi) = spread(p, th.dim_pct);
            for (what, c, need) in [("ink", th.ink, f.ink), ("dim", th.dim, f.dim)] {
                let got = against(c, (lo, hi));
                if got < need {
                    out.push(format!(
                        "`{key}`: the {mode} text colour {mode}.{what} reaches contrast {got:.2} on the picture's lightest or darkest part, needs {need:.2}: make the picture plainer or change {mode}.{what}"
                    ));
                }
            }
            out
        };
        [
            one(&self.bg, false, KEYS[0]),
            one(&self.bg_night, true, KEYS[1]),
        ]
    }

    /// `self` with the pictures that cannot sit behind `tokens`' text left out: the listener's
    /// choice of another palette may bring colours the picture was not made for.
    pub fn readable_for(&self, tokens: &Tokens) -> Files {
        let bad = self.unreadable(tokens);
        let mut f = self.clone();
        if !bad[0].is_empty() {
            f.bg = None;
        }
        if !bad[1].is_empty() {
            f.bg_night = None;
        }
        f
    }
}

/// Clear rows `y..y + h` across the panel to the page: the theme's `skin.page`, else
/// [`clear_np`]'s. The one place a v0.5 screen is cleared.
pub fn clear(c: &mut Canvas, t: &Theme, y: i32, h: i32) {
    if !super::skin::page(c, t, (0, y, W as i32, h)) {
        clear_np(c, t, y, h);
    }
}

/// [`clear`] for Now Playing, whose pictures are its own: the background picture or colour, and
/// the pattern on it.
pub fn clear_np(c: &mut Canvas, t: &Theme, y: i32, h: i32) {
    ground(c, t, y, h);
    super::pattern::draw(c, t, super::active().pattern, y, h);
}

fn ground(c: &mut Canvas, t: &Theme, y: i32, h: i32) {
    let look = super::worn();
    let f = &look.files;
    let pic = if t.night { &f.bg_night } else { &f.bg };
    let Some(p) = pic else {
        return match super::parts::fade(super::active(), t.night) {
            Some((to, split)) => fade(c, t, to, split, y, h),
            None => crate::widgets::fill_rect(c, 0, y, W as i32, h, t.bg),
        };
    };
    let dim = t.dim_pct.min(100);
    let tab = |n: u32, shift: u32| -> Vec<u32> {
        (0..n)
            .map(|v| (((v * 255 + n / 2) / (n - 1)) * dim / 100) << shift)
            .collect()
    };
    let (tr, tg, tb) = (tab(32, 16), tab(64, 8), tab(32, 0));
    for yy in y.max(0)..(y + h).min(H as i32) {
        let Some((skip, dst)) = c.row_run(yy, 0, W) else {
            continue;
        };
        let src = &p[yy as usize * W + skip..];
        if dim >= 100 {
            for (d, &v) in dst.iter_mut().zip(src) {
                let (r, g, b) = ((v as u32 >> 11) & 31, (v as u32 >> 5) & 63, v as u32 & 31);
                *d = (((r << 3) | (r >> 2)) << 16)
                    | (((g << 2) | (g >> 4)) << 8)
                    | ((b << 3) | (b >> 2));
            }
            continue;
        }
        for (d, &v) in dst.iter_mut().zip(src) {
            *d = tr[(v >> 11) as usize] | tg[((v >> 5) & 63) as usize] | tb[(v & 31) as usize];
        }
    }
}

/// Rows `y..y + h` from `bg` at the panel's top to `to` at its foot, or `bg` down to row `split`
/// and `to` below (`day.bg.to`, `.split`): one fill a row, as a plain clear is one fill.
fn fade(c: &mut Canvas, t: &Theme, to: u32, split: Option<i32>, y: i32, h: i32) {
    use embedded_graphics::pixelcolor::{Rgb888, RgbColor};
    let to = super::parts::scaled(to, if t.night { Theme::NIGHT_DIM_PCT } else { 100 });
    let last = H as i32 - 1;
    for yy in y.max(0)..(y + h).min(H as i32) {
        let col = match split {
            Some(s) if yy >= s => to,
            Some(_) => t.bg,
            None => {
                let mix = |a: u8, b: u8| {
                    ((a as i32 * (last - yy) + b as i32 * yy + last / 2) / last) as u8
                };
                Rgb888::new(
                    mix(t.bg.r(), to.r()),
                    mix(t.bg.g(), to.g()),
                    mix(t.bg.b(), to.b()),
                )
            }
        };
        crate::widgets::fill_rect(c, 0, yy, W as i32, 1, col);
    }
}

#[cfg(test)]
mod tests;
