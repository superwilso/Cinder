//! The liked list on disk: `cinder_liked.conf`, and the PC's copy beside it, `cinder_loved.tsv`.
//!
//! Each like is its song's object id on a line, then a `#` line with the file's path, its artist
//! and its title. The path is what the like is: ids are handed out again whenever the player's
//! database is rebuilt, and a list of ids alone then names other songs or none (12-21: 9 of 204
//! were left after a rebuild). The id line stays so a Cinder from before the `#` lines, which skips
//! what is not a number, still reads the list.
//!
//! A like whose song is not in the library now (the card is out, a file is gone) is kept under a
//! negative id of its own ([`parked`]), which no song has, and comes back with its file.

use crate::playlists::{gone, moved_to};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Mutex;

pub const PATHS: &[&str] = &[
    crate::likes::INTERNAL_LIKED_PATH,
    crate::likes::EXTERNAL_LIKED_PATH,
];

/// What a like keeps of its song.
#[derive(Clone, Copy)]
pub struct Song<'a> {
    pub id: i64,
    pub path: &'a str,
    pub artist: &'a str,
    pub title: &'a str,
}

/// One like as the file holds it. No path: an id from before paths were kept.
struct Kept {
    id: i64,
    path: String,
    artist: String,
    title: String,
}

/// The files whose last read failed: what this run holds of them is not all they hold, so they are
/// not written until a read works. (A file that is not there is an empty list, not a failure.)
static UNREAD: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Skips a torn or unknown line rather than failing: this is a list made by hand.
fn read(file: &str) -> std::io::Result<Vec<Kept>> {
    let body = match std::fs::read(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        b => b.unwrap_or_default(),
    };
    let mut out: Vec<Kept> = Vec::new();
    for line in String::from_utf8_lossy(&body).lines() {
        let mut f = line.split('\t');
        let (first, rest) = (
            f.next().unwrap_or("").trim(),
            [f.next(), f.next(), f.next()],
        );
        if let (Some(k), "#", [Some(path), Some(artist), Some(title)]) =
            (out.last_mut(), first, rest)
        {
            (k.path, k.artist, k.title) = (path.into(), artist.into(), title.into());
        } else if let Ok(id) = first.parse() {
            out.push(Kept {
                id,
                path: String::new(),
                artist: String::new(),
                title: String::new(),
            });
        }
    }
    Ok(out)
}

/// The id a like has while its song is not in the library. Only compared within one run, and
/// worked out from the path each time, so the hash need not be stable across releases.
fn parked(path: &str) -> i64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    path.hash(&mut h);
    (h.finish() | 1 << 63) as i64
}

/// The likes in `files` as ids of `songs`, and whether the files are worth writing again (an id
/// moved, a like has no path yet, or one of them is [`behind`]).
pub fn load(files: &[&str], songs: &[Song]) -> (BTreeSet<i64>, bool) {
    let ids: HashSet<i64> = songs.iter().map(|s| s.id).collect();
    let by_path: HashMap<&str, i64> = songs.iter().map(|s| (s.path, s.id)).collect();
    let mut by_name: Option<HashMap<String, Vec<&str>>> = None;
    let old = behind(files);
    let (mut liked, mut stale) = (BTreeSet::new(), !old.is_empty());
    let kept = files.iter().flat_map(|f| {
        let got = read(f);
        let mut unread = UNREAD.lock().unwrap();
        match &got {
            Ok(_) => unread.remove(*f),
            Err(e) => {
                eprintln!("cinder: likes not read from {f}: {e}");
                unread.insert(f.to_string())
            }
        };
        match old.contains(f) {
            true => Vec::new(),
            false => got.unwrap_or_default(),
        }
    });
    for k in kept {
        if k.path.is_empty() {
            stale |= ids.contains(&k.id);
            liked.insert(k.id);
            continue;
        }
        let mut now = by_path.get(k.path.as_str()).copied();
        // Renamed or moved on the PC: the song with its name, by the playlists' rule.
        if now.is_none() && !songs.is_empty() && gone(&k.path) {
            let names = by_name.get_or_insert_with(|| {
                let mut m: HashMap<String, Vec<&str>> = HashMap::new();
                for s in songs {
                    m.entry(crate::likes::key(s.artist, s.title))
                        .or_default()
                        .push(s.path);
                }
                m
            });
            now = names
                .get(&crate::likes::key(&k.artist, &k.title))
                .and_then(|paths| moved_to(&k.path, paths))
                .and_then(|p| by_path.get(p).copied());
        }
        stale |= now.is_some_and(|id| id != k.id);
        liked.insert(now.unwrap_or_else(|| parked(&k.path)));
    }
    (liked, stale)
}

