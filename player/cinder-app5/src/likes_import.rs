//! The PC's liked-songs import (`likesync`), applied as the library finishes loading.
//!
//! Same rules as v0.4 (`cinder_core::likes`): the file is the whole list, rows are matched by
//! artist + title, an unmatched file is left for the next load, a consumed one is renamed
//! `.done`. The result takes the place of what was liked (`docs/LIKES_SYNC.md`), is saved
//! (`cinder_core::liked`, with a note of the import, so it is applied once), and only then is the
//! file consumed. It runs on the library-build thread, so a large library never stalls a frame.

use crate::backend::Files;
use cinder_core::liked;
use cinder_core::likes::{self, Applied, Outcome};
use std::collections::{BTreeSet, HashMap};

/// Song `id` as a like keeps it.
pub fn song<'a>(lib: &'a cinder_ui::Library, files: &'a Files, id: i64) -> Option<liked::Song<'a>> {
    let s = lib.songs.get(*files.song.get(&id)?)?;
    Some(liked::Song {
        id,
        path: files.path.get(&id)?,
        artist: &s.artist,
        title: &s.title,
    })
}

/// The liked list for this library, with the PC's import applied, and whether what that changed is
/// saved. `lists` is where it is kept.
pub fn open(lib: &cinder_ui::Library, files: &Files, lists: &[&str]) -> (BTreeSet<i64>, bool) {
    let songs: Vec<_> = lib
        .songs
        .iter()
        .filter_map(|s| song(lib, files, s.object_id))
        .collect();
    let (liked, stale) = liked::load(lists, &songs);
    let find = |id| song(lib, files, id);
    // An import the list holds already only waits for its new name.
    let taken = liked::taken(lists);
    let (held, fresh): (Vec<&str>, Vec<&str>) = lists
        .iter()
        .partition(|l| likes::stamp(l).is_some_and(|s| taken.contains(&s)));
    let import = apply(lib, &fresh);
    let mut now = liked;
    if let Some(named) = import.named {
        let keys = likes::import_keys(&fresh);
        let all = liked::replaced(lists, &now, (named, &keys), find);
        let new: Vec<String> = import.from.iter().filter_map(|l| likes::stamp(l)).collect();
        match liked::save_import(lists, &all, find, &new) {
            Ok(()) => {
                held.iter()
                    .chain(&import.from)
                    .for_each(|l| likes::consume(l));
                return (all, true);
            }
            Err(e) => eprintln!("cinder-app5: liked import not saved, will retry: {e}"),
        }
        // What is on a drive is what is in force: the rest is written again later, and the import
        // keeps its name until then. On none of them, it is tried again at the next load.
        let on = liked::taken(lists);
        if new.iter().any(|s| on.contains(s)) {
            now = all;
        }
        return (now, false);
    }
    if !stale && held.is_empty() {
        return (now, true);
    }
    let done = liked::save(lists, &now, find);
    match &done {
        Ok(()) => held.iter().for_each(|l| likes::consume(l)),
        Err(e) => eprintln!("cinder-app5: likes not written, will retry: {e}"),
    }
    (now, done.is_ok())
}

