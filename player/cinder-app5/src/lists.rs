//! The playlists the player owns: `.m3u8` files (`cinder_core::playlists`), edited on the backend
//! thread. The rows the screens show are rebuilt from the files and the library after each edit.

use crate::backend::Snapshot;
use cinder_core::playlists::{Playlist, Store};
use cinder_ui::model::{PlaylistRow, SongRow};
use std::sync::Arc;

#[derive(Debug)]
pub enum Edit {
    /// A new playlist of these songs.
    New(String, Vec<i64>),
    Add(i64, Vec<i64>),
    Rename(i64, String),
    Delete(i64),
    /// Its songs, in this order: a move or a song taken out.
    Order(i64, Vec<i64>),
    /// Its cover: a song's file (and its album), or None for the automatic one.
    Cover(i64, Option<String>, i64),
    /// Keep song `at` of the playlist with the one above it (true), or not (false): its own glue.
    Join(i64, usize, bool),
}

/// Carry `e` out and put the new rows in the snapshot. The answer is what to tell the listener.
pub fn apply(store: &mut Store, s: &mut Snapshot, e: Edit) -> String {
    let text = cinder_ui::i18n::text;
    let named = |s: &Snapshot, id| {
        let row = s.playlists.iter().find(|p| p.id == id);
        row.map_or(String::new(), |p| p.name.clone())
    };
    let touched = match &e {
        Edit::New(..) => None,
        Edit::Add(id, _)
        | Edit::Rename(id, _)
        | Edit::Delete(id)
        | Edit::Order(id, _)
        | Edit::Cover(id, ..)
        | Edit::Join(id, ..) => Some(*id),
    };
    let done = match e {
        Edit::New(name, ids) => {
            let items = items(s, &ids);
            store.create(&name).and_then(|id| {
                store.add_many(id, &items)?;
                s.made = (s.made.0 + 1, id);
                Ok(cinder_ui::ui_format!("Saved as {name}", name = name))
            })
        }
        Edit::Add(id, ids) => {
            let items = items(s, &ids);
            let name = named(s, id);
            store.add_many(id, &items).map(|n| match n {
                0 => cinder_ui::ui_format!("Already in {name}", name = name),
                _ => cinder_ui::ui_format!("Added to {name}", name = name),
            })
        }
        Edit::Rename(id, name) => store
            .rename(id, &name)
            .map(|_| cinder_ui::ui_format!("Renamed to {name}", name = name)),
        Edit::Delete(id) => {
            let name = named(s, id);
            store
                .delete(id)
                .map(|_| cinder_ui::ui_format!("Deleted {name}", name = name))
        }
        Edit::Cover(id, path, album) => {
            let done = store
                .set_cover(id, path.as_deref())
                .map(|_| text("Cover changed").to_string());
            s.playlists = Arc::new(merged(store, s, touched));
            // The row keeps the album the listener chose (`row` cannot know it).
            let mut rows = (*s.playlists).clone();
            let kept = done.is_ok() && album != 0;
            if let Some(p) = rows.iter_mut().find(|p| p.id == id && kept) {
                p.cover_album_id = album;
            }
            s.playlists = Arc::new(rows);
            return done.unwrap_or_else(|e| {
                eprintln!("cinder-app5: playlist cover: {e}");
                text("Not saved: the storage is busy or full").to_string()
            });
        }
        Edit::Join(id, at, on) => {
            let Some(list) = store.get(id) else {
                return String::new();
            };
            let resolved: Vec<Option<i64>> =
                list.entries.iter().map(|e| s.files.find(&e.uri)).collect();
            // The songs as the screens count them: the entries the library could resolve.
            let members: Vec<(usize, i64)> = resolved
                .iter()
                .enumerate()
                .filter_map(|(k, r)| Some((k, (*r)?)))
                .collect();
            let order: Vec<i64> = members.iter().map(|m| m.1).collect();
            let glued: Vec<bool> = members
                .iter()
                .enumerate()
                .map(|(j, m)| match j == at {
                    true => on && j > 0,
                    false => list.entries[m.0].glued,
                })
                .collect();
            store
                .reorder(id, &resolved, &order, &glued)
                .map(|_| String::new())
        }
        Edit::Order(id, order) => {
            let Some(list) = store.get(id) else {
                return String::new();
            };
            let resolved: Vec<Option<i64>> =
                list.entries.iter().map(|e| s.files.find(&e.uri)).collect();
            // Each song keeps its glue to the one above, except the first, which has none.
            let glued: Vec<bool> = order
                .iter()
                .enumerate()
                .map(|(i, oid)| {
                    let at = resolved.iter().position(|r| *r == Some(*oid));
                    i > 0 && at.is_some_and(|k| list.entries[k].glued)
                })
                .collect();
            store
                .reorder(id, &resolved, &order, &glued)
                .map(|_| String::new())
        }
    };
    s.playlists = Arc::new(merged(store, s, touched));
    done.unwrap_or_else(|e| {
        eprintln!("cinder-app5: playlist: {e}");
        text("Not saved: the storage is busy or full").to_string()
    })
}

