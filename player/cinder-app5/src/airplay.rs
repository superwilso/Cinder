//! AirPlay receiver. The shell owns discovery, routing and audio. Its metadata
//! callbacks run on the thread feeding the jack. Never take the UI lock there,
//! and keep decoding and resizing outside the short state lock.
use crate::{backend::Snapshot, settings, words};
use cinder_core::library::fmt_time;
use cinder_ui::{art::Image, i18n::text, live::AirPlayMeta, opt::Opt};
use std::{
    ffi::c_char,
    sync::{Arc, Mutex, OnceLock},
    time::Instant,
};

pub const KEY: &str = Opt::WifiAirplay.key();
pub const SWITCH: i32 = 73; // CINDER_ACT_WIFI_AIRPLAY

#[no_mangle]
pub extern "C" fn cinder_wifi_airplay() -> libc::c_int {
    settings::flag(KEY, false) as _
}

/// The shell sends an empty note while disconnected or between retries.
pub fn status(joined: bool) -> &'static str {
    if !joined {
        return text("Join a Wi-Fi network first");
    }
    match state().note.as_str() {
        "Shows up as Walkman (Cinder)" => text("Choose it in the AirPlay list"),
        "Playing from AirPlay" => text("Playing from AirPlay"),
        "AirPlay is waiting: the output is in use" => text("Waiting for the audio output"),
        _ => text("Receiver not ready"),
    }
}

/// # Safety
/// The shell passes a NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_airplay_note(note: *const c_char) {
    state().note = words(note);
    crate::wifi::touch();
}

#[derive(Default)]
struct Receiver {
    note: String,
    names: AirPlayMeta,
    time: Option<Progress>,
    playing: bool,
    art: Artwork,
}

fn state() -> std::sync::MutexGuard<'static, Receiver> {
    static RX: OnceLock<Mutex<Receiver>> = OnceLock::new();
    RX.get_or_init(Default::default).lock().unwrap()
}

/// # Safety
/// Each pointer is null or a NUL-terminated string. Three nulls on receiver
/// shutdown also clear the old clock, even if no sender end marker arrived.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_airplay_meta(
    title: *const c_char,
    artist: *const c_char,
    album: *const c_char,
) {
    let names = AirPlayMeta {
        title: words(title),
        artist: words(artist),
        album: words(album),
    };
    let mut rx = state();
    if title.is_null() && artist.is_null() && album.is_null() {
        rx.time = None;
    }
    rx.names = names;
    crate::wifi::touch();
}

struct Progress {
    pos: i64,
    duration: i64,
    at: Instant,
}

impl Progress {
    fn position(&self, now: Instant, playing: bool) -> i64 {
        let dt = if playing {
            now.saturating_duration_since(self.at).as_millis() as i64
        } else {
            0
        };
        let pos = self.pos.saturating_add(dt);
        if self.duration > 0 {
            pos.min(self.duration)
        } else {
            pos
        }
    }
}

impl Receiver {
    fn position(&self, now: Instant) -> i64 {
        self.time
            .as_ref()
            .map_or(0, |t| t.position(now, self.playing))
    }

    fn play(&mut self, playing: bool, now: Instant) {
        if self.playing != playing {
            if let Some(t) = &mut self.time {
                t.pos = t.position(now, self.playing);
                t.at = now;
            }
            self.playing = playing;
        }
    }

    fn report(&mut self, pos: i64, duration: i64, now: Instant) {
        // A duration alone updates the length without rewinding the song.
        self.time = (pos >= 0 || duration > 0).then(|| Progress {
            pos: if pos < 0 { self.position(now) } else { pos },
            duration: duration.max(0),
            at: now,
        });
    }
}

#[no_mangle]
pub extern "C" fn cinder_set_airplay_progress(pos_ms: i64, dur_ms: i64) {
    state().report(pos_ms, dur_ms, Instant::now());
    crate::wifi::touch();
}

pub fn play(playing: bool) {
    state().play(playing, Instant::now());
}

/// Only the visible sender clock needs a repaint each second.
pub fn second() -> u64 {
    state().position(Instant::now()) as u64 / 1000
}

pub fn names() -> AirPlayMeta {
    state().names.clone()
}