/// `liked` after an import: the songs it names, and nothing it leaves out, since it is the whole list
/// and a song missing from it was unliked elsewhere. A like whose card is out is named like any other
/// (the PC's copy holds it) and stays; one with no name to look for stays too. A row is one name:
/// where a like already has it, another copy of the song (on a best-of) is not liked as well.
pub fn replaced<'a>(
    files: &[&str],
    liked: &BTreeSet<i64>,
    named: (BTreeSet<i64>, &HashSet<String>),
    song: impl Fn(i64) -> Option<Song<'a>>,
) -> BTreeSet<i64> {
    let (named, keys) = named;
    let away = away(files);
    let key = |id: &i64| match (song(*id), away.get(id)) {
        (Some(s), _) => Some(crate::likes::key(s.artist, s.title)),
        (_, k) => k.map(|k| crate::likes::key(&k.artist, &k.title)),
    };
    let mut out: BTreeSet<i64> = liked
        .iter()
        .filter(|id| key(id).is_none_or(|k| keys.contains(&k)))
        .copied()
        .collect();
    let held: HashSet<String> = out.iter().filter_map(key).collect();
    out.extend(
        named
            .into_iter()
            .filter(|id| key(id).is_none_or(|k| !held.contains(&k))),
    );
    out
}

/// The likes in `files` that hold a path, by the id each has while its song is away.
fn away(files: &[&str]) -> HashMap<i64, Kept> {
    files
        .iter()
        .flat_map(|f| read(f).unwrap_or_default())
        .filter(|k| !k.path.is_empty())
        .map(|k| (parked(&k.path), k))
        .collect()
}

/// The word that starts the line of an import the list holds, before its `likes::stamp`.
const TAKEN: &str = "#import\t";

/// The imports the lists in `files` already hold.
pub fn taken(files: &[&str]) -> BTreeSet<String> {
    files
        .iter()
        .filter_map(|f| std::fs::read(f).ok())
        .flat_map(|b| {
            let body = String::from_utf8_lossy(&b).into_owned();
            let lines = body.lines().filter_map(|l| l.strip_prefix(TAKEN));
            lines.map(String::from).collect::<Vec<_>>()
        })
        .collect()
}

/// The lists in `files` that missed an import still waiting to be renamed: the drive could not be
/// written as it was applied, so they hold what it unliked. Another of `files` has it and everything
/// since (each save writes them all), so nothing is taken from these until they are written again.
fn behind<'p>(files: &[&'p str]) -> Vec<&'p str> {
    let waits: BTreeSet<String> = files
        .iter()
        .filter_map(|f| crate::likes::stamp(f))
        .collect();
    if waits.is_empty() {
        return Vec::new();
    }
    let held = |f: &'p str| -> BTreeSet<String> { &taken(&[f]) & &waits };
    let most = files.iter().map(|f| held(f)).max_by_key(BTreeSet::len);
    let most = most.unwrap_or_default();
    let missed = |f: &&'p str| held(f).len() < most.len() && held(f).is_subset(&most);
    files.iter().copied().filter(missed).collect()
}

/// [`save_import`] with no new import.
pub fn save<'a>(
    files: &[&str],
    liked: &BTreeSet<i64>,
    song: impl Fn(i64) -> Option<Song<'a>>,
) -> std::io::Result<()> {
    save_import(files, liked, song, &[])
}

