//! One-off deals never change the owner's Shuffle by, Shuffle or Repeat.
use super::*;
use crate::moods::{Mix, NAMES};
use crate::shelf::Place;
use cinder_core::moods::Mood;
use cinder_ui::{icons as i, shuffle::ShuffleBy};

pub(super) fn draw(c: &mut Canvas, t: &Theme, f: &FontSet, s: &Snapshot, quick: bool) {
    let icons: [sheet5::Icon; 6] = [i::waves, i::crosshair, i::heart, i::bolt, i::rain, i::note];
    let count = cinder_ui::lib5::n_songs(s.moods.songs(Mood::Calm).len());
    let mut tiles: Vec<_> = NAMES
        .iter()
        .zip(icons)
        .map(|(&name, icon)| Tile {
            name,
            // A quick shuffle can be filtered to a subset of the full ranking.
            sub: if quick { "" } else { &count },
            icon: Some(icon),
        })
        .collect();
    tiles.push(Tile {
        name: "Mood settings",
        sub: "",
        icon: Some(i::settings),
    });
    sheet5::moods(c, t, f, &tiles, quick);
}

impl Ui {
    pub(super) fn open_moods(&mut self, quick: bool) {
        if self.snap.moods.is_empty() || !crate::moods::enabled() {
            self.go(Screen::Settings(Group::Moods));
            self.sheet = None;
        } else {
            self.sheet = Some(Sheet::Moods(quick))
        }
    }

    pub(super) fn tap_moods(&mut self, quick: bool, x: i32, y: i32) -> i32 {
        let i = match sheet5::moods_hit(x, y) {
            SheetHit::Item(i) => i,
            SheetHit::Panel => return ACT_NONE,
            SheetHit::Close => {
                self.sheet = Some(if quick {
                    Sheet::ShuffleBy
                } else {
                    Sheet::Places
                });
                return ACT_NONE;
            }
        };
        if let Some(&m) = Mood::ALL
            .get(i)
            .filter(|_| crate::moods::enabled() && !self.snap.moods.is_empty())
        {
            let mix = Mix::Ranked(m);
            if quick || crate::settings::get("v5_mood_tap").as_deref() == Some("shuffle") {
                let mut ids = mix.ids(&self.snap);
                if quick {
                    let scope: std::collections::HashSet<_> =
                        self.selection().into_iter().collect();
                    ids.retain(|id| scope.contains(id));
                }
                self.sheet = None;
                return self.start_mix(mix, ids);
            }
            self.go(Screen::Page(Kind::Mix(mix)));
        } else {
            self.go(Screen::Settings(Group::Moods));
        }
        self.sheet = None;
        ACT_NONE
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
        ui.open_moods(false);
        assert!(matches!(ui.screen, Screen::Settings(Group::Moods)));
        assert!(ui.q().list.is_empty());
        let _ = crate::settings::set("v5_moods", "0");
        assert!(!places_list().iter().any(|p| p.0 == "Moods"));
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
            u.open_moods(false);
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
            save(&mut u, "tiles");
            u.tap(100, 165);
            save(&mut u, "list");
            assert_eq!(u.page.songs, snap.moods.songs(Mood::Calm));
            assert_eq!(u.page.acts, [Do::Play, Do::Shuffle, Do::AddUp, Do::SaveMix]);
            u.go(Screen::Page(Kind::Info(1)));
            save(&mut u, "info");
            assert!(matches!(u.page.items.first(), Some(Item::Related)));
            u.go(Screen::Page(Kind::Mix(Mix::Similar(1))));
            save(&mut u, "related");
            assert_eq!(u.page.songs.len(), 10);
            assert!(!u.page.songs.contains(&1));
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
