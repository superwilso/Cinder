//! What both apps work out from the Library's lists: the Songs and Albums orders, the A-Z rail's
//! letters, and the counts and lengths written under them. No drawing.

use crate::collate;
use crate::model::Library;

pub const AZ_LETTERS: &[u8] = b"#ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// The rail letter of `s` when it is the field `key` names: artist names skip a leading "The"
/// exactly when the Library sorts them that way (`Library::ignore_the`); everything else is
/// [`library::az_bucket`](crate::library::az_bucket). The one place the rail asks, so its letters
/// and the list's order cannot disagree.
pub fn az_letter(lib: &Library, key: AzKey, s: &str) -> u8 {
    match key {
        AzKey::Artist => collate::artist_initial(s, lib.ignore_the),
        AzKey::Title | AzKey::AlbumName => collate::initial(s),
    }
}

/// Which field the A–Z rail indexes for a tab under its ACTIVE ordering — or `None` when that
/// ordering is not alphabetical at all, in which case the rail is hidden.
///
/// The rail used to bucket Songs by TITLE whatever the SORT chip said, so with any other sort
/// selected it was wrong twice over: it lit the wrong letters, and it jumped to a position in
/// `lib.songs` (DB order) instead of a visual rank. Under LENGTH / ADDED / ALBUM / YEAR there is no
/// letter ordering to index at all — "M" would land at whatever scroll offset the first M-titled
/// song happens to occupy — so showing the rail there is worse than not showing it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AzKey {
    Title,
    Artist,
    AlbumName,
}

/// Display order (indices into `lib.albums_flat()`) for the Albums ORDER chip. Sort 0 keeps the
/// artist-then-name order `albums_flat()` already has; 1-3 are flat re-orders. Ties break on name.
pub fn album_display_order(lib: &Library, sort: usize) -> Vec<usize> {
    let flat = lib.albums_flat();
    // An album survives the filter if ANY of its tracks does. An album whose track list has not
    // been resolved is kept rather than hidden: `track_list` is allowed to be empty (see AlbumRow),
    // and silently dropping those would make the filter look like it had eaten half the library.
    let mut order: Vec<usize> = (0..flat.len())
        .filter(|i| {
            lib.filter_genre.is_none()
                || flat[*i].track_list.is_empty()
                || flat[*i].track_list.iter().any(|t| lib.passes(t))
        })
        .collect();
    let year = |i: usize| flat[i].year.trim().parse::<i32>().unwrap_or(0);
    // Precomputed ranks when the library has them (it always does on the device — see
    // `Library::prepare_order`); the folding comparator otherwise. Same order either way.
    let ranks = lib.ranks();
    let by_name = |a: usize, b: usize| match ranks {
        Some(r) => r.album_name(a).cmp(&r.album_name(b)),
        None => collate::cmp(&flat[a].name, &flat[b].name),
    };
    match sort {
        1 => order.sort_by(|&a, &b| by_name(a, b)),
        2 => order.sort_by(|&a, &b| {
            flat[b]
                .added
                .cmp(&flat[a].added)
                .then_with(|| by_name(a, b))
        }),
        3 => order.sort_by(|&a, &b| year(b).cmp(&year(a)).then_with(|| by_name(a, b))),
        _ => {} // 0 = ARTIST: albums_flat() is already artist-then-name
    }
    order
}

/// An album's name as shown: the files with no album in their tags are one with no name.
pub fn album_shown(name: &str) -> &str {
    match name.trim() {
        "" => crate::i18n::text("Unknown album"),
        _ => name,
    }
}

/// The same for an artist.
pub fn artist_shown(name: &str) -> &str {
    match name.trim() {
        "" => crate::i18n::text("Unknown artist"),
        _ => name,
    }
}

