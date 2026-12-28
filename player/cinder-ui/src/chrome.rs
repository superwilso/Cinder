//! Shared chrome — the status bar (`CStatus` in cinder-proto-screens1.jsx),
//! used by every screen. Left: clock + codec badge + NIGHT. Right: menu ·
//! bookmark · bt · battery.

use crate::canvas::Canvas;
use crate::icons;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{fill_rect, sty};
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use embedded_graphics::pixelcolor::Rgb888;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};

/// Height of the status strip. It is one big touch target (see [`status_hit`]), so this is a
/// TOUCH dimension first and a layout one second: 44px is the smallest comfortable target, and the
/// old 34 made the top-right glyphs genuinely hard to hit. Everything below it starts at
/// [`HEADER_BOTTOM`], which is unchanged — the strip grew into empty space above the back chevron.
pub const STATUS_H: i32 = 44;

/// A few pixels along the BOTTOM of the status strip that the strip does not claim.
///
/// The strip is hit-tested before any screen and its fallback is "anywhere else → the Menu", so it
/// used to own every pixel right down to its edge — and every header control below starts at that
/// same edge: the back chevron on every screen (`nav.rs`, x < 80) and the Bluetooth ON/OFF switch.
/// A tap a pixel or two high therefore did not MISS the control, it navigated: to the Menu on the
/// right, to Now Playing on the left. Reported 2026-08-19, first against the Bluetooth switch and
/// then — correctly — as affecting "lots of the back buttons".
///
/// Fixing it here rather than in each control fixes all of them at once, and costs nothing that
/// matters: the strip keeps 38 of its 44 px, its glyphs are centred far from this edge, and a tap
/// in the gap now does nothing instead of doing the wrong thing. Losing your place is worse than
/// having to tap again.
pub const STATUS_DEAD_H: i32 = 6;

/// Vertical centre of the strip; every glyph in it is centred here.
const STATUS_MID: f32 = STATUS_H as f32 / 2.0;
/// The bar on v0.5's Now Playing and lock screen: nothing in it needs 44 (owner, 12-13).
pub const BAR5_H: i32 = 36;

/// The bookmark/Shelf glyph's centre and its hit half-width. Widened from ±22 to ±30 (and the glyph
/// from 19 to 23px): it is the one part of the strip that does something *other* than open the
/// Menu, so a miss here is a wrong screen rather than a no-op, and 44px was tight for a thumb on a
/// device with no d-pad. Room came from dropping the old Bluetooth glyph that used to sit at x=424
/// — it was drawn `t.faint` unconditionally and never reflected any BT state, so it was decoration
/// occupying the scarcest space on the panel.
const SHELF_CX: i32 = 390;

/// Where the menu glyph is drawn, and how wide it is. Named because the degraded banner's right
/// limit is derived from it: two literals that must agree is exactly how the banner came to paint
/// over the glyph on a host whose fonts measured the warning string wider than mine did.
const MENU_CX: f32 = 338.0;
const MENU_W: f32 = 22.0;
const SHELF_HALF_W: i32 = 30;

/// Left zone of the strip — the clock and the codec badge. Tapping it goes straight to Now Playing.
/// That badge IS the now-playing indicator, so this is where a finger already points, and it makes
/// the return a ONE-tap gesture from every screen. Before this the only route back was the Now
/// Playing bar, which appears solely on Library and Album: from Settings, EQ, Sound, Bluetooth,
/// Up Next or the Menu there was no direct way back at all.
const NP_ZONE_W: i32 = 150;

/// What a tap on the status strip means. `None` = the tap was below the strip.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum StatusTap {
    /// The bookmark glyph → the Shelf.
    Shelf,
    /// The clock/codec-badge zone → Now Playing. One tap back from anywhere.
    NowPlaying,
    /// The ☰ glyph → the Menu.
    Menu,
    /// The rest of the strip: swallowed, so it reaches neither the Menu nor the screen below.
    ///
    /// It used to be the Menu, "deliberately forgiving", and that is what threw people out of a
    /// settings page they were in the middle of: a thumb reaching for the back chevron or a row
    /// near the top landed a few pixels high and the page was gone (#51). A miss now does nothing.
    Nothing,
}

/// The Menu's target: the ☰ glyph and a thumb's width either side of it, up to the Shelf's zone.
const MENU_HALF_W: i32 = 34;

/// Hit test for the status strip. SINGLE SOURCE with [`status_bar`]'s glyph placement: the Shelf
/// zone is built from the same `SHELF_CX` the bookmark is drawn at, so the target cannot drift out
/// from under the glyph.
pub fn status_hit(x: i32, y: i32) -> Option<StatusTap> {
    if y >= STATUS_H - STATUS_DEAD_H {
        return None;
    }
    Some(
        if (SHELF_CX - SHELF_HALF_W..=SHELF_CX + SHELF_HALF_W).contains(&x) {
            StatusTap::Shelf
        } else if x < NP_ZONE_W {
            StatusTap::NowPlaying
        } else if (x - MENU_CX as i32).abs() <= MENU_HALF_W {
            StatusTap::Menu
        } else {
            StatusTap::Nothing
        },
    )
}

// ── "Sony IPC is dead for this boot" ────────────────────────────────────────────────────────────
//
// When `run_guarded` unwinds a Sony call it latches `g_ipc_dead`, and from that moment the device
// cannot play, pause, skip, drive Bluetooth volume or sleep its own panel until it is restarted.
// The ONLY trace of that was one line in `/contents/cinderhome.log`. From the user's side the
// player just stopped obeying — which on 2026-09-02 cost an evening and a reboot to guess at.
//
// So it gets said on the glass. Three properties this needs and a toast does not have:
//
//   * PERSISTENT. The condition lasts the whole boot, and the user is not necessarily looking when
//     it trips — a 1.8 s toast that fires while the device is in a pocket has said nothing.
//   * EVERYWHERE. `status_bar` is drawn by every screen, so one edit covers all of them.
//   * NO LAYOUT SHIFT. It takes over the codec-badge zone rather than adding a row. The badge
//     describes audio that is not going to play, so it is the right thing to lose, and nothing
//     below the strip moves.
//
// A process global, like the marquee clock and `text::set_scale_idx`, rather than a parameter: it
// is set from the guard's RECOVERY path, which has just siglongjmp'd and must not take a lock to
// report itself. An atomic store is the whole of it.
static IPC_DEAD: AtomicU8 = AtomicU8::new(0);

