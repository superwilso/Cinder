//! The Bluetooth Receiver (`docs/PLAN_v0.5.md` feature map: Receiver): the player is a speaker for
//! a phone or PC, which plays through the headphone jack. The Bluetooth work is the shell's
//! (`cinder-home/src/main.cpp` `apply_receiver`); this keeps the switch and what it reports, the
//! page's rows, and answers v0.4's calls and action codes unchanged.
//!
//! Unlike v0.4 it stays on when the listener leaves the page. It ends when its switch is turned off
//! or when anything else takes the sound ([`carry`], [`end`]).

use crate::{bt, settings};
use cinder_ui::i18n::text;
use cinder_ui::parts5::Chip;
use cinder_ui::receiver::codec_label;
use cinder_ui::set5::{Glyph, Kind, Row};
use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// v0.4's action codes (`cinder.h`).
pub const ACT_CHANGED: i32 = 49;
pub const ACT_SONY: i32 = 50;
pub const ACT_CODEC: i32 = 58;

#[derive(Default)]
struct Live {
    on: bool,
    /// 0 off, 1 waiting, 2 connected, 3 playing.
    phase: u8,
    peer: String,
    codec: u32,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static REV: AtomicU64 = AtomicU64::new(0);

/// Bumped when something the screen shows changed.
pub fn rev() -> u64 {
    REV.load(Ordering::SeqCst)
}

fn with<R>(f: impl FnOnce(&mut Live) -> R) -> R {
    f(LIVE.lock().unwrap().get_or_insert_with(Live::default))
}

pub fn on() -> bool {
    with(|s| s.on)
}

/// The phase (0 off, 1 waiting, 2 connected, 3 playing), who is connected, and the stream's raw
/// codec (0 while unknown).
pub fn status() -> (u8, String, u32) {
    with(|s| (s.phase, s.peer.clone(), s.codec))
}

fn set_on(on: bool) {
    with(|s| {
        *s = Live {
            on,
            ..Live::default()
        }
    });
    REV.fetch_add(1, Ordering::SeqCst);
}

/// Something else takes the sound: the switch goes off (the shell leaves the mode by itself).
pub fn end() {
    if on() {
        set_on(false);
    }
}

/// What a key or a tap asks for, while the receiver is on: the phone has the transport, and
/// whatever else takes the sound turns the receiver off first.
pub fn carry(act: i32) -> i32 {
    use crate::ui::{ACT_NEXT, ACT_NONE, ACT_PLAYPAUSE, ACT_PLAY_INDEX, ACT_PREV};
    if !on() {
        return act;
    }
    match act {
        ACT_PLAYPAUSE | ACT_NEXT | ACT_PREV => return ACT_NONE,
        ACT_PLAY_INDEX | crate::radio::ACT_PLAY => end(),
        crate::fm::ACT_POWER if crate::fm::on() => end(),
        crate::usbdac::ACT_TOGGLE if crate::usbdac::cinder_get_usb_dac() != 0 => end(),
        bt::ACT_TOGGLE if !bt::on() => end(),
        _ => {}
    }
    act
}

pub fn title() -> &'static str {
    text("Receiver")
}

/// The Bluetooth page's row: its value says when it is on.
pub fn entry() -> (&'static str, &'static str) {
    (
        text("A phone plays here"),
        if on() { text("On") } else { "" },
    )
}

/// What a tap on a row does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Nothing,
    Switch,
    Codec,
    /// Restart into the Sony player's own receiver; asks twice.
    Sony,
    Answer(bool),
}

/// What the screen does about a tap.
#[derive(Default)]
pub struct Then {
    pub save: Option<settings::Save>,
    pub act: i32,
    pub say: Option<&'static str>,
}

/// The lead card: what the receiver is doing, or the pairing question.
fn hero(on_phase: u8, peer: &str, codec: u32, ask: Option<&bt::Prompt>) -> (String, String) {
    let peer = if peer.is_empty() { text("Phone") } else { peer };
    if let Some(p) = ask {
        let sub = match p.kind {
            1 => text("Check the phone shows the same number"),
            _ => bt::prompt_title(p),
        };
        return (
            cinder_ui::ui_format!("{name} wants to pair", name = p.name),
            sub.into(),
        );
    }
    match on_phase {
        2 => (
            cinder_ui::ui_format!("{peer} connected", peer = peer),
            text("Press play on the phone").into(),
        ),
        3 => {
            let sub = match codec {
                0 => text("Through the jack").into(),
                c => cinder_ui::ui_format!("{codec}, through the jack", codec = codec_label(c)),
            };
            (
                cinder_ui::ui_format!("Playing from {peer}", peer = peer),
                sub,
            )
        }
        _ => (
            text("Waiting for a phone").into(),
            text("Choose “Walkman” in its Bluetooth list").into(),
        ),
    }
}

fn row(label: &str, sub: &str, kind: Kind, d: Do) -> (Row, Do) {
    let (label, sub) = (label.to_string(), sub.to_string());
    (Row { label, sub, kind }, d)
}

