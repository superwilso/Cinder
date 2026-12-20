//! USB storage: the screen shown while a computer has the drives, "When a cable is in", and the
//! shell's questions about it. The shell does the handing over (`cinder_show_usb_storage` is its
//! auto-detect, `ACT_ENTER` / `ACT_EXIT` the same actions v0.4 returns).

use crate::prefs::What;
use crate::settings;
use cinder_ui::i18n::text;
use cinder_ui::set5::{Glyph, Kind, Row};

pub const ACT_ENTER: i32 = 11;
pub const ACT_EXIT: i32 = 19;
const KEY: &str = "v5_usb_cable";
/// What a plugged-in computer does: ask (the default), hand over the storage, or only charge.
const MODES: &[(&str, &str)] = &[
    ("ask", "Ask"),
    ("storage", "Storage"),
    ("charge", "Charge only"),
];

/// The computer is about to have the drives, or has given them back. Phone uploads are refused
/// while it has them, and one already running is stopped before the shell unmounts /contents.
/// Every way in (the cable, the Storage row, the question) and out (Disconnect, Back, the cable
/// pulled) goes through the screen, so this is the one place to say so.
pub fn hold(on: bool) {
    cinder_core::remote::usb_storage(on);
}

fn row(label: &str, sub: &str, kind: Kind) -> Row {
    Row {
        label: text(label).into(),
        sub: text(sub).into(),
        kind,
    }
}

pub fn title() -> &'static str {
    text("USB storage")
}

/// The screen while the computer has the drives: only Disconnect is live.
pub fn rows() -> Vec<Row> {
    vec![
        row(
            "Connected to a computer",
            "Music is paused while the computer has the drives",
            Kind::Hero(Glyph::Usb),
        ),
        row("Disconnect", "", Kind::Act(false)),
    ]
}

/// The two rows under System ▸ Storage's bars.
pub fn storage_rows() -> (Vec<Row>, Vec<What>) {
    let at = settings::get(KEY).and_then(|v| MODES.iter().position(|m| m.0 == v));
    let words = MODES.iter().map(|m| text(m.1).to_string()).collect();
    (
        vec![
            row("Use as USB storage", "", Kind::Act(false)),
            row(
                "When a cable is in",
                "From a computer. A charger only charges",
                Kind::Pick(words, at.unwrap_or(0)),
            ),
        ],
        vec![What::Do(ACT_ENTER, false), What::Choice(KEY, MODES, 0, 0)],
    )
}

/// The sheet when a computer is plugged in under Ask.
pub fn ask_rows() -> Vec<Row> {
    vec![
        row(
            "Use as USB storage",
            "Music pauses while the computer has the drives",
            Kind::Entry(String::new(), Glyph::Usb),
        ),
        row(
            "Charge only",
            "Keep listening",
            Kind::Entry(String::new(), Glyph::Power),
        ),
    ]
}

pub fn ask_title() -> &'static str {
    text("A computer is connected")
}

/// For the shell's auto-detect: 0 = hand the storage over at once (v0.4), 1 = ask, 2 = charge only.
#[no_mangle]
pub extern "C" fn cinder_usb_cable_mode() -> libc::c_int {
    match settings::get(KEY).as_deref() {
        Some("storage") => 0,
        Some("charge") => 2,
        _ => 1,
    }
}

/// The shell auto-detected a computer: raise the screen (it then does the handing over itself).
/// 1 if the screen is up.
#[no_mangle]
pub extern "C" fn cinder_show_usb_storage() -> libc::c_int {
    crate::with_ui(|u| {
        u.show_usb_storage();
        1
    })
}

/// A computer was plugged in under Ask: put the question up. The shell calls it once per plug-in.
#[no_mangle]
pub extern "C" fn cinder_ask_usb_storage() {
    crate::with_ui(|u| {
        u.ask_usb_storage();
        0
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_follows_the_setting_and_defaults_to_ask() {
        let _g = settings::fresh();
        for (v, m) in [("", 1), ("ask", 1), ("storage", 0), ("charge", 2), ("x", 1)] {
            let _ = settings::set(KEY, v);
            assert_eq!(cinder_usb_cable_mode(), m, "{v}");
        }
    }
}