/// Latch the "Sony IPC is dead for this boot" indicator: 1 while the shell is about to restart by
/// itself, 2 while it cannot and the owner can. Only a restart takes it down.
pub fn set_ipc_dead(state: u8) {
    IPC_DEAD.store(state, Ordering::Relaxed);
}
pub fn ipc_dead() -> bool {
    IPC_DEAD.load(Ordering::Relaxed) != 0
}

/// The banner's words: restarting by itself, and please restart it.
const IPC_WORDS: [&str; 2] = [
    "AUDIO STOPPED \u{2014} RESTARTING",
    "AUDIO STOPPED \u{2014} RESTART",
];
pub fn ipc_dead_text() -> &'static str {
    crate::i18n::text(IPC_WORDS[(IPC_DEAD.load(Ordering::Relaxed) == 2) as usize])
}

/// The x everything in the status bar's LEFT ZONE must stop before: the left edge of the menu
/// glyph, less a gap. Derived from where the glyph is actually drawn so the two cannot drift.
///
/// Three things share this zone and all three are drawn left-to-right from the clock: the degraded
/// banner, the codec badge, and the NIGHT label. Any of them running long reaches the menu and
/// bookmark glyphs, which are the way OUT of the screen.
const fn zone_right() -> f32 {
    MENU_CX - MENU_W / 2.0 - 8.0
}

/// Widest a boxed label may be, given it starts at `wx`. The slab is drawn with 6 px of padding
/// each side, so the text has to give up both — subtracting only the left one is what left the
/// clamp 5 px short on the first attempt at this.
fn zone_text_w(wx: f32, right: f32) -> f32 {
    (right - wx - 6.0).max(0.0)
}

/// A boxed label's slab as `(x, w)`, hard-clamped to `zone_right()`.
///
/// Belt AND braces on purpose. The text is fitted to `banner_text_w` first, but that trusts
/// `text::measure` to describe what `text::draw` will do — and this whole defect was a measured
/// width that differed between two hosts. Clamping the RECTANGLE as well means the slab cannot
/// reach the menu glyph even if the fit is wrong, which is the property the test asserts and the
/// one that matters: a warning banner must never hide the control that navigates away from it.
fn zone_slab(wx: f32, text_w: f32, right: f32) -> (i32, i32) {
    let x = wx - 6.0;
    let w = (text_w + 12.0).min((right - x).max(0.0));
    (x as i32, w as i32)
}

/// Where the busy ring sits: the right end of the left zone, just short of the ☰. While it is up
/// the badge, banner and NIGHT stop short of it, so it never covers them or they it.
const BUSY_CX: f32 = zone_right() - 9.0;

/// `busy` = the phase of the ring (`widgets::spinner`) while the player is working on something —
/// a library scan, a Bluetooth or speaker search, a connect, Wi-Fi coming up, a station tuning in
/// — so it shows from every screen, not only the one that started it. `None` draws nothing.
static BARE_BAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// v0.5's status bar: clock, badge and battery, without the ≡ and the bookmark. Set once by the app.
pub fn set_bare_bar(on: bool) {
    BARE_BAR.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether v0.5 is drawing (its status bar, its 2 px icon strokes).
pub fn is_v5() -> bool {
    BARE_BAR.load(std::sync::atomic::Ordering::Relaxed)
}

static NO_CLOCK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// v0.5's lock screen: its status bar has no clock (the big one is the clock). Set by the app.
pub fn set_no_clock(on: bool) {
    NO_CLOCK.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// What the charger is doing, for the bolt before the battery number (v0.5 only: v0.4 never sets it).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Charge {
    #[default]
    None,
    /// Pulses: bright and dim on alternate seconds.
    Charging,
    /// Steady: full on the cable.
    Full,
    /// Steady: held at 90 % by Battery care.
    Held,
}

// ponytail: a global like `set_bare_bar`, so the ~20 v0.4/host callers of `status_bar` stay as
// they are and v0.4 can't change; the app sets it each frame.
static CHARGE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static CHARGE_DIM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Set by the app each frame: the charge state and, while Charging, whether this is the dim half.
pub fn set_charge(c: Charge, dim: bool) {
    use std::sync::atomic::Ordering::Relaxed;
    CHARGE.store(c as u8, Relaxed);
    CHARGE_DIM.store(dim, Relaxed);
}

pub fn charge() -> Charge {
    match CHARGE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Charge::Charging,
        2 => Charge::Full,
        3 => Charge::Held,
        _ => Charge::None,
    }
}

/// Room the bolt takes before a number of text size `px` (0 with no cable): glyph + 4 px gap.
pub fn bolt_w(px: f32) -> f32 {
    if charge() == Charge::None {
        0.0
    } else {
        (px * 0.62).round() + 4.0
    }
}

/// The bolt, drawn 4 px left of `xr`, where the number starts. Same ink as the number (`dim`);
/// `ink` on the bright half of the pulse.
pub fn bolt(c: &mut Canvas, t: &Theme, xr: f32, base: f32, px: f32) {
    if charge() == Charge::None {
        return;
    }
    let dim = CHARGE_DIM.load(std::sync::atomic::Ordering::Relaxed);
    let lit = charge() == Charge::Charging && !dim;
    let w = bolt_w(px) - 4.0;
    icons::bolt(
        c,
        xr - 4.0 - w / 2.0,
        base - px * 0.36,
        px * 1.05,
        if lit { t.ink } else { t.dim },
    );
}

/// What one radio is doing, for the link icon (v0.5 only, as [`Charge`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Radio {
    #[default]
    Off,
    /// On, with nothing at the other end: faint.
    On,
    /// Headphones connected, or a network joined: bright.
    Linked,
}

static BT: AtomicU8 = AtomicU8::new(0);
static WIFI: AtomicU8 = AtomicU8::new(0);

/// Set by the app each frame.
pub fn set_link(bt: Radio, wifi: Radio) {
    BT.store(bt as u8, Ordering::Relaxed);
    WIFI.store(wifi as u8, Ordering::Relaxed);
}

static RING: AtomicBool = AtomicBool::new(false);

/// Whether the busy ring turns this frame: with both radios off it needs room of its own.
pub fn set_ring(on: bool) {
    RING.store(on, Ordering::Relaxed);
}

const LINK_PX: i32 = 26;
/// Between the icon (its ring hangs out 4 px) and what is beside it.
const LINK_GAP: i32 = 14;

/// The ring's own width, where no radio is on for it to go round.
const RING_PX: i32 = 18;

