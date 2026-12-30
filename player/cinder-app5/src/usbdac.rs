//! USB-DAC (`docs/PLAN_v0.5.md` feature map: USB-DAC), from the PlayIt board's `usbdac` page. The
//! gadget, UAC and the LDAC bridge are the shell's (`cinder-home/src/main.cpp`); this keeps what it
//! reports, the rows the screen shows, and answers v0.4's calls and action codes unchanged.
//!
//! The output is not a choice, as in v0.4: with headphones connected the capture is bridged to
//! them, otherwise (or with low latency loaded, which is jack only) it plays on the jack.

use cinder_ui::dac5::Panel;
use cinder_ui::i18n::text;
use cinder_ui::set5::{Kind, Row};
use cinder_ui::usbdac::LlStats;
use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// v0.4's `Action::UsbDacToggle`: the shell reads `cinder_get_usb_dac()` and starts or stops.
pub const ACT_TOGGLE: i32 = 18;

#[derive(Default)]
struct Live {
    on: bool,
    /// When it came on, for the running time.
    since: Option<Instant>,
    /// The host's stream: rate, bits, channels.
    fmt: Option<(u32, u32, u32)>,
    /// llusbdac is installed, and asked for.
    ll_avail: bool,
    ll: bool,
    ll_loaded: bool,
    stats: Option<LlStats>,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static REV: AtomicU64 = AtomicU64::new(0);

/// Bumped when something the screen shows changed.
pub fn rev() -> u64 {
    REV.load(Ordering::SeqCst)
}

/// Seconds since it came on, for the running time: the screen repaints when it moves.
pub fn secs() -> u64 {
    with(|s| {
        s.since
            .filter(|_| s.on)
            .map_or(0, |t| t.elapsed().as_secs())
    })
}

fn with<R>(f: impl FnOnce(&mut Live) -> R) -> R {
    f(LIVE.lock().unwrap().get_or_insert_with(Live::default))
}

fn change(f: impl FnOnce(&mut Live)) {
    with(f);
    REV.fetch_add(1, Ordering::SeqCst);
}

pub fn title() -> &'static str {
    text("USB-DAC")
}

fn set_on(s: &mut Live, on: bool) {
    if on && !s.on {
        s.since = Some(Instant::now());
    }
    s.on = on;
    if !on {
        s.fmt = None;
        s.stats = None;
        s.since = None;
    }
}

/// What a tap on a row does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Nothing,
    /// Output's options; the one tapped is 0 the jack, 1 Bluetooth.
    Output,
    LowLatency,
    Start,
}

/// What the screen does about a tap.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Then {
    Nothing,
    Act(i32),
    Say(&'static str),
    OpenBluetooth,
}

fn llusb(s: &Live) -> bool {
    s.ll_avail && s.ll
}

/// Bluetooth carries it: headphones are connected and low latency (jack only) is not loaded.
fn to_bt(s: &Live) -> bool {
    !crate::bt::connected().is_empty() && !llusb(s)
}

pub fn low_latency_active() -> bool {
    with(|s| s.on && s.ll_loaded)
}

fn stream_format(s: &Live) -> Option<(u32, u32, u32)> {
    if !s.ll_loaded {
        return s.fmt;
    }
    let stats = s.stats.as_ref()?;
    (stats.state == "streaming" && stats.rate > 0 && stats.bits > 0)
        .then_some((stats.rate, stats.bits, 2))
}

/// What the PC sends, or nothing while it sends nothing.
pub fn format_now() -> String {
    with(|s| stream_format(s).map(format_line).unwrap_or_default())
}

fn format_line(fmt: (u32, u32, u32)) -> String {
    let (rate, bits, _) = fmt;
    let khz = if rate % 1000 == 0 {
        format!("{}", rate / 1000)
    } else {
        format!("{:.1}", rate as f32 / 1000.0)
    };
    format!("{} {}, {} {}", khz, text("kHz"), bits, text("bit"))
}

