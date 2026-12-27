//! A cassette tape folder (`docs/STYLES.md`): an 800×480 picture, a `config.txt` and a reel. It
//! becomes a turned page of its own: the picture, the reel's frames on one sheet, the song's
//! lines, and the taps v0.4 has (`crate::tape::tap_at`).

use super::{Import, Sheet, MAX_SIDE};
use crate::art::Image;
use crate::scene::MOST_PIXELS;
use crate::tape::{parse_config, Config, Field, LH, LW};

/// More reel frames than this are left out.
const MAX_FRAMES: usize = 120;
/// The most characters a theme's words hold (`decor`).
const LONGEST: usize = 80;
/// The text's size on the tape, and the height `decor` gives a line of it.
const TEXT_PX: i32 = 22;
const TEXT_H: i32 = TEXT_PX * 12 / 10;

/// A tape folder's files, read.
pub struct TapeFiles<'a> {
    pub picture: &'a [u8],
    /// `config.txt`; empty when there is none.
    pub config: &'a str,
    /// The reel's pictures in name order, or, with `atlas`, the one atlas picture.
    pub reel: &'a [Vec<u8>],
    /// `atlas.txt`: a line `x y w h` for each frame.
    pub atlas: Option<&'a str>,
}

/// JPEG, PNG, BMP or `.pkm` to pixels: the player's is `cinder_core::art_load::decode`.
pub type TapeDecode = fn(&[u8]) -> Option<Image>;

/// A decoded picture within the limits.
fn picture(bytes: &[u8], decode: TapeDecode) -> Option<Image> {
    decode(bytes).filter(|i| {
        let side = 1..=MAX_SIDE;
        side.contains(&i.w) && side.contains(&i.h) && i.rgb.len() == i.w * i.h * 3
    })
}

