//! What v0.5's Search finds, and in what order: the closest names first, not the alphabet's.
//!
//! The best few of each kind come first, the kind with the closest name on top, then the rest of
//! each: two letters must not put forty artists above the song. A song counts by its title, then
//! its artist, then its album.

use crate::model::Library;
use crate::search::Hit;

/// The most of each kind before the rest of it: artists, albums, songs.
const BEST: [usize; 3] = [3, 3, 8];

/// `s` in small letters, in `buf`: a search reads three names a song, and a new string for each
/// was most of what a key typed cost.
fn lower<'a>(s: &str, buf: &'a mut String) -> &'a str {
    buf.clear();
    if s.is_ascii() {
        buf.push_str(s);
        buf.make_ascii_lowercase();
    } else {
        buf.push_str(&s.to_lowercase());
    }
    buf
}

/// How close `name` (in small letters) is to what was typed (`q`, the same): 0 the same, 1 starts
/// with it, 2 a word does, 3 has it inside a word. "The" counts only when it was typed.
fn close(name: &str, q: &str) -> Option<u32> {
    let mut n = name;
    if !q.starts_with("the ") {
        n = n.strip_prefix("the ").unwrap_or(n);
    }
    let Some(at) = n.find(q) else {
        return name.starts_with(q).then_some(3); // "the" itself, typed as far as "th"
    };
    let word = |at: usize| {
        !n[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    };
    Some(match at {
        _ if n == q => 0,
        0 => 1,
        _ if n.match_indices(q).any(|(at, _)| word(at)) => 2,
        _ => 3,
    })
}

/// Lower is closer: (which field and how, the name's length where the name itself matched).
type Score = (u32, usize);

fn named(name: &str, q: &str, buf: &mut String) -> Option<Score> {
    Some((2 * close(lower(name, buf), q)?, name.chars().count()))
}

fn song(title: &str, artist: &str, album: &str, q: &str, buf: &mut [String; 3]) -> Option<Score> {
    let [t, a, l] = buf;
    let (t, a, l) = (lower(title, t), lower(artist, a), lower(album, l));
    let by = |s: &str, after: u32| close(s, q).map(|r| (2 * r + after, 0));
    let own = close(t, q).map(|r| (2 * r, title.chars().count()));
    let best = [own, by(a, 3), by(l, 7)];
    best.into_iter().flatten().min().or_else(|| {
        // "stevie lately": every word is somewhere in the song.
        let all = q.contains(' ')
            && q.split_whitespace()
                .all(|w| t.contains(w) || a.contains(w) || l.contains(w));
        all.then_some((14, 0))
    })
}

/// The results for `q`, closest first.
pub fn results(lib: &Library, q: &str) -> Vec<Hit> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut buf: [String; 3] = Default::default();
    let artists = (lib.artists.iter().enumerate())
        .filter_map(|(i, a)| Some((named(&a.name, &q, &mut buf[0])?, Hit::Artist(i))))
        .collect();
    let albums = (lib.albums_flat().into_iter().enumerate())
        .filter_map(|(i, a)| Some((named(&a.name, &q, &mut buf[0])?, Hit::Album(i))))
        .collect();
    let songs = (lib.songs.iter().enumerate())
        .filter_map(|(i, s)| {
            Some((
                song(&s.title, &s.artist, &s.art, &q, &mut buf)?,
                Hit::Song(i),
            ))
        })
        .collect();
    let mut kinds: [Vec<(Score, Hit)>; 3] = [artists, albums, songs];
    for k in &mut kinds {
        k.sort_by_key(|h| h.0); // stable: equals stay in the library's order
    }
    let mut order = [0, 1, 2];
    order.sort_by_key(|&k| kinds[k].first().map_or(u32::MAX, |h| h.0 .0));
    let cut = |k: usize| BEST[k].min(kinds[k].len());
    let best = order.iter().flat_map(|&k| &kinds[k][..cut(k)]);
    let rest = order.iter().flat_map(|&k| &kinds[k][cut(k)..]);
    best.chain(rest).map(|h| h.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_name_comes_first() {
        let close = |name: &str, q| close(&name.to_lowercase(), q);
        let of = |name| close(name, "la").unwrap_or(9);
        let names = ["La", "Lately", "Oh La La", "Black", "Sun"];
        assert_eq!(names.map(of), [0, 1, 2, 3, 9]);
        assert_eq!(
            close("The La's", "la"),
            Some(1),
            "The is not what was meant"
        );
        assert_eq!(close("The The", "the the"), Some(0));
        assert_eq!(close("The Beatles", "the b"), Some(1));
        assert!(close("The Beatles", "th").is_some());
    }

    #[test]
    fn a_title_beats_an_artist_beats_an_album() {
        let song = |t, a, l, q| song(t, a, l, q, &mut Default::default());
        let s = |t, a, l| song(t, a, l, "queen").unwrap();
        let title = s("Queen Bitch", "David Bowie", "Hunky Dory");
        let artist = s("Bicycle Race", "Queen", "Jazz");
        let album = s("Halo", "Texas", "Queen");
        let inside = s("Dancingqueens", "Abba", "Arrival");
        assert!(title < artist && artist < inside && inside < album);
        assert!(song(
            "Lately",
            "Stevie Wonder",
            "Hotter Than July",
            "stevie lately"
        )
        .is_some());
        assert!(song(
            "Lately",
            "Stevie Wonder",
            "Hotter Than July",
            "stevie late night"
        )
        .is_none());
    }

    /// Capitals past English count as small letters, and words may come from different names.
    #[test]
    fn accents_and_words_from_two_names_are_found() {
        let mut lib = Library::sample();
        lib.songs[0].title = "ÉTOILE".into();
        lib.songs[0].artist = "Sigur Rós".into();
        for q in ["étoile", "RÓS étoi"] {
            assert!(results(&lib, q).contains(&Hit::Song(0)), "{q}");
        }
    }

    /// Each hit once, and one kind can't push the others off the first screens.
    #[test]
    fn two_letters_still_show_every_kind() {
        let mut lib = Library::sample();
        let one = lib.artists[0].clone();
        lib.artists = vec![one; 40];
        for (i, a) in lib.artists.iter_mut().enumerate() {
            a.name = format!("Zz {i}");
        }
        lib.songs[5].title = "Zz Top Song".into();
        let r = results(&lib, "zz");
        let song = r.iter().position(|h| *h == Hit::Song(5)).unwrap();
        assert_eq!(song, 3, "{r:?}");
        assert_eq!(r.len(), 41);
    }
}