fn clock(secs: u64) -> String {
    format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

fn panel(s: &Live) -> Panel {
    let (title, sub) = if !s.on {
        (
            text("Ready").to_string(),
            text("Plays your computer’s sound").to_string(),
        )
    } else {
        let title =
            stream_format(s).map_or(text("Waiting for the computer").to_string(), format_line);
        let sub = if to_bt(s) {
            format!(
                "{} {}",
                text("From the computer to"),
                crate::bt::connected()
            )
        } else {
            text("From the computer to the headphone jack").to_string()
        };
        (title, sub)
    };
    let since = s.since.filter(|_| s.on);
    let drops = since.and(s.stats.as_ref()).map(|l| {
        let n = l.overrun + l.underrun;
        format!("{n} {}", text(if n == 1 { "drop" } else { "drops" }))
    });
    Panel {
        on: s.on,
        title,
        sub,
        time: since.map_or(String::new(), |t| clock(t.elapsed().as_secs())),
        drops: drops.unwrap_or_default(),
    }
}

/// The screen's rows, and what a tap on each does.
pub fn rows() -> (Vec<Row>, Vec<Do>) {
    with(|s| {
        let row = |label: &str, sub: &str, kind| Row {
            label: label.to_string(),
            sub: sub.to_string(),
            kind,
        };
        let mut r = vec![(row("", "", Kind::Panel(panel(s))), Do::Nothing)];
        let words = vec![
            text("Headphone jack").to_string(),
            text("Bluetooth").to_string(),
        ];
        let k = to_bt(s) as usize;
        r.push((row("", "", Kind::Pick(words, k)), Do::Output));
        if s.ll_avail {
            r.push((
                row(
                    text("Low latency"),
                    text("About 50 ms, jack only."),
                    Kind::Toggle(s.ll),
                ),
                Do::LowLatency,
            ));
        }
        r.push((row("", "", Kind::Round(s.on)), Do::Start));
        r.into_iter().unzip()
    })
}

/// Do what a tap asks; `k` is the Output option tapped.
pub fn choose(d: Do, k: Option<usize>) -> Then {
    with(|s| match d {
        Do::Nothing => Then::Nothing,
        Do::Output => match k {
            Some(1) if crate::bt::connected().is_empty() => Then::OpenBluetooth,
            Some(1) if llusb(s) => Then::Say(text("Low latency plays on the headphone jack")),
            _ => Then::Nothing,
        },
        // Chosen before DAC mode starts, never during it.
        Do::LowLatency if s.on => Then::Say(text("Low latency changes while USB-DAC is off")),
        Do::LowLatency => {
            s.ll = !s.ll;
            REV.fetch_add(1, Ordering::SeqCst);
            Then::Nothing
        }
        Do::Start => {
            let on = !s.on;
            set_on(s, on);
            REV.fetch_add(1, Ordering::SeqCst);
            Then::Act(ACT_TOGGLE)
        }
    })
}

#[no_mangle]
pub extern "C" fn cinder_get_usb_dac() -> libc::c_int {
    with(|s| s.on) as libc::c_int
}

/// The shell's reconcile: no action comes back, the gadget is already so.
#[no_mangle]
pub extern "C" fn cinder_set_usb_dac(on: libc::c_int) {
    change(|s| set_on(s, on != 0));
}

#[no_mangle]
pub extern "C" fn cinder_set_usb_dac_format(
    rate: libc::c_uint,
    bits: libc::c_uint,
    chans: libc::c_uint,
) {
    change(|s| s.fmt = (rate != 0).then_some((rate, bits, chans)));
}

/// llusbdac as the shell sees it; loaded means low latency is what runs.
#[no_mangle]
pub extern "C" fn cinder_set_usb_dac_low_latency(avail: libc::c_int, loaded: libc::c_int) {
    change(|s| {
        s.ll_avail = avail != 0;
        s.ll_loaded = loaded != 0;
        s.ll |= s.ll_loaded;
    });
}

#[no_mangle]
pub extern "C" fn cinder_get_usb_dac_low_latency() -> libc::c_int {
    with(|s| llusb(s)) as libc::c_int
}

/// `/proc/llusbdac`'s line; an empty or foreign one clears it.
///
/// # Safety
/// `line` is null or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_set_usb_dac_ll_stats(line: *const c_char) {
    let line = if line.is_null() {
        String::new()
    } else {
        CStr::from_ptr(line).to_string_lossy().into_owned()
    };
    let new = LlStats::parse(&line);
    with(|s| {
        if s.stats != new {
            s.stats = new;
            REV.fetch_add(1, Ordering::SeqCst);
        }
    });
}

#[cfg(test)]
pub fn reset() {
    *LIVE.lock().unwrap() = None;
}
