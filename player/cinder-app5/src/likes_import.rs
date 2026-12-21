//! The PC's liked-songs import (`likesync`), applied as the library finishes loading.
//!
//! Same rules as v0.4 (`cinder_core::likes`): the file is the whole list, rows are matched by
//! artist + title, an unmatched file is left for the next load, a consumed one is renamed
//! `.done`. Like v0.4 the result is merged into what is already liked, then saved. It runs on the
//! library-build thread, so a large library never stalls a frame.

use cinder_core::likes::{self, Outcome};
use std::collections::{BTreeSet, HashMap};

/// Apply the import found beside each of `liked_paths` to `liked`, and save it if one landed.
pub fn apply(lib: &cinder_ui::Library, liked_paths: &[&str], liked: &mut BTreeSet<i64>) -> Outcome {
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
    let (outcome, imported) = likes::apply_import_in(liked_paths, songs);
    match &outcome {
        Outcome::None => {}
        Outcome::Ignored(why) => eprintln!("cinder-app5: liked import ignored: {why}"),
        Outcome::Unresolved(rows) => eprintln!(
            "cinder-app5: liked import: {rows} row(s) matched nothing in the library \
             — left in place for the next boot"
        ),
        Outcome::Applied(n, missing) => {
            eprintln!("cinder-app5: liked import applied — {n} liked, {missing} not on this device")
        }
    }
    if let Some(ids) = imported {
        liked.extend(ids);
        let by_id: HashMap<i64, (&str, &str)> = lib
            .songs
            .iter()
            .map(|s| (s.object_id, (s.artist.as_str(), s.title.as_str())))
            .collect();
        likes::save_all(liked, |id| by_id.get(&id).copied());
    }
    outcome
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
        let mut liked = BTreeSet::new();
        let out = apply(&lib(), &[&path], &mut liked);
        assert_eq!(out, Outcome::Applied(1, 1));
        assert_eq!(liked, BTreeSet::from([11]));
        assert!(!file.exists() && d.join("cinder_liked_import.tsv.done").exists());
        // A second load finds no file. (Saving goes to the fixed device volumes, `save_all`.)
        assert_eq!(apply(&lib(), &[&path], &mut liked), Outcome::None);
    }

    #[test]
    fn no_file_changes_nothing() {
        let (d, path) = dir("none");
        let mut liked = BTreeSet::from([5]);
        assert_eq!(apply(&lib(), &[&path], &mut liked), Outcome::None);
        assert_eq!(liked, BTreeSet::from([5]));
        assert!(!d.join("cinder_liked.conf").exists());
    }

    #[test]
    fn rows_matching_nothing_stay_for_the_next_load() {
        let (d, path) = dir("none_match");
        std::fs::write(d.join(likes::IMPORT_NAME), "# artist\ttitle\nX\tY\n").unwrap();
        let mut liked = BTreeSet::new();
        assert_eq!(apply(&lib(), &[&path], &mut liked), Outcome::Unresolved(1));
        assert!(d.join(likes::IMPORT_NAME).exists() && liked.is_empty());
    }
}
