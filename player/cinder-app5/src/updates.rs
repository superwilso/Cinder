//! System ▸ Updates: one state at a time (up to date, checking, ready, installing, failed, charge
//! first). The work is v0.4's: `net::update_check` and `net::update_stage` (cinder-core's net.rs),
//! the shell's actions 69 (check) and 74 (stage, then `cinder-power update`), and
//! `cinder_ui::wifi::too_flat_to_update`. Both blocking calls run on the shell's Wi-Fi worker.
//! Install asks first, as v0.4 does: the first tap turns the button into "Tap again to install".

use crate::prefs::What;
use crate::{device, wifi};
use cinder_core::net;
use cinder_ui::i18n::text;
use cinder_ui::parts5::Chip;
use cinder_ui::set5::{Glyph, Kind, Row};
use std::ffi::c_char;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// cinder.h `CINDER_ACT_WIFI_UPDATE_CHECK` and `CINDER_ACT_WIFI_UPDATE_INSTALL`.
pub const ACT_CHECK: i32 = 69;
pub const ACT_INSTALL: i32 = 74;
const DAY: Duration = Duration::from_secs(86_400);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Idle,
    Checking,
    Installing,
    Failed,
}

struct St {
    phase: Phase,
    /// The newer release the last check found ("v0.5.1"), or "".
    offer: String,
    /// The install's step in words, or why it failed.
    note: String,
    /// Still on the first step, the download itself (the one with a bar).
    downloading: bool,
    checked: Option<Instant>,
    /// The player's clock (minutes after midnight) at that check.
    checked_at: i32,
    /// The offered release's payload in MB, 0 when GitHub did not say.
    mb: u64,
    /// Why the last check could not tell.
    error: String,
}

static ST: Mutex<St> = Mutex::new(St {
    phase: Phase::Idle,
    offer: String::new(),
    note: String::new(),
    downloading: false,
    checked: None,
    checked_at: 0,
    mb: 0,
    error: String::new(),
});

fn st() -> MutexGuard<'static, St> {
    ST.lock().unwrap_or_else(|e| e.into_inner())
}

fn row(label: String, sub: String, kind: Kind) -> Row {
    Row { label, sub, kind }
}

pub fn title() -> &'static str {
    text("Updates")
}

/// The System row's value.
pub fn summary() -> String {
    let s = st();
    match (s.phase, s.offer.is_empty()) {
        (Phase::Installing, _) => text("Installing").to_string(),
        (_, false) => cinder_ui::ui_format!("Cinder {tag} is ready", tag = shown(&s.offer)),
        _ => String::new(),
    }
}

pub fn rows(asking: bool) -> (Vec<Row>, Vec<What>) {
    let (pct, status) = device::battery();
    let s = st();
    let have = device::VERSION;
    let hero = |l: String, sub: String| row(l, sub, Kind::Hero(Glyph::System));
    let button = |w: &str, c: Chip| row(text(w).into(), String::new(), Kind::Button(c));
    let ready = cinder_ui::ui_format!("Cinder {tag} is ready", tag = shown(&s.offer));
    let (mut r, mut a) = (Vec::new(), Vec::new());
    let mut put = |x: Row, w: What| {
        r.push(x);
        a.push(w);
    };
    match s.phase {
        Phase::Installing => {
            put(
                hero(
                    s.note.clone(),
                    text("Then the player restarts to install it. Keep it on").into(),
                ),
                What::Sec,
            );
            if s.downloading && s.mb > 0 {
                let got = std::fs::metadata(net::archive_path()).map_or(0, |m| m.len() >> 20);
                let got = got.min(s.mb);
                let figure = cinder_ui::ui_format!(
                    "{x} of {y} MB",
                    x = got.to_string(),
                    y = s.mb.to_string()
                );
                let share = (got * 100 / s.mb) as u8;
                put(
                    row(
                        text("Downloaded").into(),
                        String::new(),
                        Kind::Bar(figure, vec![share]),
                    ),
                    What::Sec,
                );
            }
        }
        Phase::Failed => {
            let why = if s.note.is_empty() {
                text("Nothing on the player changed").to_string()
            } else {
                s.note.clone()
            };
            let head = cinder_ui::ui_format!("Cinder {tag} did not install", tag = shown(&s.offer));
            put(hero(head, why), What::Sec);
            put(button("Try again", Chip::On), What::Update);
        }
        Phase::Checking => put(
            hero(format!("Cinder {have}"), text("Checking…").into()),
            What::Sec,
        ),
        Phase::Idle if s.offer.is_empty() => {
            let sub = match (s.checked, s.error.is_empty()) {
                (_, false) => s.error.clone(),
                // ponytail: "today" for a day; later it says nothing about when.
                (Some(t), _) if t.elapsed() < DAY => {
                    text("The newest. Checked today over Wi-Fi").into()
                }
                (Some(_), _) => text("The newest. Checked over Wi-Fi").into(),
                _ => text("Not checked yet").into(),
            };
            put(hero(format!("Cinder {have}"), sub), What::Sec);
            put(button("Check now", Chip::Off), What::Update);
        }
        Phase::Idle => {
            let flat = cinder_ui::wifi::too_flat_to_update(pct, &status);
            let (head, sub) = if flat {
                let sub = cinder_ui::ui_format!(
                    "Updating needs 30 % or a cable. Now {n} %",
                    n = pct.to_string()
                );
                (text("Charge first").to_string(), sub)
            } else if s.mb > 0 {
                let sub = cinder_ui::ui_format!(
                    "You have {cur}. About {n} MB over Wi-Fi",
                    cur = have,
                    n = s.mb.to_string()
                );
                (ready, sub)
            } else {
                (ready, cinder_ui::ui_format!("You have {cur}", cur = have))
            };
            put(hero(head, sub), What::Sec);
            let b = match (flat, asking) {
                (true, _) => button("Install", Chip::Off),
                (false, false) => button("Install", Chip::On),
                (false, true) => button("Tap again to install", Chip::Asking),
            };
            put(b, What::Update);
        }
    }
    put(
        row(
            text("Check when Wi-Fi connects").into(),
            text("Looks for a newer Cinder each time the player joins a network").into(),
            Kind::Toggle(crate::settings::flag("wifi_updates", false)),
        ),
        What::Flag("wifi_updates", false, 0),
    );
    // The facts, under the switch: what is installed, which channel, when it last looked.
    put(
        row(text("THIS PLAYER").into(), String::new(), Kind::Sec),
        What::Sec,
    );
    let info = |l: &str, v: String| row(text(l).into(), String::new(), Kind::Info(v));
    put(info("Installed", have.to_string()), What::Sec);
    put(info("Channel", text(channel()).into()), What::Sec);
    let last = match s.checked {
        Some(t) if t.elapsed() < DAY => cinder_ui::alarm::hhmm(s.checked_at as u16),
        _ => text("Not checked yet").into(),
    };
    put(info("Last checked", last), What::Sec);
    (r, a)
}

