//! Library ▸ Database: the song count, the rebuild, and where the songs are.

use crate::backend::Snapshot;
use crate::prefs::{What, ACT_RESCAN};
use cinder_ui::i18n::text;
use cinder_ui::lib5::n_songs;
use cinder_ui::parts5::Chip;
use cinder_ui::set5::{Glyph, Kind, Row};
use cinder_ui::song_lists::{n_albums, n_artists};
use What::*;

pub fn rows(s: &Snapshot, asking: Option<usize>) -> (Vec<Row>, Vec<What>) {
    let lib = &s.library;
    let albums: usize = lib.album_groups.iter().map(|g| g.albums.len()).sum();
    let mut out = vec![Row {
        label: n_songs(lib.songs.len()),
        sub: format!(
            "{}, {}",
            n_albums(albums as u32),
            n_artists(lib.artists.len() as u32)
        ),
        kind: Kind::Hero(Glyph::Library),
    }];
    let mut acts = vec![Sec];
    out.push(Row {
        label: text("Rebuild").into(),
        sub: String::new(),
        kind: Kind::Button(Chip::Off),
    });
    // Switched off half-way it can leave Sony's library file empty, so it says it is at it.
    let note = if s.rescan {
        out[1].label = text("Rebuilding…").into();
        acts.push(Sec);
        text("Reading every file. Keep the player on until it is done")
    } else {
        if asking == Some(1) {
            out[1].label = text("Tap again to do it").into();
            out[1].kind = Kind::Button(Chip::Asking);
        }
        acts.push(Do(ACT_RESCAN, true));
        text("Reads every file again. About two minutes for 5,000 songs")
    };
    out.push(Row {
        label: note.into(),
        sub: String::new(),
        kind: Kind::Note,
    });
    acts.push(Sec);
    // Where they are: the card, and the rest is the player's. Counted as the top line counts:
    // `files` holds the audiobooks' chapters too.
    let (mut card, mut total) = (0, 0);
    for p in lib
        .songs
        .iter()
        .filter_map(|x| s.files.path.get(&x.object_id))
    {
        total += 1;
        card += usize::from(cinder_ui::storage::on_sd(p));
    }
    for (label, n) in [("Player", total - card), ("SD card", card)] {
        // A bare player has no card to name.
        if n == 0 && label == "SD card" {
            continue;
        }
        let share = (n * 100).checked_div(total).unwrap_or(0);
        out.push(Row {
            label: text(label).into(),
            sub: String::new(),
            kind: Kind::Bar(n_songs(n), vec![share as u8]),
        });
        acts.push(Sec);
    }
    (out, acts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// While the library is read again there is nothing to tap, and it says to stay on.
    #[test]
    fn a_running_rebuild_says_so_and_takes_no_second_tap() {
        let _turn = crate::settings::fresh();
        let mut s = Snapshot::default();
        let (r, acts) = rows(&s, None);
        assert_eq!(r[1].label, "Rebuild");
        assert!(matches!(acts[1], Do(ACT_RESCAN, true)));
        s.rescan = true;
        for asking in [None, Some(1)] {
            let (r, acts) = rows(&s, asking);
            assert_eq!(r[1].label, "Rebuilding…");
            assert!(matches!(acts[1], Sec));
            assert!(r[2].label.contains("Keep the player on"));
            assert_eq!(r.len(), acts.len());
        }
    }

    /// A book's chapters are files too, but not songs: the bars add up to the line at the top.
    #[test]
    fn the_bars_add_up_to_the_songs() {
        let _turn = crate::settings::fresh();
        let song = |id| cinder_ui::model::SongRow {
            object_id: id,
            ..Default::default()
        };
        let paths = [
            (1, "/contents/MUSIC/a.flac"),
            (2, "/contents_ext/MUSIC/b.flac"),
            (3, "/contents/LEARNING/c.flac"),
        ];
        let s = Snapshot {
            library: Arc::new(cinder_ui::Library {
                songs: vec![song(1), song(2)],
                ..Default::default()
            }),
            files: Arc::new(crate::backend::Files {
                path: paths.map(|(id, p)| (id, p.into())).into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let bars: Vec<_> = (rows(&s, None).0.into_iter())
            .filter_map(|r| match r.kind {
                Kind::Bar(n, share) => Some((n, share)),
                _ => None,
            })
            .collect();
        assert_eq!(bars, [(n_songs(1), vec![50]), (n_songs(1), vec![50])]);
    }
}
