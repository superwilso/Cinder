//! Bluetooth — on/off, the connected device, and the **transmit codec** selector (the device-wide
//! preference used for both normal BT playback and the USB-DAC→LDAC bridge). Codecs Sony's stack
//! transmits: LDAC · aptX HD · aptX · SBC; with the `bt-aac` component also AAC, and optionally
//! SBC as SBC XQ (see [`chips`]). When LDAC is the choice, a sound-quality sub-row (Auto/990/660/330) appears. Geometry lives in `hit()` so the
//! navigator and the renderer can't drift.

use crate::icons;
use crate::text::{self, Family, FontSet, Weight};
use crate::theme::Theme;
use crate::widgets::{center, fill_rect, stroke_rect, sty};
use crate::Canvas;

/// Transmit codecs. Index = the persisted `bt_codec` value, and the Sony switch it turns on:
/// 0 SetLdac, 1 SetAptxHD, 2 SetAptxClassic, 3 none of them, 4 SetAptxHD again (see [`AAC`]),
/// 5 all of them ([`BEST`]), 6 none of them, with SBC XQ held back ([`SBC_STD`]). [`choices`] is
/// which of them this boot offers, in display order.
///
/// Each has its name, one line that says what it is for in words anyone can follow (owner,
/// 2026-11-03: "so people who don't understand the codecs can get the gist"), and a rough tag of
/// how it sounds. Short enough for Big view.
pub const CODECS: [(&str, &str, &str); 7] = [
    ("LDAC", "Sony's hi-res · Sony headphones", "HI-RES"),
    ("aptX HD", "High quality, if they have it", "HIGH"),
    ("aptX", "Good, with less delay for video", "GOOD"),
    ("SBC", "Works with all headphones", "BASIC"),
    ("AAC", "Apple's · AirPods and Beats", "GOOD"),
    ("Best", "Not sure? This one picks for you", "AUTO"),
    ("SBC", "Works with all headphones", "BASIC"),
];
/// SBC XQ's line and tag, for [`SBC`] while the `bt-sbc-xq` component is on.
const SBC_XQ_INFO: (&str, &str) = ("Richer SBC · glitches? use SBC", "HIGH");
/// Every codec the player can send is offered and the link takes the best the headphones share —
/// LDAC first where they have it. The shared slot holds AAC (more headphones have it than aptX HD).
/// Owner request, 2026-11-02.
pub const BEST: u8 = 5;
/// AAC, from the `bt-aac` component (cinder-aac). The stack offers headphones four codecs, so AAC
/// and aptX HD take turns in one slot: whichever of the two is chosen fills it when Bluetooth
/// starts (the shell restarts Bluetooth to swap them), and Sony's aptX HD switch drives either.
pub const AAC: u8 = 4;
const SBC: u8 = 3;
/// Plain SBC while the `bt-sbc-xq` component is on, where [`SBC`] goes as SBC XQ. Some headphones'
/// radios cannot carry XQ's 540 kbit/s: the stack drops packets and the music plays fast (#44, JBL
/// Live Pro 2, 5.7 % of packets skipped). The endpoint is set when Bluetooth starts, so choosing
/// it restarts Bluetooth, as moving between AAC and aptX HD does.
pub const SBC_STD: u8 = 6;
/// The codecs this boot offers, as `CODECS` ids in display order: one row each on the page, Best
/// first. `aac` comes from the `bt-aac` library (`/tmp/cinder_aac_codecs`, read by the shell), and
/// `xq` adds plain SBC beside SBC XQ.
pub fn choices(aac: bool, xq: bool) -> &'static [u8] {
    match (aac, xq) {
        (true, true) => &[BEST, 0, 1, 2, AAC, SBC, SBC_STD],
        (true, false) => &[BEST, 0, 1, 2, AAC, SBC],
        (false, true) => &[BEST, 0, 1, 2, SBC, SBC_STD],
        (false, false) => &[BEST, 0, 1, 2, SBC],
    }
}

/// The link's SBC is SBC XQ: the component is on and plain SBC is not the choice.
fn xq_live(bt: &Bt) -> bool {
    bt.xq && bt.codec_sel != SBC_STD
}

/// A codec's name. SBC goes as SBC XQ while the `bt-sbc-xq` component is on.
pub fn codec_name(id: u8, xq: bool) -> &'static str {
    match id {
        SBC if xq => "SBC XQ",
        BEST => crate::i18n::text("Best"),
        _ => CODECS[(id as usize).min(CODECS.len() - 1)].0,
    }
}

/// A codec's plain-language line and its tag, as the page shows them.
pub fn codec_info(id: u8, xq: bool) -> (&'static str, &'static str) {
    let (line, tag) = match id {
        SBC if xq => SBC_XQ_INFO,
        _ => {
            let c = CODECS[(id as usize).min(CODECS.len() - 1)];
            (c.1, c.2)
        }
    };
    (crate::i18n::text(line), crate::i18n::text(tag))
}

/// LDAC's quality rows apply: LDAC is the choice, or may be what Best picks.
pub fn shows_ldac(codec_sel: u8) -> bool {
    codec_sel == LDAC || codec_sel == BEST
}

/// The codec A2DP actually NEGOTIATED on the live link, as reported by
/// `BtTransmitterService::GetSoundStatus`. This is Sony's own `BtSoundCodec` enum, NOT the
/// Bluetooth assigned-numbers codec ID — 0x02 there would be MPEG-2/4 AAC, and it is not.
///
/// Measured on device 2026-08-17 with a WH-1000XM4: the player requested LDAC, the peer advertised
/// `ldac support:1` with both aptX flags clear, and the link reported 0x02 for the whole session.
/// 0x03 = AAC, measured 2026-09-30 on the RECEIVER side: a Windows PC and an iPhone both reported
/// 0x03 through BtPlayerService, and the HCI snoop of the same sessions shows each one's AVDTP
/// SET_CONFIGURATION choosing AAC (object type MPEG-2 LC, 48 kHz / 44.1 kHz, 256 kbps VBR) from
/// the sink's SBC / LDAC / AAC offer. Sink and source report through the same `btmw_av_codec_t`
/// (libBtCompIf's two `NotifySoundStatus` signatures), so the value means AAC on both.
///
/// 0x01 = SBC, from a user's log on 2026-11-01 (#44): `bt-sound: codec:0x01` on a link that
/// cinder-aac logged as `link is SBC: bitpool 35..46 … mode 4` (Dual Channel, so SBC XQ: `xq`).
///
/// The other enumerators are NOT known yet, so anything else is shown as its raw byte rather than
/// guessed at — a wrong codec label is worse than an honest hex value on a screen whose entire
/// purpose is telling you what you are actually listening to.
pub fn link_codec_name(raw: u8, xq: bool) -> Option<&'static str> {
    match raw {
        0x01 => Some(if xq { "SBC XQ" } else { "SBC" }),
        0x02 => Some("LDAC"),
        0x03 => Some("AAC"),
        _ => None,
    }
}

