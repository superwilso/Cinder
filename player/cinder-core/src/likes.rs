//! Liked-songs **import** — the PC half of the likes sync landing on the device.
//!
//! Cinder already exports `/contents/cinder_loved.tsv` (`artist \t title`) whenever the liked
//! list changes, because the object ids in `cinder_liked.conf` mean nothing off-device. This is
//! the return path: a PC tool (`likesync`) writes `/contents/cinder_liked_import.tsv` in the same
//! two-column format, and on the next database open Cinder resolves those rows against its own
//! library and makes them the liked set.
//!
//! **The import is the whole list, not a delta.** It is produced by merging the device's own
//! export with Last.fm and MusicBee, so it already contains everything liked on the device; a
//! track missing from it was deliberately unliked somewhere. Merging instead of replacing would
//! make an unlike impossible to express and the device would slowly accumulate every like it had
//! ever seen.
//!
//! Three refusals guard the replace, because the failure mode is losing a hand-curated list:
//!
//! * a file without the `# artist\ttitle` header is not one of ours — ignored, left in place;
//! * a file with a row that is no `artist \t title` is damaged, and what it leaves out may only be
//!   lost — ignored, left in place until the PC writes it again;
//! * a file with rows that resolve to **nothing** is either a library that has not finished
//!   loading or a wildly mismatched pair of tag sets — ignored, and left in place so the next
//!   boot can try again.
//!
//! An empty list *with* the header is honoured: that is "everything was unliked", and the file
//! is written atomically on the PC side so a zero-row file cannot be a torn write.
//!
//! Matching is by artist + title, normalised the same way the PC side normalises: the two sides
//! must agree or nothing lines up, so the rules here mirror `likesync/keys.py` deliberately —
//! case, curly punctuation, `feat.` credits and re-issue suffixes are folded away, and anything
//! that marks a *different recording* (live, remix, acoustic, demo) is left alone.

use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Name of the file the PC writes, beside `cinder_liked.conf`.
pub const IMPORT_NAME: &str = "cinder_liked_import.tsv";
/// What it is renamed to once consumed, so the PC can tell it landed.
pub const DONE_SUFFIX: &str = ".done";
const HEADER: &str = "# artist";

/// Re-issue markers: the same recording under another release. Deliberately excludes live,
/// remix, acoustic, demo and instrumental — those are different recordings.
const NOISE: &[&str] = &[
    "remaster",
    "remastered",
    "explicit",
    "explicit version",
    "clean",
    "clean version",
    "album version",
    "single version",
    "original version",
    "bonus track",
    "deluxe",
    "deluxe edition",
    "expanded",
    "expanded edition",
    "anniversary edition",
    "mono",
    "stereo",
];

const FEAT_MARKERS: &[&str] = &[
    "(feat.",
    "(feat ",
    "[feat.",
    "[feat ",
    " feat. ",
    " feat ",
    " ft. ",
    " ft ",
    " featuring ",
    "(ft.",
    "(ft ",
    "(featuring",
    "[featuring",
];

const ARTIST_SPLITS: &[&str] = &[
    " & ", ", ", "; ", " and ", " vs. ", " vs ", " x ", " / ", "/",
];

pub(crate) fn fold_punctuation(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' | '\u{201B}' | '\u{2032}' => '\'',
            '\u{201C}' | '\u{201D}' => '"',
            '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
            '\u{00A0}' => ' ',
            other => other,
        })
        .collect()
}

