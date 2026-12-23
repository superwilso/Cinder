//! One-off deals never change the owner's Shuffle by, Shuffle or Repeat.
use super::*;
use crate::moods::{Mix, NAMES};
use crate::shelf::Place;
use cinder_core::moods::Mood;
use cinder_ui::shuffle::ShuffleBy;

/// There are moods to pick from.
pub(super) fn any(s: &Snapshot) -> bool {
    crate::moods::enabled() && !s.moods.is_empty()
}

/// Shuffle by ▸ Mood, and Play for… ▸ Mood: one row a mood, the chosen one marked.
pub(super) fn draw(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    title: &str,
    chosen: Option<Mood>,
) {
    let rows: Vec<_> = NAMES
        .iter()
        .zip(pages::MOOD_ICONS)
        .zip(Mood::ALL)
        .map(|((name, g), mood)| {
            let name = cinder_ui::i18n::text(name);
            let row = cinder_ui::kit::Row::new(name).icon(Some(cinder_ui::set5::icon_of(g)));
            let sel = chosen == Some(mood);
            cinder_ui::kit::Row { sel, ..row }
        })
        .collect();
    sheet5::song_actions(c, t, f, size, "", title, &rows);
}

impl Ui {
    fn mood(&self, i: usize) -> Option<Mix> {
        Mood::ALL
            .get(i)
            .filter(|_| any(&self.snap))
            .map(|m| Mix::Ranked(*m))
    }

    /// Places ▸ Moods. With no analysis yet, its settings say how to get one.
    pub(super) fn open_moods(&mut self) {
        self.go(match self.mood(0) {
            Some(_) => Screen::Page(Kind::Moods),
            None => Screen::Settings(Group::Moods),
        });
    }

    /// Tile `i` of the Moods page: its songs, or a shuffle of them at once (Tap a mood).
    pub(super) fn open_mood(&mut self, i: usize) -> i32 {
        let Some(mix) = self.mood(i) else {
            return ACT_NONE;
        };
        if crate::settings::get("v5_mood_tap").as_deref() == Some("shuffle") {
            return self.start_mix(mix, mix.ids(&self.snap));
        }
        self.go(Screen::Page(Kind::Mix(mix)));
        ACT_NONE
    }

    pub(super) fn tap_mood_sheet(&mut self, y: i32) -> i32 {
        let i = match sheet5::song_actions_hit(self.size, NAMES.len(), y) {
            SheetHit::Item(i) => i,
            SheetHit::Panel => return ACT_NONE,
            SheetHit::Close => {
                self.sheet = Some(Sheet::ShuffleBy);
                return ACT_NONE;
            }
        };
        self.sheet = None;
        let Some(mix) = self.mood(i) else {
            self.open_moods();
            return ACT_NONE;
        };
        // Only what the Library's chips let through.
        let scope: std::collections::HashSet<_> = self.selection().into_iter().collect();
        let mut ids = mix.ids(&self.snap);
        ids.retain(|id| scope.contains(id));
        self.start_mix(mix, ids)
    }

