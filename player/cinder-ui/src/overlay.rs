//! Transient overlays drawn on top of the current screen (volume HUD). The navigator holds a
//! frame countdown (`vol_overlay`) decremented each `App::tick`; while it's > 0 the volume HUD
//! is drawn over whatever screen is current — exactly the daily "press Vol± → see the level"
//! interaction. Volume is the stock 0..120 step scale (CXD3778GF 'master volume'), shown as
//! "N / 120" like the stock player.

use crate::canvas::{Canvas, H, W};
use crate::icons;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{fill_rect, sty};

/// Stock hardware volume is 0..120 steps (HAGOROMO_DEFAULT_VOLUME_MAX; ALSA card0
/// 'master volume' range) — the UI level maps 1:1 onto the mixer.
pub const VOL_MAX: u8 = 120;

/// Bluetooth output runs on its own, much coarser scale. AVRCP has no "set level" — the only
/// volume verbs `BtTransmitterServiceClient` exposes are `SetVolumeUp`/`SetVolumeDown` (vtable
/// slots 17/16), one sink step per call — so the UI level here has to BE the step count rather
/// than something rescaled onto it. 30 is the usual A2DP sink granularity; the HUD stretches it
/// back over the same 0..VOL_MAX bar so both routes look identical on screen.
///
/// 127, which is AVRCP's own scale exactly — one press moves the sink by ONE unit, and there is no
/// finer control available over Bluetooth at all: absolute volume is a 7-bit field, so 0..127 is
/// the protocol's floor on granularity, not a choice we are making.
///
/// The history is worth keeping because it explains why this is not over-engineering. 30 steps
/// (pre-2026-08-11) moved the sink ~4.2 units a press — audibly coarse. 64 halved that to ~2, which
/// still skipped every other value the sink could distinguish. 127 is 1:1 and cannot be improved on.
///
/// The cost is presses, and it is bounded: the rocker auto-repeats every 120 ms while held, so a
/// full sweep is ~15 s — the same order as the 3.5 mm route's own 0..120 scale, which users already
/// live with. A finer scale than the wire allows would be a lie; a coarser one throws away levels
/// the headphones can actually resolve.
pub const BT_VOL_MAX: u8 = 127;
/// The scale `bt_volume` was persisted on before 2026-08-11 (0..30), and `bt_volume64` the one used
/// between then and 2026-08-18 (0..64). Reading either as 0..127 without rescaling would leave a
/// user quieter than they left themselves — not dangerous, but wrong — so `cinder_ffi::settings_load`
/// migrates both. Kept here next to the live value because they only make sense together.
pub const BT_VOL_MAX_LEGACY: u8 = 30;
pub const BT_VOL_MAX_LEGACY_64: u8 = 64;

/// How many pump frames the volume HUD stays up after the last change (~1.6 s at the 60 fps
/// pump; the exact pump rate is the shell's, this is just "a moment").
pub const VOL_FRAMES: u8 = 96;

/// Draw the volume HUD: a centered slab with a speaker icon, a level bar, and the step value.
pub fn volume(c: &mut Canvas, t: &Theme, f: &FontSet, level: u8) {
    c.begin_layer(); // drawn over the screen on purpose (see `Canvas::begin_layer`)
    volume_trimmed(c, t, f, level, 0, false)
}

