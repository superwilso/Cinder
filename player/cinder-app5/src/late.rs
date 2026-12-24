//! What is liked or rated while the library is being read again, or could not be written. The new
//! library brings its own likes and stars, read from the files a moment before, so these would go
//! out of sight until the next read. Kept by path: a rebuilt database hands the songs new ids.

use crate::backend::Files;
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub struct Late {
    pub liked: HashMap<String, bool>,
    pub stars: HashMap<String, u8>,
}

impl Late {
    /// Put the likes into the new library's, and hand back the stars by its ids.
    pub fn apply(&self, files: &Files, liked: &mut BTreeSet<i64>) -> Vec<(i64, u8)> {
        for (path, on) in &self.liked {
            if let Some(&id) = files.id.get(path) {
                if *on {
                    liked.insert(id);
                } else {
                    liked.remove(&id);
                }
            }
        }
        let stars = self.stars.iter();
        let stars = stars.filter_map(|(p, n)| Some((*files.id.get(p)?, *n)));
        stars.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_like_made_during_a_reload_survives_it() {
        let files = Files {
            id: HashMap::from([
                ("/m/a".into(), 10),
                ("/m/b".into(), 11),
                ("/m/c".into(), 12),
            ]),
            ..Default::default()
        };
        let late = Late {
            liked: HashMap::from([("/m/a".into(), true), ("/m/b".into(), false)]),
            stars: HashMap::from([("/m/c".into(), 4), ("/m/gone".into(), 5)]),
        };
        let mut liked = BTreeSet::from([11, 12]);
        assert_eq!(late.apply(&files, &mut liked), [(12, 4)]);
        assert_eq!(liked, BTreeSet::from([10, 12]));
    }

    #[test]
    fn a_missing_playlist_song_is_not_another_with_its_name() {
        let path = HashMap::from([
            (1, "/m/A/01 Intro.flac".to_string()),
            (2, "/m/B/01 Intro.flac".to_string()),
            (3, "/m/B/02 Song.flac".to_string()),
        ]);
        let files = Files {
            path,
            ..Default::default()
        };
        assert_eq!(files.find("/m/Gone/01 Intro.flac"), None);
        assert_eq!(files.find("B/01 Intro.flac"), Some(2));
        assert_eq!(files.find("/m/Old/02 Song.flac"), Some(3));
    }
}
