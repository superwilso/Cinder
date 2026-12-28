//! The theme and colours in use, a theme on trial (Keep or Go back, back by itself after 15 s),
//! and why a theme did not load.

use super::*;
use crate::prefs;
use crate::settings;
use cinder_ui::set5::SetHit;
use cinder_ui::theme5::{self, TrialHit};

/// How long a theme just tapped stays before it goes back by itself.
pub(super) const TRIAL: Duration = Duration::from_secs(15);

#[derive(Default)]
pub(super) struct Trial {
    /// A theme on trial since then.
    pub(super) at: Option<Instant>,
    /// Where Back went as it began: the theme page, and what led there.
    pub(super) way_back: Vec<super::Left>,
    /// It is tried for Night, so it is drawn in Night's colours.
    pub(super) night: bool,
    /// The seconds its bar last showed.
    pub(super) shown: u32,
    /// The Accent page's colour before the first tap there.
    pub(super) accent_was: Option<String>,
    /// A theme changed then: the freed heap goes back to the system a second later.
    pub(super) trim_at: Option<Instant>,
    /// A theme page asked for the whole list and it has not come.
    pub(super) asked: bool,
    /// The themes and palettes last put to use.
    pub(super) looks_seen: Arc<crate::looks::Looks>,
}

impl Ui {
    /// Put the chosen theme and colours to use. The cover's placeholder is baked in the old
    /// colours, so it goes when they change.
    pub(super) fn restyle(&mut self) {
        let user = self.snap.looks.user_font.as_ref().map(|u| &u.font.0);
        self.fonts.use_user_font(user);
        if self.snap.looks.undressed(&prefs::theme_id()) {
            // The theme before stays until the backend has read this one's pictures.
            self.cmds.push(Cmd::Dress);
            return;
        }
        let chosen = prefs::chosen(&self.snap);
        let night = settings::night() || (self.trial.at.is_some() && self.trial.night);
        let theme = settings::night_dim(chosen.tokens.theme(night, prefs::accent()));
        if theme != self.theme {
            self.theme = theme;
            self.cover = None;
        }
        if *cinder_ui::look::worn() != chosen.look {
            cinder_ui::look::set_active(chosen.look);
            self.trial.trim_at = Some(Instant::now());
        }
    }

    /// Theme `k`'s tile was tapped, on the page or in its family's sheet: the one in use opens its
    /// Adjust page, any other is tried.
    pub(super) fn tap_theme(&mut self, k: usize, night: bool) {
        let id = self.snap.looks.themes.get(k).map(|t| &t.id);
        if id.is_some() && id == prefs::kept_theme(night).as_ref() {
            let to = [prefs::Group::Adjust, prefs::Group::AdjustNight][usize::from(night)];
            self.go(Screen::Settings(to));
            // Back reopens the sheet; the page itself has none.
            self.sheet = None;
        } else {
            self.try_theme(k, night);
        }
    }

    /// A tap on the sheet of family `k`'s variations.
    pub(super) fn tap_family(&mut self, k: usize, x: i32, y: i32) {
        let night = self.screen == Screen::Settings(prefs::Group::ThemesNight);
        let Some((_, rows, members)) = prefs::family_rows(&self.snap, night, k) else {
            self.sheet = None;
            return;
        };
        let l = cinder_ui::set5::lay_tight(&self.fonts, &self.theme, self.size, &rows);
        match sheet5::rows_hit_at(&rows, &l, x, y, self.pick_scroll) {
            None => self.sheet = None,
            Some(Some(SetHit::Opt(_, j))) => self.tap_theme(members[j], night),
            Some(_) => {}
        }
    }