/// The page's rows, and what a tap on each does; `asking` is the row tapped once.
pub fn rows(asking: Option<usize>) -> (Vec<Row>, Vec<Do>) {
    let on = on();
    let (phase, peer, codec) = status();
    let sub = text("A phone or PC plays through the jack. Your music pauses");
    let mut out = vec![row(text("Receiver"), sub, Kind::Toggle(on), Do::Switch)];
    if on {
        let ask = bt::prompt();
        let (label, sub) = hero(phase, &peer, codec, ask.as_ref());
        out.push(row(&label, &sub, Kind::Hero(Glyph::Phone), Do::Nothing));
        if let Some(p) = &ask {
            // The sheet's pieces: the code (if it has one), then the answers as buttons.
            let (rows, acts) = bt::prompt_rows(p);
            for (r, d) in rows.into_iter().zip(acts).skip(1) {
                out.push(match d {
                    bt::Do::Answer(true) => {
                        row(&r.label, "", Kind::Button(Chip::On), Do::Answer(true))
                    }
                    bt::Do::Answer(no) => {
                        row(text("No"), "", Kind::Button(Chip::Off), Do::Answer(no))
                    }
                    _ => row(&r.label, "", r.kind, Do::Nothing),
                });
            }
        }
    }
    let words = ["Auto", "LDAC", "AAC", "SBC"].map(|w| text(w).to_string());
    let at = settings::num("rx_codec", 0).clamp(0, 3) as usize;
    out.push(row(
        text("Codec"),
        "",
        Kind::Pick(words.into(), at),
        Do::Codec,
    ));
    let asks = asking == Some(out.len());
    let sub = text(if asks {
        "Tap again to do it"
    } else {
        "Restarts into the Sony player"
    });
    out.push(row(
        text("Use Sony’s receiver"),
        sub,
        Kind::Act(asks),
        Do::Sony,
    ));
    out.into_iter().unzip()
}

/// Do what a tap asks. `live` is the source making the sound now (`cinder_ui::live`).
pub fn choose(d: Do, k: usize, live: u8) -> Then {
    let say = |words| Then {
        say: Some(words),
        ..Then::default()
    };
    match d {
        Do::Nothing => Then::default(),
        Do::Answer(yes) => Then {
            act: bt::choose(bt::Do::Answer(yes), 0).1,
            ..Then::default()
        },
        Do::Sony => Then {
            act: ACT_SONY,
            ..Then::default()
        },
        Do::Codec => {
            let k = k.min(3);
            if settings::num("rx_codec", 0) as usize == k {
                return Then::default();
            }
            Then {
                save: settings::set("rx_codec", &k.to_string()),
                act: ACT_CODEC,
                say: Some(if on() {
                    text("Reconnect from your phone to apply.")
                } else {
                    text("Saved; applies when receiver is on.")
                }),
            }
        }
        Do::Switch if on() => {
            set_on(false);
            Then {
                act: ACT_CHANGED,
                ..Then::default()
            }
        }
        Do::Switch if !bt::on() => say(text("Bluetooth is off. Turn it on first.")),
        Do::Switch => {
            set_on(true);
            Then {
                act: take_the_sound(live),
                ..Then::default()
            }
        }
    }
}

/// Whatever else has the sound ends, as v0.4's one-source rule. The tap carries one action, so the
/// first thing to stop gets it; the shell's once-a-second check then enters the mode the switch
/// asks for.
fn take_the_sound(live: u8) -> i32 {
    use cinder_ui::live::RADIO;
    // A server's song is the radio's stream: its stop is the radio's.
    let song = crate::servers::end();
    if crate::speakers::on() {
        crate::speakers::let_go();
    }
    if song || live == RADIO {
        crate::radio::ACT_STOP
    } else if crate::fm::on() {
        crate::fm::off();
        crate::fm::ACT_POWER
    } else if crate::usbdac::cinder_get_usb_dac() != 0 {
        match crate::usbdac::choose(crate::usbdac::Do::Start, None) {
            crate::usbdac::Then::Act(a) => a,
            _ => ACT_CHANGED,
        }
    } else {
        ACT_CHANGED
    }
}

#[no_mangle]
pub extern "C" fn cinder_get_rx_on() -> libc::c_int {
    on() as libc::c_int
}

#[no_mangle]
pub extern "C" fn cinder_get_rx_codec_pref() -> libc::c_int {
    settings::num("rx_codec", 0).clamp(0, 3)
}

/// The shell's once-a-second read of the sink.
///
/// # Safety
/// `peer` is null or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_rx_status(
    phase: libc::c_int,
    peer: *const c_char,
    codec: libc::c_uint,
    _freq: libc::c_uint,
    _bitrate: libc::c_uint,
) {
    let peer = if peer.is_null() {
        String::new()
    } else {
        CStr::from_ptr(peer).to_string_lossy().trim().to_string()
    };
    let phase = phase.clamp(0, 3) as u8;
    let moved = with(|s| {
        let new = (phase, peer, codec);
        let same = (s.phase, &s.peer, s.codec) == (new.0, &new.1, new.2);
        (s.phase, s.peer, s.codec) = new;
        !same
    });
    if moved {
        REV.fetch_add(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
pub fn reset() {
    *LIVE.lock().unwrap() = None;
}