    pub(super) fn start_mix(&mut self, mix: Mix, mut ids: Vec<i64>) -> i32 {
        if ids.is_empty() {
            self.say(cinder_ui::i18n::text("No matches in this selection"));
            return ACT_NONE;
        }
        let src = Some(Place::Mix(mix));
        {
            let mut q = self.q();
            let by = std::mem::replace(&mut q.by, ShuffleBy::Songs);
            q.deal_ids(&mut ids, src.as_ref());
            q.by = by;
        }
        self.play_at(src, &ids, 0, &self.snap.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Files;
    use cinder_ui::model::SongRow;
    use std::collections::HashSet;

    fn sample(n: i64) -> Snapshot {
        let mut lib = cinder_ui::Library::sample();
        lib.songs = (1..=n)
            .map(|id| SongRow {
                object_id: id,
                album_id: 1,
                title: format!("Song {id}"),
                artist: "Artist".into(),
                dur: "3:30".into(),
                ..Default::default()
            })
            .collect();
        lib.prepare_order();
        Snapshot {
            files: Arc::new(Files {
                path: (1..=n).map(|i| (i, format!("/music/{i}"))).collect(),
                song: crate::backend::rows_of(&lib),
                ..Default::default()
            }),
            library: Arc::new(lib),
            ..Default::default()
        }
    }

    #[test]
    fn one_off_deal_keeps_every_track_and_playback_options() {
        let _guard = crate::settings::fresh();
        let mut ui = Ui::new(None, Default::default());
        ui.snap = Arc::new(sample(515));
        {
            let mut q = ui.q();
            q.by = ShuffleBy::Albums;
            q.shuffle = true;
            q.repeat = 1;
        }
        let mix = Mix::Ranked(Mood::Calm);
        ui.start_mix(mix, (1..=515).collect());
        let q = ui.q();
        assert_eq!(q.list.len(), 515);
        assert_eq!(
            q.list.iter().copied().collect::<HashSet<_>>(),
            (1..=515).collect()
        );
        assert_eq!((q.shuffle, q.by, q.repeat), (true, ShuffleBy::Albums, 1));
        assert!(q.unshuffled().is_none());
        assert_eq!(Place::parse(&mix.encode()), Some(Place::Mix(mix)));
    }

    #[test]
    fn without_analysis_the_settings_explain_how_to_get_it() {
        let _guard = crate::settings::fresh();
        let mut ui = Ui::new(None, Default::default());
        ui.open_moods();
        assert!(matches!(ui.screen, Screen::Settings(Group::Moods)));
        assert!(ui.q().list.is_empty());
        let _ = crate::settings::set("v5_moods", "0");
        assert!(!places_list().iter().any(|p| p.2 == Go::Moods));
        assert_eq!(item_ui::shuffle_options().len(), 4);
    }

    // Optional private smoke test with Flint's simulated two-drive transfer.
    #[test]
    fn flint_trial() {
        let Some(dir) = std::env::var_os("CINDER_MOOD_TRIAL") else {
            return;
        };
        let dir = std::path::Path::new(&dir);
        let _guard = crate::settings::fresh();
        let data = cinder_core::moods::transfer::Library::load(
            &dir.join("test-drive"),
            &dir.join("test-sd"),
            |_, p, _| p.strip_suffix(".flac")?.parse().ok(),
        )
        .unwrap();
        let mut snap = sample(data.len() as i64);
        snap.moods = Arc::new(data);
        crate::moods::query(&mut snap, 1);
        let snap = Arc::new(snap);
        for size in [Size::Big, Size::Huge] {
            let mut u = Ui::new(None, Default::default());
            u.prefs_rev = None;
            u.size = size;
            u.draw(&snap);
            u.open_moods();
            let save = |u: &mut Ui, name: &str| {
                u.draw(&snap);
                let rgb: Vec<_> = u
                    .canvas
                    .buf
                    .iter()
                    .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
                    .collect();
                std::fs::write(dir.join(format!("{size:?}-{name}.rgb")), rgb).unwrap();
            };
            assert_eq!(u.screen, Screen::Page(Kind::Moods));
            save(&mut u, "tiles");
            // The row under the tiles is the settings; Back comes back to them.
            let gear = u.page.items.len() - 1;
            let y = (0..800).find(|&y| u.page_hit(240, y) == Some(PageHit::Item(gear)));
            u.tap(240, y.expect("Mood settings"));
            assert_eq!(u.screen, Screen::Settings(Group::Moods));
            u.input(BTN_BACK);
            u.draw(&snap);
            // Shuffle by ▸ Mood: a row a mood; Close goes back a step.
            u.sheet = Some(Sheet::Moods);
            save(&mut u, "sheet");
            u.tap(240, 780);
            assert_eq!(u.sheet, Some(Sheet::ShuffleBy));
            u.sheet = None;
            u.tap(100, 165);
            save(&mut u, "list");
            assert_eq!(u.page.songs, snap.moods.songs(Mood::Calm));
            assert_eq!(
                u.page.acts,
                [Do::Play, Do::Shuffle, Do::Next, Do::Later, Do::SaveMix]
            );
            u.go(Screen::Page(Kind::Info(1)));
            save(&mut u, "info");
            assert!(matches!(u.page.items.first(), Some(Item::Link(..))));
            u.go(Screen::Page(Kind::Mix(Mix::Similar(1))));
            save(&mut u, "related");
            assert_eq!(u.page.songs.len(), 10);
            assert!(!u.page.songs.contains(&1));
            // The page, a mood and a song's likenesses are each pinned, and come back.
            for to in [
                Kind::Moods,
                Kind::Mix(Mix::Ranked(Mood::Calm)),
                Kind::Mix(Mix::Similar(1)),
            ] {
                u.go(Screen::Page(to.clone()));
                let pin = u.here().unwrap();
                u.go(Screen::NowPlaying);
                u.open_place(pin);
                assert_eq!(u.screen, Screen::Page(to));
            }
            u.go(Screen::Settings(Group::Moods));
            save(&mut u, "settings");
            let mix = Mix::Ranked(Mood::Calm);
            u.start_mix(mix, mix.ids(&snap));
            let before = u.q().list.clone();
            u.open_play_for(None);
            assert_eq!(u.play_for.first.as_ref().unwrap().0, mix.title());
            // Pick the offered From row. No change to playback until Play.
            u.tap_play_for(cinder_ui::set5::SetHit::Opt(1, 0));
            let (songs, seconds) = u.play_for.shown(&snap).unwrap();
            assert!(seconds <= 30 * 60);
            assert!(songs
                .iter()
                .all(|id| snap.moods.songs(Mood::Calm).contains(id)));
            assert_eq!(before, u.q().list);
        }
    }
}
