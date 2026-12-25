// Written by tools/third_party_licenses.py. Do not edit: change PARTS there and run it.

/// Each part on the player and its licence, by name.
#[rustfmt::skip]
pub const PARTS: &[(&str, &str)] = &[
    ("Atkinson Hyperlegible", "OFL-1.1"),
    ("Barlow Condensed", "OFL-1.1"),
    ("Cinder Hans UI", "OFL-1.1"),
    ("Cinder Serif (from Source Serif 4)", "OFL-1.1"),
    ("curl", "curl (MIT-style)"),
    ("dr_flac", "Public domain or MIT-0"),
    ("fdk-aac", "Fraunhofer FDK AAC"),
    ("Hanken Grotesk", "OFL-1.1"),
    ("iw", "ISC"),
    ("JetBrains Mono", "OFL-1.1"),
    ("Kernel option", "GPL-2.0"),
    ("libldac", "Apache-2.0"),
    ("libnl, libnl-tiny, libconfig, libgcrypt, libgpg-error, libplist, alsa-lib, FFmpeg", "LGPL-2.1"),
    ("libsodium", "ISC"),
    ("minimp3", "CC0-1.0"),
    ("Noto Sans Arabic", "OFL-1.1"),
    ("Noto Sans Devanagari", "OFL-1.1"),
    ("Noto Sans Hebrew", "OFL-1.1"),
    ("nqptp", "GPL-2.0"),
    ("Nunito", "OFL-1.1"),
    ("OpenSSL", "Apache-2.0"),
    ("Pixelify Sans", "OFL-1.1"),
    ("popt", "MIT"),
    ("Shairport Sync, tinysvcmdns, tinyhttp, ALAC decoder", "MIT and BSD"),
    ("Wi-Fi option and its kernel modules", "GPL-2.0"),
    ("wpa_supplicant", "BSD-3-Clause"),
    ("Zilla Slab", "OFL-1.1"),
];

/// The Rust libraries: how many, and the licences they are used under.
pub const RUST_COUNT: usize = 55;
pub const RUST_LICENCES: &str = "Apache-2.0, MIT, Unicode-3.0, Zlib";