/// Write the list to every one of `files` whose drive is there, and the PC's copy beside it once the
/// list is written.
///
/// `new`: the stamps of the imports this list holds for the first time. They are in the same write
/// as the likes, and stay for as long as their files do.
///
/// The copy is `artist \t title`, one like a line: what Last.fm's `track.love` takes. It names the
/// songs that are away too, since the PC reads a missing one as unliked.
///
/// The error is the first file's that was not written, by name; the others are. The caller logs it:
/// one that tries again every few seconds says it once.
pub fn save_import<'a>(
    files: &[&str],
    liked: &BTreeSet<i64>,
    song: impl Fn(i64) -> Option<Song<'a>>,
    new: &[String],
) -> std::io::Result<()> {
    let away = away(files);
    let there: Vec<String> = files
        .iter()
        .filter_map(|f| crate::likes::stamp(f))
        .collect();
    let mut marks = taken(files);
    // A note goes with its import's file. With its drive away that cannot be told, and a note
    // dropped then would have the import applied again when the drive is back.
    let away_drive = |m: &str| {
        let beside = |f: &&str| m.starts_with(&crate::likes::import_path(f));
        files
            .iter()
            .any(|f| beside(f) && !std::path::Path::new(f).exists())
    };
    marks.retain(|m| there.contains(m) || away_drive(m));
    marks.extend(new.iter().cloned());
    let mut list: String = marks.iter().map(|m| format!("{TAKEN}{m}\n")).collect();
    let mut names = String::from("# artist\ttitle — liked in Cinder; feed to Last.fm track.love\n");
    for &id in liked {
        list.push_str(&format!("{id}\n"));
        let kept = away.get(&id).map(|k| Song {
            id,
            path: &k.path,
            artist: &k.artist,
            title: &k.title,
        });
        let Some(s) = song(id).or(kept) else { continue };
        let word = |w: &str| w.replace(['\t', '\n', '\r'], " ");
        let (artist, title) = (word(s.artist), word(s.title));
        names.push_str(&format!("{artist}\t{title}\n"));
        // A path the line cannot hold is left out: that like is its id alone, as before.
        if !s.path.is_empty() && !s.path.contains(['\t', '\n', '\r']) {
            list.push_str(&format!("#\t{}\t{artist}\t{title}\n", s.path));
        }
    }
    let mut done = Ok(());
    for file in files {
        if UNREAD.lock().unwrap().contains(*file) || read(file).is_err() {
            done = done.and(Err(std::io::Error::other(format!(
                "{file}: it could not be read"
            ))));
            continue;
        }
        if std::path::Path::new(file)
            .parent()
            .is_some_and(|d| d.exists())
        {
            let tsv = file.replace("cinder_liked.conf", "cinder_loved.tsv");
            for (to, body) in [(*file, &list), (tsv.as_str(), &names)] {
                if let Err(e) = crate::write_atomic(to, body) {
                    done = done.and(Err(std::io::Error::new(e.kind(), format!("{to}: {e}"))));
                    // The PC's copy names what the list holds, never more.
                    break;
                }
            }
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(std::path::PathBuf);
    impl Dir {
        fn new(name: &str) -> Dir {
            let d =
                std::env::temp_dir().join(format!("cinder_liked_{name}_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
        fn at(&self, name: &str) -> String {
            self.0.join(name).to_str().unwrap().into()
        }
        fn touch(&self, name: &str) -> String {
            std::fs::write(self.0.join(name), "x").unwrap();
            self.at(name)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn song<'a>(id: i64, path: &'a str, title: &'a str) -> Song<'a> {
        Song {
            id,
            path,
            artist: "A",
            title,
        }
    }

    fn put(file: &str, liked: &BTreeSet<i64>, songs: &[Song]) {
        save(&[file], liked, |id| {
            songs
                .iter()
                .find(|s| s.id == id)
                .map(|s| song(id, s.path, s.title))
                .map(|s| Song {
                    path: Box::leak(s.path.to_string().into_boxed_str()),
                    artist: "A",
                    title: Box::leak(s.title.to_string().into_boxed_str()),
                    id,
                })
        })
        .unwrap();
    }

    /// The bug this file is for: the database is rebuilt, every id moves, no like does.
    /// One bad byte, or a read that fails, is not an empty list: the next like must not be the
    /// only one left.
    #[test]
    fn a_list_that_could_not_be_read_is_not_written_over() {
        let d = Dir::new("unread");
        let songs = [song(1, "/a", "A"), song(2, "/b", "B")];
        let find = |id: i64| songs.iter().find(|s| s.id == id).copied();
        let odd = d.at("cinder_liked.conf");
        std::fs::write(&odd, b"1\n#\t/a\tBj\xf6rk\tA\n").unwrap();
        assert_eq!(load(&[&odd], &songs).0, BTreeSet::from([1]));
        // Unreadable as the library opens, readable again when a song is liked.
        std::fs::remove_file(&odd).unwrap();
        std::fs::create_dir(&odd).unwrap();
        let (mut liked, _) = load(&[&odd], &songs);
        std::fs::remove_dir(&odd).unwrap();
        std::fs::write(&odd, "1\n#\t/a\tX\tA\n").unwrap();
        liked.insert(2);
        assert!(save(&[&odd], &liked, find).is_err(), "and it says so");
        assert_eq!(
            load(&[&odd], &songs).0,
            BTreeSet::from([1]),
            "left as it was"
        );
        // Read since, so it is written again.
        save(&[&odd], &BTreeSet::from([1, 2]), find).unwrap();
        assert_eq!(load(&[&odd], &songs).0, BTreeSet::from([1, 2]));
    }

    #[test]
    fn likes_follow_their_files_when_ids_are_dealt_again() {
        let d = Dir::new("rebuild");
        let file = d.at("cinder_liked.conf");
        let (a, b) = (d.touch("a.flac"), d.touch("b.flac"));
        put(
            &file,
            &[1, 2].into(),
            &[song(1, &a, "One"), song(2, &b, "Two")],
        );
        // Ids swapped and one new: by id alone "1" would now be song b.
        let after = [
            song(7, &a, "One"),
            song(1, &b, "Two"),
            song(2, "/x", "Three"),
        ];
        assert_eq!(load(&[&file], &after), ([1, 7].into(), true));
        put(&file, &[1, 7].into(), &after);
        assert_eq!(load(&[&file], &after), ([1, 7].into(), false), "settled");
    }

    #[test]
    fn a_song_that_is_away_keeps_its_like_and_its_name() {
        let d = Dir::new("away");
        let file = d.at("cinder_liked.conf");
        let a = d.touch("a.flac");
        let all = [song(1, &a, "One"), song(2, "/nowhere/card/b.flac", "Two")];
        put(&file, &[1, 2].into(), &all);
        let (liked, _) = load(&[&file], &all[..1]);
        assert_eq!(liked.len(), 2);
        assert!(liked.iter().any(|i| *i < 0), "parked, not a song's id");
        // Another like is made meanwhile; an empty library (no scan yet) loses nothing either.
        put(&file, &liked, &all[..1]);
        let (none, stale) = load(&[&file], &[]);
        assert!(none.iter().all(|i| *i < 0) && !stale);
        put(&file, &none, &[]);
        assert_eq!(load(&[&file], &all).0, [1, 2].into());
        let tsv = std::fs::read_to_string(d.at("cinder_loved.tsv")).unwrap();
        assert!(
            tsv.contains("A\tOne\n") && tsv.contains("A\tTwo\n"),
            "{tsv}"
        );
    }

    #[test]
    fn a_renamed_file_is_found_by_its_name() {
        let d = Dir::new("renamed");
        let file = d.at("cinder_liked.conf");
        let new = d.touch("01 One.flac");
        put(&file, &[1].into(), &[song(1, &d.at("One.flac"), "One")]);
        assert_eq!(
            load(&[&file], &[song(5, &new, "One (Remastered)")]),
            ([5].into(), true)
        );
    }

    /// Lists from before paths, torn lines and all; and an old Cinder reads the new file's ids.
    #[test]
    fn old_lists_load_and_old_versions_can_read_new_ones() {
        let d = Dir::new("old");
        let file = d.at("cinder_liked.conf");
        std::fs::write(&file, "101\n202\n\nnot-a-number\n  303  \n\u{0}\n404").unwrap();
        let lib = [song(202, "/m/b", "B")];
        assert_eq!(load(&[&file], &lib), ([101, 202, 303, 404].into(), true));
        assert!(!load(&[&file], &[]).1, "nothing to add yet");
        put(&file, &[101, 202].into(), &lib);
        let body = std::fs::read_to_string(&file).unwrap();
        let old: Vec<i64> = body.lines().filter_map(|l| l.trim().parse().ok()).collect();
        assert_eq!(old, [101, 202]);
        assert!(load(&["/nonexistent/liked.conf"], &lib).0.is_empty());
    }
}
