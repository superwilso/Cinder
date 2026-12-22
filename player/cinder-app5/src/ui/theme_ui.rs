//! The theme and colours in use, a theme on trial (Keep or Go back, back by itself after 15 s),
//! and why a theme did not load.

use super::*;
use crate::prefs;
use crate::settings;
use cinder_ui::theme5::{self, TrialHit};

/// How long a theme just tapped stays before it goes back by itself.
pub(super) const TRIAL: Duration = Duration::from_secs(15);

impl Ui {
    /// Put the chosen theme and colours to use. The cover's placeholder is baked in the old
    /// colours, so it goes when they change.
    pub(super) fn restyle(&mut self) {
        let chosen = prefs::chosen(&self.snap);
        let night = settings::night() || (self.trial.is_some() && self.trial_night);
        let theme = chosen.tokens.theme(night, prefs::accent());
        if theme != self.theme {
            self.theme = theme;
            self.cover = None;
        }
        if *cinder_ui::look::active() != chosen.look {
            cinder_ui::look::set_active(chosen.look);
            self.trim_at = Some(Instant::now());
        }
    }

    /// Theme tile `k` was tapped (on the night page: `night`): it is drawn at once, on trial.
    pub(super) fn try_theme(&mut self, k: usize, night: bool) {
        let Some(id) = self.snap.looks.themes.get(k).map(|t| t.id.clone()) else {
            return;
        };
        let kept = if night {
            prefs::night_theme_id()
        } else {
            Some(prefs::day_theme_id())
        };
        if kept.as_deref() == Some(id.as_str()) {
            return;
        }
        // On the drive before the theme is drawn, so a start after a stop mid-trial knows: the
        // one write the UI thread makes itself (a line, once a tap).
        if let Some(save) = settings::set("v5_theme_trial", &id) {
            save.write();
        }
        eprintln!("cinder-app5: theme {id} on trial");
        (self.trial, self.trial_night) = (Some(Instant::now()), night);
        (self.sheet, self.screen) = (None, Screen::NowPlaying);
        self.trail.clear();
        self.dirty = true;
    }

    /// Keep the theme on trial, or go back to the one before.
    pub(super) fn end_trial(&mut self, keep: bool) {
        let Some(at) = self.trial.take() else {
            return;
        };
        let ms = at.elapsed().as_millis();
        eprintln!("cinder-app5: theme trial ended after {ms} ms, kept: {keep}");
        let id = settings::get("v5_theme_trial").unwrap_or_default();
        let mut saves = Vec::new();
        if keep && !id.is_empty() {
            let key = ["v5_theme", "v5_theme_night"][usize::from(self.trial_night)];
            saves.extend(settings::set(key, &id));
        }
        saves.extend(settings::set("v5_theme_trial", ""));
        self.cmds.extend(saves.into_iter().map(Cmd::Save));
        let name = prefs::chosen(&self.snap).look.name;
        let words = if keep {
            cinder_ui::i18n::text("Kept").to_string()
        } else {
            cinder_ui::ui_format!("Back to {name}", name = name)
        };
        self.say(&words);
    }

    /// Each frame: the seconds left, and the end of them.
    pub(super) fn trial_tick(&mut self) {
        // The old theme's fonts and layers are freed, but the allocator keeps the pages (+2.4 MB
        // RSS after trying all twelve shared themes): hand them back, once things have settled.
        if self
            .trim_at
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.trim_at = None;
            #[cfg(target_env = "gnu")]
            // SAFETY: no arguments to get wrong; glibc takes its own arena locks.
            unsafe {
                libc::malloc_trim(0);
            }
        }
        let Some(at) = self.trial else { return };
        if at.elapsed() >= TRIAL {
            self.end_trial(false);
        } else if self.trial_left() != self.trial_shown {
            self.dirty = true;
        }
    }

    fn trial_left(&self) -> u32 {
        let gone = self.trial.map_or(TRIAL, |at| at.elapsed());
        TRIAL.saturating_sub(gone).as_secs_f32().ceil() as u32
    }

    /// A tap while a theme is on trial: the bar's, or None for the screen under it.
    pub(super) fn trial_tap(&mut self, x: i32, y: i32) -> Option<i32> {
        self.trial?;
        match theme5::trial_hit(&self.fonts, self.size, x, y)? {
            TrialHit::Keep => self.end_trial(true),
            TrialHit::Back => self.end_trial(false),
            TrialHit::Bar => {}
        }
        Some(ACT_NONE)
    }

    pub(super) fn draw_trial(&mut self) {
        if self.trial.is_none() {
            return;
        }
        let left = self.trial_left();
        self.trial_shown = left;
        let name = prefs::chosen(&self.snap).look.name;
        let (c, t, f) = (&mut self.canvas, &self.theme, &self.fonts);
        theme5::trial(c, t, f, self.size, &name, left);
    }

    /// Why refused theme `i` did not load.
    pub(super) fn refused_rows(s: &Snapshot, i: usize) -> (String, Vec<cinder_ui::set5::Row>) {
        use cinder_ui::set5::{Kind, Row};
        let Some(r) = s.looks.refused.get(i) else {
            return (String::new(), Vec::new());
        };
        let row = |label: String, sub: &str| Row {
            label,
            sub: sub.into(),
            kind: Kind::Info(String::new()),
        };
        let mut rows: Vec<Row> = r.problems.iter().map(|p| row(p.clone(), "")).collect();
        let file = format!("cinder_themes/{}/{}", r.id, cinder_ui::look::FILE_NAME);
        rows.push(row(file, cinder_ui::i18n::text("Fix it on a computer")));
        let title = cinder_ui::ui_format!("{name} did not load", name = r.name);
        (title, rows)
    }
}