/// Room the link icon takes, its gap included: with both radios off only the busy ring's, if it
/// turns.
pub fn link_w() -> i32 {
    match (radios(), RING.load(Ordering::Relaxed)) {
        (true, _) => LINK_PX + LINK_GAP,
        (false, true) => RING_PX + LINK_GAP,
        (false, false) => 0,
    }
}

fn radios() -> bool {
    BT.load(Ordering::Relaxed) + WIFI.load(Ordering::Relaxed) > 0
}

/// Bluetooth, Wi-Fi and loading in one icon, its right edge at `xr`: the Wi-Fi sign, with the
/// Bluetooth rune for its dot when both are on. `busy` puts the ring round it, or alone where
/// no radio is on. Returns the x that what is left of it must stop before.
pub fn link(c: &mut Canvas, t: &Theme, xr: i32, mid: i32, busy: Option<f32>) -> i32 {
    let ink = |r: &AtomicU8| match r.load(Ordering::Relaxed) {
        0 => None,
        1 => Some(t.faint),
        _ => Some(t.ink),
    };
    let (bt, wifi) = (ink(&BT), ink(&WIFI));
    let shown = radios();
    let half = if shown { LINK_PX } else { RING_PX } / 2;
    let cx = xr - half;
    let (x, y, px) = (cx as f32, mid as f32, LINK_PX as f32);
    match (bt, wifi) {
        (Some(b), Some(w)) => icons::link(c, x, y, px, b, w),
        (Some(b), None) => icons::bt(c, x, y, px * 0.86, b),
        (None, Some(w)) => icons::wifi(c, x, y, px * 0.86, w),
        (None, None) => {}
    }
    if let Some(phase) = busy {
        let r = if shown { half + 3 } else { 7 };
        crate::widgets::spinner(c, cx, mid, r, 3, phase, t.acc);
    }
    if shown || busy.is_some() {
        cx - half - LINK_GAP
    } else {
        xr
    }
}

/// The clock's and the battery number's px in v0.5: one size on Now Playing, the lock screen and
/// every page's header, so nothing changes size from screen to screen (owner, 12-13).
pub const fn bar_px(huge: bool) -> f32 {
    if huge {
        23.0
    } else {
        20.0
    }
}

/// The baseline that centres text `px` high about `mid`.
pub fn bar_base(mid: i32, px: f32) -> f32 {
    (mid as f32 + px * 0.36).round()
}

pub fn status_bar(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    clock: &str,
    badge: &str,
    battery: u8,
    busy: Option<f32>,
) {
    status_bar5(c, t, f, clock, badge, battery, busy, None)
}