/// The installed channel as the page names it: the drive's cinder_components.conf says.
fn channel() -> &'static str {
    let conf = std::fs::read_to_string("/contents/cinder_components.conf").unwrap_or_default();
    match net::component(&conf, "CINDER_CHANNEL").as_deref() {
        Some("dev") => "Dev",
        _ => "Stable",
    }
}

/// A tap on the button asks first: an install is ready and the battery allows it.
pub fn asks() -> bool {
    let (pct, status) = device::battery();
    let s = st();
    s.phase == Phase::Idle
        && !s.offer.is_empty()
        && !cinder_ui::wifi::too_flat_to_update(pct, &status)
}

/// What the button did.
#[derive(Debug, PartialEq, Eq)]
pub enum Press {
    Nothing,
    Say(&'static str),
    Act(i32),
}

/// A release tag as the page shows it: "v0.4.4" reads "0.4.4", like the version beside it.
fn shown(tag: &str) -> &str {
    tag.strip_prefix('v').unwrap_or(tag)
}

/// The button was tapped: check, or install, or say why not.
pub fn press() -> Press {
    let (pct, status) = device::battery();
    let mut s = st();
    if matches!(s.phase, Phase::Checking | Phase::Installing) {
        return Press::Nothing;
    }
    if s.offer.is_empty() {
        if !wifi::connected() {
            return Press::Say(text("Join Wi-Fi first"));
        }
        (s.phase, s.error) = (Phase::Checking, String::new());
        wifi::touch();
        return Press::Act(ACT_CHECK);
    }
    if cinder_ui::wifi::too_flat_to_update(pct, &status) {
        return Press::Say(text("Charge first: updating needs 30% or a cable"));
    }
    s.phase = Phase::Installing;
    s.note = cinder_ui::ui_format!("Downloading Cinder {}…", shown(&s.offer));
    s.downloading = true;
    wifi::touch();
    Press::Act(ACT_INSTALL)
}

pub(crate) unsafe fn put_note(t: &str, out: *mut c_char, cap: libc::c_int) {
    if out.is_null() || cap <= 0 {
        return;
    }
    let mut n = t.len().min(cap as usize - 1);
    while !t.is_char_boundary(n) {
        n -= 1;
    }
    std::ptr::copy_nonoverlapping(t.as_ptr(), out.cast::<u8>(), n);
    *out.add(n) = 0;
}

/// Ask GitHub whether a newer Cinder is out. BLOCKING: the shell's Wi-Fi worker only. 1 newer, 0
/// newest, -1 could not tell.
///
/// # Safety
/// `note` is valid for `cap` bytes or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_update_check(note: *mut c_char, cap: libc::c_int) -> libc::c_int {
    // /contents/cinder_update_reinstall offers the newest release even when this is it.
    let version = if std::path::Path::new("/contents/cinder_update_reinstall").exists() {
        "0.0.0"
    } else {
        device::VERSION
    };
    let (said, code) = heard(net::latest_release(version));
    wifi::touch();
    put_note(&said, note, cap);
    code
}

