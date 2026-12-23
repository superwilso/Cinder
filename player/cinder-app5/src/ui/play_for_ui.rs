//! The Play for… page (`play_for.rs` picks the songs): the choices stand above the list they make,
//! and nothing plays until Play. The state lives here, not in the page's `Kind`, so Song info or
//! typing a name and Back show the same list. A new list is made only when the page opens, a choice
//! changes, or Mix again; a library change only drops the songs that are gone.

use super::*;
use crate::glue;
use crate::moods::Mix as MoodMix;
use crate::play_for::{self, From as Pool, Mix, Nothing};
use crate::shelf::Place;
use cinder_core::moods::Mood;
use cinder_ui::i18n::text;
use cinder_ui::set5::{self, Row, SetHit};
use cinder_ui::shuffle::Rng;

/// The lengths the chips offer, in minutes; "Other" opens the stepper after them.
const LENGTHS: [u32; 3] = [15, 30, 60];
/// The stepper's ends and step, in minutes.
const LEAST: u32 = 5;
const MOST: u32 = 180;
const STEP: u32 = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Src {
    /// The list the page was opened from, or the one that is playing.
    First,
    Library,
    Forgotten,
    Unplayed,
    Mood(Mood),
}

const POOLS: [Src; 3] = [Src::Library, Src::Forgotten, Src::Unplayed];

/// A list on offer: its name, where it came from, its songs.
type Offer = (String, Option<Place>, Vec<i64>);

/// What a row of the page is, top to bottom.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    Long,
    Step,
    First,
    Pool,
    /// Opens the six moods, and says which is chosen.
    Mood,
    /// Why there is no list.
    Why,
    Total,
    /// The list is longer than was asked.
    Over,
    Actions,
}

pub(super) struct PlayFor {
    pub(super) mins: u32,
    /// The stepper is open.
    other: bool,
    pub(super) first: Option<Offer>,
    pub(super) src: Src,
    pub(super) mix: Result<Mix, Nothing>,
    /// Which mix this is, in unix ms: its Place, so the Shelf tells two lists apart.
    made: i64,
    rev: u64,
}

impl Default for PlayFor {
    fn default() -> Self {
        PlayFor {
            mins: 30,
            other: false,
            first: None,
            src: Src::Library,
            mix: Err(Nothing::Empty),
            made: 0,
            rev: 0,
        }
    }
}

fn clock_nanos() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}

impl PlayFor {
    /// Changes whenever the page's rows or songs do.
    pub(super) fn rev(&self) -> u64 {
        self.rev
    }

    fn limit(&self) -> u32 {
        self.mins * 60
    }

    /// The list the choice names, to pick from.
    fn pool(&self) -> Pool {
        match (&self.first, self.src) {
            (Some((_, Some(Place::Mix(MoodMix::Ranked(m))), _)), Src::First) => Pool::Mood(*m),
            (Some((name, place, ids)), Src::First) => {
                Pool::List(name.clone(), place.clone(), ids.clone())
            }
            (_, Src::Forgotten) => Pool::Forgotten,
            (_, Src::Unplayed) => Pool::Unplayed,
            (_, Src::Mood(m)) => Pool::Mood(m),
            _ => Pool::Library,
        }
    }

    /// The mood picked from the sheet.
    pub(super) fn mood(&self) -> Option<Mood> {
        match self.src {
            Src::Mood(m) => Some(m),
            _ => None,
        }
    }

    fn pool_name(&self) -> String {
        match (&self.first, self.src) {
            (Some(f), Src::First) => f.0.clone(),
            (_, Src::Forgotten) => text("Forgotten").into(),
            (_, Src::Unplayed) => text("Unplayed").into(),
            (_, Src::Mood(m)) => MoodMix::Ranked(m).title().into(),
            _ => text("Library").into(),
        }
    }

    /// The mix's songs that are still in the library, and their time; None when there is no list.
    pub(super) fn shown(&self, s: &Snapshot) -> Option<(Vec<i64>, u32)> {
        let ids = self.mix.as_ref().ok()?.ids.iter().copied();
        let ids: Vec<i64> = ids.filter(|id| s.song(*id).is_some()).collect();
        let secs = ids.iter().filter_map(|id| play_for::secs_of(s, *id)).sum();
        Some((ids, secs)).filter(|l| !l.0.is_empty())
    }

    fn roles(&self, s: &Snapshot, shown: &Option<(Vec<i64>, u32)>) -> Vec<Role> {
        let mut r = vec![Role::Long];
        r.extend(self.other.then_some(Role::Step));
        r.extend(self.first.is_some().then_some(Role::First));
        r.push(Role::Pool);
        r.extend(mood_ui::any(s).then_some(Role::Mood));
        match shown {
            None => r.push(Role::Why),
            Some((_, secs)) => {
                r.push(Role::Total);
                r.extend((*secs > self.limit()).then_some(Role::Over));
                r.push(Role::Actions);
            }
        }
        r
    }

