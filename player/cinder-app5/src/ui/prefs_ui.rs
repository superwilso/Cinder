//! The settings screens' taps, and putting the settings to use.

use super::*;
use crate::prefs::{self, Group, What};
use crate::settings;
use cinder_ui::set5::{self, SetHit};
use cinder_ui::shuffle::ShuffleBy;

impl Ui {
    pub(super) fn open_settings(&mut self, to: Group) {
        // The folders may have changed since: read them again on the way in. Every theme only for
        // the page that shows them all.
        let read = match to {
            Group::Look | Group::Colours => Some(Cmd::Looks as fn(_) -> _),
            Group::Themes | Group::ThemesNight => Some(Cmd::Themes as fn(_) -> _),
            _ => None,
        };
        self.cmds
            .extend(read.zip(settings::dir()).map(|(c, d)| c(d)));
        self.trial.asked = matches!(to, Group::Themes | Group::ThemesNight);
        self.go(Screen::Settings(to))
    }

    /// Back on a theme page after the list was let go (the library was opened again): ask, once.
    fn ask_themes(&mut self) {
        let page = matches!(
            self.screen,
            Screen::Settings(Group::Themes | Group::ThemesNight)
        );
        if !self.snap.looks.more {
            self.trial.asked = false;
        } else if page && !self.trial.asked {
            self.trial.asked = true;
            self.cmds.extend(settings::dir().map(Cmd::Themes));
        }
    }

    /// Put the settings to use when one changed: size, toolbar, theme, sorting.
    pub(super) fn apply_prefs(&mut self) {
        self.ask_themes();
        let rev = settings::rev();
        let same = Arc::ptr_eq(&self.trial.looks_seen, &self.snap.looks);
        if self.prefs_rev.is_none_or(|was| was == rev && same) {
            return;
        }
        self.prefs_rev = Some(rev);
        self.trial.looks_seen = self.snap.looks.clone();
        self.size = prefs::size();
        self.load_layouts();
        self.load_sorts();
        self.read_place();
        cinder_ui::rail5::set_edge(prefs::edge());
        self.motion.moving_bars = settings::flag("v5_bars", true);
        self.q().no_park = !settings::flag("v5_park", true);
        self.q().by = ShuffleBy::from_token(&settings::get("shuffle_by").unwrap_or_default());
        self.night = settings::night();
        self.restyle();
        // Both defaults come from the active theme. A trial and Go back must take effect
        // on the first frame, even if no further settings change follows.
        self.tools = prefs::tools();
        self.np_cover = prefs::cover();
        // Once the theme in force has loaded: the switches set before Adjust carry to it.
        let look = prefs::chosen(&self.snap).look;
        if look.id == prefs::theme_id() {
            let saves = crate::adjust::carry(&look);
            self.cmds.extend(saves.into_iter().map(Cmd::Save));
        }
        let the = settings::flag("ignore_the", false);
        if self.the != the {
            self.the = the;
            self.cmds.push(Cmd::IgnoreThe(the));
        }
        let books = crate::books::in_folders().0;
        if std::mem::replace(&mut self.book_folders, books) != books {
            self.cmds.push(Cmd::BookFolders(books));
        }
        // Off is not loaded either.
        let moods = crate::moods::enabled();
        if std::mem::replace(&mut self.moods, moods) != moods {
            self.cmds.push(Cmd::ReloadMoods);
        }
        // v0.5's first start: the welcome page, once. Marked seen as it opens, so a restart
        // halfway never shows it twice; Places ▸ Help ▸ First start opens it again.
        if settings::loaded() && !settings::flag("v5_intro", false) {
            self.cmds
                .extend(settings::set("v5_intro", "1").map(Cmd::Save));
            self.started = true;
            self.go(Screen::Settings(Group::Welcome));
        }
        // The first time, the player opens on what was chosen.
        if !self.started {
            self.started = settings::get("home_screen").is_some();
            match settings::get("home_screen").as_deref() {
                Some("library") => self.go(Screen::Library),
                Some("menu") => self.sheet = Some(Sheet::Places),
                // The Library opens on its own list and place (`place_ui`).
                Some("last") if settings::get("v5_last").as_deref() == Some("library") => {
                    self.go(Screen::Library)
                }
                _ => {}
            }
        }
    }