/// 1842 -> "1,842".
pub fn group_thousands(n: usize) -> String {
    let s = n.to_string();
    let b = s.as_bytes();
    let mut out = String::new();
    for (i, ch) in b.iter().enumerate() {
        if i > 0 && (b.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(*ch as char);
    }
    out
}

/// The Songs tab's DRAW order (indices into `lib.songs`) for the given sort chip. Shared by
/// `render()` and every selection path (tap + button Select), so the row you act on is always
/// the row that was drawn — indexing `lib.songs` directly with a visual rank selects the wrong
/// song whenever the sort differs from DB order. Secondary key = title, so ties are stable.
pub fn song_order(lib: &Library, sort: usize) -> Vec<usize> {
    let s = &lib.songs;
    // FILTER FIRST, then sort. The returned values stay ABSOLUTE indices into `lib.songs`, so
    // `song_at` and every other consumer keeps working unchanged — only the set shrinks. This is
    // the one place the visible Songs list is defined, which is why the filter belongs here rather
    // than at each call site.
    let mut order: Vec<usize> = (0..s.len()).filter(|i| lib.passes(&s[*i])).collect();
    // The Library's collation, not `str::cmp`: byte order sorted every lowercase or accented name
    // below "Z" (127 titles on the reference library, 2026-09-15). This runs every frame the Songs
    // tab is drawn, so it compares the ranks `Library::prepare_order` computed once; the folding
    // comparator is the fallback for a library that has none, and gives the same order.
    let ranks = lib.ranks();
    let by_title = |a: usize, b: usize| match ranks {
        Some(r) => r.title(a).cmp(&r.title(b)),
        None => collate::cmp(&s[a].title, &s[b].title),
    };
    let by_artist = |a: usize, b: usize| match ranks {
        Some(r) => r.artist(a).cmp(&r.artist(b)),
        None => collate::cmp_artist(&s[a].artist, &s[b].artist, lib.ignore_the),
    };
    match sort {
        0 => order.sort_by(|&a, &b| by_title(a, b)),
        1 => order.sort_by(|&a, &b| by_artist(a, b).then_with(|| by_title(a, b))),
        2 => order.sort_by(|&a, &b| by_artist(b, a).then_with(|| by_title(a, b))),
        3 => order.sort_by(|&a, &b| {
            dur_secs(&s[a].dur)
                .unwrap_or(0)
                .cmp(&dur_secs(&s[b].dur).unwrap_or(0))
                .then_with(|| by_title(a, b))
        }),
        // Recently added: newest addedtime first.
        4 => order.sort_by(|&a, &b| s[b].added.cmp(&s[a].added).then_with(|| by_title(a, b))),
        // Album order: album, then disc/track within it.
        5 => order.sort_by(|&a, &b| {
            (s[a].album_id, s[a].disc, s[a].track).cmp(&(s[b].album_id, s[b].disc, s[b].track))
        }),
        // Release year: newest first (0 = unresolved years sink to the bottom).
        6 => order.sort_by(|&a, &b| s[b].year.cmp(&s[a].year).then_with(|| by_title(a, b))),
        _ => {}
    }
    order
}

/// "1 album" / "3 albums", in the UI's language.
pub fn n_albums(n: u32) -> String {
    if n == 1 {
        crate::ui_format!("{} album", n)
    } else {
        crate::ui_format!("{} albums", n)
    }
}

/// "1 artist" / "3 artists".
pub fn n_artists(n: u32) -> String {
    if n == 1 {
        crate::ui_format!("{} artist", n)
    } else {
        crate::ui_format!("{} artists", n)
    }
}

/// A row's length in seconds: "3:05", "1:02:03", or a remaining time's "-2:31". `None` for an
/// empty or malformed length — an unknown, not a zero.
pub fn dur_secs(d: &str) -> Option<u32> {
    let d = d.trim().trim_start_matches('-');
    if d.is_empty() {
        return None;
    }
    d.split(':').try_fold(0u32, |acc, p| {
        Some(acc * 60 + p.trim().parse::<u32>().ok()?)
    })
}

/// The sum of some lengths, or `None` if any one is unknown: a total that quietly skips a track
/// is a wrong number, and nothing is better than a wrong number.
pub fn total_secs<'a>(durs: impl IntoIterator<Item = &'a str>) -> Option<u32> {
    durs.into_iter()
        .try_fold(0u32, |acc, d| Some(acc + dur_secs(d)?))
}