pub(crate) fn collapse(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn base(input: &str) -> String {
    collapse(&fold_punctuation(input).to_lowercase())
}

/// Strip a trailing `feat. …` credit, in any of the spellings tag editors use.
fn strip_feat(input: &str) -> String {
    let lower = input;
    let mut cut = None;
    for marker in FEAT_MARKERS {
        if let Some(position) = lower.rfind(marker) {
            cut = Some(match cut {
                Some(existing) if existing < position => existing,
                _ => position,
            });
        }
    }
    match cut {
        Some(position) => input[..position]
            .trim_end_matches([' ', '(', '[', '-'])
            .trim()
            .to_string(),
        None => input.to_string(),
    }
}

/// Is `tail` a re-issue marker rather than part of the title?
fn is_noise(tail: &str) -> bool {
    let tail = tail.trim().trim_matches(['(', ')', '[', ']']).trim();
    if tail.is_empty() {
        return false;
    }
    if NOISE.contains(&tail) {
        return true;
    }
    // "2009 remaster", "remastered 2011", "2021 mix", "2021 stereo mix" — year-anchored only, so
    // a bare "club mix" (a different recording) is never stripped.
    let words: Vec<&str> = tail.split(' ').collect();
    let has_year = words
        .iter()
        .any(|w| w.len() == 4 && w.chars().all(|c| c.is_ascii_digit()));
    if !has_year {
        return false;
    }
    words.iter().any(|w| {
        let w = *w;
        w.starts_with("remaster") || w == "mix" || w == "mixes"
    })
}

fn strip_noise(input: &str) -> String {
    let trimmed = input.trim_end();
    // "( … )" or "[ … ]" at the end
    if trimmed.ends_with(')') || trimmed.ends_with(']') {
        let open = if trimmed.ends_with(')') { '(' } else { '[' };
        if let Some(position) = trimmed.rfind(open) {
            if is_noise(&trimmed[position..]) {
                return trimmed[..position].trim().to_string();
            }
        }
    }
    // " - … " at the end
    if let Some(position) = trimmed.rfind(" - ") {
        if is_noise(&trimmed[position + 3..]) {
            return trimmed[..position].trim().to_string();
        }
    }
    trimmed.to_string()
}

pub fn norm_title(value: &str) -> String {
    let mut text = base(value);
    for _ in 0..3 {
        let stripped = strip_noise(&strip_feat(&text));
        if stripped == text || stripped.is_empty() {
            break;
        }
        text = stripped;
    }
    text
}

pub fn norm_artist(value: &str) -> String {
    strip_feat(&base(value)).trim().to_string()
}

/// First credited artist — the fallback when a collaboration is spelled differently on each side.
pub fn primary_artist(value: &str) -> String {
    let normalised = norm_artist(value);
    let mut cut = normalised.len();
    for separator in ARTIST_SPLITS {
        if let Some(position) = normalised.find(separator) {
            if position < cut {
                cut = position;
            }
        }
    }
    normalised[..cut].trim().to_string()
}

/// The join key. `\u{241F}` (unit separator) cannot occur in a tag.
pub fn key(artist: &str, title: &str) -> String {
    format!("{}\u{241F}{}", norm_artist(artist), norm_title(title))
}

fn loose_key(artist: &str, title: &str) -> String {
    format!("{}\u{241F}{}", primary_artist(artist), norm_title(title))
}

/// A parsed import file.
pub struct Import {
    pub tracks: Vec<(String, String)>,
    /// True when the file carries our header — the proof it was written by the PC tool and not
    /// left behind by something else.
    pub had_header: bool,
    /// Rows that are not an artist and a title.
    pub damaged: usize,
}

/// A `#` line is a comment only when it holds no tab: an artist's name may start with one, and both
/// sides write names as they are. The header is the one comment that has a tab: without it an empty
/// list is not "everything was unliked", so no other comment may pass for it.
pub fn parse_import(body: &str) -> Import {
    let mut import = Import {
        tracks: Vec::new(),
        had_header: false,
        damaged: 0,
    };
    for line in body.lines().filter(|l| !l.trim().is_empty()) {
        let (first, rest) = match line.split_once('\t') {
            Some((first, rest)) => (first, Some(rest)),
            None => (line, None),
        };
        if first.trim_end() == HEADER && rest.is_some_and(|r| r.trim_start().starts_with("title")) {
            import.had_header = true;
            continue;
        }
        let Some(rest) = rest else {
            import.damaged += usize::from(!line.starts_with('#'));
            continue;
        };
        let title = rest.split('\t').next().unwrap_or(rest);
        let (artist, title) = (first.trim(), title.trim());
        if artist.is_empty() || title.is_empty() {
            import.damaged += 1;
        } else {
            import.tracks.push((artist.to_string(), title.to_string()));
        }
    }
    import
}

/// Resolve import rows against the library. Returns the object ids and how many rows matched
/// nothing (a track the device does not hold — normal, and reported, not an error).
///
/// Each song is `(object_id, artist, title, album_artist)`. The album artist is the fourth
/// column because a featured-artist track is tagged to the *guest* — the device holds
/// "Cleo Sol — Woman" on a Little Simz album, and Last.fm calls the same track
/// "Little Simz feat. Cleo Sol". Indexing the album artist as well is what joins the two, and it
/// mirrors what the PC side does with the album folder name. Pass "" when there is none.
pub fn resolve<'a, I>(songs: I, import: &Import) -> (BTreeSet<i64>, usize)
where
    I: Iterator<Item = (i64, &'a str, &'a str, &'a str)>,
{
    let mut exact: BTreeMap<String, i64> = BTreeMap::new();
    let mut loose: BTreeMap<String, i64> = BTreeMap::new();
    for (id, artist, title, album_artist) in songs {
        // First writer wins, so a duplicate track resolves to the same id run after run.
        exact.entry(key(artist, title)).or_insert(id);
        loose.entry(loose_key(artist, title)).or_insert(id);
        if !album_artist.is_empty() {
            loose.entry(key(album_artist, title)).or_insert(id);
            loose.entry(loose_key(album_artist, title)).or_insert(id);
        }
    }

    let mut ids = BTreeSet::new();
    let mut missing = 0usize;
    for (artist, title) in &import.tracks {
        let candidates = [
            exact.get(&key(artist, title)),
            exact.get(&loose_key(artist, title)),
            loose.get(&key(artist, title)),
            loose.get(&loose_key(artist, title)),
        ];
        match candidates.into_iter().flatten().next() {
            Some(id) => {
                ids.insert(*id);
            }
            None => missing += 1,
        }
    }
    (ids, missing)
}

/// Outcome of one import attempt, for the log line and for the tests.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// No import file present — the normal case on almost every boot.
    None,
    /// Present but not ours (no header), damaged or unreadable: left alone.
    Ignored(&'static str),
    /// Rows were present and none of them resolved: left alone so the next boot can retry.
    Unresolved(usize),
    /// Applied. `(liked, missing)` — ids now liked, and rows the library does not hold.
    Applied(usize, usize),
}

pub const INTERNAL_LIKED_PATH: &str = "/contents/cinder_liked.conf";
pub const EXTERNAL_LIKED_PATH: &str = "/contents_ext/cinder_liked.conf";

/// Full-file path of the import that sits beside `liked_path`.
pub fn import_path(liked_path: &str) -> String {
    match liked_path.rfind('/') {
        Some(position) => format!("{}/{}", &liked_path[..position], IMPORT_NAME),
        None => IMPORT_NAME.to_string(),
    }
}

/// Every row of the imports beside `liked_paths`, as [`key`]s: what the PC still has as liked.
pub fn import_keys(liked_paths: &[&str]) -> HashSet<String> {
    let bodies = liked_paths
        .iter()
        .filter_map(|p| std::fs::read_to_string(import_path(p)).ok());
    bodies
        .map(|b| parse_import(&b))
        .filter(|i| i.had_header)
        .flat_map(|i| i.tracks)
        .map(|(artist, title)| key(&artist, &title))
        .collect()
}

/// The import beside `liked_path` as it lies there now: its path, when it was written and a hash of
/// what it says. The liked list keeps this of an import it holds (`liked::save_import`), so one that
/// cannot be renamed is not applied again over what was liked since. Both halves are needed: the next
/// import can have the last one's time and length, and Flint writes the same list again when nothing
/// changed, while the note of the last one is still in the list. The time is in FAT's steps of two
/// seconds: a file just written has a finer one, which is gone after a restart.
pub fn stamp(liked_path: &str) -> Option<String> {
    let path = import_path(liked_path);
    let at = std::fs::metadata(&path).ok()?.modified().ok()?;
    let at = at.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let body = std::fs::read(&path).ok()?;
    let hash = crate::art_cache::fnv(&body);
    Some(format!("{path}\t{}\t{hash:016x}", at.as_secs() / 2))
}

/// The import beside `liked_path` is applied and saved.
///
/// Consuming means a rename to `…​.tsv.done`, not a delete: the PC uses the file's absence as
/// the signal that the push landed, and keeping the content makes a failed sync inspectable over
/// USB. Called after the save, so a save that fails leaves the import for the next load.
pub fn consume(liked_path: &str) {
    let path = import_path(liked_path);
    if let Err(e) = std::fs::rename(&path, format!("{path}{DONE_SUFFIX}")) {
        if e.kind() != std::io::ErrorKind::NotFound {
            eprintln!("cinder: {path} not renamed, will retry: {e}");
        }
    }
}

/// Read and resolve the import file. Returns the songs it names on success; [`consume`] it once
/// they are saved.
pub fn apply_import<'a, I>(liked_path: &str, songs: I) -> (Outcome, Option<BTreeSet<i64>>)
where
    I: Iterator<Item = (i64, &'a str, &'a str, &'a str)>,
{
    let path = import_path(liked_path);
    let body = match std::fs::read_to_string(&path) {
        Ok(body) => body,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Outcome::None, None),
        Err(_) => return (Outcome::Ignored("it cannot be read"), None),
    };
    let import = parse_import(&body);
    if !import.had_header {
        return (Outcome::Ignored("no likesync header"), None);
    }
    if import.damaged > 0 {
        return (Outcome::Ignored("a row is damaged"), None);
    }
    let (ids, missing) = resolve(songs, &import);
    if ids.is_empty() && !import.tracks.is_empty() {
        return (Outcome::Unresolved(import.tracks.len()), None);
    }
    (Outcome::Applied(ids.len(), missing), Some(ids))
}

/// What the imports beside several liked lists came to.
pub struct Applied<'a> {
    pub outcome: Outcome,
    /// The songs they name, when at least one was applied.
    pub named: Option<BTreeSet<i64>>,
    /// The lists whose import that was: the ones to [`consume`]. Another drive's may still wait.
    pub from: Vec<&'a str>,
}

/// The imports of `liked_paths` (one per drive), each on its own.
pub fn apply_import_in<'a, 'p, I>(liked_paths: &[&'p str], songs: I) -> Applied<'p>
where
    I: Iterator<Item = (i64, &'a str, &'a str, &'a str)> + Clone,
{
    let mut all = Applied {
        outcome: Outcome::None,
        named: None,
        from: Vec::new(),
    };
    let mut total_missing = 0;
    for &liked_path in liked_paths {
        let (outcome, ids) = apply_import(liked_path, songs.clone());
        match (outcome, ids) {
            (Outcome::Applied(_, missing), Some(ids)) => {
                total_missing += missing;
                let named = all.named.get_or_insert_default();
                named.extend(ids);
                all.outcome = Outcome::Applied(named.len(), total_missing);
                all.from.push(liked_path);
            }
            (Outcome::None, _) => {}
            // The first one's reason, unless another was applied.
            (why, _) if all.outcome == Outcome::None => all.outcome = why,
            (why, _) => eprintln!("cinder: {}: {why:?}", import_path(liked_path)),
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same file is in Flint's tree. A like is matched by these keys on both sides, so a
    /// one-sided edit sends a like across as a different track (`contracts/likes_keys.tsv`).
    #[test]
    fn keys_match_the_shared_contract() {
        let rows = include_str!("../../../contracts/likes_keys.tsv")
            .lines()
            .filter(|l| !l.starts_with('#'));
        let mut seen = 0;
        for row in rows {
            let f: Vec<&str> = row.split('\t').collect();
            assert_eq!(f.len(), 5, "{row:?}");
            assert_eq!(norm_artist(f[0]), f[2], "{row:?}");
            assert_eq!(norm_title(f[1]), f[3], "{row:?}");
            assert_eq!(primary_artist(f[0]), f[4], "{row:?}");
            seen += 1;
        }
        assert_eq!(seen, 20);
    }

    fn library() -> Vec<(i64, String, String, String)> {
        vec![
            (
                1,
                "The Beatles".into(),
                "Don't Let Me Down (2021 Mix)".into(),
                "The Beatles".into(),
            ),
            // Tagged to the guest artist, filed on the host artist's album — the real shape of
            // "02 - Cleo Sol - Woman.flac" inside "Little Simz - Sometimes I Might Be Introvert".
            (2, "Cleo Sol".into(), "Woman".into(), "Little Simz".into()),
            (
                3,
                "Bob Marley".into(),
                "No Woman No Cry".into(),
                "Bob Marley".into(),
            ),
            (
                4,
                "Bob Marley".into(),
                "No Woman No Cry (Live)".into(),
                "Bob Marley".into(),
            ),
            (
                5,
                "America, George Martin".into(),
                "Ventura Highway".into(),
                "America".into(),
            ),
        ]
    }

    fn resolve_rows(rows: &[(&str, &str)]) -> (BTreeSet<i64>, usize) {
        let owned = library();
        let import = Import {
            tracks: rows
                .iter()
                .map(|(a, t)| (a.to_string(), t.to_string()))
                .collect(),
            had_header: true,
            damaged: 0,
        };
        resolve(
            owned
                .iter()
                .map(|(id, a, t, aa)| (*id, a.as_str(), t.as_str(), aa.as_str())),
            &import,
        )
    }

    #[test]
    fn reissue_suffixes_fold_together() {
        for variant in [
            "Don't Let Me Down",
            "Don't Let Me Down - Remastered 2009",
            "Don\u{2019}t Let Me Down (Remastered)",
            "DON'T LET ME DOWN (2021 Mix)",
        ] {
            let (ids, missing) = resolve_rows(&[("The Beatles", variant)]);
            assert_eq!(missing, 0, "{variant}");
            assert!(ids.contains(&1), "{variant}");
        }
    }

    #[test]
    fn a_different_recording_stays_different() {
        // The live take must not be pulled in by liking the studio one.
        let (ids, _) = resolve_rows(&[("Bob Marley", "No Woman No Cry")]);
        assert!(ids.contains(&3) && !ids.contains(&4));
        let (ids, _) = resolve_rows(&[("Bob Marley", "No Woman No Cry (Live)")]);
        assert!(ids.contains(&4) && !ids.contains(&3));
    }

    #[test]
    fn featured_artist_credit_matches_the_album_tag() {
        let (ids, missing) =
            resolve_rows(&[("Little Simz feat. Cleo Sol", "Woman (feat. Cleo Sol)")]);
        assert_eq!(missing, 0);
        assert!(ids.contains(&2));
    }

    #[test]
    fn primary_artist_matches_a_longer_credit() {
        let (ids, missing) = resolve_rows(&[("America", "Ventura Highway")]);
        assert_eq!(missing, 0);
        assert!(ids.contains(&5));
    }

    #[test]
    fn unknown_rows_are_counted_not_fatal() {
        let (ids, missing) =
            resolve_rows(&[("Nobody", "Nothing"), ("Bob Marley", "No Woman No Cry")]);
        assert_eq!(missing, 1);
        assert_eq!(ids.len(), 1);
    }

    #[test]
    fn parse_counts_junk_and_finds_the_header() {
        let import =
            parse_import("# artist\ttitle — pushed from the PC\n\nA\tB\nbroken\nC\tD\tE\n");
        assert!(import.had_header);
        assert_eq!(
            import.tracks,
            vec![("A".into(), "B".into()), ("C".into(), "D".into())]
        );
        assert_eq!(import.damaged, 1);
        // What Flint writes: its second comment has no tab. An artist may start with a `#`.
        let flint = parse_import("# artist\ttitle — x\n# Cinder merges this.\n#1 Dads\tSo\n");
        assert_eq!(flint.tracks, vec![("#1 Dads".into(), "So".into())]);
        assert_eq!((flint.had_header, flint.damaged), (true, 0));
        assert_eq!(parse_import("# artist\ttitle\nA\t\n").damaged, 1);
        for other in [
            "# artists listed below\n",
            "# artist\n",
            "# artists\ttitle\n",
        ] {
            assert!(!parse_import(other).had_header, "{other:?}");
        }
    }

    #[test]
    fn a_file_without_our_header_is_ignored() {
        let import = parse_import("A\tB\n");
        assert!(!import.had_header);
    }

    #[test]
    fn import_path_sits_beside_the_liked_list() {
        assert_eq!(
            import_path("/contents/cinder_liked.conf"),
            "/contents/cinder_liked_import.tsv"
        );
    }

    #[test]
    fn apply_import_consumes_the_file() {
        let dir = std::env::temp_dir().join(format!("cinder_likes_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let liked = dir.join("cinder_liked.conf");
        let import = dir.join(IMPORT_NAME);
        std::fs::write(&import, "# artist\ttitle\nBob Marley\tNo Woman No Cry\n").unwrap();

        let owned = library();
        let (outcome, ids) = apply_import(
            liked.to_str().unwrap(),
            owned
                .iter()
                .map(|(id, a, t, aa)| (*id, a.as_str(), t.as_str(), aa.as_str())),
        );
        assert_eq!(outcome, Outcome::Applied(1, 0));
        assert_eq!(ids.unwrap().into_iter().collect::<Vec<_>>(), vec![3]);
        assert!(import.exists(), "until it is saved");
        consume(liked.to_str().unwrap());
        assert!(!import.exists());
        assert!(dir.join(format!("{IMPORT_NAME}{DONE_SUFFIX}")).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_but_headed_file_clears_the_list() {
        let dir = std::env::temp_dir().join(format!("cinder_likes_empty_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let liked = dir.join("cinder_liked.conf");
        std::fs::write(dir.join(IMPORT_NAME), "# artist\ttitle\n").unwrap();

        let owned = library();
        let (outcome, ids) = apply_import(
            liked.to_str().unwrap(),
            owned
                .iter()
                .map(|(id, a, t, aa)| (*id, a.as_str(), t.as_str(), aa.as_str())),
        );
        assert_eq!(outcome, Outcome::Applied(0, 0));
        assert!(ids.unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rows_that_resolve_to_nothing_leave_the_file_alone() {
        let dir = std::env::temp_dir().join(format!("cinder_likes_unres_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let liked = dir.join("cinder_liked.conf");
        let import = dir.join(IMPORT_NAME);
        std::fs::write(&import, "# artist\ttitle\nSomeone\tElse\n").unwrap();

        let (outcome, ids) = apply_import(liked.to_str().unwrap(), std::iter::empty());
        assert_eq!(outcome, Outcome::Unresolved(1));
        assert!(ids.is_none());
        assert!(
            import.exists(),
            "an unresolved import must survive for the next boot"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