    /// A vertical swipe on Now Playing ended `dy` px down (up is negative): open what Controls
    /// picked (v0.4's `np_swipe_up` / `np_swipe_down`, same words). None: not taken; else the
    /// action for the shell.
    pub fn np_swipe(&mut self, dy: i32) -> Option<i32> {
        // A drag down a theme's list was the list's.
        let listed = self.scene.press == Some(cinder_ui::scene::Control::List);
        if self.screen != Screen::NowPlaying
            || self.sheet.is_some()
            || self.locked
            || listed
            || dy.abs() < 80
        {
            return None;
        }
        let key = if dy < 0 {
            "np_swipe_up"
        } else {
            "np_swipe_down"
        };
        let mut act = ACT_NONE;
        match settings::get(key).as_deref() {
            Some("upnext") => self.go(Screen::UpNext),
            Some("library") => self.go(Screen::Library),
            Some("menu") => self.open_places(),
            Some("sound") => self.go(Screen::Sound(crate::sound::Page::Main)),
            Some("eq") => self.go(Screen::Sound(crate::sound::Page::Eq)),
            Some("bluetooth") => act = self.open_bt(crate::bt::Page::Main),
            Some("folders") => act = self.open_folders(),
            // Up: anything else, v0.4's "off" among them, is what Controls shows: the Shelf.
            _ if dy < 0 => return self.open_shelf().then_some(ACT_NONE),
            _ => return None,
        }
        self.dirty = true;
        Some(act)
    }

    pub(super) fn set_rows(&self, g: Group) -> (Vec<set5::Row>, Vec<What>) {
        let asking = self.sure.and(self.asking);
        prefs::rows(g, &self.snap, asking)
    }

    pub(super) fn set_hit(&self, g: Group, x: i32, y: i32) -> Option<SetHit> {
        let (rows, _) = self.set_rows(g);
        let l = self.set_laid(&rows, true);
        set5::hit(self.size, &rows, &l, self.page_scroll, x, y)
    }

    pub(super) fn tap_settings(&mut self, g: Group, x: i32, y: i32) -> i32 {
        let (rows, acts) = self.set_rows(g);
        let hit = self.set_hit(g, x, y);
        let (i, k) = match hit {
            Some(SetHit::Back) => {
                self.back();
                return ACT_NONE;
            }
            Some(SetHit::Return) => {
                self.go(Screen::NowPlaying);
                return ACT_NONE;
            }
            Some(SetHit::PlayPause) => return self.play_pause(),
            Some(SetHit::Row(i)) => (i, 0),
            Some(SetHit::Opt(i, k)) => (i, k),
            None => return ACT_NONE,
        };
        // Restart and the like rename themselves to ask, so only when rows came or went.
        let same = self
            .kept
            .as_ref()
            .is_none_or(|k| k.rows.len() == rows.len());
        if !same && self.row_moved(&rows, i) {
            return ACT_NONE;
        }
        match acts[i] {
            What::Open(to) => self.open_settings(to),
            What::NightTile if k == 0 => {
                let save = settings::set("v5_theme_night", "");
                self.cmds.extend(save.map(Cmd::Save));
            }
            What::ThemeTile | What::NightTile => {
                let night = acts[i] == What::NightTile;
                let k = k - usize::from(night);
                let families = cinder_ui::look::families(&self.snap.looks.themes);
                match families.get(k) {
                    Some(f) if f.len() > 1 => {
                        (self.sheet, self.pick_scroll) = (Some(Sheet::Family(k.min(255) as u8)), 0);
                    }
                    Some(f) => self.tap_theme(f[0], night),
                    None => {
                        let i = (k - families.len()).min(255) as u8;
                        self.pick_scroll = 0;
                        self.sheet = Some(Sheet::Refused(i));
                    }
                }
            }
            What::AccentTile => self.try_accent(k),
            What::Accent if k == cinder_ui::theme::Accent::COUNT => {
                self.open_settings(Group::Accent)
            }
            What::ColourTile => {
                if let Some(id) = prefs::colour_of(&self.snap, k) {
                    self.cmds
                        .extend(settings::set("v5_colours", &id).map(Cmd::Save));
                }
            }
            What::OpenSound => self.go(Screen::Sound(crate::sound::Page::Main)),
            What::Start => self.go(Screen::NowPlaying),
            What::Size => self.sheet = Some(Sheet::Size),
            What::VizStyle => self.open_viz_sheet(),
            What::Slots => self.sheet = Some(Sheet::Tool(k as u8)),
            // Storage by hand: the same screen and act the sheet's row gives.
            What::Do(crate::usb::ACT_ENTER, _) => return self.enter_usb_storage(),
            // An install cannot be taken back either: the first tap asks.
            What::Update
                if crate::updates::asks() && (self.asking != Some(i) || self.sure.is_none()) =>
            {
                (self.asking, self.sure) = (Some(i), Some(Instant::now()));
            }
            What::Update => {
                (self.asking, self.sure) = (None, None);
                match crate::updates::press() {
                    crate::updates::Press::Say(words) => self.say(words),
                    crate::updates::Press::Act(act) => return act,
                    crate::updates::Press::Nothing => {}
                }
            }
            // It cannot be taken back, so it asks: the second tap does it.
            What::Do(_, true) if self.asking != Some(i) || self.sure.is_none() => {
                (self.asking, self.sure) = (Some(i), Some(Instant::now()));
            }
            what => {
                (self.asking, self.sure) = (None, None);
                let (saves, act) = prefs::choose(what, k, &self.snap);
                self.cmds.extend(saves.into_iter().map(Cmd::Save));
                if matches!(what, What::Do(prefs::ACT_RESCAN, _)) {
                    // The shell scans in rounds and the page counts up by itself.
                    self.say(cinder_ui::i18n::text("Looking for new music"));
                }
                if matches!(what, What::Do(prefs::ACT_SETTINGS_RESET, _)) {
                    self.say(cinder_ui::i18n::text("Settings reset"));
                }
                return act;
            }
        }
        ACT_NONE
    }