/// [`status_bar`] as v0.5 has it: `sleep` is what is left of the sleep timer, after a moon ("" = it is
/// off), and there is no NIGHT: the screen is dark already, and the line holds enough (owner, 12-13).
#[allow(clippy::too_many_arguments)]
pub fn status_bar5(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    clock: &str,
    badge: &str,
    battery: u8,
    busy: Option<f32>,
    sleep: Option<&str>,
) {
    // Big view ▸ Bigger top bar (#51) grows the clock, the battery, the ☰ and the bookmark by a
    // quarter; the codec badge keeps its size so the zone left of the ☰ still holds it. The strip
    // sizes its own glyphs, so Bigger icons is held off here. With it off, `k` is 1 and every
    // number below is what it always was.
    let _own_sizes = crate::scale::IconsExempt::new(true);
    if !c.sees(0, STATUS_H) {
        return;
    }
    // v0.5 (the bare bar) is bigger by its Size alone.
    let big = crate::scale::big_bar()
        || (BARE_BAR.load(std::sync::atomic::Ordering::Relaxed) && crate::scale::big_bar_set());
    let k = if big { 1.25 } else { 1.0 };
    // left: clock + codec badge + (NIGHT)
    let bare = BARE_BAR.load(std::sync::atomic::Ordering::Relaxed);
    let mid = if bare { BAR5_H / 2 } else { STATUS_MID as i32 };
    // The clock's and the number's type, and the badge's with its box's top and height.
    let (px, ls, base, x0) = match bare {
        true => (bar_px(big), 0.0, bar_base(mid, bar_px(big)), 20.0),
        false => (15.0 * k, 0.06, 27.0 + (k - 1.0) * 6.0, 18.0),
    };
    let (badge_px, badge_ls, badge_base, box_y, box_h) = match bare {
        true => (16.0, 0.08, 24.0, 6, 24),
        false => (12.0, 0.12, 26.0, 11, 21),
    };
    let clock = if bare && NO_CLOCK.load(std::sync::atomic::Ordering::Relaxed) {
        ""
    } else {
        clock
    };
    let cx = text::draw(
        c,
        f,
        x0,
        base,
        clock,
        &sty(Family::Mono, Weight::Regular, px, t.dim, ls),
    );
    // Skip the whole badge when there is no codec string. Drawing it unconditionally left a bare
    // 12px accent-stroked rectangle floating next to the clock whenever nothing was loaded —
    // caught on a live device screenshot; the host harness never renders that state.
    // The degraded banner OWNS the badge zone while it is up — see IPC_DEAD above — and NOTHING
    // ELSE. It replaces the codec badge and the NIGHT label, then falls through to the shared
    // right-hand block below.
    //
    // FALL THROUGH, NOT `return`. The first version returned here after redrawing the menu and
    // bookmark glyphs, which silently dropped the battery readout — number, outline, nub and
    // charge fill — from every screen for as long as the device was degraded. That is precisely
    // backwards: a device that has just lost playback and its idle screen-off is a device whose
    // battery you most want to see, because it will now stay awake until it is flat. Duplicating
    // the right-hand glyphs into this branch would have "fixed" it by creating a second copy of
    // that layout to keep in step; one path through it cannot drift.
    let degraded = ipc_dead();
    let right = if bare {
        // v0.5: the number alone, at the right margin, as dim as the clock.
        let bs = sty(Family::Mono, Weight::Regular, px, t.dim, ls);
        let batt = battery.to_string();
        crate::widgets::right(c, f, 464.0, base, &batt, &bs);
        let x = 464.0 - text::measure(f, &batt, &bs);
        bolt(c, t, x, base, px);
        link(c, t, (x - bolt_w(px)) as i32 - LINK_GAP, mid, busy) as f32
    } else if radios() {
        link(c, t, zone_right() as i32 - 4, mid, busy) as f32
    } else if let Some(phase) = busy {
        crate::widgets::spinner(c, BUSY_CX as i32, mid, 7, 3, phase, t.acc);
        BUSY_CX - 13.0
    } else {
        zone_right()
    };
    let words = sleep.unwrap_or("");
    let right = if words.is_empty() || degraded {
        right
    } else {
        let st = sty(Family::Mono, Weight::Regular, px, t.acc, 0.0);
        crate::widgets::right(c, f, right, base, words, &st);
        let half = px * 0.55;
        let moon = right - text::measure(f, words, &st) - 4.0 - half;
        icons::moon(c, moon, mid as f32, half * 2.0, t.acc);
        moon - half - 12.0
    };
    if degraded {
        let wst = sty(Family::Mono, Weight::SemiBold, 12.0, t.acc_ink, 0.10);
        let wx = cx + 12.0;
        // CLAMPED TO THE BADGE ZONE. This used to draw the string at its natural width and trust
        // that it fitted, which is not a property the code had — it is one the font happened to
        // give it. CI measured the same string 50% wider than this machine does and the accent
        // slab covered the menu glyph completely (828 of 828 px in its band) and clipped the
        // bookmark; `the_banner_keeps_the_strip_navigable` is the assertion that caught it.
        //
        // The device is the case that matters, not the runner: Sony's fallback faces are PRESENT
        // there (`text::FALLBACK_DIR`) and are picked per glyph, so the rendered width of anything
        // containing a non-ASCII character — this string has an em dash — is not a constant across
        // hosts. A warning banner that hides the way out of the screen it is warning about is the
        // worst possible failure for this particular control.
        //
        // The limit is derived from where the glyph is actually drawn, so the two cannot drift.
        //
        // NO ROOM => NO BANNER. If the clock ever ran long enough to push `wx` past the limit, a
        // zero-width slab would still have been paired with text drawn AT `wx` — i.e. straight over
        // the glyphs, which is the exact failure this clamp exists to stop. Saying nothing is the
        // right answer there: the banner is a hint, and the way out of the screen is not.
        let avail = zone_text_w(wx, right);
        if avail > 0.0 {
            let msg = crate::widgets::fit(f, ipc_dead_text(), &wst, avail);
            let (bx, bw) = zone_slab(wx, text::measure(f, &msg, &wst), right);
            fill_rect(c, bx, mid - 12, bw, 23, t.acc);
            text::draw(c, f, wx, mid as f32 + 4.0, &msg, &wst);
        }
    }
    let mut nx = cx;
    if !degraded && !badge.is_empty() {
        // THE BADGE IS CALLER DATA, and it shares the banner's zone. It is a codec string built
        // from the file being played — "FLAC 24/192", "DSF \u{00b7} Hi-Res" — so it is neither
        // fixed-length nor pure ASCII, which is both halves of what made the banner overrun.
        // Unclamped it drew its outline and text at whatever the font measured, straight through
        // the menu and bookmark glyphs.
        let bst = sty(Family::Mono, Weight::Regular, badge_px, t.acc, badge_ls);
        let bx = cx + if bare { 20.0 } else { 12.0 };
        let avail = zone_text_w(bx, right);
        // Beside the sleep countdown the badge shows whole or not at all: "FL…" says nothing.
        let room = words.is_empty() || text::measure(f, badge, &bst) <= avail;
        if avail > 0.0 && room {
            let shown = crate::widgets::fit(f, badge, &bst, avail);
            let (ox, ow) = zone_slab(bx, text::measure(f, &shown, &bst), right);
            Rectangle::new(Point::new(ox, box_y), Size::new(ow as u32, box_h))
                .into_styled(PrimitiveStyle::with_stroke(t.acc, 1))
                .draw(c)
                .ok();
            nx = text::draw(c, f, bx, badge_base, &shown, &bst);
        }
    }
    if t.night && !degraded && sleep.is_none() {
        // NIGHT rides on the END of the badge, so a long badge pushes it further right than the
        // badge itself ever goes. Drawn only when it fits whole: a clipped "NIGH" says less than
        // nothing, and the glyphs behind it matter more than the label does.
        let nst = sty(Family::Mono, Weight::Regular, 12.0, t.faint, 0.18);
        let nx2 = nx + 12.0;
        if text::measure(f, crate::i18n::text("NIGHT"), &nst) <= (right - nx2).max(0.0) {
            text::draw(c, f, nx2, 26.0, crate::i18n::text("NIGHT"), &nst);
        }
    }

    // right: menu ≡, bookmark, bt, [battery].
    // The ≡ sits LEFT of the Shelf zone on purpose: the whole strip opens the Menu, so the glyph
    // only has to be outside SHELF_CX ± SHELF_HALF_W for "tap the ≡" to mean what it looks like.
    // v0.5 drops both (its boards): Places and the swipe-up Shelf replace them.
    if !BARE_BAR.load(std::sync::atomic::Ordering::Relaxed) {
        icons::menu(c, MENU_CX, STATUS_MID, MENU_W * k, t.dim);
        icons::bookmark(c, SHELF_CX as f32, STATUS_MID, 23.0 * k, t.dim);
    }
    if bare {
        return;
    }
    let batt = format!("{}", battery);
    let bs = sty(Family::Mono, Weight::Regular, 13.0 * k, t.faint, 0.04);
    let bwid = text::measure(f, &batt, &bs);
    // The battery's outline keeps its right edge at the nub and grows left and both ways in y.
    let (bw, bh) = ((18.0 * k) as i32, (13.0 * k) as i32);
    let (bx0, by0) = (470 - bw, 15 + (13 - bh) / 2);
    text::draw(
        c,
        f,
        (bx0 - 4) as f32 - bwid,
        27.0 + (k - 1.0) * 6.0,
        &batt,
        &bs,
    );
    Rectangle::new(Point::new(bx0, by0), Size::new(bw as u32, bh as u32))
        .into_styled(PrimitiveStyle::with_stroke(t.faint, 1))
        .draw(c)
        .ok();
    fill_rect(c, 470, by0 + (bh - 5) / 2, 2, 5, t.faint); // nub
    fill_rect(
        c,
        bx0 + 2,
        by0 + 2,
        ((bw - 4) as f32 * battery as f32 / 100.0) as i32,
        bh - 4,
        t.faint,
    ); // charge
}

// ── Now Playing return bar ──────────────────────────────────────────────────────────────────
// A full-width slab pinned to the bottom of the browsing screens. Getting back to Now Playing used
// to mean Back-ing out of however deep the library drill-in went; this is one tap from anywhere in
// it. Full width × 64 makes it the largest target in the app, which is the point — it is meant to
// be hit without looking.