/// Label for the negotiated codec: its name if we know the enumerator, else the raw byte.
pub fn link_codec_label(raw: u8, xq: bool) -> String {
    link_codec_name(raw, xq).map_or_else(|| format!("CODEC 0x{raw:02X}"), |n| n.to_string())
}

/// LDAC sound-quality tiers. Index = the persisted `bt_ldac_quality` value.
pub const QUALITIES: [&str; 4] = ["Auto", "990", "660", "330"];

pub const LDAC: u8 = 0; // codec index whose quality sub-row is shown

pub struct Bt<'a> {
    pub on: bool,
    pub connected: Option<&'a str>,
    /// Does the shell actually KNOW the link state on this firmware? False = no detector was
    /// found, so we say so rather than claiming "No device connected" (which would be a guess) —
    /// and certainly rather than the hard-coded "WH-1000XM5 · CONNECTED" this screen used to show
    /// whenever the on/off toggle happened to be on.
    pub link_known: bool,
    pub codec_sel: u8, // index into CODECS
    /// This boot offers AAC / sends SBC as SBC XQ (the `bt-aac` component): [`chips`].
    pub aac: bool,
    pub xq: bool,
    pub ldac_quality: u8, // index into QUALITIES (only meaningful when codec_sel == LDAC)
    /// Sony's "Use Enhanced Mode" (firmware message 230077, helped by 230079 "Select this check
    /// box if you cannot change the volume"). It is the AVRCP **absolute-volume** switch:
    /// `BtTransmitterService::SetControlAbsoluteVolume`. On, the player sends the headphone the
    /// level it should sit at; off, it sends VOLUME_UP/VOLUME_DOWN key events, which many sinks
    /// answer with their own volume beep.
    pub enhanced: bool,
    /// Does the CONNECTED sink accept absolute volume (`IsSupportedAbsoluteVolume`)? Pushed by the
    /// shell. False = the row still shows, but says the sink can't do it rather than pretending.
    pub enhanced_supported: bool,
    /// A connect attempt is in flight (name if known). This screen used to have NO in-flight state
    /// at all: tapping connect on the Devices screen came straight back here, which still read
    /// "No device connected" for however many seconds the link took — indistinguishable from the
    /// attempt having failed outright.
    pub connecting: bool,
    /// Spinner phase in seconds, advanced by nav while `connecting`.
    pub busy_phase: f32,
    /// The codec the LINK actually negotiated (raw `BtSoundCodec`), pushed by the shell from
    /// `GetSoundStatus`. `None` = nothing connected, or the service wrote nothing.
    ///
    /// Distinct from `codec_sel`, which is only what the user ASKED for. They disagree whenever a
    /// sink doesn't support the requested codec and A2DP falls back — which the radio does
    /// silently, and which is exactly the thing this screen existed to not tell you.
    pub link_codec: Option<u8>,
    /// Bluetooth fine volume: how far one AVRCP step is subdivided, as a label ("OFF", "±2 dB").
    ///
    /// AVRCP's step on this firmware is 4 units of 127 — about 2 dB — and there is no finer command
    /// to send: absolute volume is inert here (measured on a WH-1000XM4 and a set of CMF buds, both
    /// of which report every relative step and ignore every absolute write). So the finer steps are
    /// made at the SOURCE, by attenuating through the 10-band EQ in half-dB units, and this row is
    /// how much of a step that trim is allowed to cover.
    pub fine_volume: &'a str,
    /// The radio's paired devices, so this screen can CONNECT to one directly.
    ///
    /// They used to live only on the separate Devices screen, behind "Pair new device" — a button
    /// whose label says you are about to pair something new, which is the wrong door for "put my
    /// headphones back on". Reconnecting to a known device is the commonest thing anyone does here,
    /// so it is now the body of the screen.
    pub paired: &'a [crate::pairing::PairedDevice],
    /// The HCI capture is running (THIS DEVICE ▸ Debug log). Never persisted: every boot starts
    /// with it off, because it is a growing file in RAM.
    pub debug_log: bool,
}

// ---- layout (shared by render + hit) ----
const CARD_Y: i32 = 92;
const CARD_H: i32 = 86;
const DISC: (i32, i32, i32, i32) = (348, 136, 104, 34); // x,y,w,h

// ---- main screen: the paired list is the content ----
const PAIRED_Y0: i32 = 212;
#[allow(non_snake_case)]
fn PAIRED_RH() -> i32 {
    crate::scale::TRACK_ROW_H()
}

/// Rows shown before the list is cut off. Five fills the space between the card and the footer
/// without pushing either off; a longer pairing history is managed on the Devices screen, which is
/// where forgetting lives anyway. Four in Big view: four of its taller rows are the height of five.
#[allow(non_snake_case)]
pub fn PAIRED_SHOWN() -> usize {
    if crate::scale::large() {
        4
    } else {
        5
    }
}
/// THIS DEVICE (handoff 2g): its section label, then "Sound quality ›" — the codec page.
/// Straight under the list, with no gap.
#[allow(non_snake_case)]
fn THIS_DEVICE_Y() -> i32 {
    PAIRED_Y0 + PAIRED_SHOWN() as i32 * PAIRED_RH()
}

#[allow(non_snake_case)]
fn ADV_Y() -> i32 {
    THIS_DEVICE_Y() + crate::kit::SECTION_H
}

#[allow(non_snake_case)]
fn ADV_H() -> i32 {
    crate::kit::ROW_H()
}

/// THIS DEVICE ▸ Debug log (`docs/archive/PLAN_community_2026-09-23.md` B6): a switch that records the
/// radio's HCI traffic, so a "won't connect" report can arrive with the evidence.
#[allow(non_snake_case)]
fn DEBUG_Y() -> i32 {
    ADV_Y() + ADV_H()
}

#[allow(non_snake_case)]
fn DEBUG_H() -> i32 {
    crate::kit::ROW_H()
}

/// The PAIRED DEVICES label, whose right half is "PAIR NEW" (handoff 2g: a list's own action lives
/// in its section label, as CLEAR does on Up Next). It sits straight under the connected card.
const PAIRED_LABEL_Y: i32 = CARD_Y + CARD_H;