/// The import found beside each of `liked_paths`, and the songs of `lib` it names.
fn apply<'p>(lib: &cinder_ui::Library, liked_paths: &[&'p str]) -> Applied<'p> {
    // album_id -> the artist the album is filed under, so a featured-artist track is found by the
    // name the PC knows it by (see `likes::resolve`).
    let filed_under: HashMap<i64, &str> = lib
        .album_groups
        .iter()
        .flat_map(|g| {
            g.albums
                .iter()
                .map(move |a| (a.album_id, g.artist.as_str()))
        })
        .collect();
    let songs = lib.songs.iter().map(|s| {
        let filed = filed_under.get(&s.album_id).copied().unwrap_or("");
        (s.object_id, s.artist.as_str(), s.title.as_str(), filed)
    });
    let import = likes::apply_import_in(liked_paths, songs);
    match &import.outcome {
        Outcome::None => {}
        Outcome::Ignored(why) => eprintln!("cinder-app5: liked import ignored: {why}"),
        Outcome::Unresolved(rows) => eprintln!(
            "cinder-app5: liked import: {rows} row(s) matched nothing in the library \
             — left in place for the next boot"
        ),
        Outcome::Applied(n, missing) => {
            eprintln!("cinder-app5: liked import read — {n} liked, {missing} not on this device")
        }
    }
    import
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib() -> cinder_ui::Library {
        let mut lib = cinder_ui::Library::sample();
        lib.songs.truncate(2);
        lib.songs[0].artist = "Bob Marley".into();
        lib.songs[0].title = "No Woman No Cry (Remastered)".into();
        lib.songs[0].object_id = 11;
        lib
    }

    /// A temp dir with a liked list path inside it (the import sits beside it).
    fn dir(name: &str) -> (std::path::PathBuf, String) {
        let d = std::env::temp_dir().join(format!("cinder_li5_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("cinder_liked.conf").to_str().unwrap().to_string();
        (d, p)
    }

    #[test]
    fn matches_by_v04_rules_counts_unknowns_and_does_not_reimport() {
        let (d, path) = dir("ok");
        let file = d.join(likes::IMPORT_NAME);
        std::fs::write(
            &file,
            "# artist\ttitle\nbob marley\tNo Woman No Cry\nNobody\tNothing\n",
        )
        .unwrap();
        let got = apply(&lib(), &[&path]);
        assert_eq!(got.outcome, Outcome::Applied(1, 1));
        assert_eq!(got.named, Some(BTreeSet::from([11])));
        assert_eq!(open(&lib(), &files(11), &[&path]).0, BTreeSet::from([11]));
        assert!(!file.exists() && d.join("cinder_liked_import.tsv.done").exists());
        // A second load finds no file.
        assert_eq!(apply(&lib(), &[&path]).outcome, Outcome::None);
    }

    fn files(id: i64) -> Files {
        Files {
            path: HashMap::from([(id, "/m/no woman.flac".to_string())]),
            song: HashMap::from([(id, 0)]),
            ..Default::default()
        }
    }

    /// The import is the whole list: a song it leaves out was unliked elsewhere. One whose card is
    /// out is judged by its name, and a like from before paths were kept has none, so it stays.
    #[test]
    fn a_song_the_import_leaves_out_is_unliked() {
        let (d, path) = dir("replace");
        let body = "# artist\ttitle\nOn Card\tKept\n";
        std::fs::write(d.join(likes::IMPORT_NAME), body).unwrap();
        let list = "11\n#\t/m/no woman.flac\tBob Marley\tNo Woman No Cry\n\
                    21\n#\t/contents_ext/a.flac\tOn Card\tKept\n\
                    22\n#\t/contents_ext/b.flac\tOn Card\tGone\n77\n";
        std::fs::write(&path, list).unwrap();
        let mut lib = lib();
        // Something of the import is here: with nothing at all it waits.
        lib.songs[1].artist = "On Card".into();
        lib.songs[1].title = "Kept".into();
        lib.songs[1].object_id = 12;
        let (liked, saved) = open(&lib, &files(11), &[&path]);
        assert!(saved && liked.contains(&12) && liked.contains(&77));
        assert!(!liked.contains(&11), "unliked on the PC");
        let now = std::fs::read_to_string(&path).unwrap();
        assert!(now.contains("a.flac") && !now.contains("b.flac"), "{now}");
        assert!(!d.join(likes::IMPORT_NAME).exists());
    }

    /// A save that fails changes nothing and leaves the import for the next load.
    #[test]
    fn an_import_that_cannot_be_saved_waits() {
        let (d, path) = dir("unsaved");
        std::fs::create_dir(&path).unwrap(); // a folder where the list goes: no read, no write
        let import = d.join(likes::IMPORT_NAME);
        std::fs::write(&import, "# artist\ttitle\nbob marley\tNo Woman No Cry\n").unwrap();
        assert_eq!(open(&lib(), &files(11), &[&path]).0, BTreeSet::new());
        assert!(import.exists());
    }

    /// An import lands in the saved list, by path; a later library with other ids still finds it.
    #[test]
    fn an_import_is_saved_and_outlives_new_ids() {
        let (d, path) = dir("open");
        std::fs::write(
            d.join(likes::IMPORT_NAME),
            "# artist\ttitle\nbob marley\tNo Woman No Cry\n",
        )
        .unwrap();
        let mut lib = lib();
        assert_eq!(
            open(&lib, &files(11), &[&path]),
            (BTreeSet::from([11]), true)
        );
        lib.songs[0].object_id = 99;
        assert_eq!(
            open(&lib, &files(99), &[&path]),
            (BTreeSet::from([99]), true)
        );
    }

    #[test]
    fn no_file_changes_nothing() {
        let (d, path) = dir("none");
        let got = apply(&lib(), &[&path]);
        assert_eq!((got.outcome, got.named), (Outcome::None, None));
        assert!(!d.join("cinder_liked.conf").exists());
    }

    #[test]
    fn rows_matching_nothing_stay_for_the_next_load() {
        let (d, path) = dir("none_match");
        std::fs::write(d.join(likes::IMPORT_NAME), "# artist\ttitle\nX\tY\n").unwrap();
        let got = apply(&lib(), &[&path]);
        assert_eq!((got.outcome, got.named), (Outcome::Unresolved(1), None));
        assert!(d.join(likes::IMPORT_NAME).exists());
    }

    /// Two songs by "Artist", One (1) and Two (2), both liked and saved.
    fn two(name: &str) -> (std::path::PathBuf, String, cinder_ui::Library, Files) {
        let (d, path) = dir(name);
        let mut lib = lib();
        for (i, title) in ["One", "Two"].into_iter().enumerate() {
            let s = &mut lib.songs[i];
            (s.object_id, s.title, s.artist) = (i as i64 + 1, title.into(), "Artist".into());
        }
        let files = Files {
            path: HashMap::from([(1, "/a".to_string()), (2, "/b".to_string())]),
            song: HashMap::from([(1, 0), (2, 1)]),
            ..Default::default()
        };
        liked::save(&[&path], &[1, 2].into(), |id| song(&lib, &files, id)).unwrap();
        (d, path, lib, files)
    }

    fn import(d: &std::path::Path, rows: &str) -> std::path::PathBuf {
        let file = d.join(likes::IMPORT_NAME);
        std::fs::write(&file, format!("# artist\ttitle\n{rows}")).unwrap();
        file
    }

    /// What a damaged file leaves out may only be lost: nothing is unliked for it.
    #[test]
    fn a_damaged_import_changes_nothing_and_waits() {
        let (d, path, lib, files) = two("damaged");
        let was = std::fs::read(&path).unwrap();
        for rows in [
            "Artist One\nArtist Two\n",
            "Artist\tOne\nArti",
            "Artist\t\n",
        ] {
            let file = import(&d, rows);
            let got = open(&lib, &files, &[&path]);
            assert_eq!(got, (BTreeSet::from([1, 2]), true), "{rows:?}");
            assert!(file.exists() && std::fs::read(&path).unwrap() == was);
        }
        // Not text at all.
        std::fs::write(d.join(likes::IMPORT_NAME), b"# artist\ttitle\nA\xff\tB\n").unwrap();
        assert_eq!(open(&lib, &files, &[&path]).0.len(), 2);
        // The header alone still says that everything was unliked.
        import(&d, "");
        assert_eq!(open(&lib, &files, &[&path]), (BTreeSet::new(), true));
    }

    /// Cinder's own export, brought back as an import, is the same list.
    #[test]
    fn an_artist_may_start_with_a_hash() {
        let (d, path, mut lib, files) = two("hash");
        lib.songs[0].artist = "#Artist".into();
        lib.songs[1].artist = "# Artist".into();
        liked::save(&[&path], &[1, 2].into(), |id| song(&lib, &files, id)).unwrap();
        let out = std::fs::read_to_string(d.join("cinder_loved.tsv")).unwrap();
        std::fs::write(d.join(likes::IMPORT_NAME), out).unwrap();
        assert_eq!(open(&lib, &files, &[&path]), (BTreeSet::from([1, 2]), true));
        assert!(!d.join(likes::IMPORT_NAME).exists(), "it was applied");
    }

    /// An import that cannot be renamed is applied once: a like made since is kept, whatever is
    /// saved in between, and the next file of that name is a new one.
    #[test]
    fn an_import_that_keeps_its_name_is_not_applied_again() {
        let (d, path, lib, files) = two("rename");
        let find = |id| song(&lib, &files, id);
        let file = import(&d, "Artist\tOne\n");
        let done = d.join("cinder_liked_import.tsv.done");
        std::fs::create_dir(&done).unwrap();
        assert_eq!(open(&lib, &files, &[&path]), (BTreeSet::from([1]), true));
        assert!(file.exists());
        for _ in 0..2 {
            liked::save(&[&path], &[1, 2].into(), find).unwrap();
            assert_eq!(open(&lib, &files, &[&path]), (BTreeSet::from([1, 2]), true));
        }
        // The name is free again: the file goes, and with it the note of it.
        std::fs::remove_dir(&done).unwrap();
        assert_eq!(open(&lib, &files, &[&path]).0.len(), 2);
        assert!(!file.exists() && done.is_file());
        liked::save(&[&path], &[1, 2].into(), find).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("#import"));
        import(&d, "Artist\tTwo\n");
        assert_eq!(open(&lib, &files, &[&path]), (BTreeSet::from([2]), true));
    }

    /// The list is written and the PC's copy is not: what is in force is what is on the drive, it
    /// says it is not done, and the PC still sees its import waiting (so it takes nothing away).
    #[test]
    fn an_import_whose_export_fails_is_in_force_and_waits() {
        let (d, path, lib, files) = two("export");
        let tsv = d.join("cinder_loved.tsv");
        std::fs::remove_file(&tsv).unwrap();
        std::fs::create_dir(&tsv).unwrap();
        let file = import(&d, "Artist\tOne\n");
        assert_eq!(open(&lib, &files, &[&path]), (BTreeSet::from([1]), false));
        let songs: Vec<_> = [1, 2]
            .iter()
            .filter_map(|i| song(&lib, &files, *i))
            .collect();
        assert_eq!(liked::load(&[&path], &songs).0, BTreeSet::from([1]));
        assert!(file.exists());
        // A like made meanwhile, then a start once the copy can be written.
        std::fs::remove_dir(&tsv).unwrap();
        liked::save(&[&path], &[1, 2].into(), |id| song(&lib, &files, id)).unwrap();
        assert_eq!(open(&lib, &files, &[&path]), (BTreeSet::from([1, 2]), true));
        assert!(!file.exists() && std::fs::read_to_string(&tsv).unwrap().contains("Two"));
    }

    /// The card's import matches nothing yet: it waits, whatever became of the player's own.
    #[test]
    fn each_drives_import_is_done_on_its_own() {
        let (d, path, lib, files) = two("internal");
        let (card, there, ..) = two("card");
        let (mine, cards) = (import(&d, "Artist\tOne\n"), import(&card, "No\tSuch\n"));
        assert_eq!(open(&lib, &files, &[&path, &there]).0, BTreeSet::from([1]));
        assert!(!mine.exists() && cards.exists());
    }

    /// The next import may have the last one's length and time: it is told by what it says.
    #[test]
    fn another_import_of_the_same_size_and_time_is_a_new_one() {
        let (d, path, lib, files) = two("same_time");
        for (rows, id) in [("Artist\tOne\n", 1), ("Artist\tTwo\n", 2)] {
            let file = import(&d, rows);
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
            let opened = std::fs::File::options().write(true).open(&file).unwrap();
            opened.set_modified(at).unwrap();
            assert_eq!(open(&lib, &files, &[&path]), (BTreeSet::from([id]), true));
        }
    }

    /// Only the header clears the list, not a note that starts like it.
    #[test]
    fn a_note_is_not_the_header() {
        let (d, path, lib, files) = two("note");
        let file = d.join(likes::IMPORT_NAME);
        std::fs::write(&file, "# artists listed below\n").unwrap();
        assert_eq!(open(&lib, &files, &[&path]).0, BTreeSet::from([1, 2]));
        assert!(file.exists());
    }

    /// One drive cannot be written as an import is applied: the list it still holds is from before,
    /// and what the import unliked does not come back from it. Whichever drive it is, however many
    /// starts it takes, and a like made meanwhile stays.
    #[test]
    fn a_drive_that_missed_an_import_brings_nothing_back() {
        for blocked in [0, 1] {
            let (d, path, mut lib, mut files) = two(&format!("missed_{blocked}"));
            let (card, there, ..) = two(&format!("missed_card_{blocked}"));
            let mut third = lib.songs[0].clone();
            (third.object_id, third.title) = (3, "Three".into());
            lib.songs.push(third);
            files.path.insert(3, "/c".into());
            files.song.insert(3, 2);
            let lists = [path.as_str(), there.as_str()];
            let file = import(&d, "Artist\tOne\n");
            let stop = [&d, &card][blocked].join("cinder_liked.conf.tmp");
            std::fs::create_dir(&stop).unwrap();
            for _ in 0..2 {
                assert_eq!(open(&lib, &files, &lists), (BTreeSet::from([1]), false));
                assert!(file.exists());
            }
            let find = |id| song(&lib, &files, id);
            assert!(liked::save(&lists, &[1, 3].into(), find).is_err());
            assert_eq!(open(&lib, &files, &lists).0, BTreeSet::from([1, 3]));
            std::fs::remove_dir(&stop).unwrap();
            for _ in 0..2 {
                assert_eq!(open(&lib, &files, &lists), (BTreeSet::from([1, 3]), true));
                assert!(!file.exists());
            }
            for drive in [&d, &card] {
                let tsv = std::fs::read_to_string(drive.join("cinder_loved.tsv")).unwrap();
                assert!(tsv.contains("One") && tsv.contains("Three") && !tsv.contains("Two"));
            }
        }
    }

    /// A song on two albums: the copy that is liked stays the only one, sync after sync.
    #[test]
    fn a_like_on_the_second_copy_does_not_spread_to_the_first() {
        let (d, path, mut lib, files) = two("copies");
        lib.songs[1].title = "One".into();
        liked::save(&[&path], &[2].into(), |id| song(&lib, &files, id)).unwrap();
        import(&d, "Artist\tOne\n");
        assert_eq!(open(&lib, &files, &[&path]), (BTreeSet::from([2]), true));
    }

    /// Flint writes the list again when nothing changed. The note of the last one is still in the
    /// list, and this is a new file all the same: a song copied to the player since gets its like.
    #[test]
    fn the_same_list_written_again_is_applied_again() {
        let (d, path, mut lib, mut files) = two("again");
        import(&d, "Artist\tOne\nArtist\tThree\n");
        assert_eq!(open(&lib, &files, &[&path]).0, BTreeSet::from([1]));
        let mut third = lib.songs[0].clone();
        (third.object_id, third.title) = (3, "Three".into());
        lib.songs.push(third);
        files.path.insert(3, "/c".into());
        files.song.insert(3, 2);
        let file = import(&d, "Artist\tOne\nArtist\tThree\n");
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(4);
        let f = std::fs::File::options().write(true).open(file).unwrap();
        f.set_modified(later).unwrap();
        assert_eq!(open(&lib, &files, &[&path]).0, BTreeSet::from([1, 3]));
    }

    /// An import on a card that cannot be written is in force from the internal list. With the card
    /// out, a save must not forget that it was taken: it is still there when the card is back.
    #[test]
    fn a_cards_import_is_not_taken_again_after_a_save_without_the_card() {
        let (d, path, lib, files) = two("note_away");
        let (card, there, ..) = two("note_away_card");
        let lists = [path.as_str(), there.as_str()];
        let file = import(&card, "Artist\tOne\n");
        let stop = card.join("cinder_liked.conf.tmp");
        std::fs::create_dir(&stop).unwrap();
        assert_eq!(open(&lib, &files, &lists).0, BTreeSet::from([1]));
        let out = card.with_extension("out");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::rename(&card, &out).unwrap();
        liked::save(&lists, &[].into(), |id| song(&lib, &files, id)).unwrap();
        std::fs::rename(&out, &card).unwrap();
        std::fs::remove_dir(&stop).unwrap();
        assert!(file.exists() && d.exists());
        assert_eq!(open(&lib, &files, &lists), (BTreeSet::new(), true));
    }
}
