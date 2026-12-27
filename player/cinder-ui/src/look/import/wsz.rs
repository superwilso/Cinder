//! A Winamp classic skin, a `.wsz`: a zip of BMP sheets. Each sheet keeps the skin's own name and
//! size, for a theme's lines to cut; the two colour files become [`Import::colours`].
//!
//! A zip member is stored or deflated (the two methods skin tools write); BMPs are 24/32-bit, or
//! 1/4/8-bit with a palette, uncompressed or RLE.

use super::{Import, Sheet, MAX_PIXELS, MAX_SIDE};
use crate::skin::{parse_pledit, parse_region, parse_viscolor};

const MAX_MEMBER: usize = 4 * 1024 * 1024;
/// Sheets are tens of KB; a file with more than this is not a skin.
const MAX_TOTAL: usize = 16 * 1024 * 1024;

/// What a skin is made of; nothing else in the zip is unpacked.
const WANTED: [&str; 16] = [
    "main.bmp",
    "titlebar.bmp",
    "cbuttons.bmp",
    "numbers.bmp",
    "text.bmp",
    "posbar.bmp",
    "shufrep.bmp",
    "volume.bmp",
    "balance.bmp",
    "playpaus.bmp",
    "monoster.bmp",
    "pledit.bmp",
    "nums_ex.bmp",
    "pledit.txt",
    "viscolor.txt",
    "region.txt",
];
/// The classic size of each sheet, the first of `WANTED` under their own names. A smaller one is
/// filled out with see-through pixels: a theme's cuts must lie inside their sheet, and many skins
/// stop short (v0.4 drew what there was).
const CLASSIC: [(usize, usize); 12] = [
    (275, 116),
    (344, 87),
    (136, 36),
    (108, 13),
    (155, 18),
    (307, 10),
    (92, 85),
    (68, 433),
    (68, 433),
    (42, 9),
    (58, 24),
    (280, 186),
];

// `get(o..)?.get(..n)`, never `o..o + n`: an offset read from the file can be near the top of a
// 32-bit usize.
fn u16le(b: &[u8], o: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(o..)?.get(..2)?.try_into().ok()?) as usize)
}
fn u32le(b: &[u8], o: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(o..)?.get(..4)?.try_into().ok()?) as usize)
}