// ---- codec page: Bluetooth ▸ Sound quality (handoff 5l) ----

/// The LDAC rows in the order the handoff draws them — best sound first, Auto last — as indices
/// into [`QUALITIES`] (the persisted order, which Auto leads and which cannot move).
const LDAC_ORDER: [usize; 4] = [1, 2, 3, 0];
/// Sony's own names for the four LDAC modes, by [`QUALITIES`] index.
const LDAC_NAMES: [&str; 4] = [
    "Best effort",
    "Sound quality priority",
    "Standard",
    "Connection priority",
];

/// One band of the Sound quality page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Strip,
    Label(&'static str),
    /// The row for codec `id` (a [`CODECS`] index).
    Codec(u8),
    /// LDAC row `k` in display order (see [`LDAC_ORDER`]).
    Ldac(usize),
    Enhanced,
    /// "Fine volume" — the source-side vernier, directly under Enhanced Mode because it is the row
    /// you reach for when Enhanced Mode has failed to give you the volume resolution you wanted.
    /// (It usually has: absolute volume is inert on this firmware, measured on two sinks.)
    Fine,
}

/// The page, top to bottom, as `(part, top, height)` in screen pixels. `render_codec` draws it and
/// `hit_codec` reads it, so a band cannot be drawn in one place and answer taps in another. The
/// LDAC section exists only while LDAC is the chosen codec; `ids` are the codec rows ([`choices`]).
fn codec_parts(ldac: bool, ids: &[u8]) -> Vec<(Part, i32, i32)> {
    use crate::kit::{ROW_H, SECTION_H, STRIP_H};
    let mut out = Vec::new();
    let mut y = crate::chrome::HEADER_BOTTOM;
    let mut push = |p: Part, h: i32| {
        out.push((p, y, h));
        y += h;
    };
    push(Part::Strip, STRIP_H);
    push(
        Part::Label(crate::i18n::text("HOW MUSIC IS SENT")),
        SECTION_H,
    );
    for &id in ids {
        push(Part::Codec(id), ROW_H());
    }
    if ldac {
        push(Part::Label(crate::i18n::text("LDAC QUALITY")), SECTION_H);
        for k in 0..LDAC_ORDER.len() {
            push(Part::Ldac(k), ROW_H());
        }
    }
    push(Part::Label(crate::i18n::text("VOLUME CONTROL")), SECTION_H);
    push(Part::Enhanced, ROW_H());
    push(Part::Fine, ROW_H());
    out
}

/// Room under the last row for the footer note.
const CODEC_FOOT_H: i32 = 48;

/// How far the page scrolls: a row per codec runs past the glass, and further in Big view.
pub fn codec_max_scroll(ldac: bool, aac: bool, xq: bool) -> i32 {
    let bottom = codec_parts(ldac, choices(aac, xq))
        .last()
        .map_or(0, |&(_, top, h)| top + h);
    (bottom + CODEC_FOOT_H - crate::canvas::H as i32).max(0)
}

