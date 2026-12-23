//! Play for…: a random list that lasts as near a chosen time as it can without passing it. Whole
//! songs only, and songs kept together (`glue.rs`) go in together, in order, or not at all.

use crate::backend::Snapshot;
use crate::glue;
use crate::queue::MAX;
use crate::shelf::Place;
use cinder_ui::shuffle::Rng;
use cinder_ui::song_lists::dur_secs;
use cinder_ui::views::{Played, SavedView};
use std::collections::{HashMap, HashSet};

/// What the list is picked from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum From {
    /// An album, artist or playlist, or the list that is playing: its name, the place it came
    /// from (for the songs kept together there) and its songs.
    List(String, Option<Place>, Vec<i64>),
    Library,
    /// Use the same full ranking as Places, independent of queue edits.
    Mood(cinder_core::moods::Mood),
    /// Played once, but not for three months (`Played::NotLately`).
    Forgotten,
    Unplayed,
}

impl From {
    /// Its songs. Audiobooks are never among the library's songs (`Library::books`).
    pub fn ids(&self, s: &Snapshot, now: i64) -> Vec<i64> {
        let rule = |played| {
            let v = SavedView {
                played,
                ..Default::default()
            };
            crate::smart::tracks(s, &v, now)
        };
        match self {
            // A book can be what is playing; its chapters are not songs.
            From::List(_, _, ids) => ids
                .iter()
                .copied()
                .filter(|id| s.song(*id).is_some())
                .collect(),
            From::Mood(mood) => crate::moods::Mix::Ranked(*mood).ids(s),
            From::Library => s.library.songs.iter().map(|t| t.object_id).collect(),
            From::Forgotten => rule(Played::NotLately),
            From::Unplayed => rule(Played::Never),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mix {
    pub ids: Vec<i64>,
    pub secs: u32,
}

/// With no exact fit, any list within this many seconds of the best one will do: always the best
/// would give a short album the same songs every time.
const SLACK: usize = 30;

/// Why there is no list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nothing {
    /// No songs to pick from.
    Empty,
    /// None of them has a known length.
    NoLengths,
}

/// A chosen time in words: "45 min", "60 min", "2 h", "1 h 5 min".
pub fn words(mins: u32) -> String {
    match (mins / 60, mins % 60) {
        (h, 0) if h > 1 => cinder_ui::ui_format!("{} h", h),
        (h, m) if h > 0 && m > 0 => cinder_ui::ui_format!("{} h {} min", h, m),
        _ => cinder_ui::ui_format!("{} min", mins),
    }
}

/// A song's length in seconds; None when the library does not know it.
pub fn secs_of(s: &Snapshot, id: i64) -> Option<u32> {
    dur_secs(&s.song(id)?.dur)
}

/// Pick from `ids` at random, `limit` seconds at most and [`MAX`] songs at most. `pairs` are the
/// joins that hold (`glue::holding`). When every song, or run of kept songs, is longer than the
/// limit the shortest one comes back (`secs > limit` says so): the page shows the closest.
///
/// The songs are shuffled, and the first [`MAX`] of them searched for the set that comes nearest
/// the limit: `by[t]` is the first of them to bring a total of `t` seconds within reach, so every
/// step back from the best total lands on an earlier one and none is used twice.
// ponytail: seconds, as the library has them. Its lengths are cut to the second, so a long list
// can run a few seconds over; use the index's milliseconds if anyone minds.
pub fn pick(
    ids: &[i64],
    secs: impl Fn(i64) -> Option<u32>,
    pairs: &HashMap<i64, i64>,
    limit: u32,
    rng: &mut Rng,
) -> Result<Mix, Nothing> {
    if ids.is_empty() {
        return Err(Nothing::Empty);
    }
    let mut seen = HashSet::new();
    let ids: Vec<i64> = ids.iter().copied().filter(|id| seen.insert(*id)).collect();
    let mut units: Vec<(Vec<i64>, u32)> = Vec::new();
    let (order, joined) = glue::runs(pairs, &ids);
    let mut run: Vec<i64> = Vec::new();
    for (k, &i) in order.iter().enumerate() {
        run.push(ids[i]);
        if joined.get(k + 1) != Some(&true) {
            let run = std::mem::take(&mut run);
            // One unknown length leaves out the whole run: it cannot be split, or timed.
            let total = run
                .iter()
                .try_fold(0u32, |a, id| a.checked_add(secs(*id).filter(|&d| d > 0)?));
            units.extend(total.map(|t| (run, t)));
        }
    }
    // A run of more than MAX songs cannot be played whole: it counts as no run at all.
    units.retain(|u| u.0.len() <= MAX);
    let Some(shortest) = units.iter().map(|u| u.1).min() else {
        return Err(Nothing::NoLengths);
    };
    if shortest > limit {
        units.retain(|u| u.1 == shortest);
        let (ids, secs) = units.swap_remove(rng.below(units.len()));
        return Ok(Mix { ids, secs });
    }
    units.retain(|u| u.1 <= limit);
    rng.shuffle(&mut units);
    let mut songs = 0;
    units.retain(|u| {
        let fits = songs + u.0.len() <= MAX;
        songs += if fits { u.0.len() } else { 0 };
        fits
    });
    const NONE: u16 = u16::MAX;
    let limit = limit as usize;
    let mut by = vec![NONE; limit + 1];
    let (mut best, mut reach) = (0, 0);
    for (u, (_, d)) in units.iter().enumerate() {
        let d = *d as usize;
        reach = (reach + d).min(limit);
        for t in (d..=reach).rev() {
            if by[t] == NONE && (t == d || by[t - d] != NONE) {
                by[t] = u as u16;
                best = best.max(t);
            }
        }
        if best == limit {
            break;
        }
    }
    if best < limit {
        let near: Vec<usize> = (best.saturating_sub(SLACK).max(1)..=best)
            .filter(|&t| by[t] != NONE)
            .collect();
        best = near[rng.below(near.len())];
    }
    let mut out = Mix {
        ids: Vec::new(),
        secs: best as u32,
    };
    let mut at = best;
    while at > 0 {
        let (run, d) = &units[by[at] as usize];
        // Back to front, and the whole is turned round at the end.
        out.ids.extend(run.iter().rev());
        at -= *d as usize;
    }
    out.ids.reverse();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(
        lens: &[(i64, u32)],
        pairs: &[(i64, i64)],
        limit: u32,
        seed: u64,
    ) -> Result<Mix, Nothing> {
        let len: HashMap<i64, u32> = lens.iter().copied().collect();
        let ids: Vec<i64> = lens.iter().map(|l| l.0).collect();
        let pairs = pairs.iter().copied().collect();
        let of = |id: i64| len.get(&id).copied().filter(|d| *d > 0);
        let r = pick(&ids, of, &pairs, limit, &mut Rng::new(seed));
        if let Ok(m) = &r {
            let sum: u32 = m.ids.iter().map(|id| len[id]).sum();
            let once: HashSet<&i64> = m.ids.iter().collect();
            assert_eq!((sum, once.len()), (m.secs, m.ids.len()), "{m:?}");
            assert!(!m.ids.is_empty() && m.ids.len() <= MAX);
        }
        r
    }

    #[test]
    fn an_exact_fit_is_found_whatever_the_shuffle() {
        // 7 + 11 + 13 = 31 is the only way to it.
        let l = [(1, 700), (2, 1100), (3, 1300), (4, 2900), (5, 2500)];
        for seed in 1..200 {
            let mut m = go(&l, &[], 3100, seed).unwrap();
            m.ids.sort();
            assert_eq!((m.ids, m.secs), (vec![1, 2, 3], 3100));
        }
    }

    #[test]
    fn kept_songs_go_in_together_and_in_order() {
        let l: Vec<(i64, u32)> = (1..=12).map(|i| (i, 200 + i as u32)).collect();
        let mut held = 0;
        for seed in 1..200 {
            let m = go(&l, &[(3, 9), (9, 1)], 1000, seed).unwrap();
            assert!(m.secs <= 1000);
            match m.ids.iter().position(|&i| i == 3) {
                Some(k) => {
                    assert_eq!(m.ids[k..k + 3], [3, 9, 1]);
                    held += 1;
                }
                None => assert!(!m.ids.contains(&9) && !m.ids.contains(&1)),
            }
        }
        assert!(held > 0);
    }

    #[test]
    fn a_run_too_long_or_with_an_unknown_length_is_left_out_whole() {
        let l = [(1, 900), (2, 950), (3, 300), (4, 0), (5, 200)];
        assert_eq!(go(&l, &[(1, 2), (3, 4)], 1800, 1).unwrap().ids, [5]);
        // Both runs too long: the shorter comes back, over the limit, whole.
        let over = go(&l[..2], &[(1, 2)], 1800, 1).unwrap();
        assert_eq!((over.ids, over.secs), (vec![1, 2], 1850));
        let l = [(1, 900), (2, 950), (3, 1000), (4, 1000)];
        let over = go(&l, &[(1, 2), (3, 4)], 1800, 1).unwrap();
        assert_eq!((over.ids, over.secs), (vec![1, 2], 1850));
    }

    #[test]
    fn a_time_reads_as_people_say_it() {
        let said = [5, 60, 65, 120, 180].map(words);
        assert_eq!(said, ["5 min", "60 min", "1 h 5 min", "2 h", "3 h"]);
    }

    #[test]
    fn nothing_says_why() {
        assert_eq!(go(&[], &[], 900, 1), Err(Nothing::Empty));
        assert_eq!(go(&[(1, 0)], &[], 900, 1), Err(Nothing::NoLengths));
        let one = go(&[(1, 1000)], &[], 900, 1).unwrap();
        assert_eq!((one.ids, one.secs), (vec![1], 1000));
        // Equally short: they take turns.
        let l = [(1, 1000), (2, 1000), (3, 1200)];
        let firsts: HashSet<i64> = (1..50)
            .map(|s| go(&l, &[], 900, s).unwrap().ids[0])
            .collect();
        assert_eq!(firsts, HashSet::from([1, 2]));
    }

    #[test]
    fn a_big_library_fills_the_time_and_another_go_is_another_list() {
        let l: Vec<(i64, u32)> = (1..=5000)
            .map(|i| (i, 150 + (i * 37 % 200) as u32))
            .collect();
        for limit in [900, 1800, 3600, 10_800] {
            let (a, b) = (
                go(&l, &[], limit, 1).unwrap(),
                go(&l, &[], limit, 2).unwrap(),
            );
            assert_eq!((a.secs, b.secs), (limit, limit));
            assert_ne!(a.ids, b.ids);
        }
        // Short songs and a long time: the song limit holds.
        let l: Vec<(i64, u32)> = (1..=5000).map(|i| (i, 10)).collect();
        assert!(go(&l, &[], 10_800, 1).unwrap().ids.len() >= MAX - SLACK / 10);
    }
}
