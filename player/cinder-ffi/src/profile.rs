//! Output profiles: preset bodies and the load/apply of a saved profile.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

// Serialise the persisted UI preferences (theme + visualiser + EQ + sound effects) to the file body.
/// Every saved preset, its lines under `preset<N>_` (`SoundSetup::body`),
/// and `preset<N>_name=` when it has a name (one line: `presets::clean_name` drops control chars).
pub(crate) fn presets_body(p: &[cinder_ui::nav::SoundSetup], names: &[String]) -> String {
    p.iter()
        .enumerate()
        .map(|(i, s)| {
            let mut b = s.body(&format!("preset{}_", i + 1));
            if let Some(n) = names.get(i).filter(|n| !n.is_empty()) {
                b.push_str(&format!("preset{}_name={n}\n", i + 1));
            }
            b
        })
        .collect()
}

/// Write `body` to `path` so that a crash or a power cut leaves either the old file or the new
/// one, never half of one: the body goes to a temporary file beside it, is flushed to the card,
/// and is renamed over the original. `/contents` is vfat on flash and the player can lose power
/// at any moment (the battery, the Hold-off reboot), and this file now holds both sound profiles —
/// a truncated write used to cost a preference; it would now cost a tuning.
/// The profile half of a settings file while it is being read: the spare profile (`bank_*`), which
/// of the two was live (`setup`) and which one each output uses (`profile_*`). The live profile is
/// NOT here — it is the ordinary `eq=` / `sound=` / `adv=` … keys, so a build from before the
/// profiles existed reads the same file and finds what it expects.
#[derive(Default)]
pub(crate) struct ProfileLoad {
    pub(crate) bank: cinder_ui::nav::SoundSetup,
    /// The file had a spare at all. One written before A/B existed does not.
    pub(crate) bank_seen: bool,
    /// The file carried the spare's Advanced values. One written before R5 does not.
    pub(crate) bank_adv_seen: bool,
    pub(crate) live_idx: usize,
    /// Saved presets, each read through the same keys as the spare (`preset<N>_` for `bank_`).
    pub(crate) presets: Vec<ProfileLoad>,
    /// `preset<N>_name=`: a saved preset's name; empty for "Preset N".
    pub(crate) name: String,
    /// `jack_eq=`: Some(true) for the DAC, Some(false) for the 10-band, None when absent.
    pub(crate) jack_eq: Option<bool>,
    /// `album_sound=<preset>\t<album key>`, one line per album (Track info ▸ ALBUM SOUND).
    pub(crate) album_sounds: Vec<(String, u8)>,
    /// `album_prev_*`: the sound from before an album's preset took over, read like the spare.
    pub(crate) album_prev: Option<Box<ProfileLoad>>,
}

impl ProfileLoad {
    /// Take one `key=value` line. True if the key was one of ours (whether or not the value
    /// parsed — a garbage value is ignored, never an error: a bad config must not stop a boot).
    pub(crate) fn line(&mut self, k: &str, v: &str) -> bool {
        match k {
            k if k.starts_with("bank_") => {
                let rest = &k["bank_".len()..];
                self.bank_seen |= self.bank.line(rest, v);
                self.bank_adv_seen |= rest == "adv" && v.parse::<u8>().is_ok();
            }
            "setup" => {
                if let Ok(n) = v.parse::<usize>() {
                    self.live_idx = n & 1;
                }
            }
            // Sound profiles per output, retired 2026-10-18: taken and ignored.
            "profile_jack" | "profile_bt" | "profile_usb" => {}
            "jack_eq" => self.jack_eq = Some(v != "10band"),
            "album_sound" => {
                if let Some((n, key)) = v.split_once('\t') {
                    if let Ok(n) = n.parse::<u8>() {
                        self.album_sounds.push((key.to_string(), n));
                    }
                }
            }
            k if k.starts_with("album_prev_") => {
                let rest = &k["album_prev_".len()..];
                self.album_prev
                    .get_or_insert_with(Default::default)
                    .line(&format!("bank_{rest}"), v);
            }
            k if k.starts_with("preset") => {
                let Some((n, rest)) = k[6..].split_once('_') else {
                    return false;
                };
                let Ok(n) = n.parse::<usize>() else {
                    return false;
                };
                if !(1..=cinder_ui::presets::MAX).contains(&n) {
                    return true;
                }
                while self.presets.len() < n {
                    self.presets.push(ProfileLoad::default());
                }
                if rest == "name" {
                    self.presets[n - 1].name = v.to_string();
                } else {
                    self.presets[n - 1].line(&format!("bank_{rest}"), v);
                }
            }
            _ => return false,
        }
        true
    }

    /// Install what was read, once every line has been seen. The live profile is already in `app`
    /// (from the ordinary keys); this banks the spare beside it and then lets the outputs decide
    /// which of the two is live.
    pub(crate) fn install(mut self, app: &mut cinder_ui::nav::App) {
        // A file written before A/B existed has no spare: it stays at its default and A/B still
        // works — it just starts out as "your setup" versus "a fresh one".
        if self.bank_seen {
            let live = app.setup();
            // A file from before R5: Sound ▸ Advanced was ONE set of values shared by A and B.
            // Give the spare the same ones, so the upgrade changes nothing that is heard — a spare
            // starting from "everything off" would switch Source Direct or Tone Control off the
            // first time B was picked.
            if !self.bank_adv_seen {
                self.bank.set_adv_bits(live.adv_bits());
                self.bank.dsee_mode = live.dsee_mode;
                self.bank.vinyl_type = live.vinyl_type;
                self.bank.tone_bands = live.tone_bands;
            }
            app.restore_setups(live, self.bank, self.live_idx);
        }
        let (presets, names): (Vec<_>, Vec<_>) = self
            .presets
            .into_iter()
            .filter(|p| p.bank_seen)
            .map(|p| (p.bank, p.name))
            .unzip();
        app.restore_presets(presets, names);
        app.restore_album_sounds(self.album_sounds);
        app.restore_album_sound_prev(self.album_prev.filter(|p| p.bank_seen).map(|p| p.bank));
        // A file from before 2026-10-18 has no `jack_eq`: the DAC unless the owner has a 10-band
        // curve, so an upgrade never takes a curve they hear off the jack.
        app.set_jack_eq_dac(self.jack_eq.unwrap_or(app.eq_bands() == [0; 10]));
    }
}