/// Without AAC or SBC XQ: the row accessors below are for tests and callers of that page.
fn codec_part_centre(ldac: bool, want: Part) -> i32 {
    codec_parts(ldac, choices(false, false))
        .into_iter()
        .find(|&(p, _, _)| p == want)
        .map_or(0, |(_, top, h)| top + h / 2)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BtHit {
    None,
    Toggle,
    Disconnect,
    Codec(usize),
    Quality(usize),
    /// "Use Enhanced Mode" toggled — the absolute-volume switch.
    Enhanced,
    /// "Fine volume" cycled — how far one AVRCP step is subdivided by the source-side trim.
    FineVolume,
    Pair,
    /// A paired device row — connect to it, or hang up if it is the connected one. Which of the
    /// two is the caller's call, from its own `connected` flag, so geometry stays geometry.
    PairedRow(usize),
    /// Open the codec / volume-control page.
    Advanced,
    /// The Debug log switch.
    DebugLog,
    /// The "RECEIVER MODE ›" link in the footer.
    Receiver,
}

/// Geometry accessors, so tests and any future caller ask the layout where a control is rather
/// than repeating a pixel that silently rots when the screen moves.
pub fn advanced_row() -> (i32, i32, i32, i32) {
    (0, ADV_Y(), crate::canvas::W as i32, ADV_H())
}
/// Vertical centre of the Debug log row.
pub fn debug_row_y() -> i32 {
    DEBUG_Y() + DEBUG_H() / 2
}
/// Vertical centre of codec `id`'s row on the Sound quality page (unscrolled, LDAC rows hidden).
pub fn codec_row_y(id: u8, aac: bool, xq: bool) -> i32 {
    codec_parts(false, choices(aac, xq))
        .into_iter()
        .find(|&(p, _, _)| p == Part::Codec(id))
        .map_or(0, |(_, top, h)| top + h / 2)
}
/// Vertical centre of the LDAC row for quality `q` (an index into [`QUALITIES`]). Only drawn, and
/// only tappable, while LDAC is the chosen codec.
pub fn quality_row_y(q: usize) -> i32 {
    let k = LDAC_ORDER.iter().position(|&i| i == q).unwrap_or(0);
    codec_part_centre(true, Part::Ldac(k))
}
/// Vertical centre of the Enhanced Mode row. It moves up when the LDAC section is hidden.
pub fn enhanced_row_y(ldac: bool) -> i32 {
    codec_part_centre(ldac, Part::Enhanced)
}
/// Vertical centre of the Fine volume row.
pub fn fine_row_y(ldac: bool) -> i32 {
    codec_part_centre(ldac, Part::Fine)
}

/// Top of the footer band holding the "RECEIVER MODE ›" link (its baseline is 780).
pub const FOOTER_LINK_TOP: i32 = 752;

/// Map a tap on the BLUETOOTH screen. The codec controls moved to their own page, so this now
/// answers only: the radio switch, the connected card, a paired device, and the two footer rows.
pub fn hit(x: i32, y: i32, on: bool, paired: usize) -> BtHit {
    // Header ON/OFF toggle. Three sizes so far: a 72x34 strip hugging the switch graphic (too
    // small), then the full header band from `STATUS_H` to `HEADER_BOTTOM` at x>=356, and now this.
    //
    // The second version was still wrong, and in a way that made a MISS worse than a miss. It began
    // at exactly `STATUS_H`, sharing an edge with the status strip — and `chrome::status_hit`
    // claims every y below that line with "anywhere else along the strip → the Menu". So a tap two
    // pixels high did not fail to toggle Bluetooth, it navigated away to the Menu. Reported
    // 2026-08-19 as hitting the top bar by accident.
    //
    // So: a deliberate DEAD BAND under the status strip, and the rest of the growth downward into
    // the empty space beside the connected card, which has no other target above `DISC`. A tap in
    // the gap now does nothing at all, which is the right outcome for a near miss — losing your
    // place is worse than having to tap again.
    // The dead band now lives in `chrome::STATUS_DEAD_H`, where every header control benefits from
    // it, so this starts at STATUS_H again and simply grows DOWNWARD into the empty space beside
    // the connected card — which has no other target above `DISC`.
    const TOGGLE_BOTTOM: i32 = 128;
    const TOGGLE_LEFT: i32 = 336;
    if (crate::chrome::STATUS_H..TOGGLE_BOTTOM).contains(&y) && x >= TOGGLE_LEFT {
        return BtHit::Toggle;
    }
    // The footer link, right half (the left half is the NFC hint). It was drawn with a chevron
    // and answered nothing — "can't open the receiver screen", 2026-09-29. Reachable with the
    // radio off too: the screen explains that it needs it.
    if (FOOTER_LINK_TOP..crate::canvas::H as i32).contains(&y) && x >= crate::canvas::W as i32 / 2 {
        return BtHit::Receiver;
    }
    if !on {
        return BtHit::None; // everything else is inert while BT is off
    }
    let (dx, dy, dw, dh) = DISC;
    if (dy..dy + dh).contains(&y) && (dx..dx + dw).contains(&x) {
        return BtHit::Disconnect;
    }
    // PAIR NEW before the rows: its 44 px zone reaches 10 px into the first paired row.
    if crate::kit::section_action_hit(PAIRED_LABEL_Y, x, y) {
        return BtHit::Pair;
    }
    let rows = paired.min(PAIRED_SHOWN()) as i32;
    if (PAIRED_Y0..PAIRED_Y0 + rows * PAIRED_RH()).contains(&y) {
        return BtHit::PairedRow(((y - PAIRED_Y0) / PAIRED_RH()) as usize);
    }
    if (ADV_Y()..ADV_Y() + ADV_H()).contains(&y) {
        return BtHit::Advanced;
    }
    if (DEBUG_Y()..DEBUG_Y() + DEBUG_H()).contains(&y) {
        return BtHit::DebugLog;
    }
    BtHit::None
}

/// Map a tap on the Sound quality page. `codec_is_ldac` gates the LDAC rows (only shown for LDAC).
/// The whole of a row is its target, the switch's row included: nothing else shares the band.
pub fn hit_codec(x: i32, y: i32, on: bool, codec_is_ldac: bool, aac: bool, xq: bool) -> BtHit {
    if !on {
        return BtHit::None;
    }
    let _ = x; // every band is a full-width row
    for (p, top, h) in codec_parts(codec_is_ldac, choices(aac, xq)) {
        if !(top..top + h).contains(&y) {
            continue;
        }
        return match p {
            Part::Codec(id) => BtHit::Codec(id as usize),
            Part::Ldac(k) => BtHit::Quality(LDAC_ORDER[k]),
            Part::Enhanced => BtHit::Enhanced,
            Part::Fine => BtHit::FineVolume,
            Part::Strip | Part::Label(_) => BtHit::None,
        };
    }
    BtHit::None
}

/// The Sound quality strip: what the link is actually doing. A2DP picks the codec while
/// connecting and falls back without telling anyone, so when the live codec is not the one asked
/// for, the strip says both — the one thing the codec chips below, which are only a request,
/// cannot say.
fn codec_strip(bt: &Bt) -> String {
    let want = codec_name(bt.codec_sel, bt.xq);
    if !bt.on {
        return "BLUETOOTH IS OFF \u{b7} TURN IT ON FIRST".into();
    }
    let Some(name) = bt.connected else {
        // Big view's text cut the long form after "THE" (reported 10-26).
        return if crate::scale::large() {
            "NOT CONNECTED \u{b7} FOR THE NEXT LINK"
        } else {
            "NOTHING CONNECTED \u{b7} THESE APPLY TO THE NEXT LINK"
        }
        .into();
    };
    let name = name.to_uppercase();
    match bt.link_codec {
        Some(raw) => {
            let live = link_codec_label(raw, xq_live(bt));
            // Not every enumerator is known (see `link_codec_name`), so a raw byte proves a
            // fallback only from LDAC, or when it names a codec that is not the one asked for.
            // Best asks for nothing in particular, so whatever the link took is what it asked for.
            let fell_back = bt.codec_sel != BEST
                && match link_codec_name(raw, xq_live(bt)) {
                    Some(n) => n != want,
                    None => bt.codec_sel == LDAC,
                };
            if fell_back {
                format!(
                    "{name} \u{b7} {live} \u{b7} ASKED FOR {}",
                    want.to_uppercase()
                )
            } else {
                format!("{name} \u{b7} {live}")
            }
        }
        None => format!("{name} \u{b7} CONNECTED"),
    }
}

pub fn render(c: &mut Canvas, t: &Theme, f: &FontSet, bt: &Bt) {
    c.fill(t.bg);
    let _y0 = crate::chrome::header(c, t, f, crate::i18n::text("Bluetooth"), None);
    // Header right slot: the kit's switch (handoff: a header's right slot is a caption, a switch,
    // an icon or nothing). Sits low in the header band, away from the status strip the user kept
    // catching, and near the middle of its much larger touch target (see `hit`).
    crate::kit::switch(c, t, crate::kit::RIGHT - crate::kit::SWITCH_W, 58, bt.on);

    // connected card (or empty state)
    if let Some(name) = bt.connected.filter(|_| bt.on) {
        fill_rect(c, 22, CARD_Y, 436, CARD_H, t.panel);
        stroke_rect(c, 22, CARD_Y, 436, CARD_H, t.line, 1);
        // The tag carries the NEGOTIATED codec when the link reports one. This is the answer to
        // "am I actually getting LDAC" — the radio falls back silently, so the codec radio list
        // below (which is only a request) can say LDAC while the link is running something else.
        let tag = match bt.link_codec.map(|raw| link_codec_label(raw, xq_live(bt))) {
            Some(codec) => crate::ui_format!("CONNECTED · {}", codec.to_uppercase()),
            None => crate::i18n::text("CONNECTED").to_string(),
        };
        text::draw(
            c,
            f,
            40.0,
            (CARD_Y + 24) as f32,
            &tag,
            &sty(Family::Mono, Weight::Regular, 11.0, t.acc, 0.18),
        );
        // There used to be a "HP BATT 60%" readout here. It was hardcoded, and it cannot be made
        // real on this firmware: the entire BT stack exposes exactly one battery API — AVRCP's
        // coarse 5-state BtBatteryStatus, via BtTransmitterService::ChangeBatteryStatus and
        // BtMwAvrcpSrcRequestCurrentBatteryStatus — and it runs the OTHER WAY, the Walkman
        // announcing its own level to the sink. There is no BLE Battery Service (0x180F) client, no
        // iPhoneAccEv, and no percentage string anywhere in libBtMw / libBtCompIf /
        // libBtTransmitterService / either BLE service. HFP exists only in Hands-Free-unit role
        // (receiver mode) with nothing battery-shaped attached.
        //
        // So the number was not a placeholder waiting to be wired — it was unwireable. A confident
        // "60%" on a stranger's headphones is worse than no reading at all, so the slot is empty.
        // Fitted to end 12 px short of Disconnect. A name is whatever the headphones advertise,
        // and a long one ran straight through the button and off the card — 898 px of it clipped
        // off the panel for a 42-character name (`tests/ui_overflow.rs`, hostile Bluetooth state).
        let (dx, dy, dw, dh) = DISC;
        let nst = sty(Family::Sans, Weight::Bold, 24.0, t.ink, 0.0);
        text::draw(
            c,
            f,
            40.0,
            (CARD_Y + 52) as f32,
            &crate::widgets::fit(f, name, &nst, (dx - 12 - 40) as f32),
            &nst,
        );
        stroke_rect(c, dx, dy, dw, dh, t.line, 1);
        center(
            c,
            f,
            (dx + dw / 2) as f32,
            (dy + dh / 2 + 4) as f32,
            crate::i18n::text("Disconnect"),
            &sty(Family::Sans, Weight::SemiBold, 14.0, t.dim, 0.0),
        );
    } else if bt.on && bt.connecting {
        // In flight. A solid card rather than the dashed empty state, because something IS
        // happening — and a moving spinner, because a connect can take several seconds and the
        // difference between "trying" and "failed" has to be visible without waiting it out.
        fill_rect(c, 22, CARD_Y, 436, CARD_H, t.panel);
        stroke_rect(c, 22, CARD_Y, 436, CARD_H, t.line, 1);
        text::draw(
            c,
            f,
            64.0,
            (CARD_Y + 24) as f32,
            crate::i18n::text("CONNECTING"),
            &sty(Family::Mono, Weight::Regular, 11.0, t.acc, 0.18),
        );
        text::draw(
            c,
            f,
            64.0,
            (CARD_Y + 52) as f32,
            crate::i18n::text("Linking to device…"),
            &sty(Family::Sans, Weight::Regular, 18.0, t.dim, 0.0),
        );
        crate::widgets::spinner(c, 42, CARD_Y + CARD_H / 2, 9, 3, bt.busy_phase, t.acc);
    } else {
        let mut dx = 22;
        while dx < 458 {
            fill_rect(c, dx, CARD_Y + 28, 5, 1, t.line);
            fill_rect(c, dx, CARD_Y + CARD_H - 8, 5, 1, t.line);
            dx += 11;
        }
        let msg = if !bt.on {
            crate::i18n::text("Bluetooth is off")
        } else if bt.link_known {
            crate::i18n::text("No device connected")
        } else {
            crate::i18n::text("Link state unavailable on this firmware")
        };
        center(
            c,
            f,
            240.0,
            (CARD_Y + CARD_H / 2 + 4) as f32,
            msg,
            &sty(Family::Sans, Weight::Regular, 15.0, t.faint, 0.0),
        );
    }

    // PAIRED DEVICES — the body of the screen, and tappable.
    //
    // Reconnecting to headphones you already own is the commonest reason anyone opens this screen,
    // and until now it was the one thing you could not do from it: the list lived behind a button
    // labelled "Pair new device". The codec radio list that used to occupy this space is a
    // set-once preference and has moved to its own page.
    // SAY SO WHEN THIS IS ONLY PART OF THE LIST. This is a summary — the complete surface, with
    // FORGET and a page turn, is Devices — but a list that quietly stops at five looks like the
    // whole truth, and for a while it WAS the whole truth in the sense that nothing else could
    // reach past it either (see pairing::MAX_PAIRED). Naming the count costs one line and makes
    // "Pair new device", which is the route to the rest, an obvious next step rather than a
    // guess.
    let head = if bt.on && bt.paired.len() > PAIRED_SHOWN() {
        crate::ui_format!("PAIRED DEVICES · {} OF {}", PAIRED_SHOWN(), bt.paired.len())
    } else {
        crate::i18n::text("PAIRED DEVICES").to_string()
    };
    crate::kit::section_label(
        c,
        t,
        f,
        PAIRED_LABEL_Y,
        &head,
        bt.on.then_some(crate::i18n::text("PAIR NEW")),
    );
    if !bt.on {
        // Nothing here is actionable with the radio off, and greyed rows invite taps that do
        // nothing. Say why the list is empty instead of showing a dead one.
        center(
            c,
            f,
            240.0,
            (PAIRED_Y0 + 40) as f32,
            crate::i18n::text("Turn Bluetooth on to see your devices"),
            &sty(Family::Sans, Weight::Regular, 15.0, t.faint, 0.0),
        );
    } else if bt.paired.is_empty() {
        center(
            c,
            f,
            240.0,
            (PAIRED_Y0 + 40) as f32,
            crate::i18n::text("No paired devices yet"),
            &sty(Family::Sans, Weight::Regular, 15.0, t.faint, 0.0),
        );
    } else {
        for (i, d) in bt.paired.iter().take(PAIRED_SHOWN()).enumerate() {
            let y = PAIRED_Y0 + i as i32 * PAIRED_RH();
            let cy = y + PAIRED_RH() / 2;
            if d.connected {
                fill_rect(c, 0, y, crate::canvas::W as i32, PAIRED_RH(), t.row_sel);
            }
            let icol = if d.connected { t.acc } else { t.dim };
            icons::bt(c, 38.0, cy as f32, 16.0, icol);
            let nst = sty(
                Family::Sans,
                Weight::SemiBold,
                crate::scale::ROW,
                if d.connected { t.acc } else { t.ink },
                0.0,
            );
            // Leave room for the right-hand status word rather than running under it.
            crate::widgets::draw_fit(c, f, 64.0, (cy - 2) as f32, &d.name, &nst, 360.0);
            let sub = if d.connected {
                crate::i18n::text("CONNECTED")
            } else {
                d.kind.as_str()
            };
            let scol = if d.connected { t.acc } else { t.faint };
            crate::widgets::draw_fit(
                c,
                f,
                64.0,
                (cy + 16) as f32,
                sub,
                &sty(Family::Mono, Weight::Regular, 11.0, scol, 0.06),
                360.0,
            );
            crate::widgets::right(
                c,
                f,
                458.0,
                (cy + 4) as f32,
                if d.connected {
                    "\u{2022}"
                } else {
                    crate::i18n::text("CONNECT")
                },
                &sty(
                    Family::Mono,
                    Weight::Regular,
                    11.0,
                    if d.connected { t.acc } else { t.dim },
                    0.1,
                ),
            );
            crate::widgets::hline(c, y + PAIRED_RH(), t.line);
        }
    }

    // THIS DEVICE — how this player sends to headphones: the codec page, one row rather than a
    // quarter of the screen. Codec and Enhanced Mode are set once and then never touched, so they
    // were paying for prime screen space with the thing people actually came for. The row still
    // SHOWS what is in use, because that is the part worth glancing at.
    crate::kit::section_label(
        c,
        t,
        f,
        THIS_DEVICE_Y(),
        crate::i18n::text("THIS DEVICE"),
        None,
    );
    let live = bt.link_codec.map(|raw| link_codec_label(raw, xq_live(bt)));
    let want = codec_name(bt.codec_sel, bt.xq);
    let detail = match live {
        // What the link NEGOTIATED, when that differs from the request — the radio falls back
        // silently and this row is now the only place that discrepancy is visible from.
        Some(l) if bt.codec_sel == BEST => format!("{want} \u{b7} {l} in use"),
        Some(l) if !l.eq_ignore_ascii_case(want) => format!("{want} requested \u{b7} {l} in use"),
        Some(l) => l,
        None => want.to_string(),
    };
    // The value is the LDAC bitrate when LDAC is the request (the handoff's "990"), otherwise the
    // codec itself.
    let value = if bt.codec_sel == LDAC {
        QUALITIES[(bt.ldac_quality as usize).min(QUALITIES.len() - 1)].to_uppercase()
    } else {
        want.to_uppercase()
    };
    crate::kit::row(
        c,
        t,
        f,
        ADV_Y(),
        ADV_H(),
        &crate::kit::Row::new(crate::i18n::text("Sound quality"))
            .sub(&detail)
            .trail(crate::kit::Trail::Open(&value)),
    );
    let dsub = if bt.debug_log {
        crate::i18n::text("Recording · switch off to save it to the drive")
    } else if crate::scale::tight() {
        crate::i18n::text("Record radio traffic for support")
    } else {
        crate::i18n::text("Record the radio's traffic for a bug report")
    };
    crate::kit::row(
        c,
        t,
        f,
        DEBUG_Y(),
        DEBUG_H(),
        &crate::kit::Row::new(crate::i18n::text("Debug log"))
            .sub(dsub)
            .trail(crate::kit::Trail::Switch(bt.debug_log)),
    );

    // Footer: an NFC hint on the left and the Receiver-mode link on the right, on ONE baseline.
    // Both were drawn at fixed x, so at 140% "…TO REAR PANEL" ran straight through "RECEIVER
    // MODE ›". The link keeps its width (it names a destination); the hint gives way.
    let hint = crate::i18n::text("NFC: touch the rear panel");
    let hint_st = crate::kit::hint_style(t);
    let link = "RECEIVER MODE \u{203a}";
    let link_st = sty(Family::Mono, Weight::Regular, 11.0, t.dim, 0.08);
    // Two lines when one would cut the hint: in Big view always, and at a large text size without
    // it (the slider's 140%) as long as the Debug log row ends above the hint's line.
    let one_line =
        text::measure(f, hint, &hint_st) + 14.0 + text::measure(f, link, &link_st) <= 458.0 - 46.0;
    let room = DEBUG_Y() + DEBUG_H() + 16 <= 736;
    if crate::scale::large() || (!one_line && room) {
        // Big view: the hint takes the line above the link, in the room four paired rows leave,
        // so neither is cut. The link's target band (`FOOTER_LINK_TOP`) starts under the hint.
        icons::rx(c, 30.0, 744.0, 14.0, t.faint);
        text::draw(c, f, 46.0, 748.0, hint, &hint_st);
        crate::widgets::right(c, f, 458.0, 780.0, link, &link_st);
        return;
    }
    icons::rx(c, 30.0, 776.0, 14.0, t.faint);
    crate::widgets::row_pair(
        c, f, 46.0, 458.0, 780.0, hint, &hint_st, link, &link_st, 14.0,
    );
}

/// Bluetooth ▸ Sound quality (handoff 5l), reached from THIS DEVICE on the Bluetooth screen. These
/// controls were the top half of that screen; they are configured once and then ignored, so they
/// were the wrong thing to give the most reachable space to.
///
/// Drawn on the kit from [`codec_parts`]: a strip with what the link is doing, a row per codec with
/// what it is for in plain words (Best first, for anyone who does not know the names),
/// LDAC's four modes as rows under Sony's own names, and VOLUME CONTROL. While the radio is off the
/// page is inert, the rows are drawn in `faint` and nothing is marked chosen.
pub fn render_codec(c: &mut Canvas, t: &Theme, f: &FontSet, bt: &Bt, scroll: i32) {
    use crate::kit::{self, Row, Trail};
    c.fill(t.bg);
    let head_bottom = crate::chrome::header(c, t, f, crate::i18n::text("Sound quality"), None);
    c.set_clip_y(head_bottom, crate::canvas::H as i32);
    let ldac = shows_ldac(bt.codec_sel);
    let mut bottom = 0;
    for (p, top, h) in codec_parts(ldac, choices(bt.aac, bt.xq)) {
        let top = top - scroll;
        bottom = top + h;
        match p {
            Part::Strip => {
                kit::strip(c, t, f, top, &codec_strip(bt));
            }
            Part::Label(l) => {
                kit::section_label(c, t, f, top, l, None);
            }
            Part::Codec(id) => {
                let (line, tag) = codec_info(id, bt.xq);
                let r = Row::new(codec_name(id, bt.xq))
                    .sub(line)
                    .trail(Trail::Value(tag))
                    .sel(bt.on && bt.codec_sel == id);
                row_or_off(c, t, f, top, h, &r, bt.on);
            }
            Part::Ldac(k) => {
                let q = LDAC_ORDER[k];
                let chosen = bt.on && bt.ldac_quality as usize == q;
                let sub = crate::i18n::text(match q {
                    0 => "Adjusts to the signal as you move",
                    1 => "Best sound · keep the player close",
                    2 => "A balance of sound and signal",
                    _ => "Fewest dropouts in busy places",
                });
                let value = crate::i18n::text(QUALITIES[q]).to_uppercase();
                let r = Row::new(crate::i18n::text(LDAC_NAMES[q]))
                    .sub(sub)
                    .trail(Trail::Value(&value))
                    .sel(chosen);
                row_or_off(c, t, f, top, h, &r, bt.on);
            }
            Part::Enhanced => {
                // Sony's own name for the AVRCP absolute-volume switch. With it on, a volume step
                // sends the headphone the level to sit at (SetCurrentVolume); with it off, the
                // player sends VOLUME_UP/VOLUME_DOWN key events instead and sinks like the CMF Buds
                // answer each one with their own feedback beep. Sony gates SetCurrentVolume on this
                // preference internally ("Not control absolute volume mode"), so the shell must set
                // it — reading IsSupportedAbsoluteVolume alone is not enough.
                let sub = if !bt.enhanced_supported {
                    crate::i18n::text("Not supported by the connected device")
                } else if bt.enhanced {
                    if crate::scale::large() {
                        crate::i18n::text("Sets headphone level; no beep")
                    } else {
                        "Sets the headphone's level \u{b7} no button beep"
                    }
                } else {
                    "Sends key presses \u{b7} on if volume won't change"
                };
                let r = Row::new(crate::i18n::text("Use Enhanced Mode"))
                    .sub(sub)
                    .trail(Trail::Switch(bt.on && bt.enhanced));
                row_or_off(c, t, f, top, h, &r, bt.on);
            }
            Part::Fine => {
                // A cycling value rather than a switch, because "how much finer" is the actual
                // question — and the honest answer depends on the sink, whose step size can be
                // measured in AVRCP units but not in dB. The trim rides on the EQ, so a curve
                // already at the service's floor leaves nothing to trim with.
                let sub = if bt.fine_volume == "OFF" {
                    crate::i18n::text("One Bluetooth step per press (~2 dB)")
                } else {
                    crate::i18n::text("Splits each Bluetooth step, via the EQ")
                };
                let value = bt.fine_volume.to_uppercase();
                let r = Row::new(crate::i18n::text("Fine volume"))
                    .sub(sub)
                    .trail(Trail::Value(&value));
                row_or_off(c, t, f, top, h, &r, bt.on);
            }
        }
    }
    // What the chips and rows apply to, once, under them: the codec and the LDAC rate are the
    // device's, not the headphone's, and the USB-DAC → LDAC bridge sends with them too.
    let st = sty(
        Family::Mono,
        Weight::Regular,
        crate::scale::CAPTION,
        t.faint,
        0.04,
    );
    // A codec choice reaches the link at the next connection, so an AAC link stays AAC until the
    // headphones reconnect. Said here, where the chip that has not taken effect yet is.
    let note = crate::i18n::text(if aac_sticks(bt) {
        if crate::scale::large() {
            "AAC until they reconnect."
        } else {
            "AAC stays until the headphones reconnect."
        }
    } else if crate::scale::large() {
        "Applies to Bluetooth and USB-DAC."
    } else {
        "Used everywhere, USB-DAC to LDAC included."
    });
    let note = crate::widgets::fit(f, note, &st, (kit::RIGHT - kit::LEFT) as f32);
    text::draw(c, f, kit::LEFT as f32, (bottom + 28) as f32, &note, &st);
    c.clear_clip();
}

/// The link is AAC although another codec is chosen: the choice waits for the next connection.
fn aac_sticks(bt: &Bt) -> bool {
    bt.on
        && bt.connected.is_some()
        && bt.link_codec == Some(0x03)
        && bt.codec_sel != AAC
        && bt.codec_sel != BEST
}

/// The theme a Sound quality control is drawn in: as it is, or — while the radio is off — with its
/// text in `faint`, so an inert page does not look like one that will answer.
fn shown(t: &Theme, on: bool) -> Theme {
    let mut s = *t;
    if !on {
        s.ink = t.faint;
        s.dim = t.faint;
    }
    s
}

fn row_or_off(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    y: i32,
    h: i32,
    r: &crate::kit::Row,
    on: bool,
) {
    crate::kit::row(c, &shown(t, on), f, y, h, &r.sel(r.sel && on));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The footer's "RECEIVER MODE ›" opens the Receiver, radio on or off, and never steals a tap
    /// from the Debug log row above it.
    #[test]
    fn the_receiver_link_answers_and_stays_below_the_rows() {
        assert_eq!(hit(400, 780, true, 0), BtHit::Receiver);
        assert_eq!(hit(400, 780, false, 0), BtHit::Receiver);
        assert_ne!(
            hit(60, 780, true, 0),
            BtHit::Receiver,
            "the left half is the NFC hint"
        );
        assert!(
            DEBUG_Y() + DEBUG_H() <= FOOTER_LINK_TOP,
            "{} > {}",
            DEBUG_Y() + DEBUG_H(),
            FOOTER_LINK_TOP
        );
        // Big view: the rows still end above the footer, with room for the hint's own line.
        crate::scale::set_large(true);
        let end = DEBUG_Y() + DEBUG_H();
        crate::scale::set_large(false);
        assert!(end <= 730, "Big view's Debug log row ends at {end}");
    }

    /// Best is offered first, shows LDAC's quality rows, and never calls the live codec a fallback.
    #[test]
    fn best_takes_whatever_the_link_agreed() {
        assert_eq!(choices(true, false)[0], BEST);
        assert_eq!(choices(false, false)[0], BEST);
        assert!(shows_ldac(BEST) && shows_ldac(LDAC) && !shows_ldac(AAC));
        let mut b = bt(true, Some("WH-1000XM4"), BEST, Some(0x03));
        assert!(!aac_sticks(&b), "AAC is one of Best's");
        assert!(!codec_strip(&b).contains("ASKED FOR"));
        b.link_codec = Some(0x02);
        assert_eq!(codec_strip(&b), "WH-1000XM4 \u{b7} LDAC");
    }

    /// An AAC link with another codec chosen says the choice waits for the next connection.
    #[test]
    fn aac_left_running_says_restart_bluetooth() {
        assert!(aac_sticks(&bt(true, Some("CMF Buds Pro 2"), 3, Some(0x03))));
        assert!(
            !aac_sticks(&bt(true, Some("CMF Buds Pro 2"), AAC, Some(0x03))),
            "AAC chosen"
        );
        assert!(
            !aac_sticks(&bt(true, Some("CMF Buds Pro 2"), 3, Some(0x01))),
            "SBC took"
        );
        assert!(
            !aac_sticks(&bt(true, None, 3, Some(0x03))),
            "nothing connected"
        );
    }

    fn bt(on: bool, connected: Option<&str>, codec_sel: u8, link_codec: Option<u8>) -> Bt<'_> {
        Bt {
            on,
            connected,
            link_known: true,
            codec_sel,
            aac: false,
            xq: false,
            ldac_quality: 0,
            enhanced: true,
            enhanced_supported: true,
            connecting: false,
            busy_phase: 0.0,
            link_codec,
            fine_volume: "OFF",
            paired: &[],
            debug_log: false,
        }
    }

    /// The hit test reads the layout the render draws: every band answers at its centre, with the
    /// LDAC section and without it, and nothing answers while the radio is off.
    #[test]
    fn every_sound_quality_band_answers_where_it_is_drawn() {
        for ldac in [true, false] {
            for (p, top, h) in codec_parts(ldac, choices(false, false)) {
                let got = hit_codec(240, top + h / 2, true, ldac, false, false);
                let want = match p {
                    Part::Ldac(k) => BtHit::Quality(LDAC_ORDER[k]),
                    Part::Enhanced => BtHit::Enhanced,
                    Part::Fine => BtHit::FineVolume,
                    Part::Codec(id) => BtHit::Codec(id as usize),
                    Part::Strip | Part::Label(_) => BtHit::None,
                };
                assert_eq!(got, want, "{p:?} (ldac {ldac})");
                assert_eq!(
                    hit_codec(240, top + h / 2, false, ldac, false, false),
                    BtHit::None,
                    "{p:?} answered with the radio off"
                );
            }
            // A row per codec runs past the glass: the page scrolls just far enough for the note.
            for (aac, xq) in [(false, false), (true, true)] {
                let (_, top, h) = *codec_parts(ldac, choices(aac, xq)).last().unwrap();
                let max = codec_max_scroll(ldac, aac, xq);
                let end = top + h + CODEC_FOOT_H - max;
                assert!(end <= crate::canvas::H as i32);
                assert!(max == 0 || end == crate::canvas::H as i32);
            }
        }
        for aac in [false, true] {
            for xq in [false, true] {
                for &id in choices(aac, xq) {
                    let y = codec_row_y(id, aac, xq);
                    assert_eq!(
                        hit_codec(240, y, true, true, aac, xq),
                        BtHit::Codec(id as usize)
                    );
                }
            }
        }
        // Best, the choice for anyone who does not know the names, is the first row on the page.
        assert!(codec_row_y(BEST, true, true) < codec_row_y(LDAC, true, true));
        for q in 0..QUALITIES.len() {
            assert_eq!(
                hit_codec(240, quality_row_y(q), true, true, false, false),
                BtHit::Quality(q)
            );
        }
        assert_eq!(
            hit_codec(240, enhanced_row_y(false), true, false, false, false),
            BtHit::Enhanced
        );
        assert_eq!(
            hit_codec(240, fine_row_y(true), true, true, false, false),
            BtHit::FineVolume
        );
    }

    /// The strip names the live codec, and says so when it is not the one asked for — the silent
    /// A2DP fallback this page exists to expose.
    #[test]
    fn the_strip_says_when_the_link_fell_back() {
        const LDAC_RAW: u8 = 0x02;
        const OTHER_RAW: u8 = 0x05;
        assert_eq!(
            codec_strip(&bt(true, Some("WH-1000XM5"), LDAC, Some(LDAC_RAW))),
            "WH-1000XM5 · LDAC"
        );
        assert_eq!(
            codec_strip(&bt(true, Some("WH-1000XM5"), LDAC, Some(OTHER_RAW))),
            "WH-1000XM5 · CODEC 0x05 · ASKED FOR LDAC"
        );
        // An unknown byte while SBC was asked for may well BE SBC: no claim either way.
        assert_eq!(
            codec_strip(&bt(true, Some("Buds"), 3, Some(OTHER_RAW))),
            "BUDS · CODEC 0x05"
        );
        assert_eq!(
            codec_strip(&bt(true, Some("Buds"), 3, None)),
            "BUDS · CONNECTED"
        );
        // #44: LDAC asked for, earphones without it, Sony's 0x01 = SBC (XQ with the component).
        let mut b = bt(true, Some("Buds"), LDAC, Some(0x01));
        assert_eq!(codec_strip(&b), "BUDS · SBC · ASKED FOR LDAC");
        b.xq = true;
        assert_eq!(codec_strip(&b), "BUDS · SBC XQ · ASKED FOR LDAC");
        b.codec_sel = 3;
        assert_eq!(
            codec_strip(&b),
            "BUDS · SBC XQ",
            "SBC XQ asked for is no fallback"
        );
        // Plain SBC chosen beside SBC XQ: the link is plain SBC, and that is what was asked for.
        b.codec_sel = SBC_STD;
        assert_eq!(codec_strip(&b), "BUDS · SBC");
        assert!(codec_strip(&bt(true, None, LDAC, None)).starts_with("NOTHING CONNECTED"));
        assert!(codec_strip(&bt(false, Some("Buds"), LDAC, Some(LDAC_RAW)))
            .starts_with("BLUETOOTH IS OFF"));
    }

    /// With the `bt-aac` component the chips are what the stack offers: all five, AAC before
    /// SBC, SBC named SBC XQ when that is what it sends, and an AAC link chosen as AAC is no
    /// fallback.
    #[test]
    fn the_chips_follow_what_this_boot_offers() {
        let names = |aac, xq| {
            choices(aac, xq)
                .iter()
                .map(|&i| codec_name(i, xq))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(false, false),
            ["Best", "LDAC", "aptX HD", "aptX", "SBC"]
        );
        assert_eq!(
            names(true, false),
            ["Best", "LDAC", "aptX HD", "aptX", "AAC", "SBC"]
        );
        assert_eq!(
            names(true, true),
            ["Best", "LDAC", "aptX HD", "aptX", "AAC", "SBC XQ", "SBC"]
        );
        assert_eq!(
            names(false, true),
            ["Best", "LDAC", "aptX HD", "aptX", "SBC XQ", "SBC"]
        );
        let mut b = bt(true, Some("AirPods"), AAC, Some(0x03));
        b.aac = true;
        assert_eq!(codec_strip(&b), "AIRPODS · AAC");
    }
}