/// The check's answer: in words, and as [`cinder_update_check`] returns it.
fn heard(found: Result<Option<(String, u64)>, String>) -> (String, libc::c_int) {
    let mut s = st();
    // An automatic check that was out when Install was tapped: the offer stays the one agreed to.
    if s.phase == Phase::Installing {
        return (s.note.clone(), 0);
    }
    s.phase = Phase::Idle;
    s.error.clear();
    match found {
        Ok(Some((tag, bytes))) => {
            let said = cinder_ui::ui_format!("Cinder {tag} is ready", tag = shown(&tag));
            s.offer = tag;
            s.mb = bytes.div_ceil(1 << 20);
            (s.checked, s.checked_at) = (Some(Instant::now()), crate::clock::now());
            (said, 1)
        }
        Ok(None) => {
            s.offer.clear();
            (s.checked, s.checked_at) = (Some(Instant::now()), crate::clock::now());
            (text("This is the newest Cinder").to_string(), 0)
        }
        Err(e) => {
            s.error = e.clone();
            (e, -1)
        }
    }
}

fn on_cable() -> bool {
    ["usb", "dc", "ac"].iter().any(|n| {
        std::fs::read_to_string(format!("/sys/class/power_supply/{n}/online"))
            .is_ok_and(|s| s.trim() == "1")
    })
}

/// Step `n` of the install begins, named `t`. The first is the download itself: `press` named it, and
/// the bar stays until the next.
fn step(s: &mut St, n: u32, t: &str) {
    s.downloading = n == 0;
    if n > 0 {
        s.note = t.to_string();
    }
}

fn stage() -> Result<(), String> {
    let tag = st().offer.clone();
    let (pct, _) = device::battery();
    if tag.is_empty() {
        return Err(text("No update to install").to_string());
    }
    // Sony's updater runs with no Cinder to watch the battery.
    if pct < 30 && !on_cable() {
        return Err(text("Charge to 30% or plug in first").to_string());
    }
    // The bar reads the archive's size; this makes the page look again each second.
    let done = Arc::new(AtomicBool::new(false));
    let tick = done.clone();
    std::thread::spawn(move || {
        while !tick.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_secs(1));
            wifi::touch();
        }
    });
    let mut steps = 0;
    let w1 = net::is_walkman_one(std::path::Path::new("/"));
    let r = net::update_stage(&tag, w1, &mut |t| {
        step(&mut st(), steps, t);
        steps += 1;
    });
    done.store(true, Ordering::Relaxed);
    r
}

/// Download the release the last check found and stage it. BLOCKING for minutes: the Wi-Fi
/// worker only. 0 = staged (the shell then runs `cinder-power update`), -1 = stopped.
///
/// # Safety
/// `note` is valid for `cap` bytes or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_update_stage(note: *mut c_char, cap: libc::c_int) -> libc::c_int {
    let r = stage();
    let mut s = st();
    let (said, code) = match r {
        Ok(()) => {
            s.note = text("Restarting to update…").to_string();
            s.downloading = false;
            (s.note.clone(), 0)
        }
        Err(e) => {
            (s.phase, s.note) = (Phase::Failed, e.clone());
            (e, -1)
        }
    };
    drop(s);
    wifi::touch();
    put_note(&said, note, cap);
    code
}

