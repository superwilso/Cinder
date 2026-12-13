//! A whole sound under one name: every effect, the equalizers, the tone and the balance. A preset,
//! a side of the A/B compare, and the sound an album's preset replaced are each one of these.
//!
//! The settings file's lines for one ([`SoundSetup::body`], [`SoundSetup::line`]) are here too, so
//! v0.4 and v0.5 read and write the same file.

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SoundSetup {
    pub dsee: bool,
    pub vinyl: bool,
    pub vpt: bool,
    /// Index into [`crate::nav::VPT_MODES`]. Travels with the setup so A and B can hold different rooms.
    pub vpt_mode: usize,
    pub dc: bool,
    /// Index into [`crate::nav::DC_PHASE_TYPES`]. Travels with the setup, like the VPT room.
    pub dc_type: usize,
    pub norm: bool,
    pub clear: bool,
    /// L/R balance 0..=100, 50 = centre. Jack-only (see sound::Sound::bt_route), but still part of
    /// the setup — a wired listening setup is exactly where it matters.
    pub balance: usize,
    pub eq_preset: usize,
    pub eq_bands: [i8; 10],
    // ── Sound ▸ Advanced, in the setup since R5 (2026-09-30) ─────────────────────────────────
    // A setup is now a PROFILE: every DSP value Cinder can set, so an output can carry the whole
    // of its tuning (see `profile.rs`). Before R5 these were deliberately left out, on the grounds
    // that Advanced is "set once for a pair of headphones" — which is exactly what a per-output
    // profile is, so the reason for leaving them out became the reason for putting them in.
    /// Source Direct (bypasses the whole chain).
    pub src_direct: bool,
    /// Clear Phase (headphone).
    pub clear_phase: bool,
    /// DSEE AI. Present in the API, unverified on this hardware (see `advanced.rs`).
    pub dsee_ai: bool,
    /// DSEE HX Custom, and which of `advanced::DSEE_MODES`.
    pub dsee_custom: bool,
    pub dsee_mode: usize,
    /// Index into `advanced::VINYL_TYPES`.
    pub vinyl_type: usize,
    /// Tone Control in the path instead of the 10-band EQ, and its three bands (raw half-dB).
    pub tone: bool,
    pub tone_bands: [i8; crate::tone::BANDS],
    // ── optional members (2026-10-04) ────────────────────────────────────────────────────────
    // Mono, the linear headphone amp and the DAC EQ are ONE value for every output unless the
    // owner switches them into the profiles (Sound profiles ▸ ALSO PER PROFILE, each Off by
    // default; `App::profile_follow`). They are always carried here; while an item is not
    // followed, `App::swap_to_setup` keeps both profiles' copies equal to the live value.
    pub mono: bool,
    pub linear_amp: bool,
    pub dac_eq: [i8; crate::dac_eq::BANDS],
}

/// `App::profile_follow` bits: which of the optional members travel with a profile.
pub const FOLLOW_MONO: u8 = 1;
pub const FOLLOW_AMP: u8 = 1 << 1;
pub const FOLLOW_DAC_EQ: u8 = 1 << 2;
pub const FOLLOW_ALL: u8 = FOLLOW_MONO | FOLLOW_AMP | FOLLOW_DAC_EQ;

/// One line saying what a saved sound holds, for its Presets row: "Direct", or what is on.
pub fn describe_setup(s: &SoundSetup) -> String {
    if s.src_direct {
        return "Direct \u{b7} no effects".into();
    }
    let mut on: Vec<&str> = Vec::new();
    if s.tone {
        on.push(crate::i18n::text("Tone Control"));
    } else if s.eq_bands != [0; 10] {
        on.push("EQ");
    }
    if s.dac_eq != [0; crate::dac_eq::BANDS] {
        on.push(crate::i18n::text("DAC EQ"));
    }
    for (flag, name) in [
        (s.dsee, "DSEE HX"),
        (s.norm, crate::i18n::text("Normalizer")),
        (s.vinyl, crate::i18n::text("Vinyl")),
        (s.vpt, "VPT"),
        (s.dc, crate::i18n::text("DC Phase")),
    ] {
        if flag {
            on.push(name);
        }
    }
    if s.balance != crate::sound::BALANCE_CENTRE {
        on.push(crate::i18n::text("Balance"));
    }
    if on.is_empty() {
        "Flat \u{b7} no effects".into()
    } else {
        on.join(" \u{b7} ")
    }
}

