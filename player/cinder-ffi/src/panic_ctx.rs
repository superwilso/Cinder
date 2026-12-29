//! The panic context: which screen, page and track were live, and the hook that logs them.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

// ── Panic context ────────────────────────────────────────────────────────────────────────────
// `panic = "abort"` means a Rust panic kills the process, appmgr calls android_reboot, and the
// bad-boot counter takes a life. The panic message itself does reach cinderhome.log through the
// launcher's stderr redirect — but "panicked at lib.rs:1234" says nothing about what the user was
// doing, and on a device whose only symptom is "it rebooted", that is most of the diagnosis.
//
// The hook must not touch the renderer mutex: a panic raised while that lock is held would then
// deadlock instead of aborting, turning a clean reboot into a hang. So the context it prints is
// kept in plain atomics, updated once a frame, and the hook only ever reads them.
pub(crate) static PANIC_SCREEN: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(u8::MAX);

pub(crate) static PANIC_PAGE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub(crate) static PANIC_TRACK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Screen names for the panic line, indexed by `screen_ord`. Static strings only — the hook
/// allocates nothing it does not have to.
pub(crate) const SCREEN_NAMES: [&str; 60] = [
    "Lock",
    "NowPlaying",
    "Menu",
    "Library",
    "Album",
    "Artist",
    "Playlist",
    "UpNext",
    "Eq",
    "Sound",
    "Bluetooth",
    "Settings",
    "Fm",
    "UsbDac",
    "Receiver",
    "Onboarding",
    "UsbStorage",
    "Shelf",
    "Pairing",
    "GenreFilter",
    "TrackInfo",
    "Folders",
    "ClockSet",
    "Advanced",
    "Tone",
    "BtCodec",
    "Keyboard",
    "PlaylistPick",
    "TrackPick",
    "Device",
    "VizSet",
    "Lyrics",
    "Search",
    "SensMe",
    "Display",
    "Palette",
    "Help",
    "DacEq",
    "PlaylistEdit",
    "ViewEdit",
    // 40 is Soundscape (2026-10-04); 41 and 42 were left spare when R4 and R5 were built side by
    // side; R5's screens start at 43. 41 is Noise cancelling (2026-10-19).
    "Soundscape",
    "Nc",
    "?",
    "Presets",
    "Books",
    "Language",
    "Zappin",
    "VolCurve",
    "Skins",
    "Storage",
    "Wifi",
    "WifiNetworks",
    "NetRadio",
    "WifiRemote",
    "WifiOptions",
    "WifiSpeakers",
    "RadioFind",
    "MediaServers",
    "Alarm",
    "PlaylistCover",
];

/// Exhaustive on purpose: adding a `Screen` variant without a name here fails the build rather
/// than silently printing the wrong screen in a crash report.
pub(crate) fn screen_ord(s: cinder_ui::nav::Screen) -> u8 {
    use cinder_ui::nav::Screen as S;
    match s {
        S::Lock => 0,
        S::NowPlaying => 1,
        S::Menu => 2,
        S::Library => 3,
        S::Album => 4,
        S::Artist => 5,
        S::Playlist => 6,
        S::UpNext => 7,
        S::Eq => 8,
        S::Sound => 9,
        S::Bluetooth => 10,
        S::Settings => 11,
        S::Fm => 12,
        S::UsbDac => 13,
        S::Receiver => 14,
        S::Onboarding => 15,
        S::UsbStorage => 16,
        S::Shelf => 17,
        S::Pairing => 18,
        S::GenreFilter => 19,
        S::TrackInfo => 20,
        S::Folders => 21,
        S::ClockSet => 22,
        S::Advanced => 23,
        S::Tone => 24,
        S::BtCodec => 25,
        S::Keyboard => 26,
        S::PlaylistPick => 27,
        S::TrackPick => 28,
        S::Device => 29,
        S::VizSet => 30,
        S::Lyrics => 31,
        S::Search => 32,
        S::SensMe => 33,
        S::Display => 34,
        S::Palette => 35,
        S::Help => 36,
        S::DacEq => 37,
        S::VolCurve => 47,
        S::PlaylistEdit => 38,
        S::ViewEdit => 39,
        S::Soundscape => 40,
        S::Nc => 41,
        S::Presets => 43,
        S::Books => 44,
        S::Language => 45,
        S::Zappin => 46,
        S::Skins => 48,
        S::Storage => 49,
        S::Wifi => 50,
        S::WifiNetworks => 51,
        S::NetRadio => 52,
        S::WifiRemote => 53,
        S::WifiOptions => 54,
        S::WifiSpeakers => 55,
        S::RadioFind => 56,
        S::MediaServers => 57,
        S::Alarm => 58,
        S::PlaylistCover => 59,
    }
}

static PANICKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 1 once Rust has panicked, for the shell's fault handler (`cinder.h`).
#[no_mangle]
pub extern "C" fn cinder_panicked() -> libc::c_int {
    PANICKED.load(std::sync::atomic::Ordering::SeqCst) as libc::c_int
}

pub(crate) fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        use std::sync::atomic::Ordering::Relaxed;
        PANICKED.store(true, std::sync::atomic::Ordering::SeqCst);
        let name = SCREEN_NAMES
            .get(PANIC_SCREEN.load(Relaxed) as usize)
            .copied()
            .unwrap_or("<pre-init>");
        eprintln!(
            "[cinder-ffi] PANIC — screen={} np_page={} track_id={} frames_presented={}",
            name,
            PANIC_PAGE.load(Relaxed),
            PANIC_TRACK.load(Relaxed),
            FRAMES_PRESENTED.load(Relaxed),
        );
        prev(info); // then the standard message + location, which is the other half of the story
    }));
}
