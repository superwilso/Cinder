//! A Winamp skin or a cassette tape, turned into what a theme is made of (`docs/THEME_PICTURES.md`,
//! "A skin or a tape from the drive"): `layout.` lines and sheets. The player lays them over the
//! theme that says `art.from`; the editor writes them out as a theme folder. Neither draws a skin.
//!
//! [`wsz`] and [`tape`] take bytes and touch no file: the player finds them in
//! `cinder-core/src/art_drive.rs`. Their input is anybody's, so nothing here panics or allocates
//! past [`MAX_PIXELS`] on what a file claims.

mod tape;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_worn;
mod wsz;

pub use tape::{tape, TapeDecode, TapeFiles};
pub(super) use wsz::members as zip_members;
pub use wsz::wsz;

/// The most pixels an import's sheets hold together: 24 MB at 4 bytes each.
pub const MAX_PIXELS: usize = (24 << 20) / 4;
/// The most a sheet measures a side.
pub const MAX_SIDE: usize = 4096;

/// A picture parts are cut from: straight alpha, `0xAARRGGBB`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

/// What a skin or a tape becomes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Import {
    /// `theme.conf` lines, one a line. They win over the theme's own.
    pub lines: String,
    /// The lines take the place of every part the theme has, not only of those they name.
    pub whole: bool,
    /// Sheets by the name a line uses. One of a name the theme has replaces it.
    pub sheets: Vec<(String, Sheet)>,
    /// Colours for a line the theme keeps: (`"viz"`, `"#rrggbb #rrggbb …"`) takes the place of
    /// the words after `colours` in its `viz` lines, top to bottom; (`"list"`,
    /// `"colour #rrggbb now #rrggbb on #rrggbb ground #rrggbb"`) of the same words in its `list`
    /// lines. Where the part is stays the theme's.
    pub colours: Vec<(&'static str, String)>,
}