/// Height of the Now Playing return bar.
pub const NP_BAR_H: i32 = 64;

/// Rect `(x, y, w, h)` of the return bar. SINGLE SOURCE: [`np_bar`] fills exactly this,
/// [`hit_np_bar`] tests exactly this, and `library::LIST_BOTTOM` is derived from it so the list
/// never scrolls underneath.
/// Did a tap on the Now Playing bar land on its PLAY/PAUSE button (left zone) rather than the
/// navigate-to-Now-Playing rest of it? Built from the same constant the divider is drawn at.
pub fn hit_np_bar_play(x: i32, y: i32) -> bool {
    hit_np_bar(x, y) && x < NP_BAR_PLAY_W
}

pub fn np_bar_rect() -> (i32, i32, i32, i32) {
    (0, crate::H as i32 - NP_BAR_H, crate::W as i32, NP_BAR_H)
}

/// True if `(x, y)` is on the Now Playing return bar.
pub fn hit_np_bar(x: i32, y: i32) -> bool {
    let (bx, by, bw, bh) = np_bar_rect();
    (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y)
}

/// Draw the return bar: play/pause state glyph, the current title/artist, and a "NOW PLAYING"
/// caption. Drawn on every browsing screen regardless of whether anything is loaded — a bar that
/// appears and disappears would move `LIST_BOTTOM` under the user mid-scroll.
/// Width of the bar's left zone: the play/pause button. The REST of the bar navigates to Now
/// Playing. Single source with [`hit_np_bar_play`].
pub const NP_BAR_PLAY_W: i32 = 74;

pub fn np_bar(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    title: &str,
    artist: &str,
    playing: bool,
    progress: f32,
) {
    t.style
        .look()
        .np_bar(c, t, f, title, artist, playing, progress)
}

/// Cinder's return bar: the default of `style::Look::np_bar`. The box is [`np_bar_rect`] and the
/// play button's zone [`NP_BAR_PLAY_W`] in every style.
pub fn cinder_np_bar(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    title: &str,
    artist: &str,
    playing: bool,
    progress: f32,
) {
    let (x, y, w, h) = np_bar_rect();
    fill_rect(c, x, y, w, h, t.panel);
    fill_rect(c, x, y, w, 1, t.line);
    // Live progress along the bar's top edge. Two pixels, no labels: it costs nothing, and it makes
    // the strip read as the running track rather than a static label — you can see at a glance that
    // something is playing and roughly how far in, without leaving the list.
    let fillw = (w as f32 * progress.clamp(0.0, 1.0)) as i32;
    if fillw > 0 {
        fill_rect(c, x, y, fillw, 2, t.acc);
    }

    // Left zone is a REAL play/pause button now. It used to be a state-only glyph, on the reasoning
    // that drawing a pause icon would promise a control that didn't exist — the better answer is to
    // make the control exist: it is the one transport action worth having without leaving the list,
    // and every mini-player behaves this way, so a tap here was being attempted regardless.
    let gy = y + h / 2;
    if playing {
        icons::pause(c, 34.0, gy as f32, 22.0, t.acc);
    } else {
        icons::play(c, 34.0, gy as f32, 22.0, t.dim);
    }
    // Divider: makes the button read as a separate target from the rest of the bar.
    fill_rect(c, NP_BAR_PLAY_W, y + 14, 1, h - 28, t.line);

    let cap = sty(Family::Mono, Weight::Regular, 11.0, t.faint, 0.16);
    let cap_w = text::measure(f, crate::i18n::text("NOW PLAYING"), &cap);
    text::draw(
        c,
        f,
        (crate::W as f32) - 34.0 - cap_w,
        (y + 26) as f32,
        crate::i18n::text("NOW PLAYING"),
        &cap,
    );
    // Chevron pointing UP, under the caption: says "this opens something" rather than leaving the
    // bar looking like a passive label. Without it the strip reads as status, not as a target.
    icons::chevron_up(c, (crate::W as f32) - 20.0, (y + 46) as f32, 12.0, t.faint);

    // Title + artist, clamped so they never run under the caption.
    let avail = (crate::W as f32) - 88.0 - cap_w - 34.0;
    let ts = sty(Family::Sans, Weight::Bold, 17.0, t.ink, -0.01);
    let title = if title.is_empty() {
        crate::i18n::text("Nothing playing")
    } else {
        title
    };
    let title = crate::widgets::fit(f, title, &ts, avail);
    text::draw(c, f, 90.0, (y + 28) as f32, &title, &ts);
    if !artist.is_empty() {
        let asty = sty(Family::Sans, Weight::Regular, 13.0, t.dim, 0.0);
        let artist = crate::widgets::fit(f, artist, &asty, avail);
        text::draw(c, f, 90.0, (y + 48) as f32, &artist, &asty);
    }
}

/// Screen header (`CHeader`): back chevron + title (27/700) + optional right caption.
/// Returns the y where content below the header should start.
/// Y where `header` ends and a screen's own content begins. Screens lay out from this and their
/// hit tests measure from it, so the two can't drift apart.
pub const HEADER_BOTTOM: i32 = 91;

const TITLE_X: f32 = 50.0;

/// Width of the back chevron's hit zone at 100%: the whole header-left block, from just under the
/// status strip to the header rule, `x < 80`. It grows with [`text::touch_scale`] so the target
/// keeps pace with the glyph, capped where the widest header controls could begin.
const BACK_HIT_W: f32 = 80.0;
const BACK_HIT_W_MAX: i32 = 112;

/// The back chevron's size at 100%; drawn at this × [`text::touch_scale`].
const BACK_GLYPH: f32 = 20.0;

/// Width of the back chevron's hit zone at the current UI scale.
pub fn back_hit_w() -> i32 {
    ((BACK_HIT_W * text::touch_scale()).round() as i32).min(BACK_HIT_W_MAX)
}

/// Is `(x, y)` on the back chevron's target? SINGLE SOURCE for the navigator's Back test, so the
/// zone grows exactly as the glyph does.
pub fn back_hit(x: i32, y: i32) -> bool {
    (STATUS_H..HEADER_BOTTOM).contains(&y) && x < back_hit_w()
}

/// The header's right caption drawn as a CHIP: a boxed, tappable control rather than a faint
/// label. Vertical centre shared with the header's icons (y 62). Height at 100%; scales with
/// [`text::touch_scale`].
const CHIP_CY: f32 = 62.0;
const CHIP_H: f32 = 28.0;
/// Horizontal padding inside the chip, each side.
const CHIP_PAD: f32 = 10.0;
/// The chip's right edge. The plain caption ends at 458; the chip's box ends there instead, so the
/// right margin matches every other screen's.
const CHIP_RIGHT: f32 = 458.0;