    fn row(&self, role: Role, shown: &Option<(Vec<i64>, u32)>) -> Row {
        let row = |label: &str, sub: String, kind| Row {
            label: label.into(),
            sub,
            kind,
        };
        let pick = |label: &str, words: Vec<String>, sel| {
            row(label, String::new(), set5::Kind::Pick(words, sel))
        };
        let from = text("From");
        match role {
            Role::Long => {
                let mut words: Vec<String> = LENGTHS.iter().map(|m| play_for::words(*m)).collect();
                words.push(text("Other").into());
                let at = LENGTHS.iter().position(|m| *m == self.mins);
                let sel = if self.other { None } else { at };
                pick(text("How long"), words, sel.unwrap_or(LENGTHS.len()))
            }
            Role::Step => row(
                "",
                String::new(),
                set5::Kind::Stepper(play_for::words(self.mins)),
            ),
            Role::First => {
                let name = self.first.iter().map(|f| f.0.clone()).collect();
                pick(
                    from,
                    name,
                    if self.src == Src::First {
                        0
                    } else {
                        usize::MAX
                    },
                )
            }
            Role::Pool => {
                let words = ["Library", "Forgotten", "Unplayed"];
                let words = words.iter().map(|w| text(w).to_string()).collect();
                let sel = POOLS.iter().position(|p| *p == self.src);
                let label = if self.first.is_some() { "" } else { from };
                pick(label, words, sel.unwrap_or(usize::MAX))
            }
            Role::Mood => match self.mood() {
                Some(m) => {
                    let name = MoodMix::Ranked(m).title();
                    pick(
                        "",
                        vec![cinder_ui::ui_format!("Mood: {name}", name = name)],
                        0,
                    )
                }
                None => pick("", vec![text("Mood").into()], usize::MAX),
            },
            Role::Why => {
                let why = match &self.mix {
                    Err(Nothing::NoLengths) => text("None of these songs has a known length."),
                    // Empty until a history is three months old: say so, or it looks broken.
                    _ if self.src == Src::Forgotten => text(
                        "Nothing yet. Songs come here three months after you last played them.",
                    ),
                    _ => text("No songs to pick from."),
                };
                row(why, String::new(), set5::Kind::Note)
            }
            Role::Total => {
                let (ids, secs) = shown.as_ref().map_or((&[][..], 0), |s| (&s.0[..], s.1));
                let time = cinder_core::library::fmt_time(secs as i64 * 1000);
                let (n, name) = (ids.len(), self.pool_name());
                let sub = if n == 1 {
                    cinder_ui::ui_format!("1 song from {name}", name = name)
                } else {
                    cinder_ui::ui_format!("{n} songs from {name}", n = n, name = name)
                };
                row(&time, sub, set5::Kind::Total)
            }
            Role::Over => {
                let n = self.mins;
                let why = cinder_ui::ui_format!(
                    "Nothing here is as short as {n} minutes. This is the closest.",
                    n = n
                );
                row(&why, String::new(), set5::Kind::Note)
            }
            Role::Actions => {
                let words = ["Play", "Mix again", "Save"];
                let words = words.iter().map(|w| text(w).to_string()).collect();
                row("", String::new(), set5::Kind::Actions(words))
            }
        }
    }

    /// The page: the choices over the songs.
    pub(super) fn build(&self, s: &Snapshot) -> Built {
        let shown = self.shown(s);
        let ids = shown.iter().flat_map(|l| l.0.iter().copied());
        let above = self
            .roles(s, &shown)
            .into_iter()
            .map(|r| self.row(r, &shown));
        Built::over(text("Play for…"), above.collect(), ids.collect())
    }
}

impl Ui {
    /// Open the page: from Places, or from a held album, artist or playlist (`held`: its name,
    /// place and songs), which comes first and is chosen.
    pub(super) fn open_play_for(&mut self, held: Option<Offer>) {
        let src = if held.is_some() {
            Src::First
        } else {
            Src::Library
        };
        let first = held.or_else(|| {
            let q = self.q();
            let place = q.src.clone()?;
            // Offer a playing mood in the existing From row. Rerank against
            // the current library even if the queue was shuffled or edited.
            if let Place::Mix(MoodMix::Ranked(m)) = &place {
                return (crate::moods::enabled() && !self.snap.moods.songs(*m).is_empty())
                    .then(|| (place.name(&self.snap), Some(place), Vec::new()));
            }
            let list = matches!(
                place,
                Place::Album(..) | Place::Artist(_) | Place::Playlist(..)
            );
            list.then(|| (place.name(&self.snap), Some(place), q.list.clone()))
        });
        self.play_for = PlayFor {
            first,
            src,
            rev: self.play_for.rev + 1,
            ..Default::default()
        };
        self.mix_again();
        self.go(Screen::Page(Kind::PlayFor));
    }

