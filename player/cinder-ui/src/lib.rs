//! Cinder UI rendering core for the NW-A50 replacement player.
//!
//! Renders into a 480x800 XRGB8888 buffer (the device panel format:
//! `/dev/graphics/fb0`, mtkfb, 0x00RRGGBB). `embedded-graphics` draws the
//! primitives; `ab_glyph` rasterises the Cinder type scale (proportional Hanken
//! Grotesk + mono JetBrains Mono). Backends (host PNG / device framebuffer)
//! live in their own crates and just hand us a `Canvas`.
// Draw helpers take position, size, colours and style as plain arguments, the way the rest of
// the kit does; bundling them into structs would only move the same values around.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

pub mod accent5;
pub mod advanced;
pub mod alarm;
pub mod art;
pub mod audiobooks;
pub mod bars;
pub mod bluetooth;
pub mod bt_fine;
pub mod canvas;
pub mod chrome;
pub mod clockset;
pub mod collate;
pub mod confirm;
pub mod contract;
pub mod dac5;
pub mod dac_eq;
pub mod data;
pub(crate) mod decor;
pub mod delete;
pub mod device;
pub mod display;
pub mod eq;
pub mod find5;
pub mod fm;
pub mod fm5;
pub mod folders;
pub mod folders5;
pub mod glue5;
pub mod help;
pub mod hide5;
pub mod hostile;
pub mod hp_eq;
pub mod i18n;
pub mod icons;
pub mod json;
pub mod keyboard;
pub mod keyboard5;
pub mod keys;
pub mod kit;
pub mod language;
pub mod lib5;
pub mod library;
pub mod live;
pub mod lock;
pub mod lock5;
pub mod look;
pub mod lyr5;
pub mod lyrics;
pub mod media_server;
pub mod menu;
pub mod model;
pub mod nav;
pub mod nc;
pub mod netradio;
pub mod now_playing;
pub mod np5;
pub mod onboarding;
pub mod opt;
pub mod overlay;
pub mod page5;
pub mod pairing;
pub mod palette;
pub mod palette_list;
pub mod parts;
pub mod parts5;
pub mod playfor5;
pub mod playlist_cover;
pub mod playlist_edit;
pub mod playlist_pick;
pub mod presets;
pub mod preview;
pub mod profile;
pub mod quick;
pub mod rail5;
pub mod receiver;
pub mod retro_preview;
pub mod rows5;
pub mod samples;
pub mod scale;
pub mod scene;
pub mod search;
pub mod select5;
pub mod sensme;
pub mod set5;
pub mod settings;
pub mod settings_keys;
pub mod setup;
pub mod sheet5;
pub mod shelf;
pub mod shelf5;
pub mod shuffle;
pub mod sizes;
pub mod skin;
pub mod skins;
pub mod slots;
pub mod smooth;
pub mod song_lists;
pub mod sound;
pub mod soundscape;
pub mod spectrum;
pub mod spots5;
pub mod step5;
pub mod storage;
pub mod style;
pub mod styles;
pub mod swipe5;
pub mod tape;
pub mod text;
pub mod theme;
pub mod theme5;
pub mod tone;
pub mod track_info;
pub mod type5;
pub mod up5;
pub mod up_next;
pub mod usb_storage;
pub mod usbdac;
pub mod view_edit;
pub mod views;
pub mod viz;
pub mod vizcfg;
pub mod vizset;
pub mod vizsig;
pub mod vol_curve;
pub mod widgets;
pub mod wifi;
pub mod winamp;
pub mod zappin;

pub use canvas::{Canvas, H, W};
pub use model::Library;
pub use text::{Family, FontSet, TextStyle, Weight};
pub use theme::{Accent, Theme};

/// The choice after `x` in `all`, wrapping: a Settings row that steps through its values.
pub(crate) fn next_in<T: Copy + PartialEq>(all: &[T], x: T) -> T {
    let i = all.iter().position(|v| *v == x).unwrap_or(0);
    all[(i + 1) % all.len()]
}

/// The choice in `all` whose settings-file word is `s`; the default for a word it does not know.
pub(crate) fn from_token<T: Copy + Default>(
    all: &[T],
    token: impl Fn(T) -> &'static str,
    s: &str,
) -> T {
    all.iter()
        .copied()
        .find(|v| token(*v) == s.trim())
        .unwrap_or_default()
}