    /// Theme `k` was tapped (on the night page: `night`): it is drawn at once, on trial.
    pub(super) fn try_theme(&mut self, k: usize, night: bool) {
        let Some(id) = self.snap.looks.themes.get(k).map(|t| t.id.clone()) else {
            return;
        };
        if prefs::kept_theme(night).as_ref() == Some(&id) {
            return;
        }
        // On the drive before the theme is drawn, so a start after a stop mid-trial knows: the
        // one write the UI thread makes itself (a line, once a tap).
        if let Some(save) = settings::set("v5_theme_trial", &id) {
            save.write();
        }
        eprintln!("cinder-app5: theme {id} on trial");
        (self.trial.at, self.trial.night) = (Some(Instant::now()), night);
        // Now Playing keeps the way back, so Back is the theme page too: with the family's sheet
        // open again, where the next is to be tried.
        let sheet = self.sheet.take();
        self.go(Screen::NowPlaying);
        if let Some(last) = self.trail.last_mut() {
            last.2 = sheet.map(|s| (s, self.about));
        }
        self.trial.way_back = self.trail.clone();
        self.dirty = true;
    }

    /// Keep the theme on trial, or go back to the one before: and to the theme page, at the place it
    /// was left, to try the next (#77).
    pub(super) fn end_trial(&mut self, keep: bool) {
        let Some(at) = self.trial.at.take() else {
            return;
        };
        let ms = at.elapsed().as_millis();
        eprintln!("cinder-app5: theme trial ended after {ms} ms, kept: {keep}");
        let id = settings::get("v5_theme_trial").unwrap_or_default();
        let mut saves = Vec::new();
        if keep {
            // A theme kept is the choice made: Back is the page, not its sheet.
            for left in &mut self.trail {
                left.2 = left.2.filter(|s| !matches!(s.0, Sheet::Family(_)));
            }
        }
        if keep && !id.is_empty() {
            let key = ["v5_theme", "v5_theme_night"][usize::from(self.trial.night)];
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
        let way_back = std::mem::take(&mut self.trial.way_back);
        let there = way_back.last().is_some_and(|w| w.0 == self.screen);
        if !keep && !there && !way_back.is_empty() && self.screen != Screen::Usb {
            self.trail = way_back;
            self.back();
        }
        self.say(&words);
    }

    /// Each frame: the seconds left, and the end of them.
    pub(super) fn trial_tick(&mut self) {
        // The old theme's fonts and layers are freed, but the allocator keeps the pages (+2.4 MB
        // RSS after trying all twelve shared themes): hand them back, once things have settled.
        if self
            .trial
            .trim_at
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.trial.trim_at = None;
            #[cfg(target_env = "gnu")]
            // SAFETY: no arguments to get wrong; glibc takes its own arena locks.
            unsafe {
                libc::malloc_trim(0);
            }
        }
        let Some(at) = self.trial.at else { return };
        if at.elapsed() >= TRIAL {
            self.end_trial(false);
        } else if self.trial_left() != self.trial.shown {
            self.dirty = true;
        }
    }

    fn trial_left(&self) -> u32 {
        let gone = self.trial.at.map_or(TRIAL, |at| at.elapsed());
        TRIAL.saturating_sub(gone).as_secs_f32().ceil() as u32
    }

    /// A tap while a theme is on trial: the bar's, or None for the screen under it.
    pub(super) fn trial_tap(&mut self, x: i32, y: i32) -> Option<i32> {
        let accent = self.accent_trial();
        if self.trial.at.is_none() && !accent {
            return None;
        }
        match theme5::trial_hit(&self.fonts, self.size, x, y)? {
            TrialHit::Keep if accent => self.back(),
            TrialHit::Back if accent => {
                let was = self.trial.accent_was.take().unwrap_or_default();
                let save = settings::set("v5_accent", &was);
                self.cmds.extend(save.map(Cmd::Save));
            }
            TrialHit::Keep => self.end_trial(true),
            TrialHit::Back => self.end_trial(false),
            TrialHit::Bar => {}
        }
        Some(ACT_NONE)
    }

    /// A colour was tapped on the Accent page: what was there before is one tap away while the page is
    /// open. It is on the drive already, so leaving the page any other way keeps it.
    pub(super) fn try_accent(&mut self, k: usize) {
        let Some(hex) = prefs::accent_at(&self.snap, k) else {
            return;
        };
        if self.trial.accent_was.is_none() {
            self.trial.accent_was = Some(settings::get("v5_accent").unwrap_or_default());
        }
        let save = settings::set("v5_accent", &hex);
        self.cmds.extend(save.map(Cmd::Save));
    }