fn base(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// The zip's [`WANTED`] members as (that name, bytes). Folders inside the zip are looked into.
fn unzip(z: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    members(z, |name| {
        let named = |w: &&&str| base(name).eq_ignore_ascii_case(w);
        WANTED.iter().find(named).copied()
    })
}

/// The members of zip `z` that `pick` has a name for, as (that name, bytes), the first of each.
pub(in crate::look) fn members<N: PartialEq + Clone>(
    z: &[u8],
    pick: impl Fn(&str) -> Option<N>,
) -> Vec<(N, Vec<u8>)> {
    let mut out = Vec::new();
    let mut total = 0;
    // The end-of-central-directory record, within the last 64 KiB (its comment can be that long).
    let lo = z.len().saturating_sub(65_557);
    let Some(eocd) = (lo..z.len().saturating_sub(21))
        .rev()
        .find(|&i| z[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
    else {
        return out;
    };
    let (Some(n), Some(mut p)) = (u16le(z, eocd + 10), u32le(z, eocd + 16)) else {
        return out;
    };
    // Each name is unpacked once, good or bad: a zip of 65,000 broken main.bmp is not 65,000
    // inflations.
    let mut tried: Vec<N> = Vec::new();
    for _ in 0..n {
        let Some(e) = z.get(p..).and_then(|e| e.get(..46)) else {
            break;
        };
        if e[..4] != [0x50, 0x4b, 0x01, 0x02] {
            break;
        }
        let (
            Some(method),
            Some(csize),
            Some(usize_),
            Some(nlen),
            Some(xlen),
            Some(clen),
            Some(lho),
        ) = (
            u16le(e, 10),
            u32le(e, 20),
            u32le(e, 24),
            u16le(e, 28),
            u16le(e, 30),
            u16le(e, 32),
            u32le(e, 42),
        )
        else {
            break;
        };
        let name = z.get(p + 46..).and_then(|r| r.get(..nlen)).unwrap_or(&[]);
        let name = String::from_utf8_lossy(name);
        p = p.saturating_add(46 + nlen + xlen + clen);
        let Some(n) = pick(&name) else {
            continue;
        };
        if usize_ > MAX_MEMBER || tried.contains(&n) {
            continue;
        }
        tried.push(n.clone());
        let data = z.get(lho..).and_then(|h| {
            let skip = 30 + u16le(h, 26)? + u16le(h, 28)?;
            h.get(skip..)?.get(..csize)
        });
        let Some(data) = data else {
            continue;
        };
        let bytes = match method {
            0 if data.len() <= MAX_MEMBER => data.to_vec(),
            8 => match miniz_oxide::inflate::decompress_to_vec_with_limit(data, MAX_MEMBER) {
                Ok(v) => v,
                Err(_) => continue,
            },
            _ => continue,
        };
        total += bytes.len();
        if total > MAX_TOTAL {
            break;
        }
        out.push((n, bytes));
    }
    out
}

/// A BMP sheet, opaque. `Ok(None)`: not one that can be read. `Err`: past a limit, seen in its
/// header before anything is allocated. `room`: the pixels the import still has.
fn bmp(b: &[u8], room: &mut usize) -> Result<Option<Sheet>, String> {
    let Some((w, h)) = bmp_size(b) else {
        return Ok(None);
    };
    if w > MAX_SIDE || h > MAX_SIDE {
        return Err(format!("{w} x {h}, at most {MAX_SIDE} a side"));
    }
    *room = room
        .checked_sub(w * h)
        .ok_or("the skin's pictures are over 24 MB")?;
    Ok(bmp_pixels(b, w, h).map(|px| Sheet { w, h, px }))
}

fn bmp_size(b: &[u8]) -> Option<(usize, usize)> {
    // An OS/2 bitmap (a shorter header) has its size elsewhere: that sheet is left out.
    if b.get(0..2)? != b"BM" || u32le(b, 0x0E)? < 40 {
        return None;
    }
    let w = i32::from_le_bytes(b.get(0x12..0x16)?.try_into().ok()?);
    let h = i32::from_le_bytes(b.get(0x16..0x1A)?.try_into().ok()?);
    (w > 0 && h != 0).then_some((w as usize, h.unsigned_abs() as usize))
}

/// `w`×`h` as `bmp_size` read them, already within [`MAX_SIDE`]. Bottom-up or top-down.
fn bmp_pixels(b: &[u8], w: usize, h: usize) -> Option<Vec<u32>> {
    const OPAQUE: u32 = 0xff00_0000;
    let data_off = u32le(b, 0x0A)?;
    let hdr = u32le(b, 0x0E)?;
    let top_down = i32::from_le_bytes(b.get(0x16..0x1A)?.try_into().ok()?) < 0;
    let bpp = u16le(b, 0x1C)?;
    let compression = u32le(b, 0x1E)?;
    // 0 plain; 1 RLE8 and 2 RLE4, which some paint programs saved skins with.
    let rle = match (compression, bpp) {
        (0, 1 | 4 | 8 | 24 | 32) => false,
        (1, 8) | (2, 4) if !top_down => true,
        _ => return None,
    };
    let palette: Vec<u32> = if bpp <= 8 {
        let used = u32le(b, 0x2E)?;
        let n = if used == 0 { 1 << bpp } else { used.min(256) };
        let at = hdr.saturating_add(14);
        (0..n)
            .map(|i| {
                let q = b.get(at.saturating_add(i * 4)..)?.get(..3)?;
                Some(OPAQUE | u32::from_le_bytes([q[0], q[1], q[2], 0]))
            })
            .collect::<Option<_>>()?
    } else {
        Vec::new()
    };
    if rle {
        let idx = unrle(b.get(data_off..)?, w, h, bpp == 4);
        return (0..h)
            .rev()
            .flat_map(|y| &idx[y * w..(y + 1) * w])
            .map(|&i| palette.get(i as usize).copied())
            .collect();
    }
    let stride = (w * bpp).div_ceil(32) * 4;
    if data_off.checked_add(stride * h)? > b.len() {
        return None;
    }
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let row = data_off + if top_down { y } else { h - 1 - y } * stride;
        for x in 0..w {
            out.push(match bpp {
                24 | 32 => {
                    let s = row + x * bpp / 8;
                    OPAQUE | u32::from_le_bytes([b[s], b[s + 1], b[s + 2], 0])
                }
                _ => {
                    let bit = x * bpp;
                    let byte = b[row + bit / 8];
                    let idx = (byte >> (8 - bpp - bit % 8)) & ((1u16 << bpp) - 1) as u8;
                    *palette.get(idx as usize)?
                }
            });
        }
    }
    Some(out)
}

/// An RLE8 (or, `four`, RLE4) pixel stream as palette indices, bottom row first. A run past the
/// edge is clipped and a truncated stream leaves index 0, so a damaged sheet still draws.
fn unrle(d: &[u8], w: usize, h: usize, four: bool) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    let (mut x, mut y, mut i) = (0usize, 0usize, 0usize);
    let mut put = |x: &mut usize, y: usize, v: u8| {
        if *x < w && y < h {
            out[y * w + *x] = v;
        }
        *x += 1;
    };
    while i + 1 < d.len() && y < h {
        let (n, v) = (d[i] as usize, d[i + 1]);
        i += 2;
        if n > 0 {
            // Only as far as the edge: megabytes of long runs are not worth walking.
            for k in 0..n.min(w.saturating_sub(x)) {
                let px = if four {
                    if k % 2 == 0 {
                        v >> 4
                    } else {
                        v & 15
                    }
                } else {
                    v
                };
                put(&mut x, y, px);
            }
            continue;
        }
        match v {
            0 => (x, y) = (0, y + 1),
            1 => break,
            2 => {
                let (dx, dy) = (*d.get(i).unwrap_or(&0), *d.get(i + 1).unwrap_or(&0));
                i += 2;
                (x, y) = (x + dx as usize, y + dy as usize);
            }
            n => {
                let n = n as usize;
                let bytes = if four { n.div_ceil(2) } else { n };
                for k in 0..n {
                    let byte = *d.get(i + if four { k / 2 } else { k }).unwrap_or(&0);
                    let px = if !four {
                        byte
                    } else if k % 2 == 0 {
                        byte >> 4
                    } else {
                        byte & 15
                    };
                    put(&mut x, y, px);
                }
                i += bytes + bytes % 2; // literals pad to a 16-bit boundary
            }
        }
    }
    out
}

/// `s` at least `(w, h)`, what was added see-through.
fn filled_out(s: Sheet, (w, h): (usize, usize)) -> Sheet {
    if s.w >= w && s.h >= h {
        return s;
    }
    let (wide, high) = (s.w.max(w), s.h.max(h));
    let mut px = vec![0; wide * high];
    for (row, src) in s.px.chunks_exact(s.w).enumerate() {
        px[row * wide..][..s.w].copy_from_slice(src);
    }
    Sheet {
        w: wide,
        h: high,
        px,
    }
}

/// The skin in `bytes`, a whole `.wsz`. An error without a readable main.bmp.
pub fn wsz(bytes: &[u8]) -> Result<Import, String> {
    let members = unzip(bytes);
    let member = |name: &str| members.iter().find(|m| m.0 == name).map(|m| &m.1[..]);
    let text = |name: &str| member(name).map(String::from_utf8_lossy);
    let mut room = MAX_PIXELS;
    let mut out = Import::default();
    for (file, classic) in WANTED.iter().zip(CLASSIC) {
        let mut read = |file: &str| match member(file) {
            Some(b) => bmp(b, &mut room).map_err(|e| format!("{file}: {e}")),
            None => Ok(None),
        };
        let mut sheet = read(file)?;
        // As v0.4 has it: a skin with only the wider digits, or one slider sheet for both.
        let stand_in = match *file {
            "numbers.bmp" => Some("nums_ex.bmp"),
            "balance.bmp" => Some("volume.bmp"),
            _ => None,
        };
        if let (None, Some(other)) = (&sheet, stand_in) {
            sheet = read(other)?;
        }
        if let Some(sheet) = sheet {
            let name = file.trim_end_matches(".bmp").to_string();
            out.sheets.push((name, filled_out(sheet, classic)));
        }
    }
    let Some((_, main)) = out.sheets.iter_mut().find(|s| s.0 == "main") else {
        return Err("no readable main.bmp".into());
    };
    // region.txt's holes, in the window's own pixels: see-through.
    for (y, x0, x1) in text("region.txt").map_or(Vec::new(), |t| parse_region(&t)) {
        let (y, x0, x1) = (y as usize, x0 as usize, x1 as usize);
        if y < main.h {
            main.px[y * main.w..][x0.min(main.w)..x1.min(main.w)].fill(0);
        }
    }
    let hex = |c: u32| format!("#{c:06x}");
    if let Some(t) = text("viscolor.txt") {
        // 2..=17 are the spectrum, top to bottom.
        let bars: Vec<String> = parse_viscolor(&t)[2..18].iter().map(|&c| hex(c)).collect();
        out.colours.push(("viz", bars.join(" ")));
    }
    if let Some(t) = text("pledit.txt") {
        let [normal, current, ground, selected] = parse_pledit(&t).map(hex);
        let words = format!("colour {normal} now {current} on {selected} ground {ground}");
        out.colours.push(("list", words));
    }
    Ok(out)
}

#[cfg(test)]
pub(in crate::look::import) mod tests {
    use super::*;

    /// An 8-bit palette BMP, `w`×`h`, every pixel palette index (x + y) % 2: red / blue.
    pub(in crate::look::import) fn bmp8(w: usize, h: usize) -> Vec<u8> {
        let stride = (w + 3) & !3;
        let data_off = 14 + 40 + 2 * 4;
        let mut b = Vec::new();
        b.extend_from_slice(b"BM");
        b.extend_from_slice(&((data_off + stride * h) as u32).to_le_bytes());
        b.extend_from_slice(&[0; 4]);
        b.extend_from_slice(&(data_off as u32).to_le_bytes());
        b.extend_from_slice(&40u32.to_le_bytes());
        b.extend_from_slice(&(w as i32).to_le_bytes());
        b.extend_from_slice(&(h as i32).to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&8u16.to_le_bytes());
        b.extend_from_slice(&[0; 4]); // BI_RGB
        b.extend_from_slice(&[0; 12]);
        b.extend_from_slice(&2u32.to_le_bytes()); // colours used
        b.extend_from_slice(&[0; 4]);
        b.extend_from_slice(&[0, 0, 255, 0, 255, 0, 0, 0]); // BGRA: red, blue
        for y in 0..h {
            let row: Vec<u8> = (0..stride).map(|x| ((x + (h - 1 - y)) % 2) as u8).collect();
            b.extend_from_slice(&row);
        }
        b
    }

    /// A zip of stored and deflated members, as a skin tool writes it.
    pub(in crate::look::import) fn zip(members: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut z = Vec::new();
        let mut cd = Vec::new();
        for (name, data, deflate) in members {
            let body = if *deflate {
                miniz_oxide::deflate::compress_to_vec(data, 6)
            } else {
                data.to_vec()
            };
            let off = z.len() as u32;
            let method: u16 = if *deflate { 8 } else { 0 };
            z.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0]);
            z.extend_from_slice(&method.to_le_bytes());
            z.extend_from_slice(&[0; 8]); // time, date, crc (not checked)
            z.extend_from_slice(&(body.len() as u32).to_le_bytes());
            z.extend_from_slice(&(data.len() as u32).to_le_bytes());
            z.extend_from_slice(&(name.len() as u16).to_le_bytes());
            z.extend_from_slice(&0u16.to_le_bytes());
            z.extend_from_slice(name.as_bytes());
            z.extend_from_slice(&body);
            cd.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0, 0]);
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&[0; 8]);
            cd.extend_from_slice(&(body.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&[0; 12]);
            cd.extend_from_slice(&off.to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
        }
        let cd_off = z.len() as u32;
        z.extend_from_slice(&cd);
        z.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
        z.extend_from_slice(&(members.len() as u16).to_le_bytes());
        z.extend_from_slice(&(members.len() as u16).to_le_bytes());
        z.extend_from_slice(&(cd.len() as u32).to_le_bytes());
        z.extend_from_slice(&cd_off.to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z
    }

    fn read(b: &[u8]) -> Sheet {
        bmp(b, &mut { MAX_PIXELS }).unwrap().unwrap()
    }

    const RED: u32 = 0xffff_0000;
    const BLUE: u32 = 0xff00_00ff;

    fn sheet<'a>(i: &'a Import, name: &str) -> Option<&'a Sheet> {
        i.sheets.iter().find(|s| s.0 == name).map(|s| &s.1)
    }

    #[test]
    fn palette_bmps_decode_top_row_first() {
        let img = read(&bmp8(3, 2));
        assert_eq!((img.w, img.h), (3, 2));
        assert_eq!(img.px[0], RED, "top-left is index 0");
        assert_eq!(img.px[1], BLUE, "then blue");
        assert_eq!(img.px[3], BLUE, "the next row starts blue");
    }

    #[test]
    fn a_skin_comes_out_of_a_wsz_in_a_folder_with_either_method() {
        let main = bmp8(275, 116);
        let nums = bmp8(99, 13);
        let z = zip(&[
            ("Base/MAIN.BMP", &main, true),
            ("Base/nums_ex.bmp", &nums, false),
            ("volume.bmp", &nums, false),
        ]);
        let skin = wsz(&z).expect("main.bmp is enough");
        let m = sheet(&skin, "main").unwrap();
        assert_eq!((m.w, m.h), (275, 116), "the skin's own size");
        let n = sheet(&skin, "numbers").expect("nums_ex");
        assert_eq!(
            (n.w, n.h, n.px[0]),
            (108, 13, RED),
            "filled out to its classic width"
        );
        assert_eq!(
            (n.px[98], n.px[99]),
            (RED, 0),
            "and see-through past its own"
        );
        assert_eq!(sheet(&skin, "balance"), sheet(&skin, "volume"));
        let names: Vec<&str> = skin.sheets.iter().map(|s| s.0.as_str()).collect();
        assert_eq!(names, ["main", "numbers", "volume", "balance"]);
        assert!(skin.lines.is_empty() && !skin.whole && skin.colours.is_empty());
        assert!(wsz(&zip(&[("x.bmp", &nums, false)])).is_err());
        assert!(wsz(b"not a zip").is_err());
    }

    #[test]
    fn colours_and_the_window_s_holes_come_from_the_skin_s_text_files() {
        let main = bmp8(275, 116);
        let z = zip(&[
            ("main.bmp", &main, true),
            (
                "pledit.txt",
                b"[Text]\nNormal=#00FF00\nCurrent=#FFFFFF\nNormalBG=#000000\nSelectedBG=#0000FF\n",
                false,
            ),
            ("viscolor.txt", b"0,0,0\n24,33,41\n239,49,16\n", false),
            (
                "region.txt",
                b"[Normal]\nNumPoints=4\nPointList=3,1, 275,1, 275,116, 3,116\n",
                false,
            ),
        ]);
        let skin = wsz(&z).unwrap();
        assert_eq!(skin.colours[0].0, "viz");
        let bars: Vec<&str> = skin.colours[0].1.split(' ').collect();
        assert_eq!((bars.len(), bars[0]), (16, "#ef3110"));
        assert_eq!(
            skin.colours[1],
            (
                "list",
                "colour #00ff00 now #ffffff on #0000ff ground #000000".to_string()
            )
        );
        let m = sheet(&skin, "main").unwrap();
        assert_eq!(m.px[0], 0, "the top row is outside the polygon");
        assert_eq!(m.px[274], 0);
        assert_eq!(m.px[275 + 2], 0, "so is the left strip");
        assert_eq!(m.px[275 + 3] >> 24, 0xff);
        // A small main.bmp takes the part of the mask that fits it.
        let small = zip(&[
            ("main.bmp", &bmp8(2, 2), true),
            (
                "region.txt",
                b"[Normal]\nNumPoints=3\nPointList=0,0,0,1,1,1\n",
                false,
            ),
        ]);
        let got = wsz(&small).unwrap();
        let m = sheet(&got, "main").unwrap();
        assert_eq!((m.w, m.h), (275, 116));
    }

    /// A zip of many large members is not unpacked: only a skin's own sheets are, once each.
    #[test]
    fn only_a_skins_own_sheets_are_unpacked() {
        let main = bmp8(275, 116);
        let big = vec![0u8; 1024 * 1024];
        let names: Vec<String> = (0..150).map(|i| format!("pad{i}.bin")).collect();
        let mut m: Vec<(&str, &[u8], bool)> =
            names.iter().map(|n| (n.as_str(), &big[..], true)).collect();
        m.extend([
            ("a/main.bmp", &main[..], true),
            ("b/main.bmp", &big[..], true),
        ]);
        let out = unzip(&zip(&m));
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].0, &out[0].1), ("main.bmp", &main));
        // An offset and a size at the top of 32 bits end the member, not the app.
        let mut z = zip(&[("main.bmp", &main, false)]);
        let cd = z.windows(4).rposition(|w| w == [0x50, 0x4b, 1, 2]).unwrap();
        z[cd + 20..cd + 24].fill(0xff);
        assert!(unzip(&z).is_empty());
        z[cd + 42..cd + 46].fill(0xff);
        assert!(unzip(&z).is_empty());
    }

    #[test]
    fn rle_bmps_decode_like_plain_ones() {
        // A 4x2 RLE8 sheet: bottom row red ×4 (a run), top row red, blue, blue, red (literals
        // then a run). Palette and header as `bmp8`, compression 1.
        let mut b = bmp8(4, 2);
        let data_off = u32le(&b, 0x0A).unwrap();
        b[0x1E] = 1;
        b.truncate(data_off);
        b.extend_from_slice(&[4, 0, 0, 0, 0, 3, 0, 1, 1, 0, 1, 0, 0, 0, 0, 1]);
        let img = read(&b);
        assert_eq!(img.px[4], RED, "the bottom row's run");
        assert_eq!(img.px[1], BLUE, "a literal on the top row");
        assert_eq!(img.px[3], RED, "the run after the padded literals");
        // RLE4: a run of alternating nibbles.
        assert_eq!(unrle(&[4, 0x10, 0, 1], 4, 1, true), [1, 0, 1, 0]);
        // Truncated or past the edge: no panic, the rest is index 0.
        assert_eq!(unrle(&[9, 1, 0, 5, 1], 3, 2, false), [1, 1, 1, 0, 0, 0]);
    }

    /// Sizes a header claims are refused before anything is made of them.
    #[test]
    fn a_picture_past_a_limit_is_refused_with_the_reason() {
        let claim = |w: i32, h: i32| {
            let mut b = bmp8(4, 2);
            b[0x12..0x16].copy_from_slice(&w.to_le_bytes());
            b[0x16..0x1A].copy_from_slice(&h.to_le_bytes());
            b
        };
        let skin = |b: &[u8]| wsz(&zip(&[("main.bmp", b, false)]));
        for (w, h) in [(4097, 1), (i32::MAX, i32::MIN), (1, -5000)] {
            assert!(skin(&claim(w, h)).unwrap_err().contains("at most 4096"));
        }
        assert!(skin(&claim(4096, 4096)).unwrap_err().contains("24 MB"));
        assert!(skin(&claim(0, 2)).is_err());
        assert!(skin(&claim(4, 2000)).is_err(), "claims more than it holds");
        // An OS/2 bitmap costs a skin that sheet, not the whole of it.
        let mut os2 = bmp8(4, 2);
        os2[0x0E] = 12;
        os2[0x14] = 1; // planes, where a newer header has the width
        let main = bmp8(4, 2);
        let two = wsz(&zip(&[
            ("main.bmp", &main, false),
            ("text.bmp", &os2, false),
        ]));
        assert_eq!(two.unwrap().sheets.len(), 1);
    }
}