/// Cinder's header title: the default of `style::Look::header_title`.
pub fn cinder_title_style(col: Rgb888) -> crate::text::TextStyle {
    sty(Family::Sans, Weight::Bold, 30.0, col, -0.01)
}

/// Where [`header`]'s title ends, in px — for a screen that draws its own furniture to the right
/// of it (Up Next's caption and chips). Measured, not assumed: the title grows with the UI scale,
/// and its type is the style's.
pub fn header_title_end(t: &Theme, f: &FontSet, title: &str) -> f32 {
    TITLE_X + text::measure(f, title, &t.style.look().header_title(Rgb888::new(0, 0, 0)))
}

pub fn header(c: &mut Canvas, t: &Theme, f: &FontSet, title: &str, right: Option<&str>) -> i32 {
    header_caption_from(c, t, f, title, right, 0.0)
}

/// [`header`] with the right caption also kept right of `min_x` — for a screen that puts a control
/// of its own between the title and the caption (the Library's search button).
pub fn header_caption_from(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    title: &str,
    right: Option<&str>,
    min_x: f32,
) -> i32 {
    header_around(c, t, f, title, right, min_x, min_x)
}

/// [`header`] for a screen with a row of controls between the title and the caption: the title is
/// fitted to end before `controls_x0`, and the caption kept right of `controls_x1`. The Library's
/// view and search buttons.
pub fn header_around(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    title: &str,
    right: Option<&str>,
    controls_x0: f32,
    controls_x1: f32,
) -> i32 {
    header_impl(c, t, f, title, right, controls_x0, controls_x1, None, false)
}

/// [`header`] whose right slot is an ACTION — DONE, SAVE, EDIT — drawn in the accent (handoff
/// §2.1: "a caption … in `acc` when it is an action"). Tapped through [`header_action_hit`].
pub fn header_action(c: &mut Canvas, t: &Theme, f: &FontSet, title: &str, action: &str) -> i32 {
    header_impl(c, t, f, title, Some(action), 0.0, 0.0, None, true)
}

/// Left edge of the header action's target. The words are short (DONE, SAVE, EDIT), so the right
/// quarter of the header band is the target: well over 44 px each way, and clear of the title,
/// which is fitted to end before the caption.
pub const HEADER_ACTION_X: i32 = 360;

/// Is `(x, y)` on the header's right-slot action?
pub fn header_action_hit(x: i32, y: i32) -> bool {
    (STATUS_H..HEADER_BOTTOM).contains(&y) && x >= HEADER_ACTION_X
}

/// [`header_around`] with the right caption drawn as a boxed CHIP — for a caption that is a
/// control (the Library's SORT/ORDER), not a readout. The box never starts left of `controls_x1`,
/// so a hit zone of "right of the header controls" always contains it.
pub fn header_chip(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    title: &str,
    chip: &str,
    short: &str,
    controls_x0: f32,
    controls_x1: f32,
) -> i32 {
    header_impl(
        c,
        t,
        f,
        title,
        Some(chip),
        controls_x0,
        controls_x1,
        Some(short),
        false,
    )
}

fn header_impl(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    title: &str,
    right: Option<&str>,
    controls_x0: f32,
    controls_x1: f32,
    chip_short: Option<&str>,
    action: bool,
) -> i32 {
    let chip = chip_short.is_some();
    let min_x = controls_x0;
    let look = t.style.look();
    look.back_glyph(c, t, 30.0, 62.0, BACK_GLYPH * text::touch_scale());
    let ts = look.header_title(t.ink);
    let rs = sty(Family::Mono, Weight::Regular, 12.0, t.faint, 0.1);
    // The title is FITTED. Most titles are fixed words, but some are the user's own — a playlist's
    // name on the track picker — and an unfitted one ran off the panel and left the caption a
    // zero-width space to draw "…" into, on top of it (`tests/ui_overflow.rs`, hostile library).
    // It keeps room for a caption of up to 140 px and never reaches past a control at `min_x`;
    // the caption is then fitted into whatever the title left, as before.
    let rs = if chip {
        sty(Family::Mono, Weight::Regular, 12.0, t.dim, 0.1)
    } else {
        rs
    };
    let rs = if action {
        sty(
            Family::Mono,
            Weight::Regular,
            crate::scale::CAPTION,
            t.acc,
            0.14,
        )
    } else {
        rs
    };
    let pad = if chip { CHIP_PAD } else { 0.0 };
    let cap_room = right.map_or(0.0, |r| {
        text::measure(f, r, &rs).min(140.0) + 16.0 + 2.0 * pad
    });
    let mut title_right = 458.0 - cap_room;
    if min_x > 0.0 {
        title_right = title_right.min(min_x - 16.0);
    }
    let room = (title_right - TITLE_X).max(0.0);
    // A title a little too wide steps down in size (to 85 %) before it loses letters: Terminal's
    // mono title cut "Library" to "Libra…" beside the view button (11-23). Anything wider than
    // that is the user's own text and is fitted with "…" as before.
    let mut ts = ts;
    let w = text::measure(f, title, &ts);
    if w > room && w * 0.85 <= room {
        ts.size *= room / w;
    }
    let title = crate::widgets::fit(f, title, &ts, room);
    let title_end = text::draw(c, f, TITLE_X, 70.0, &title, &ts);
    if let Some(r) = right {
        // Clamp the caption to the space right of the title (never let it overlap the title).
        let avail = (458.0 - (title_end + 16.0).max(controls_x1) - 2.0 * pad).max(0.0);
        // A chip that cannot show its whole label shows its VALUE ("ARTIST"), not a clipped
        // prefix ("ORDER · ART…"): the value is what the user is checking, and it changes.
        let r = match chip_short {
            Some(short) if text::measure(f, r, &rs) > avail => short,
            _ => r,
        };
        let r = crate::widgets::fit(f, r, &rs, avail);
        let rw = text::measure(f, &r, &rs);
        if chip {
            let (x, y, w, h) = chip_box(rw);
            stroke_rect(c, x, y, w, h, t.ctrl());
            // Baseline from the centre: a mono cap/digit is ~0.72 em tall.
            let base = CHIP_CY + 0.36 * text::scaled(rs.size);
            text::draw(c, f, CHIP_RIGHT - pad - rw, base.round(), &r, &rs);
        } else {
            text::draw(c, f, 458.0 - rw, 65.0, &r, &rs);
        }
    }
    HEADER_BOTTOM
}