/// The volume HUD, plus the Bluetooth fine-volume trim.
///
/// `trim_half_db` is the source-side attenuation the vernier is currently applying (<= 0, in
/// half-dB units), and it is drawn as its own small readout rather than folded into the bar. It has
/// to be visible SOMEWHERE: one AVRCP step is about a quarter of a unit on this 0..120 bar per fine
/// press, which rounds to no movement at all, and a volume rocker that appears to miss three
/// presses out of four is worse than a coarse one. So the bar keeps showing the sink's level and
/// the trim says, exactly, how far below it the source is sitting.
pub fn volume_trimmed(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    level: u8,
    trim_half_db: i8,
    bt_route: bool,
) {
    c.begin_layer(); // drawn over the screen on purpose (see `Canvas::begin_layer`)
                     // A slim pill just under the status bar, NOT a card in the middle of the screen.
                     //
                     // It used to be a 320x96 slab centred on the panel, parked over the focal point of the album
                     // art, and it said the same number three separate ways: "18", "/ 120" and "15%". Volume is a
                     // transient nudge — you already know what you pressed, you just want confirmation — so it needs
                     // to be readable at a glance and gone, not to take over the screen. One icon (what it is), one
                     // bar (where it is), one number (exactly where it is), out of the way of the artwork.
    let level = level.min(VOL_MAX);
    // ZERO IS NOT MUTE ON BLUETOOTH, and saying so was a defect.
    //
    // On the jack, level 0 writes 0 to the codec's `master volume` and the output is silent, so
    // "MUTE" is the truth. On Bluetooth the bar tracks the SINK's AVRCP level, and AVRCP 0 is the
    // sink's own floor — most headphones still play there. Reported 2026-09-07 as "the mute on bt
    // is not actually muted, i can still hear audio".
    //
    // Nothing can be done about that from here: A2DP PCM leaves over the BT transmitter socket and
    // never crosses the codec, so no codec control reaches it (measured — pulsing `playback mute`
    // through four 3 s cycles on a live A2DP stream was inaudible), and Sony's own stack has the
    // same limit: `VolumeA2dpOut::SetVolume` is a stub that touches nothing, and Sony reaches the
    // sink through the same AVRCP up/down steps Cinder sends. Sony's stock player cannot mute a
    // Bluetooth sink either. See analysis/RE_volume_service.md.
    //
    // So the word changes rather than the behaviour: the bottom of the Bluetooth scale is MIN.
    let at_floor = level == 0;
    let floor_word = if bt_route {
        crate::i18n::text("MIN")
    } else {
        crate::i18n::text("MUTE")
    };
    let pill_h = 40;
    let x0 = 24;
    let y0 = crate::chrome::STATUS_H + 12;
    let pill_w = W as i32 - x0 * 2;

    fill_rect(c, x0, y0, pill_w, pill_h, t.panel);
    // Hairline edge only — no full border box; the panel tone already separates it from the art.
    fill_rect(c, x0, y0, pill_w, 1, t.line);
    fill_rect(c, x0, y0 + pill_h - 1, pill_w, 1, t.line);

    let mid = y0 + pill_h / 2;
    icons::sound(
        c,
        (x0 + 26) as f32,
        mid as f32,
        20.0,
        if at_floor { t.faint } else { t.acc },
    );

    // Number on the right, so the bar between them gets the width.
    let val = if at_floor {
        String::from(floor_word)
    } else {
        format!("{level}")
    };
    let vst = sty(
        Family::Mono,
        Weight::Bold,
        15.0,
        if at_floor { t.faint } else { t.ink },
        0.04,
    );
    let vw = text::measure(f, &val, &vst);
    text::draw(
        c,
        f,
        (x0 + pill_w - 20) as f32 - vw,
        (mid + 5) as f32,
        &val,
        &vst,
    );

    // The trim, when there is one: "-1.5" in the same mono face, dimmer, immediately left of the
    // level. Drawn before the bar is measured so the bar gives up the width rather than overlapping.
    let trim_txt = if trim_half_db < 0 {
        format!(
            "-{}.{} dB",
            -trim_half_db / 2,
            if trim_half_db % 2 == 0 { 0 } else { 5 }
        )
    } else {
        String::new()
    };
    let tst = sty(Family::Mono, Weight::Regular, 12.0, t.faint, 0.04);
    let tw2 = if trim_txt.is_empty() {
        0.0
    } else {
        text::measure(f, &trim_txt, &tst) + 10.0
    };
    if !trim_txt.is_empty() {
        text::draw(
            c,
            f,
            (x0 + pill_w - 20) as f32 - vw - tw2,
            (mid + 4) as f32,
            &trim_txt,
            &tst,
        );
    }

    // Level bar fills the space between the icon and the number.
    let bx = x0 + 48;
    let bw = (x0 + pill_w - 32) - bx - vw as i32 - tw2 as i32;
    let bh = 4;
    let by = mid - bh / 2;
    if bw > 8 {
        fill_rect(c, bx, by, bw, bh, t.line);
        let filled = (bw as f32 * (level as f32 / VOL_MAX as f32)).round() as i32;
        if filled > 0 {
            fill_rect(
                c,
                bx,
                by,
                filled,
                bh,
                if at_floor { t.faint } else { t.acc },
            );
        }
    }
}