/// Read every playlist file again. The store is opened for its one-query name lookup: a list from
/// the card names its songs by relative paths, and `Files::find` would read every path for each.
pub fn reread(store: &mut Store, s: &mut Snapshot, db: &str) {
    use cinder_core::playlists::{merge, rows, DIR};
    let Ok(db) = cinder_db::Db::open(db) else {
        return;
    };
    *store = Store::open(DIR);
    store.relink(|| db.tracks(cinder_db::Sort::Title).unwrap_or_default());
    let mut all = merge(rows(store, Some(&db)), &s.library.playlists);
    crate::playlist_picture::mark(store, &mut all);
    cinder_core::library::auto_playlist_covers(&mut all);
    eprintln!("cinder-app5: playlists read again: {}", store.lists.len());
    s.playlists = Arc::new(all);
}

/// (path, label) of these songs, as the files keep them.
fn items(s: &Snapshot, ids: &[i64]) -> Vec<(String, String)> {
    ids.iter()
        .filter_map(|id| {
            let (r, path) = (s.row(*id)?, s.files.path.get(id)?);
            Some((path.clone(), format!("{} - {}", r.artist, r.title)))
        })
        .collect()
}

/// Ours from the files, and the read-only ones already shown, one row a name. A list that was not
/// `touched` keeps the row it has: finding every list's songs again took about a second on the
/// player (12-21).
fn merged(store: &Store, s: &Snapshot, touched: Option<i64>) -> Vec<PlaylistRow> {
    let kept = |id| {
        let old = s
            .playlists
            .iter()
            .find(|p| p.id == id && touched != Some(id));
        old.cloned()
    };
    let ours = store.lists.iter();
    let ours = ours.map(|l| kept(l.id).unwrap_or_else(|| row(l, s)));
    let ours = ours.collect();
    let sonys: Vec<PlaylistRow> = s
        .playlists
        .iter()
        .filter(|p| !p.user && !p.smart)
        .cloned()
        .collect();
    let mut rows = cinder_core::playlists::merge(ours, &sonys);
    crate::playlist_picture::mark(store, &mut rows);
    cinder_core::library::auto_playlist_covers(&mut rows);
    rows
}