/// The `w`×`h` piece of `img` at (`x`, `y`); None when it does not fit inside.
fn crop(img: &Image, x: usize, y: usize, w: usize, h: usize) -> Option<Image> {
    if w == 0 || h == 0 || x.checked_add(w)? > img.w || y.checked_add(h)? > img.h {
        return None;
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    for row in y..y + h {
        let o = (row * img.w + x) * 3;
        rgb.extend_from_slice(&img.rgb[o..o + w * 3]);
    }
    Some(Image { w, h, rgb })
}

/// The reel's frames, and the one cell size that holds each.
struct Reel {
    frames: Vec<Image>,
    cell: (usize, usize),
    room: usize,
    /// Every how many of the folder's frames is kept: more than one when all would not fit.
    step: usize,
}

impl Reel {
    /// How many of `n` cells stand side by side, and in how many rows: the fewest empty cells, then
    /// the widest.
    fn grid(n: usize, (w, h): (usize, usize)) -> (usize, usize) {
        (1..=n.min(MAX_SIDE / w).max(1))
            .rev()
            .map(|across| (across, n.div_ceil(across)))
            .filter(|(_, rows)| rows * h <= MAX_SIDE)
            .min_by_key(|(across, rows)| across * rows)
            .unwrap_or((1, n))
    }

    /// Take `img`, the folder's frame `nth`; false ends the reel. When its sheet would pass the
    /// limits, every second frame goes and the rest show twice as long: the loop stays whole.
    fn push(&mut self, nth: usize, img: Image) -> bool {
        if nth >= MAX_FRAMES {
            return false;
        }
        // No more of a frame than the page has can show.
        let (w, h) = (img.w.min(LW as usize), img.h.min(LH as usize));
        let cell = (self.cell.0.max(w), self.cell.1.max(h));
        while nth.is_multiple_of(self.step) {
            let (across, rows) = Reel::grid(self.frames.len() + 1, cell);
            let tall = rows * cell.1;
            if tall <= MAX_SIDE && across * cell.0 * tall <= self.room {
                let img = match (w, h) == (img.w, img.h) {
                    true => Some(img),
                    false => crop(&img, 0, 0, w, h),
                };
                self.cell = cell;
                self.frames.extend(img);
                return true;
            }
            if self.frames.is_empty() {
                return false;
            }
            let mut n = 0;
            self.frames.retain(|_| {
                n += 1;
                n % 2 == 1
            });
            self.step *= 2;
        }
        true
    }

    /// Every frame in one sheet, a smaller one in the middle of its cell.
    fn sheet(&self) -> (Sheet, usize) {
        let (cw, ch) = self.cell;
        let (across, rows) = Reel::grid(self.frames.len(), self.cell);
        let (w, h) = (across * cw, rows * ch);
        let mut px = vec![0u32; w * h];
        for (n, f) in self.frames.iter().enumerate() {
            let x = n % across * cw + (cw - f.w) / 2;
            let y = n / across * ch + (ch - f.h) / 2;
            for (row, src) in f.rgb.chunks_exact(f.w * 3).enumerate() {
                let dst = &mut px[(y + row) * w + x..][..f.w];
                for (d, s) in dst.iter_mut().zip(src.as_chunks::<3>().0) {
                    *d = u32::from_be_bytes([0xff, s[0], s[1], s[2]]);
                }
            }
        }
        (Sheet { w, h, px }, across)
    }
}

fn reel(files: &TapeFiles, decode: TapeDecode, room: usize) -> Reel {
    let mut out = Reel {
        frames: Vec::new(),
        cell: (0, 0),
        room,
        step: 1,
    };
    let mut nth = 0..;
    if let Some(txt) = files.atlas {
        let Some(img) = files.reel.first().and_then(|b| picture(b, decode)) else {
            return out;
        };
        for line in txt.lines() {
            let n: Vec<usize> = (line.split_whitespace())
                .filter_map(|v| v.parse().ok())
                .collect();
            let frame = (n.len() == 4)
                .then(|| crop(&img, n[0], n[1], n[2], n[3]))
                .flatten();
            if frame.is_some_and(|f| !out.push(nth.next().unwrap_or(MAX_FRAMES), f)) {
                break;
            }
        }
    } else {
        for bytes in files.reel {
            if picture(bytes, decode)
                .is_some_and(|f| !out.push(nth.next().unwrap_or(MAX_FRAMES), f))
            {
                break;
            }
        }
    }
    out
}

/// A `config.txt` format line as a theme's words: `$title` is the live field `{title}`, `$TITLE`
/// in capitals. Quotes and braces of its own cannot stay: they are the line's grammar.
// ponytail: `durationformat` has no field to go to; `{length}` is the player's own "4:21".
fn words(format: &str) -> String {
    const NAMES: [(&str, &str); 12] = [
        ("$title", "{title}"),
        ("$TITLE", "{TITLE}"),
        ("$artist", "{artist}"),
        ("$ARTIST", "{ARTIST}"),
        ("$album", "{album}"),
        ("$ALBUM", "{ALBUM}"),
        ("$year", "{year}"),
        ("$YEAR", "{year}"),
        ("$track", "{track}"),
        ("$TRACK", "{track}"),
        ("$duration", "{length}"),
        ("$DURATION", "{length}"),
    ];
    let (mut out, mut len, mut rest) = (String::new(), 0, format);
    while let Some(c) = rest.chars().next() {
        let mut one = [0; 4];
        let (add, used) = match NAMES.iter().find(|n| rest.starts_with(n.0)) {
            Some((name, field)) => (*field, name.len()),
            None => {
                let kept = match c {
                    '{' => '(',
                    '}' => ')',
                    '"' => '\'',
                    c if c.is_control() => ' ',
                    c => c,
                };
                (&*kept.encode_utf8(&mut one), c.len_utf8())
            }
        };
        len += add.chars().count();
        if len > LONGEST {
            break;
        }
        out.push_str(add);
        rest = &rest[used..];
    }
    out
}

/// `layout.all.text.N` for one of the config's three lines; None when it is hidden or says nothing.
fn text(n: usize, field: &Field, c: &Config) -> Option<String> {
    let words = words(&field.format);
    // A negative x hides a line (and so does one that is no number).
    if field.x.is_nan() || field.x < 0.0 || words.trim().is_empty() {
        return None;
    }
    let x = (field.x as i32).clamp(0, LW - 44);
    // v0.4 put the baseline 22 px under `y`; a theme's words put it 21 under their box's top.
    let y = (field.y as i32).saturating_add(1).clamp(0, LH - TEXT_H);
    let w = (c.title_width as i32).clamp(44, LW - x);
    let ink = c.text_color & 0x00ff_ffff;
    Some(format!(
        "layout.all.text.{n} = {x},{y} w{w} size {TEXT_PX} align left colour #{ink:06x} weight 600 \"{words}\"\n"
    ))
}

/// The tape in `files`. An error when its picture cannot be read.
pub fn tape(files: &TapeFiles, decode: TapeDecode) -> Result<Import, String> {
    let img = picture(files.picture, decode).ok_or("its picture cannot be read")?;
    let (w, h) = (LW as usize, LH as usize);
    let img = if (img.w, img.h) == (w, h) {
        img
    } else {
        img.scaled_to(w, h)
    };
    let px = (img.rgb.as_chunks::<3>().0.iter())
        .map(|s| u32::from_be_bytes([0xff, s[0], s[1], s[2]]))
        .collect();
    let config = parse_config(files.config);
    let mut lines = String::from("np.turn = left\nnp.bar = hide\n");
    for part in [
        "page",
        "title",
        "like",
        "rail",
        "times",
        "transport",
        "toolbar",
        "codec",
    ] {
        lines += &format!("layout.all.{part} = none\n");
    }
    lines += &format!("layout.all.pic.1 = 0,0 {w}x{h} sheet tape\n");
    let mut sheets = vec![("tape".to_string(), Sheet { w, h, px })];
    let reel = reel(files, decode, MOST_PIXELS as usize - w * h);
    let n = reel.frames.len();
    if n > 0 {
        let ((cw, ch), (sheet, across)) = (reel.cell, reel.sheet());
        let x = (config.reel_x as i32).clamp(0, LW - cw as i32);
        let y = (config.reel_y as i32).clamp(0, LH - ch as i32);
        lines += &format!("layout.all.pic.2 = {x},{y} {cw}x{ch} sheet reel at 0,0 {cw}x{ch}");
        if n > 1 {
            let ms = crate::tape::FRAME_MS as usize * reel.step;
            lines += &format!(" frames {n} across {across} every {ms}");
        }
        lines += "\n";
        sheets.push(("reel".to_string(), sheet));
    }
    for (i, field) in [&config.artist, &config.title, &config.album]
        .into_iter()
        .enumerate()
    {
        lines += &text(i + 1, field, &config).unwrap_or_default();
    }
    // As `tap_at` has it; the corner is above the third under it.
    lines += "layout.all.button.1 = 0,0 267x480 do prev\n\
              layout.all.button.2 = 267,0 267x480 do play-pause\n\
              layout.all.button.3 = 534,0 266x480 do next\n\
              layout.all.button.4 = 680,0 120x100 do places\n";
    Ok(Import {
        lines,
        whole: true,
        sheets,
        colours: Vec::new(),
    })
}