/// Where [`volume5`] and [`volume_minimal`] draw.
pub fn volume_rects() -> [(i32, i32, i32, i32); 2] {
    let bar = crate::chrome::STATUS_H;
    [(20, bar + 11, W as i32 - 40, 66), (0, bar, W as i32, 3)]
}

/// v0.5's volume readout, the live player's: a 438 x 64 panel under the status bar with a 1 px
/// edge, the speaker, an 8 px bar and the level in 20 px bold. `trim` is Bluetooth fine volume's
/// half-decibels while it is on, said beside the level: one is too little to move the bar. v0.4 keeps [`volume_trimmed`].
pub fn volume5(c: &mut Canvas, t: &Theme, f: &FontSet, level: u8, trim: Option<i8>) {
    c.begin_layer(); // drawn over the screen on purpose (see `Canvas::begin_layer`)
    let edge = volume_rects()[0];
    let (x0, y0, w, h) = (edge.0 + 1, edge.1 + 1, edge.2 - 2, edge.3 - 2);
    crate::parts5::tile(c, edge, t.ctrl());
    crate::parts5::tile(c, (x0, y0, w, h), t.panel);
    let mid = y0 + h / 2;
    let level = level.min(VOL_MAX);
    icons::sound(c, (x0 + 19 + 14) as f32, mid as f32, 28.0, t.acc);
    let half = |n: i8| format!("{level}  {:.1} dB", f32::from(n) / 2.0);
    let val = trim.map_or(level.to_string(), half);
    let st = sty(Family::Sans, Weight::Bold, 24.0, t.ink, 0.0);
    let vw = text::measure(f, &val, &st);
    let end = x0 + w - 20;
    text::draw(c, f, end as f32 - vw, mid as f32 + 7.0, &val, &st);
    let bx = x0 + 19 + 28 + 16;
    // With a trim the bar keeps its length whatever the trim is.
    let room = trim
        .map_or(vw, |_| text::measure(f, &half(-1), &st))
        .max(vw);
    let bw = end - room as i32 - 16 - bx;
    fill_rect(c, bx, mid - 4, bw, 8, t.line);
    fill_rect(
        c,
        bx,
        mid - 4,
        bw * i32::from(level) / i32::from(VOL_MAX),
        8,
        t.acc,
    );
}

/// The Minimal volume readout (design handoff 2e): a 3 px bar across the whole width, directly
/// under the status bar — the track in `line`, the level in the accent. No icon, no number.
///
/// For people who find the pill too much: it says "that press did something, and about how far"
/// without covering the artwork. Same lifetime as the pill (`VOL_FRAMES`). The exact level and the
/// Bluetooth trim stay on Full, which is why Full is the default.
pub fn volume_minimal(c: &mut Canvas, t: &Theme, level: u8) {
    c.begin_layer(); // drawn over the screen on purpose (see `Canvas::begin_layer`)
    let (_, y, _, h) = volume_rects()[1];
    fill_rect(c, 0, y, W as i32, h, t.line);
    let filled = W as i32 * i32::from(level.min(VOL_MAX)) / i32::from(VOL_MAX);
    fill_rect(c, 0, y, filled, h, t.acc);
}