/// `cinder-power update` came back (it does not when it works): the page says why. Or what the
/// button asked for never ran, `note` empty: a check goes back to its button.
///
/// # Safety
/// `note` is a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn cinder_update_failed(note: *const c_char) {
    let mut s = st();
    if s.phase == Phase::Checking {
        (s.phase, s.error) = (Phase::Idle, crate::words(note));
    } else {
        (s.phase, s.note) = (Phase::Failed, crate::words(note));
    }
    drop(s);
    wifi::touch();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hero_and_button() -> (String, String, Option<String>) {
        let (r, _) = rows(false);
        let b = r.iter().find(|x| matches!(x.kind, Kind::Button(_)));
        (
            r[0].label.clone(),
            r[0].sub.clone(),
            b.map(|b| b.label.clone()),
        )
    }

    #[test]
    fn each_state_has_its_words_and_the_button_obeys() {
        let _turn = crate::settings::fresh();
        *st() = St {
            phase: Phase::Idle,
            offer: String::new(),
            note: String::new(),
            downloading: false,
            checked: Some(Instant::now()),
            checked_at: 14 * 60 + 32,
            mb: 0,
            error: String::new(),
        };
        let v = device::VERSION;
        assert_eq!(
            hero_and_button(),
            (
                format!("Cinder {v}"),
                "The newest. Checked today over Wi-Fi".into(),
                Some("Check now".into())
            )
        );
        // No link: it says so instead of asking the shell.
        assert_eq!(press(), Press::Say("Join Wi-Fi first"));
        // The facts under the switch.
        let (r, _) = rows(false);
        let fact = |l: &str| match &r.iter().find(|x| x.label == l).unwrap().kind {
            Kind::Info(v) => v.clone(),
            k => panic!("{k:?}"),
        };
        assert_eq!(fact("Installed"), v);
        assert_eq!(fact("Last checked"), "14:32");
        // A newer release, a healthy battery; GitHub gave no size, then 34 MB.
        st().offer = "v9.0.0".into();
        let (h, sub, b) = hero_and_button();
        assert_eq!(h, "Cinder 9.0.0 is ready");
        assert_eq!(sub, format!("You have {v}"));
        assert_eq!(b.as_deref(), Some("Install"));
        st().mb = 34;
        assert_eq!(
            hero_and_button().1,
            format!("You have {v}. About 34 MB over Wi-Fi")
        );
        // It asks first: the page shows the second tap's words.
        assert!(asks());
        let (r, _) = rows(true);
        let b = r
            .iter()
            .find(|x| matches!(x.kind, Kind::Button(_)))
            .unwrap();
        assert_eq!(
            (b.label.as_str(), &b.kind),
            ("Tap again to install", &Kind::Button(Chip::Asking))
        );
        // Flat and off the cable: Charge first, and the button toasts.
        unsafe {
            device::cinder_set_battery_detail(
                12,
                c"Discharging".as_ptr(),
                c"".as_ptr(),
                0,
                0,
                0,
                c"".as_ptr(),
            )
        };
        assert_eq!(hero_and_button().0, "Charge first");
        assert_eq!(
            hero_and_button().1,
            "Updating needs 30 % or a cable. Now 12 %"
        );
        assert_eq!(
            press(),
            Press::Say("Charge first: updating needs 30% or a cable")
        );
        unsafe {
            device::cinder_set_battery_detail(
                12,
                c"Charging".as_ptr(),
                c"".as_ptr(),
                0,
                0,
                0,
                c"".as_ptr(),
            )
        };
        assert_eq!(press(), Press::Act(ACT_INSTALL));
        let (r, _) = rows(false);
        assert_eq!(r[0].label, "Downloading Cinder 9.0.0…");
        assert!(matches!(r[1].kind, Kind::Bar(..)), "the bar");
        // The worker names its steps: the bar is there for the whole of the first.
        step(&mut st(), 0, "Downloading Cinder v9.0.0…");
        let (r, _) = rows(false);
        assert_eq!(r[0].label, "Downloading Cinder 9.0.0…");
        assert!(matches!(r[1].kind, Kind::Bar(..)), "still the bar");
        step(&mut st(), 1, "Unpacking…");
        let (r, _) = rows(false);
        assert_eq!(r[0].label, "Unpacking…");
        assert!(!r.iter().any(|r| matches!(r.kind, Kind::Bar(..))), "no bar");
        assert_eq!(press(), Press::Nothing, "running");
        // An automatic check that was already out answers now: this install goes on, with its release.
        heard(Ok(Some(("v9.0.1".into(), 1))));
        heard(Ok(None));
        assert_eq!(st().offer, "v9.0.0");
        assert_eq!(st().phase, Phase::Installing);
        // It stopped.
        unsafe { cinder_update_failed(c"The download is damaged; try again".as_ptr()) };
        let (h, sub, b) = hero_and_button();
        assert_eq!(h, "Cinder 9.0.0 did not install");
        assert_eq!(sub, "The download is damaged; try again");
        assert_eq!(b.as_deref(), Some("Try again"));
        unsafe { cinder_update_failed(c"".as_ptr()) };
        assert_eq!(hero_and_button().1, "Nothing on the player changed");
        assert_eq!(press(), Press::Act(ACT_INSTALL));
        // A check that never ran gives its button back, and nothing "did not install".
        st().offer.clear();
        st().phase = Phase::Checking;
        unsafe { cinder_update_failed(c"".as_ptr()) };
        assert_eq!(hero_and_button().2.as_deref(), Some("Check now"));
        unsafe {
            device::cinder_set_battery_detail(0, c"".as_ptr(), c"".as_ptr(), 0, 0, 0, c"".as_ptr())
        };
        *st() = St {
            phase: Phase::Idle,
            offer: String::new(),
            note: String::new(),
            downloading: false,
            checked: None,
            checked_at: 0,
            mb: 0,
            error: String::new(),
        };
    }
}