    pub(super) fn tap_size(&mut self, y: i32) {
        match sheet5::sort_hit(self.size, 2, false, 240, y) {
            SheetHit::Item(i) => {
                let word = ["big", "huge"][i.min(1)];
                self.cmds
                    .extend(settings::set("v5_size", word).map(Cmd::Save));
            }
            SheetHit::Close => self.sheet = None,
            SheetHit::Panel => {}
        }
    }

    /// The Hold switch. Off goes to Now Playing, as v0.4.
    pub fn set_hold(&mut self, held: bool) {
        if held != self.locked {
            self.locked = held;
            self.sheet = None;
            self.go(Screen::NowPlaying);
            (self.scrub, self.dirty) = (None, true);
        }
    }

    /// Power was held: its menu, unless Hold is on or it is up already.
    pub fn power_held(&mut self) -> bool {
        let opens = !self.locked && !self.power_menu();
        if opens {
            self.sheet = Some(Sheet::Power);
            self.dirty = true;
        }
        opens
    }

    pub fn power_menu(&self) -> bool {
        self.sheet == Some(Sheet::Power)
    }

    /// A pull from the top edge is the panel's: on by default in v0.5 (owner, 11-30). Taken even
    /// with the panel off, so the pull can say where to turn it on.
    pub fn pull_begin(&self, y: i32) -> bool {
        // Not over USB storage: the computer has the drives, and the panel leads elsewhere.
        y < cinder_ui::chrome::STATUS_H
            && self.sheet.is_none()
            && !self.locked
            && self.screen != Screen::Usb
    }

    pub fn pull_open(&mut self) -> bool {
        if !self.pull_begin(0) {
            return false;
        }
        if settings::flag("v5_quick", true) {
            self.sheet = Some(Sheet::Quick);
            self.dirty = true;
        } else {
            self.say(cinder_ui::i18n::text(
                "The pull-down panel is off: Settings ▸ Controls",
            ));
        }
        true
    }

    pub(super) fn tap_rows(&mut self, sheet: Sheet, x: i32, y: i32) -> i32 {
        let (rows, acts) = prefs::rows(group_of(sheet), &self.snap, None);
        let l = set5::lay_tight(&self.fonts, &self.theme, self.size, &rows);
        let (i, k) = match sheet5::rows_hit(&rows, &l, x, y) {
            None => {
                self.sheet = None;
                return ACT_NONE;
            }
            Some(Some(SetHit::Row(i))) => (i, 0),
            Some(Some(SetHit::Opt(i, k))) => (i, k),
            Some(_) => return ACT_NONE,
        };
        // Bluetooth and Wi-Fi: the words open the page, the switch switches.
        if let (set5::Kind::Door(_), Some(Some(SetHit::Opt(..)))) =
            (&rows[i].kind, sheet5::rows_hit(&rows, &l, x, y))
        {
            self.sheet = None;
            return match acts[i] {
                What::WifiSwitch => self.open_wifi(crate::wifi::Page::Main),
                _ => self.open_bt(crate::bt::Page::Main),
            };
        }
        let (saves, act) = prefs::choose(acts[i], k, &self.snap);
        self.cmds.extend(saves.into_iter().map(Cmd::Save));
        if acts[i] == What::UseCinder {
            self.trial.at = None;
            self.say(cinder_ui::i18n::text("Cinder’s theme is on"));
        }
        if sheet == Sheet::Power {
            self.sheet = None;
        }
        act
    }
}