/// Confirmation toast: a bottom-centered pill with a one-line message (e.g. after swipe-to-queue).
/// Sized to the text; a long title ends in "…" inside the pill rather than wrapping.
pub fn toast(c: &mut Canvas, t: &Theme, f: &FontSet, msg: &str) {
    c.begin_layer(); // drawn over the screen on purpose (see `Canvas::begin_layer`)
    let st = sty(Family::Sans, Weight::SemiBold, 16.0, t.ink, 0.0);
    let msg = &crate::widgets::fit(f, msg, &st, (W - 64) as f32);
    let tw = text::measure(f, msg, &st);
    let pw = tw as i32 + 44;
    let ph = 44;
    let x0 = (W as i32 - pw) / 2;
    let y0 = H as i32 - 96;
    fill_rect(c, x0, y0, pw, ph, t.panel);
    for (bx, by, bw, bh) in [
        (x0, y0, pw, 1),
        (x0, y0 + ph - 1, pw, 1),
        (x0, y0, 1, ph),
        (x0 + pw - 1, y0, 1, ph),
    ] {
        fill_rect(c, bx, by, bw, bh, t.acc);
    }
    text::draw(c, f, (x0 + 22) as f32, (y0 + 28) as f32, msg, &st);
}

/// The action button's width on [`toast_with`]: its right end.
const TOAST_ACT: i32 = 96;

/// [`toast`] the width of the screen, with `action` (Undo) on its right.
pub fn toast_with(c: &mut Canvas, t: &Theme, f: &FontSet, msg: &str, action: &str) {
    c.begin_layer(); // drawn over the screen on purpose (see `Canvas::begin_layer`)
    let st = sty(Family::Sans, Weight::SemiBold, 16.0, t.ink, 0.0);
    let (x0, y0, pw, ph) = (16, H as i32 - 96, W as i32 - 32, 44);
    let msg = &crate::widgets::fit(f, msg, &st, (pw - TOAST_ACT - 32) as f32);
    fill_rect(c, x0, y0, pw, ph, t.panel);
    for (bx, by, bw, bh) in [
        (x0, y0, pw, 1),
        (x0, y0 + ph - 1, pw, 1),
        (x0, y0, 1, ph),
        (x0 + pw - 1, y0, 1, ph),
        (x0 + pw - TOAST_ACT, y0 + 10, 1, ph - 20),
    ] {
        fill_rect(c, bx, by, bw, bh, t.acc);
    }
    text::draw(c, f, (x0 + 18) as f32, (y0 + 28) as f32, msg, &st);
    let act = sty(Family::Sans, Weight::Bold, 16.0, t.acc, 0.0);
    let aw = text::measure(f, action, &act);
    let ax = x0 + pw - TOAST_ACT / 2;
    text::draw(c, f, ax as f32 - aw / 2.0, (y0 + 28) as f32, action, &act);
}

/// A tap on [`toast_with`]'s action. The pill is 44 px; the target reaches 8 px past it.
pub fn toast_action_hit(x: i32, y: i32) -> bool {
    let (right, y0) = (W as i32 - 16, H as i32 - 96);
    (y0 - 8..y0 + 52).contains(&y) && (right - TOAST_ACT..right + 16).contains(&x)
}

/// Swipe-to-queue chip: a "+ QUEUED" pill anchored on the swiped row that slides off the right
/// edge with an ease-in, echoing the rightward flick that queued the song. `progress` runs
/// 1.0 → 0.0 (frames left / total); the pill is fully off-screen by 0. No alpha compositing
/// needed — the exit off the edge *is* the fade.
pub fn queue_chip(c: &mut Canvas, t: &Theme, f: &FontSet, row_y: i32, progress: f32) {
    c.begin_layer(); // drawn over the screen on purpose (see `Canvas::begin_layer`)
    let p = progress.clamp(0.0, 1.0);
    let pw = 128;
    let ph = 34;
    let x0 = 330 + (((1.0 - p) * (1.0 - p)) * (W as f32 - 330.0)) as i32;
    let y0 = (row_y - ph / 2).clamp(0, H as i32 - ph);
    fill_rect(c, x0, y0, pw, ph, t.acc);
    text::draw(
        c,
        f,
        (x0 + 16) as f32,
        (y0 + 23) as f32,
        crate::i18n::text("+ QUEUED"),
        &sty(Family::Mono, Weight::Bold, 14.0, t.acc_ink, 0.12),
    );
}