/// "48 min" / "1 h 12 min", to the nearest minute, in the UI's language.
pub fn fmt_total(secs: u32) -> String {
    let m = ((secs + 30) / 60).max(1);
    if m < 60 {
        crate::ui_format!("{} min", m)
    } else {
        crate::ui_format!("{} h {} min", m / 60, m % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::tests::{album, song};
    use crate::library::{ALBUM_SORTS, SORTS};
    use crate::model::ArtistGroup;

    /// The reported bug (2026-09-15): byte order sorted every lowercase or accented name below "Z",
    /// so on the device library `alt‐J`, `bôa` and `the north` sat under `Zola Jesus` while the rail
    /// filed them under A, B and N. Titles and artists both sort in the one collation now; a title
    /// keeps its "The", an artist loses it only with the setting; and under either setting the rail
    /// letters never go backwards down the list.
    #[test]
    fn names_sort_case_and_accent_blind_and_the_rail_agrees() {
        let mut l = Library {
            songs: vec![
                song("zebra", "widowdusk", "1:00", 1),
                song("Apple", "The North", "1:00", 2),
                song("bôa", "alt‐J", "1:00", 3),
                song("The Beatles Song", "The Beatles", "1:00", 4),
                song("Édith", "bôa", "1:00", 5),
            ],
            ..Default::default()
        };
        let field = |l: &Library, sort: usize| -> Vec<String> {
            song_order(l, sort)
                .iter()
                .map(|&i| {
                    if sort == 0 {
                        l.songs[i].title.clone()
                    } else {
                        l.songs[i].artist.clone()
                    }
                })
                .collect()
        };
        assert_eq!(
            field(&l, 0),
            ["Apple", "bôa", "Édith", "The Beatles Song", "zebra"]
        );
        assert_eq!(
            field(&l, 1),
            ["alt‐J", "bôa", "The Beatles", "The North", "widowdusk"]
        );

        l.ignore_the = true;
        assert_eq!(
            field(&l, 0),
            ["Apple", "bôa", "Édith", "The Beatles Song", "zebra"],
            "titles keep The"
        );
        assert_eq!(
            field(&l, 1),
            ["alt‐J", "The Beatles", "bôa", "The North", "widowdusk"]
        );

        for ignore in [false, true] {
            l.ignore_the = ignore;
            for (sort, key) in [(0, AzKey::Title), (1, AzKey::Artist)] {
                let letters: Vec<u8> = field(&l, sort)
                    .iter()
                    .map(|s| az_letter(&l, key, s))
                    .collect();
                assert!(
                    letters.windows(2).all(|w| w[0] <= w[1]),
                    "ignore_the={ignore} sort {sort}: rail letters {letters:?}"
                );
            }
        }
    }

    /// The precomputed ranks must give EXACTLY the comparator's order — every song sort, every
    /// album sort, both settings — including identical names, which is where dense ranks and a
    /// stable sort have to agree about ties.
    #[test]
    fn ranked_orders_match_the_comparator() {
        let mk = || Library {
            songs: vec![
                song("zebra", "widowdusk", "3:00", 1),
                song("Apple", "The North", "1:00", 2),
                song("apple", "alt‐J", "2:00", 3),
                song("The Beatles Song", "The Beatles", "1:00", 4),
                song("Édith", "bôa", "4:00", 5),
                song("Apple", "The North", "1:00", 6),
                song("édith", "Bôa", "4:00", 7),
            ],
            album_groups: vec![
                ArtistGroup {
                    artist: "Two".into(),
                    albums: vec![album("b1", "Two", 4), album("The End", "Two", 1)],
                },
                ArtistGroup {
                    artist: "One".into(),
                    albums: vec![album("A1", "One", 3), album("a1", "One", 2)],
                },
            ],
            ..Default::default()
        };
        for ignore in [false, true] {
            let mut plain = mk();
            plain.ignore_the = ignore;
            let mut ranked = plain.clone();
            ranked.prepare_order();
            // Same artist-group order on both sides, so album indices mean the same albums.
            plain.sort_artists();
            assert!(plain.ranks().is_none() && ranked.ranks().is_some());
            for sort in 0..SORTS.len() {
                assert_eq!(
                    song_order(&plain, sort),
                    song_order(&ranked, sort),
                    "ignore_the={ignore} song sort {sort}"
                );
            }
            for sort in 0..ALBUM_SORTS.len() {
                assert_eq!(
                    album_display_order(&plain, sort),
                    album_display_order(&ranked, sort),
                    "ignore_the={ignore} album sort {sort}"
                );
            }
            // A library changed after its ranks were built must not use them.
            ranked.songs.push(song("new", "new", "1:00", 99));
            assert!(ranked.ranks().is_none(), "stale ranks are ignored");
        }
    }
}