fn row(l: &Playlist, s: &Snapshot) -> PlaylistRow {
    let members: Vec<(&SongRow, bool)> = l
        .entries
        .iter()
        .filter_map(|e| Some((s.row(s.files.find(&e.uri)?)?, e.glued)))
        .collect();
    let old = s.playlists.iter().find(|p| p.id == l.id);
    PlaylistRow {
        id: l.id,
        name: l.name.clone(),
        tracks: l.entries.len() as u32,
        art: l.name.clone(),
        glued: members
            .iter()
            .enumerate()
            .map(|(i, m)| i > 0 && m.1)
            .collect(),
        track_list: members.into_iter().map(|m| m.0.clone()).collect(),
        user: !l.read_only,
        edited: l.edited.is_some(),
        edited_at: l.edited_at(),
        cover_custom: l.cover_is_custom(),
        // A chosen cover stays; the automatic one follows the songs (`auto_playlist_covers`).
        cover_album_id: old
            .filter(|_| l.cover_is_custom())
            .map_or(0, |p| p.cover_album_id),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A playlist made, filled, reordered, renamed and deleted: the rows and the files agree.
    #[test]
    fn a_playlist_is_made_edited_and_deleted() {
        let dir = std::env::temp_dir().join(format!("app5-lists-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut store = Store {
            dir: dir.clone(),
            lists: Vec::new(),
        };
        let lib = cinder_ui::Library::sample();
        let ids: Vec<i64> = lib.songs.iter().map(|r| r.object_id).collect();
        let path = |id: &i64| (*id, format!("/m/{id}.flac"));
        let files = crate::backend::Files {
            path: ids.iter().map(path).collect(),
            id: ids.iter().map(path).map(|(i, p)| (p, i)).collect(),
            song: crate::backend::rows_of(&lib),
            ..Default::default()
        };
        let mut s = Snapshot {
            library: Arc::new(lib),
            files: Arc::new(files),
            ..Default::default()
        };
        let say = apply(&mut store, &mut s, Edit::New("Run".into(), ids[..3].into()));
        assert_eq!(say, "Saved as Run");
        let id = s.playlists[0].id;
        let songs = |s: &Snapshot| -> Vec<i64> {
            let l = &s.playlists[0].track_list;
            l.iter().map(|t| t.object_id).collect()
        };
        assert_eq!(songs(&s), ids[..3]);
        let say = apply(&mut store, &mut s, Edit::Add(id, vec![ids[0]]));
        assert_eq!(say, "Already in Run");
        apply(&mut store, &mut s, Edit::Add(id, vec![ids[4]]));
        apply(
            &mut store,
            &mut s,
            Edit::Order(id, vec![ids[4], ids[0], ids[2]]),
        );
        assert_eq!(songs(&s), [ids[4], ids[0], ids[2]]);
        apply(&mut store, &mut s, Edit::Rename(id, "Walk".into()));
        assert_eq!(s.playlists[0].name, "Walk");
        // A list with relative paths (a PC made it) keeps its songs when another one is edited.
        let rel = format!("#EXTM3U\n../m/{}.flac\nm/{}.flac\n", ids[2], ids[1]);
        std::fs::write(dir.join("PC.m3u8"), rel).unwrap();
        store = Store::open(&dir);
        apply(&mut store, &mut s, Edit::Add(id, vec![ids[5]]));
        let pc = s.playlists.iter().find(|l| l.name == "PC").unwrap();
        let got: Vec<i64> = pc.track_list.iter().map(|t| t.object_id).collect();
        assert_eq!(got, [ids[2], ids[1]]);
        std::fs::remove_file(dir.join("PC.m3u8")).unwrap();
        store = Store::open(&dir);
        let files = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(files, 1);
        apply(&mut store, &mut s, Edit::Delete(id));
        assert!(s.playlists.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A PC's list with an audiobook chapter in it keeps the chapter through an edit here.
    #[test]
    fn a_chapter_in_a_playlist_survives_a_reorder() {
        let dir = std::env::temp_dir().join(format!("app5-lists-book-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // The sample's chapters are copies of its songs: a real one is not a song.
        let mut lib = cinder_ui::Library::sample();
        let (song, other) = (lib.songs[0].object_id, lib.songs[1].object_id);
        let chapter = 900_001;
        lib.books[1].chapters[0].object_id = chapter;
        let uri = lib.books[1].paths[0].clone();
        let mut files = crate::backend::Files {
            song: crate::backend::rows_of(&lib),
            ..Default::default()
        };
        for (id, path) in [
            (song, "/m/a.flac".to_string()),
            (chapter, uri.clone()),
            (other, "/m/b.flac".to_string()),
        ] {
            files.id.insert(path.clone(), id);
            files.path.insert(id, path);
        }
        let body = format!("#EXTM3U\n/m/a.flac\n{uri}\n");
        std::fs::write(dir.join("PC.m3u8"), body).unwrap();
        let mut store = Store::open(&dir);
        let id = store.lists[0].id;
        let mut s = Snapshot {
            library: Arc::new(lib),
            files: Arc::new(files),
            ..Default::default()
        };
        apply(&mut store, &mut s, Edit::Add(id, vec![other]));
        let shown: Vec<i64> = s.playlists[0]
            .track_list
            .iter()
            .map(|t| t.object_id)
            .collect();
        // What Up Next's editor does with the rows it has: the first song to the end.
        let mut order = shown.clone();
        order.rotate_left(1);
        apply(&mut store, &mut s, Edit::Order(id, order));
        let saved = std::fs::read_to_string(dir.join("PC.m3u8")).unwrap();
        // Up Next ▸ Save with a book in it: the new playlist has its chapters.
        apply(&mut store, &mut s, Edit::New("Book".into(), vec![chapter]));
        let made = std::fs::read_to_string(dir.join("Book.m3u8")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(
            made.contains(&uri),
            "an empty playlist was said to be saved: {made}"
        );
        assert_eq!(shown, [song, chapter, other]);
        assert!(saved.contains(&uri), "the chapter was deleted: {saved}");
    }

    /// A playlist's own join is its `#CINDER-GLUE` line, survives a reorder and a reread, and a
    /// file of v0.5's other joins beside the playlists changes nothing for v0.4 reading them.
    #[test]
    fn a_playlist_join_is_its_own_glue_line() {
        let dir = std::env::temp_dir().join(format!("app5-lists-glue-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut store = Store {
            dir: dir.clone(),
            lists: Vec::new(),
        };
        let lib = cinder_ui::Library::sample();
        let ids: Vec<i64> = lib.songs.iter().map(|r| r.object_id).collect();
        let path = |id: &i64| (*id, format!("/m/{id}.flac"));
        let files = crate::backend::Files {
            path: ids.iter().map(path).collect(),
            id: ids.iter().map(path).map(|(i, p)| (p, i)).collect(),
            song: crate::backend::rows_of(&lib),
            ..Default::default()
        };
        let mut s = Snapshot {
            library: Arc::new(lib),
            files: Arc::new(files),
            ..Default::default()
        };
        apply(&mut store, &mut s, Edit::New("Run".into(), ids[..4].into()));
        let id = s.playlists[0].id;
        apply(&mut store, &mut s, Edit::Join(id, 2, true));
        assert_eq!(s.playlists[0].glued, [false, false, true, false]);
        apply(&mut store, &mut s, Edit::Join(id, 0, true));
        assert!(!s.playlists[0].glued[0], "nothing above the first song");
        // Moving the joined song keeps its glue with it, as v0.4 does.
        apply(
            &mut store,
            &mut s,
            Edit::Order(id, vec![ids[0], ids[2], ids[1], ids[3]]),
        );
        let body = std::fs::read_to_string(dir.join("Run.m3u8")).unwrap();
        assert_eq!(body.matches("#CINDER-GLUE").count(), 1, "{body}");
        std::fs::write(dir.join("glue5.conf"), "e\t/m/1.flac\t/m/2.flac\n").unwrap();
        let back = Store::open(&dir);
        assert_eq!(back.lists.len(), 1, "the other file is not a playlist");
        assert_eq!(back.lists[0].entries.iter().filter(|e| e.glued).count(), 1);
        apply(&mut store, &mut s, Edit::Join(id, 1, false));
        apply(&mut store, &mut s, Edit::Join(id, 2, false));
        assert!(!std::fs::read_to_string(dir.join("Run.m3u8"))
            .unwrap()
            .contains("#CINDER-GLUE"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