/// Leave total_ms at zero. The sender owns the seek bar.
pub fn fill(s: &mut Snapshot) {
    let rx = state();
    s.badge = "AIRPLAY".into();
    if rx.art.image.is_some() {
        s.art = rx.art.key();
    }
    if let Some(t) = &rx.time {
        let pos = rx.position(Instant::now());
        s.elapsed = fmt_time(pos);
        if t.duration > 0 {
            s.progress = pos as f32 / t.duration as f32;
            s.remaining = format!("-{}", fmt_time(t.duration - pos));
        }
    }
}

#[derive(Default)]
struct Artwork {
    generation: u64,
    image: Option<Arc<Image>>,
    pending: Option<Vec<u8>>,
    working: bool,
}

impl Artwork {
    fn key(&self) -> String {
        format!("airplay {}", self.generation)
    }

    // One decoder, with room for only the latest request behind it.
    fn replace(&mut self, bytes: Option<Vec<u8>>) -> bool {
        self.generation += 1;
        self.image = None;
        self.pending = bytes;
        let start = !self.working && self.pending.is_some();
        self.working |= start;
        start
    }

    fn take(&mut self) -> Option<(u64, Vec<u8>)> {
        let next = self.pending.take();
        self.working = next.is_some();
        next.map(|bytes| (self.generation, bytes))
    }

    fn publish(&mut self, generation: u64, img: Option<Image>) {
        if self.generation == generation {
            self.image = img.map(Arc::new);
        }
    }
}

fn decode_covers() {
    loop {
        // End the lock scope before decode. A while-let would retain it.
        let next = state().art.take();
        let Some((generation, bytes)) = next else {
            return;
        };
        let image = cinder_core::art_load::decode(&bytes).map(|img| {
            // The largest cover is the width of the panel. Drop the full
            // source before handing a large photo to the display thread.
            let edge = cinder_ui::W;
            let square = if img.w == img.h {
                img
            } else {
                img.center_square()
            };
            if square.w > edge {
                square.scaled_to(edge, edge)
            } else {
                square
            }
        });
        state().art.publish(generation, image);
        crate::wifi::touch();
    }
}

/// # Safety
/// Non-null data points to len readable bytes for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_airplay_art(data: *const u8, len: libc::c_int) {
    // Match apmeta::Parser::kMax, the shell's maximum metadata item.
    let bytes = (!data.is_null() && (1..=4 << 20).contains(&len))
        .then(|| std::slice::from_raw_parts(data, len as usize).to_vec());
    if state().art.replace(bytes)
        && std::thread::Builder::new()
            .name("airplay-art".into())
            .spawn(decode_covers)
            .is_err()
    {
        let mut rx = state();
        rx.art.pending = None;
        rx.art.working = false;
    }
    crate::wifi::touch();
}

pub fn cover(key: &str, edge: i32) -> Option<Image> {
    let image = {
        let rx = state();
        if key != rx.art.key() {
            return None;
        }
        rx.art.image.clone()?
    };
    Some(image.scaled_to(edge as usize, edge as usize))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn sender_clock_stops_resumes_clamps_and_clears() {
        let mut rx = Receiver::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        rx.report(1200, 0, start);
        rx.play(true, at(1));
        rx.report(-1, 6000, at(2));
        assert_eq!(rx.position(at(3)), 3200);
        rx.play(false, at(3));
        assert_eq!(rx.position(at(30)), 3200);
        rx.play(true, at(30));
        assert_eq!(rx.position(at(31)), 4200);
        assert_eq!(rx.position(at(40)), 6000);
        rx.report(-1, 0, at(40));
        assert!(rx.time.is_none());
    }

    #[test]
    fn newer_covers_and_disconnect_supersede_a_slow_decode() {
        let mut a = Artwork::default();
        let pixel = || {
            Some(Image {
                w: 1,
                h: 1,
                rgb: vec![12, 34, 56],
            })
        };
        assert!(a.replace(Some(vec![1])));
        let first = a.take().unwrap();
        assert!(!a.replace(Some(vec![2])));
        assert!(!a.replace(Some(vec![3])));
        a.publish(first.0, pixel());
        assert!(a.image.is_none());
        let third = a.take().unwrap();
        assert_eq!(third.1, vec![3]);
        a.publish(third.0, pixel());
        assert!(a.image.is_some());
        assert!(!a.replace(Some(vec![4])));
        let fourth = a.take().unwrap();
        assert!(!a.replace(None));
        a.publish(fourth.0, pixel());
        assert!(a.image.is_none() && a.take().is_none());
        assert!(a.replace(Some(vec![5])));
    }
}