    /// The list the mix comes from, while this page is open: where its kept songs hold.
    pub(super) fn play_for_list(&self) -> Option<Place> {
        let pf = &self.play_for;
        match (&self.screen, &pf.first, pf.src) {
            (Screen::Page(Kind::PlayFor), Some((_, place, _)), Src::First) => place.clone(),
            _ => None,
        }
    }

    /// What the mix plays as: its own place, so another timed list parks it.
    pub(super) fn play_for_place(&self) -> Place {
        Place::PlayFor {
            made: self.play_for.made,
            mins: self.play_for.mins,
        }
    }

    /// Make a new list from the choices. The queue is not touched.
    fn mix_again(&mut self) {
        let s = self.snap.clone();
        let pf = &mut self.play_for;
        let pool = pf.pool();
        let place = match &pool {
            Pool::List(_, place, _) => place.clone(),
            _ => None,
        };
        let ids = pool.ids(&s, crate::backend::now_unix());
        let playlists: Vec<i64> = match &place {
            Some(Place::Playlist(id, _)) => vec![*id],
            _ => Vec::new(),
        };
        let links = glue_ui::links_for(&s, &playlists);
        let pairs = glue::holding(&links, place.as_ref());
        let now = clock_nanos();
        pf.mix = play_for::pick(
            &ids,
            |id| play_for::secs_of(&s, id),
            &pairs,
            pf.limit(),
            &mut Rng::new(now),
        );
        pf.made = ((now / 1_000_000) as i64).max(pf.made + 1);
        pf.rev += 1;
        self.page_scroll = 0;
        self.dirty = true;
    }

    /// A tap on the choices or on Play, Mix again or Save.
    pub(super) fn tap_play_for(&mut self, hit: SetHit) -> i32 {
        let SetHit::Opt(i, k) = hit else {
            return ACT_NONE;
        };
        let s = self.snap.clone();
        let shown = self.play_for.shown(&s);
        let Some(role) = self.play_for.roles(&s, &shown).get(i).copied() else {
            return ACT_NONE;
        };
        let pf = &mut self.play_for;
        let before = (pf.mins, pf.src);
        match (role, k) {
            (Role::Long, 3) => pf.other = true,
            (Role::Long, k) if k < LENGTHS.len() => {
                (pf.mins, pf.other) = (LENGTHS[k], false);
            }
            (Role::Step, 0) => pf.mins = pf.mins.saturating_sub(STEP).max(LEAST),
            (Role::Step, 1) => pf.mins = (pf.mins + STEP).min(MOST),
            (Role::First, 0) => pf.src = Src::First,
            (Role::Pool, k) if k < POOLS.len() => pf.src = POOLS[k],
            (Role::Mood, 0) => {
                self.sheet = Some(Sheet::PlayForMood);
                self.dirty = true;
                return ACT_NONE;
            }
            (Role::Actions, 0) => {
                let ids = shown.map(|l| l.0).unwrap_or_default();
                return self.play(&ids, 0);
            }
            (Role::Actions, 1) => return self.again(),
            (Role::Actions, 2) => {
                let ids = shown.map(|l| l.0).unwrap_or_default();
                let name = self.play_for_place().name(&s);
                self.name(Naming::New(ids), &name);
                return ACT_NONE;
            }
            _ => return ACT_NONE,
        }
        if before != (pf.mins, pf.src) {
            return self.again();
        }
        // Only the stepper opened.
        pf.rev += 1;
        self.dirty = true;
        ACT_NONE
    }

    /// A tap on the moods over the page: one makes its list, a tap above them changes nothing.
    pub(super) fn tap_play_for_mood(&mut self, y: i32) {
        let i = match sheet5::song_actions_hit(self.size, Mood::ALL.len(), y) {
            SheetHit::Item(i) => i,
            SheetHit::Panel => return,
            SheetHit::Close => return self.sheet = None,
        };
        self.sheet = None;
        let src = Src::Mood(Mood::ALL[i]);
        if self.play_for.src != src {
            self.play_for.src = src;
            self.mix_again();
        }
    }

    fn again(&mut self) -> i32 {
        self.mix_again();
        ACT_NONE
    }
}