    /// Whether the bar on the screen is the Accent page's. Forgets the old colour once the page is left.
    pub(super) fn accent_trial(&mut self) -> bool {
        if self.screen != Screen::Settings(prefs::Group::Accent) {
            self.trial.accent_was = None;
        }
        self.trial.accent_was.is_some()
    }

    pub(super) fn draw_trial(&mut self) {
        let text = cinder_ui::i18n::text;
        let (name, words) = if self.accent_trial() {
            (text("Your accent").into(), text("Trying it now").into())
        } else if self.trial.at.is_some() {
            let left = self.trial_left();
            self.trial.shown = left;
            let words = cinder_ui::ui_format!("Goes back in {n} s", n = left);
            // A variation by its short name: the bar has no room for more than its base's.
            let d = prefs::chosen(&self.snap).look;
            let base = (self.snap.looks.themes.iter()).find(|b| d.of.as_ref() == Some(&b.id));
            let name = base.map(|b| cinder_ui::look::short_name(&d, b).to_string());
            (name.unwrap_or(d.name), words)
        } else {
            return;
        };
        let (c, t, f) = (&mut self.canvas, &self.theme, &self.fonts);
        theme5::trial(c, t, f, self.size, &name, &words);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The pictures of a theme that was changed for another go, however often that is done.
    #[test]
    fn a_theme_taken_off_lets_its_pictures_go() {
        let _turn = settings::fresh();
        let mut u = crate::ui::tests::test_ui();
        let none = std::env::temp_dir().join(format!("app5-switch-{}", std::process::id()));
        Arc::make_mut(&mut u.snap).looks = Arc::new(crate::looks::read(&none));
        let mut held = Vec::new();
        for id in ["cassette-clear", "cinder", "winamp-ember", "cinder"] {
            let _ = settings::set("v5_theme_trial", id);
            let dressed = crate::looks::dress(&u.snap.looks, id, None, &none);
            let sheets = dressed.sheets.iter().filter_map(|s| s.px.as_ref());
            held.extend(sheets.map(Arc::downgrade));
            Arc::make_mut(&mut Arc::make_mut(&mut u.snap).looks).dressed = Some(dressed);
            u.restyle();
            assert_eq!(cinder_ui::look::active().id, id);
            // Every frame asks again whether the look changed: it did not.
            let was = std::ptr::from_ref(cinder_ui::look::active());
            u.restyle();
            assert!(std::ptr::eq(was, cinder_ui::look::active()));
        }
        assert!(held.len() > 8 && held.iter().all(|s| s.strong_count() == 0));
    }

    /// Many reasons: the rows scroll, down to the file's name, and a tap still puts them away.
    #[test]
    fn a_long_list_of_reasons_scrolls() {
        let _turn = settings::fresh();
        let mut u = crate::ui::tests::test_ui();
        let mut looks = crate::looks::Looks::builtin();
        looks.refused.push(cinder_ui::look::Refused {
            id: "rust".into(),
            name: "Rust".into(),
            problems: (1..40).map(|i| format!("Line {i}: not a colour")).collect(),
        });
        Arc::make_mut(&mut u.snap).looks = Arc::new(looks);
        u.sheet = Some(Sheet::Refused(0));
        let s = u.snap.clone();
        u.draw(&s);
        let top = u.canvas.buf.clone();
        u.drag(100_000);
        u.draw(&s);
        let (_, rows) = Ui::refused_rows(&s, 0);
        let l = cinder_ui::set5::lay_tight(&u.fonts, &u.theme, u.size, &rows);
        assert_eq!(u.pick_scroll, cinder_ui::sheet5::rows_max_scroll(&l));
        assert!(u.pick_scroll > 0 && u.canvas.buf != top);
        u.tap(240, 400);
        assert_eq!(u.sheet, None);
    }
}