impl Default for SoundSetup {
    fn default() -> Self {
        Self {
            dsee: false,
            vinyl: false,
            vpt: false,
            vpt_mode: 0,
            dc: false,
            dc_type: 0,
            norm: false,
            clear: false,
            balance: crate::sound::BALANCE_CENTRE,
            eq_preset: 3, // "A1"
            eq_bands: crate::data::EQ_PRESETS[3].1,
            src_direct: false,
            clear_phase: false,
            dsee_ai: false,
            dsee_custom: false,
            dsee_mode: 0,
            vinyl_type: 0,
            tone: false,
            tone_bands: [0; crate::tone::BANDS],
            mono: false,
            linear_amp: false,
            dac_eq: [0; crate::dac_eq::BANDS],
        }
    }
}

impl SoundSetup {
    /// The Advanced booleans in `App::adv_flags` bit order (bits 0..=4). Bit 5, the linear
    /// headphone amp, is hardware and NOT part of a profile, so it is never set here.
    pub fn adv_bits(&self) -> u8 {
        (self.src_direct as u8)
            | (self.clear_phase as u8) << 1
            | (self.dsee_ai as u8) << 2
            | (self.dsee_custom as u8) << 3
            | (self.tone as u8) << 4
    }
    /// Copy from `live` every optional member that `follow` does NOT name — the ones that are one
    /// value for every output.
    pub fn share_unfollowed(&mut self, live: &SoundSetup, follow: u8) {
        if follow & FOLLOW_MONO == 0 {
            self.mono = live.mono;
        }
        if follow & FOLLOW_AMP == 0 {
            self.linear_amp = live.linear_amp;
        }
        if follow & FOLLOW_DAC_EQ == 0 {
            self.dac_eq = live.dac_eq;
        }
    }
    /// The inverse of [`Self::adv_bits`]; bit 5 and above are ignored.
    pub fn set_adv_bits(&mut self, f: u8) {
        self.src_direct = f & 1 != 0;
        self.clear_phase = f & (1 << 1) != 0;
        self.dsee_ai = f & (1 << 2) != 0;
        self.dsee_custom = f & (1 << 3) != 0;
        self.tone = f & (1 << 4) != 0;
    }

    /// Every value inside what Sony's service and the screens take: a sound can come from a file a
    /// computer wrote, and a tone band out of range is ZEROED by the service, not clamped.
    pub fn in_range(mut self) -> Self {
        use crate::advanced::{DSEE_MODES, VINYL_TYPES};
        use crate::nav::{DC_PHASE_TYPES, VPT_MODES};
        self.vpt_mode = self.vpt_mode.min(VPT_MODES.len() - 1);
        self.dc_type = self.dc_type.min(DC_PHASE_TYPES.len() - 1);
        self.dsee_mode = self.dsee_mode.min(DSEE_MODES.len() - 1);
        self.vinyl_type = self.vinyl_type.min(VINYL_TYPES.len() - 1);
        self.eq_preset = self.eq_preset.min(crate::data::EQ_PRESETS.len() - 1);
        self.balance = self.balance.min(crate::sound::BALANCE_MAX);
        let max = crate::tone::BAND_MAX;
        self.tone_bands = self.tone_bands.map(|b| b.clamp(-max, max));
        self.dac_eq = self.dac_eq.map(crate::dac_eq::clamp);
        self
    }

    /// Its lines in the settings file, each key after `prefix`: `bank_` for the compare's other
    /// side, `preset1_` for a preset, `album_prev_` for what an album's preset replaced. `adv` is
    /// [`Self::adv_bits`]; the linear amp has its own line. The optional members are always
    /// written: they differ from the live values only for an item `profile_follow=` names.
    pub fn body(&self, prefix: &str) -> String {
        let list = |v: &[i8]| v.iter().map(i8::to_string).collect::<Vec<_>>().join(",");
        let flags = (self.dsee as u8)
            | (self.vinyl as u8) << 1
            | (self.vpt as u8) << 2
            | (self.dc as u8) << 3
            | (self.norm as u8) << 4
            | (self.clear as u8) << 5;
        [
            ("eq", list(&self.eq_bands)),
            ("sound", flags.to_string()),
            ("balance", self.balance.to_string()),
            ("preset", self.eq_preset.to_string()),
            ("vpt_mode", self.vpt_mode.to_string()),
            ("dc_type", self.dc_type.to_string()),
            ("adv", self.adv_bits().to_string()),
            ("dsee_mode", self.dsee_mode.to_string()),
            ("vinyl_type", self.vinyl_type.to_string()),
            ("tone", list(&self.tone_bands)),
            ("mono", (self.mono as u8).to_string()),
            ("amp", (self.linear_amp as u8).to_string()),
            ("dac_eq", list(&self.dac_eq)),
        ]
        .iter()
        .map(|(k, v)| format!("{prefix}{k}={v}\n"))
        .collect()
    }