// ── The Library's Music | Books switch ──────────────────────────────────────────────────────────
// With audiobooks in the library the Library and the Audiobooks list share one header, and its
// title is this switch: it spells the one you are in, and a tap goes to the other. The zone lies
// between the back target and the view button of a Library with search installed (x 192), the same
// on both screens and with or without search. It starts where the back target ends.
const MODE_END: i32 = 188;

/// The `(x0, x1)` of the switch.
pub fn mode_zone() -> (i32, i32) {
    (back_hit_w() + 4, MODE_END)
}

/// Whether `(x, y)` is on the switch.
pub fn mode_hit(x: i32, y: i32) -> bool {
    let (x0, x1) = mode_zone();
    (STATUS_H..HEADER_BOTTOM).contains(&y) && (x0..x1).contains(&x)
}

/// Draw the switch: the word of the library you are in (`books` for Books, else Music), underlined
/// in the accent; a tap on it goes to the other one.
pub fn mode_switch(c: &mut Canvas, t: &Theme, f: &FontSet, books: bool) {
    let (x0, x1) = mode_zone();
    let st = sty(Family::Mono, Weight::SemiBold, 15.0, t.ink, 0.04);
    let word = crate::widgets::fit(
        f,
        crate::i18n::text(if books { "Books" } else { "Music" }),
        &st,
        (x1 - x0) as f32,
    );
    let w = text::measure(f, &word, &st);
    let x = x0 as f32 + ((x1 - x0) as f32 - w) / 2.0;
    text::draw(c, f, x, 67.0, &word, &st);
    fill_rect(c, x.round() as i32, 76, w.round() as i32, 3, t.acc);
}

/// The chip's box `(x, y, w, h)` around a label `text_w` wide.
fn chip_box(text_w: f32) -> (i32, i32, i32, i32) {
    let h = CHIP_H * text::touch_scale();
    let x = CHIP_RIGHT - text_w - 2.0 * CHIP_PAD;
    (
        x.round() as i32,
        (CHIP_CY - h / 2.0).round() as i32,
        (CHIP_RIGHT - x).round() as i32,
        h.round() as i32,
    )
}

fn stroke_rect(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, col: Rgb888) {
    Rectangle::new(
        Point::new(x, y),
        Size::new(w.max(0) as u32, h.max(0) as u32),
    )
    .into_styled(PrimitiveStyle::with_stroke(col, 1))
    .draw(c)
    .ok();
}

#[cfg(test)]
mod degraded_tests {
    use super::*;
    use crate::canvas::{Canvas, W as CW};
    use std::sync::{Mutex, MutexGuard};

    /// Count pixels differing from the background inside a band, so a test can say "something is
    /// drawn here" without hard-coding glyph shapes.
    fn ink(c: &Canvas, x0: i32, x1: i32, y0: i32, y1: i32, bg: u32) -> u32 {
        let mut n = 0;
        for y in y0.max(0)..y1 {
            for x in x0.max(0)..x1.min(CW as i32) {
                if c.buf[y as usize * CW + x as usize] != bg {
                    n += 1;
                }
            }
        }
        n
    }

    /// `IPC_DEAD` is PROCESS-WIDE state and cargo runs these in parallel threads of one process,
    /// so a latch set by one test is visible inside another's render. That is not hypothetical: it
    /// failed on the first run here, exactly as the UI-scale global does in `tests/ui_overflow.rs`,
    /// which solves it the same way. Every test that touches the latch takes this first.
    static LATCH: Mutex<()> = Mutex::new(());

    fn latch_lock() -> MutexGuard<'static, ()> {
        LATCH.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn shot(dead: bool, battery: u8) -> Canvas {
        set_ipc_dead(dead as u8);
        let t = Theme::day();
        let f = FontSet::load();
        let mut c = Canvas::new();
        c.fill(t.bg);
        status_bar(&mut c, &t, &f, "14:32", "FLAC 24/96", battery, None);
        c
    }

    /// THE BUG THIS PINS: the degraded branch used to `return` before the right-hand block, which
    /// silently dropped the battery readout from every screen for as long as the device was
    /// degraded — the exact state in which the battery matters most, because the idle screen-off
    /// is among the things that have stopped working, so the device will now stay lit until flat.
    #[test]
    fn the_banner_keeps_the_battery_indicator() {
        let _g = latch_lock();
        let _scale = crate::text::scale_guard();
        let bg = crate::canvas::to_u32(Theme::day().bg);
        // The battery lives at the far right: number ~x 430..450, outline + nub 452..472.
        let normal = ink(&shot(false, 88), 425, CW as i32, 10, 34, bg);
        let warned = ink(&shot(true, 88), 425, CW as i32, 10, 34, bg);
        set_ipc_dead(0);
        assert!(
            normal > 0,
            "sanity: the battery is drawn in the normal state"
        );
        assert_eq!(
            warned, normal,
            "the degraded banner must not disturb the battery indicator \
             (drew {warned} px where the normal strip draws {normal})"
        );
    }

    /// The menu and shelf glyphs survive too — the strip has to stay navigable while warning.
    #[test]
    fn the_banner_keeps_the_strip_navigable() {
        let _g = latch_lock();
        let _scale = crate::text::scale_guard();
        let bg = crate::canvas::to_u32(Theme::day().bg);
        let band = |dead| {
            let c = shot(dead, 50);
            (
                ink(&c, 320, 356, 6, 38, bg),                     // menu glyph
                ink(&c, SHELF_CX - 16, SHELF_CX + 16, 6, 38, bg), // bookmark glyph
            )
        };
        let normal = band(false);
        let warned = band(true);
        set_ipc_dead(0);
        assert!(
            normal.0 > 0 && normal.1 > 0,
            "sanity: both glyphs draw normally"
        );
        assert_eq!(
            warned, normal,
            "menu and shelf glyphs must be untouched by the banner"
        );
    }

