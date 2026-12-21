//! Now Playing for sound that is not the library's: FM, USB-DAC, and whatever else the shell
//! reports (`cinder_set_live_source`, cinder.h's `CINDER_LIVE_*`).
//!
//! The UI draws from [`view`]: the snapshot with the source's words in the song's place, so Now
//! Playing, the lock screen and the return bar all say what is heard. The backend's own snapshot
//! keeps the song, which is there again when the source ends.

use crate::backend::Snapshot;
use cinder_ui::i18n::text;
use cinder_ui::live::{lines, Inputs, AIRPLAY, FM, RADIO, RECEIVER, USB_DAC};
use std::sync::Arc;

/// The source making the sound (0 = the library), and whether it plays.
pub type Source = (u8, bool);

/// `s` as the screens show it while `live` has the sound.
pub fn view(s: &Arc<Snapshot>, live: Source) -> Arc<Snapshot> {
    let (kind, playing) = live;
    if kind == 0 {
        if let Some(v) = crate::servers::view(s) {
            return Arc::new(v);
        }
        // The song is the library's, the sound a speaker's: not the jack's format.
        return match crate::speakers::on() {
            true => Arc::new(Snapshot {
                badge: "CAST".into(),
                ..(**s).clone()
            }),
            false => s.clone(),
        };
    }
    let sender = (kind == AIRPLAY)
        .then(crate::airplay::names)
        .unwrap_or_default();
    let (station, radio_title) = crate::radio::now();
    let (mut title, mut artist) = lines(
        kind,
        &Inputs {
            station: station.as_deref(),
            radio_title: &radio_title,
            dlna_title: &cinder_core::renderer::title(),
            airplay: &sender,
            fm_khz: crate::fm::khz(),
            rx_peer: "",
            rx_codec: 0,
            usb_dac_fmt: None,
        },
    );
    let mut right = String::new();
    let badge: String = match kind {
        FM => {
            // Next and back step through the saved stations: which one this is.
            let at = |k: &i32| *k == crate::fm::khz();
            if let Some(i) = crate::fm::stations().iter().position(at) {
                right = format!("P{}", i + 1);
            }
            "FM".into()
        }
        USB_DAC => {
            title = text("From the PC").to_string();
            let rate = crate::usbdac::format_now();
            artist = [text("USB-DAC"), &rate].join(if rate.is_empty() { "" } else { ", " });
            "USB".into()
        }
        RECEIVER => {
            let (phase, peer, codec) = crate::receiver::status();
            title = match peer.as_str() {
                _ if phase < 2 => text("Waiting for a phone").to_string(),
                "" => cinder_ui::ui_format!("From {peer}", peer = text("Phone")),
                p => cinder_ui::ui_format!("From {peer}", peer = p),
            };
            artist = text("Bluetooth receiver, plays through the jack").to_string();
            // Raw 0 is not known yet: no badge.
            match codec {
                0 => String::new(),
                c => cinder_ui::receiver::codec_label(c),
            }
        }
        // The codec's place: the stream's own is not reported.
        RADIO => "NET".into(),
        _ => String::new(),
    };
    let mut shown = Snapshot {
        title,
        artist,
        badge,
        // No cover is its own; one name a source, so tuning does not draw a new one.
        art: format!("live {kind}"),
        uri: String::new(),
        now_id: None,
        playing,
        // No length: the bar is full, and there is nowhere to seek.
        progress: 1.0,
        elapsed: text("LIVE").to_string(),
        remaining: right,
        total_ms: 0,
        pos_ms: 0,
        pos_at: None,
        lyrics: None,
        ..(**s).clone()
    };
    if kind == AIRPLAY {
        crate::airplay::fill(&mut shown);
    }
    Arc::new(shown)
}

/// What is making the sound, once a second from the shell; `playing` is 0 while it is paused.
#[no_mangle]
pub extern "C" fn cinder_set_live_source(kind: libc::c_int, playing: libc::c_int) {
    crate::airplay::play(kind == i32::from(AIRPLAY) && playing != 0);
    crate::with_ui(|u| {
        u.set_live((kind.clamp(0, 255) as u8, playing != 0));
        0
    });
}