    /// Take one line of [`Self::body`], its prefix off. True when the line shows that a sound was
    /// saved here (one of the four every build has written, with a value that reads). A value that
    /// does not read is ignored: a bad file must not stop a start. Bands are clamped, as Sony's
    /// service ZEROES one that is out of range; the types are clamped when the sound goes live.
    pub fn line(&mut self, key: &str, v: &str) -> bool {
        fn num<T: std::str::FromStr>(v: &str, to: &mut T) -> bool {
            v.parse().map(|n| *to = n).is_ok()
        }
        fn bands(v: &str, to: &mut [i8], clamp: impl Fn(i8) -> i8) {
            for (b, part) in to.iter_mut().zip(v.split(',')) {
                if let Ok(n) = part.trim().parse() {
                    *b = clamp(n);
                }
            }
        }
        let within = |max: i8| move |n: i8| n.clamp(-max, max);
        match key {
            "sound" => {
                let mut f = 0u8;
                if !num(v, &mut f) {
                    return false;
                }
                self.dsee = f & 1 != 0;
                self.vinyl = f & (1 << 1) != 0;
                self.vpt = f & (1 << 2) != 0;
                self.dc = f & (1 << 3) != 0;
                self.norm = f & (1 << 4) != 0;
                self.clear = f & (1 << 5) != 0;
                return true;
            }
            "balance" => {
                let read = num(v, &mut self.balance);
                self.balance = self.balance.min(crate::sound::BALANCE_MAX);
                return read;
            }
            "preset" => return num(v, &mut self.eq_preset),
            "eq" => {
                bands(v, &mut self.eq_bands, within(crate::eq::BAND_MAX));
                return true;
            }
            "vpt_mode" => drop(num(v, &mut self.vpt_mode)),
            "dc_type" => drop(num(v, &mut self.dc_type)),
            "dsee_mode" => drop(num(v, &mut self.dsee_mode)),
            "vinyl_type" => drop(num(v, &mut self.vinyl_type)),
            "adv" => {
                let mut f = 0u8;
                if num(v, &mut f) {
                    self.set_adv_bits(f);
                }
            }
            "tone" => bands(v, &mut self.tone_bands, within(crate::tone::BAND_MAX)),
            "mono" => self.mono = v == "1",
            "amp" => self.linear_amp = v == "1",
            "dac_eq" => bands(v, &mut self.dac_eq, crate::dac_eq::clamp),
            _ => {}
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What one build saves, the other reads back the same; junk changes nothing.
    #[test]
    fn a_sound_comes_back_from_its_lines() {
        let s = SoundSetup {
            dsee: true,
            clear: true,
            vpt_mode: 2,
            balance: 40,
            eq_bands: [8, 6, 2, 0, -2, 0, 4, 6, 20, -20],
            tone: true,
            tone_bands: [4, 0, -4],
            mono: true,
            linear_amp: true,
            dac_eq: [2, 0, 0, 0, -4],
            ..SoundSetup::default()
        };
        let body = s.body("preset3_");
        assert_eq!(body.lines().count(), 13);
        let (mut back, mut saved) = (SoundSetup::default(), false);
        for l in body.lines() {
            let (k, v) = l.split_once('=').unwrap();
            saved |= back.line(k.strip_prefix("preset3_").unwrap(), v);
        }
        assert!(saved);
        assert_eq!(back, s);
        assert!(!back.line("sound", "loud") && !back.line("balance", "x"));
        assert!(!back.line("adv", "300") && !back.line("later", "1"));
        assert_eq!(back, s, "a value that does not read is ignored");
        back.line("eq", "99");
        assert_eq!(back.eq_bands[0], crate::eq::BAND_MAX);
    }
}
