//! The PNG reader for a theme's pictures. On its own, with nothing but the `png` crate: the theme
//! editor's module (cinder-wasm) builds this same file, so it takes and refuses what the player does.

/// A PNG as (width, height, RGBA bytes), for a theme's pictures: at most 4096 px a side and 24 MB
/// of pixels (a sheet's limit; the theme holds its other pictures to less).
pub fn decode_png_rgba(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::STRIP_16 | png::Transformations::EXPAND);
    let mut reader = dec.read_info().map_err(|e| format!("not a PNG ({e})"))?;
    let (w, h) = (reader.info().width as usize, reader.info().height as usize);
    if w > 4096 || h > 4096 || w * h > 6 << 20 {
        return Err(format!("{w} x {h} is far larger than a theme needs"));
    }
    let mut buf = vec![0u8; reader.output_buffer_size().ok_or("too large")?];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("not a PNG ({e})"))?;
    let px = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => px
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Indexed => return Err("a palette PNG that did not expand".into()),
    };
    Ok((w, h, rgba))
}