    /// Cut short, the banner loses the word that says what is happening.
    #[test]
    fn the_banners_words_fit_both_bars() {
        let _scale = crate::text::scale_guard();
        let f = FontSet::load();
        let t = Theme::day();
        for words in IPC_WORDS {
            for k in [1.0, 1.25] {
                let clock = sty(Family::Mono, Weight::Regular, 15.0 * k, t.dim, 0.06);
                let wx = 18.0 + text::measure(&f, "14:32", &clock) + 12.0;
                let w = text::measure(
                    &f,
                    words,
                    &sty(Family::Mono, Weight::SemiBold, 12.0, t.ink, 0.10),
                );
                assert!(
                    w <= zone_text_w(wx, zone_right()),
                    "{words} on v0.4's bar: {w}"
                );
            }
            for size in [crate::np5::Size::Big, crate::np5::Size::Huge] {
                let room = crate::lib5::ipc_dead_room(size);
                let w = text::measure(&f, words, &crate::lib5::ipc_dead_st(&t));
                assert!(w <= room, "{words} on v0.5's: {w} in {room}");
            }
        }
    }

    /// The banner slab CANNOT reach the menu glyph, whatever the text measures.
    ///
    /// The rendering tests beside this one can only catch the failure on a host whose fonts make
    /// the string wide enough — mine do not, CI's did, and the invariant was true here by luck for
    /// however long. This one drives the geometry directly with widths no font would produce, so
    /// the rule is checked on every machine rather than on the unlucky ones.
    #[test]
    fn the_banner_slab_never_reaches_the_menu_glyph() {
        // 320 is where `the_banner_keeps_the_strip_navigable` starts sampling the glyph band; the
        // slab has to finish at or before it. CI reported the slab filling that band completely
        // (828 of 828 px) with a text width around 294 px against the 193 px measured here.
        const BAND: i32 = 320;
        for wx in [20.0_f32, 67.5, 79.5, 120.0, 300.0, 400.0] {
            for text_w in [0.0_f32, 100.0, 193.2, 294.0, 1000.0, 10_000.0] {
                let (x, w) = zone_slab(wx, text_w, zone_right());
                assert!(w >= 0, "a slab cannot have negative width (wx {wx})");
                // A zero-width slab draws nothing, and `status_bar` skips the text with it — that
                // is the "the clock ran long" case, where the banner is dropped rather than
                // allowed to paint over the way out of the screen.
                assert!(
                    w == 0 || x + w <= BAND,
                    "slab {x}..{} crosses the glyph band at {BAND} (wx {wx}, text {text_w})",
                    x + w
                );
            }
        }
        // And the text is given a width that leaves room for BOTH of the slab's 6 px margins —
        // subtracting only the left one is what left the first clamp 5 px short.
        for wx in [20.0_f32, 67.5, 120.0] {
            let (x, w) = zone_slab(wx, zone_text_w(wx, zone_right()), zone_right());
            assert!(w > 0, "these all have room");
            assert!(
                x + w <= BAND,
                "a text fitted to banner_text_w must still fit the band"
            );
        }
        // Past the limit there is no room at all, and that must be 0 rather than a negative.
        assert_eq!(zone_text_w(10_000.0, zone_right()), 0.0);
    }

    /// A long codec badge cannot reach the menu or bookmark glyphs — nor can the NIGHT label
    /// riding on the end of it.
    ///
    /// The badge is CALLER DATA, built from the file being played, so unlike the fixed banner
    /// string this can be made pathological from the test itself and the rule is checked on every
    /// host rather than only on one whose fonts happen to measure wide.
    /// The busy ring shows only while busy, and a long badge stops short of it rather than
    /// painting over it.
    #[test]
    fn the_busy_ring_keeps_its_place() {
        let _g = latch_lock();
        let _scale = crate::text::scale_guard();
        set_ipc_dead(0);
        let t = Theme::day();
        let bg = crate::canvas::to_u32(t.bg);
        let ring = |badge: &str, busy: Option<f32>| {
            let f = FontSet::load();
            let mut c = Canvas::new();
            c.fill(t.bg);
            status_bar(&mut c, &t, &f, "14:32", badge, 50, busy);
            let x = BUSY_CX as i32;
            ink(&c, x - 10, x + 10, 6, 38, bg)
        };
        assert_eq!(ring("FLAC 24/96", None), 0);
        let lit = ring("FLAC 24/96", Some(0.0));
        assert!(lit > 0);
        assert_eq!(ring(&"W".repeat(200), Some(0.0)), lit);
    }

    #[test]
    fn a_long_codec_badge_never_reaches_the_glyphs() {
        let _g = latch_lock();
        let _scale = crate::text::scale_guard();
        set_ipc_dead(0);
        let bands = |t: &Theme, badge: &str| {
            let f = FontSet::load();
            let mut c = Canvas::new();
            c.fill(t.bg);
            status_bar(&mut c, t, &f, "14:32", badge, 50, None);
            let bg = crate::canvas::to_u32(t.bg);
            (
                ink(&c, 320, 356, 6, 38, bg),                     // menu glyph
                ink(&c, SHELF_CX - 16, SHELF_CX + 16, 6, 38, bg), // bookmark glyph
                ink(&c, 425, CW as i32, 10, 34, bg),              // battery
            )
        };
        for t in [Theme::day(), Theme::night()] {
            let short = bands(&t, "FLAC 24/96");
            for badge in [
                "DSF \u{00b7} Hi-Res",
                "FLAC 32/384 \u{00b7} MULTICHANNEL \u{00b7} EXTREMELY LONG CODEC NAME",
                &"W".repeat(200),
                &"\u{00b7}".repeat(200),
            ] {
                assert_eq!(
                    bands(&t, badge),
                    short,
                    "badge {badge:?} disturbed the right-hand strip (night={})",
                    t.night
                );
            }
        }
    }

    /// It actually says something, in the badge zone, and only when latched.
    #[test]
    fn the_banner_appears_only_when_latched() {
        let _g = latch_lock();
        let _scale = crate::text::scale_guard();
        let bg = crate::canvas::to_u32(Theme::day().bg);
        // The badge/banner zone sits between the clock and the menu glyph.
        let quiet = ink(&shot(false, 50), 60, 300, 8, 36, bg);
        let loud = ink(&shot(true, 50), 60, 300, 8, 36, bg);
        set_ipc_dead(0);
        assert!(
            loud > quiet * 2,
            "the warning should dominate the zone the codec badge occupies ({loud} vs {quiet})"
        );
    }

    /// The latch is one-way from the caller's side and survives being read repeatedly — the shell
    /// sets it once from the guard's recovery path and every later frame must still see it.
    #[test]
    fn the_latch_persists_across_frames() {
        let _g = latch_lock();
        set_ipc_dead(1);
        assert!(ipc_dead());
        assert!(ipc_dead(), "reading it must not clear it");
        set_ipc_dead(0);
        assert!(!ipc_dead());
    }
}
